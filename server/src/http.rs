//! HTTP/1.1 on the loopback address: the guard (`server/guard.js`), the way answers are sent
//! (`send` in index.js: JSON, `no-store`, gzip over 4 KB when asked) and a thread per request,
//! so a K0 Desk waiting on `/api/desk/next` holds up nobody.

use crate::App;
use k0_core::js;
use serde_json::Value;
use std::io::{Read, Write};
use std::sync::Arc;

/// The names this machine answers to.
pub const NAMES: [&str; 4] = ["127.0.0.1", "localhost", "k0.localhost", "[::1]"];

/// `allowed(headers, port)`.
pub fn allowed(host: Option<&str>, origin: Option<&str>, port: u16) -> bool {
    let host = host.unwrap_or("");
    if !NAMES.iter().any(|n| host == format!("{n}:{port}")) {
        return false;
    }
    match origin {
        Some(o) if !o.is_empty() => NAMES.iter().any(|n| o == format!("http://{n}:{port}")),
        _ => true,
    }
}

pub const COMPRESS_OVER: usize = 4096;
pub const MAX_BODY: usize = 1_000_000;

/// A request as the router reads it.
pub struct Req {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub raw_body: Result<String, String>,
    pub host: String,
}

impl Req {
    /// `url.searchParams.get(name)`.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn has_param(&self, name: &str) -> bool {
        self.query.iter().any(|(k, _)| k == name)
    }

    /// `readBody(req)`: `{}` when empty, the parsed JSON otherwise, or the error the reader threw.
    pub fn body(&self) -> Result<Value, String> {
        let raw = self.raw_body.clone()?;
        if raw.is_empty() {
            return Ok(Value::Object(Default::default()));
        }
        serde_json::from_str(&raw).map_err(|e| json_error(&raw, &e))
    }
}

fn json_error(raw: &str, e: &serde_json::Error) -> String {
    if e.is_eof() {
        "Unexpected end of JSON input".into()
    } else {
        let at = raw.lines().take(e.line().saturating_sub(1)).map(|l| l.len() + 1).sum::<usize>()
            + e.column().saturating_sub(1);
        let c = raw.get(at..).and_then(|s| s.chars().next()).unwrap_or(' ');
        format!("Unexpected token '{c}', \"{}\" is not valid JSON", raw.chars().take(30).collect::<String>())
    }
}

/// An answer.
pub struct Reply {
    pub code: u16,
    pub content_type: Option<&'static str>,
    pub body: Vec<u8>,
    pub json: bool,
    /// More headers, in order (a file's own content-type, content-disposition, location…).
    pub headers: Vec<(String, String)>,
}

impl Reply {
    pub fn json(code: u16, v: &Value) -> Reply {
        Reply {
            code,
            content_type: Some("application/json; charset=utf-8"),
            body: js::stringify(v).into_bytes(),
            json: true,
            headers: vec![],
        }
    }

    pub fn text(code: u16, ct: Option<&'static str>, t: &str) -> Reply {
        Reply { code, content_type: ct, body: t.as_bytes().to_vec(), json: false, headers: vec![] }
    }

    /// Bytes as they are, with the headers given (content-type among them).
    pub fn raw(code: u16, headers: Vec<(String, String)>, body: Vec<u8>) -> Reply {
        Reply { code, content_type: None, body, json: false, headers }
    }
}

fn percent_decode(s: &str, plus: bool) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' if plus => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let h = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                match h {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What `new URL(req.url, base)` does to the path: `.` and `..` segments (also as `%2e`) are
/// resolved, so `/api/site/x/../../etc` is `/api/etc` — as old k0 saw it.
pub fn remove_dot_segments(path: &str) -> String {
    let mut out: Vec<&str> = vec![];
    let segs: Vec<&str> = path.split('/').skip(1).collect();
    let n = segs.len();
    for (i, seg) in segs.iter().enumerate() {
        let lower = seg.to_ascii_lowercase();
        let dot = lower == "." || lower == "%2e";
        let dotdot = matches!(lower.as_str(), ".." | ".%2e" | "%2e." | "%2e%2e");
        if dotdot {
            out.pop();
            if i == n - 1 {
                out.push("");
            }
        } else if dot {
            if i == n - 1 {
                out.push("");
            }
        } else {
            out.push(seg);
        }
    }
    format!("/{}", out.join("/"))
}

/// `new URLSearchParams(query)`.
pub fn parse_query(q: &str) -> Vec<(String, String)> {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (percent_decode(k, true), percent_decode(v, true))
        })
        .collect()
}

/// Serves until the server is unblocked (`Handle::shutdown`).
pub fn serve_on(app: Arc<App>, server: &tiny_http::Server, port: u16) {
    for request in server.incoming_requests() {
        let app = app.clone();
        std::thread::spawn(move || handle(app, request, port));
    }
}

/// `GET /api/session/<id>/stream`: the session whose stream is asked for.
pub fn stream_of(method: &str, url: &str) -> Option<String> {
    if !method.eq_ignore_ascii_case("GET") {
        return None;
    }
    let path = url.split(['?', '#']).next().unwrap_or("");
    let rest = path.strip_prefix("/api/session/")?;
    let (id, tail) = rest.split_once('/')?;
    let id = percent_decode(id, false);
    let ok = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    (tail == "stream" && ok).then_some(id)
}

pub fn header<'a>(r: &'a tiny_http::Request, name: &str) -> Option<&'a str> {
    r.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
}

fn handle(app: Arc<App>, mut request: tiny_http::Request, port: u16) {
    let host = header(&request, "host").map(String::from);
    let origin = header(&request, "origin").map(String::from);
    if !allowed(host.as_deref(), origin.as_deref(), port) {
        let r =
            Reply::text(403, Some("text/plain; charset=utf-8"), "k0 only answers to its own address on this machine.");
        respond(request, r, false);
        return;
    }
    // A session's live stream holds its connection for as long as somebody listens: written
    // straight to the socket, a line at a time, never through the answer below.
    if let Some(session) = stream_of(request.method().as_str(), request.url()) {
        let app2 = app.clone();
        let stopping = move || app2.stopping.load(std::sync::atomic::Ordering::Relaxed);
        crate::relay::stream(request.into_writer(), &session, stopping);
        return;
    }
    let may_zip = header(&request, "accept-encoding")
        .map(|a| a.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|w| w == "gzip"))
        .unwrap_or(false);
    let url = request.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let path = remove_dot_segments(path.split('#').next().unwrap_or(""));
    let query = parse_query(query.split('#').next().unwrap_or(""));
    let method = request.method().as_str().to_uppercase();
    let mut raw = Vec::new();
    let raw_body = match request.as_reader().take(MAX_BODY as u64 * 4 + 1).read_to_end(&mut raw) {
        Ok(_) => {
            let s = String::from_utf8_lossy(&raw).into_owned();
            if s.encode_utf16().count() > MAX_BODY { Err("Request body too large".to_string()) } else { Ok(s) }
        }
        Err(e) => Err(e.to_string()),
    };
    let req = Req { method: method.clone(), path: path.clone(), query, raw_body, host: host.unwrap_or_default() };
    let reply = if path.starts_with("/api/") {
        crate::api::api(&app, &req)
    } else if path == "/auth/callback" && method == "GET" {
        crate::services::cloud::auth_callback(&app, &req)
    } else if path == "/files.html" && method == "GET" {
        // The one page this server has: a document laid out for paper, what the PDF prints.
        crate::services::print::serve(&app, &req)
    } else {
        Reply::text(404, None, "Not found")
    };
    respond(request, reply, may_zip);
    if method != "GET" && path.starts_with("/api/") {
        crate::tick::wake(&app, 0);
    }
}

pub fn respond(request: tiny_http::Request, reply: Reply, may_zip: bool) {
    let mut headers: Vec<tiny_http::Header> = vec![];
    let mut push = |k: &str, v: &str| {
        if let Ok(h) = tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()) {
            headers.push(h);
        }
    };
    if let Some(ct) = reply.content_type {
        push("content-type", ct);
    }
    for (k, v) in &reply.headers {
        push(k, v);
    }
    // Which program is answering: K0 Desk and the skills can tell the Rust engine from old k0.
    push("x-k0-engine", "rust");
    let mut body = reply.body;
    if reply.json {
        push("cache-control", "no-store");
        if may_zip && body.len() >= COMPRESS_OVER {
            let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            if z.write_all(&body).is_ok() {
                if let Ok(zipped) = z.finish() {
                    body = zipped;
                    push("content-encoding", "gzip");
                }
            }
        }
    }
    let mut response = tiny_http::Response::from_data(body).with_status_code(reply.code);
    for h in headers {
        response.add_header(h);
    }
    let _ = request.respond(response);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guard() {
        assert!(allowed(Some("127.0.0.1:4319"), None, 4319));
        assert!(allowed(Some("localhost:4319"), Some("http://localhost:4319"), 4319));
        assert!(allowed(Some("k0.localhost:4319"), Some(""), 4319));
        assert!(allowed(Some("[::1]:4319"), None, 4319));
        assert!(!allowed(Some("127.0.0.1:4320"), None, 4319));
        assert!(!allowed(Some("evil.com:4319"), None, 4319));
        assert!(!allowed(None, None, 4319));
        assert!(!allowed(Some("127.0.0.1:4319"), Some("http://evil.com"), 4319));
        assert!(!allowed(Some("127.0.0.1:4319"), Some("https://127.0.0.1:4319"), 4319));
        assert!(!allowed(Some("127.0.0.1"), None, 4319));
    }

    #[test]
    fn the_stream_route() {
        assert_eq!(stream_of("GET", "/api/session/abc-123/stream"), Some("abc-123".into()));
        assert_eq!(stream_of("GET", "/api/session/abc/stream?x=1"), Some("abc".into()));
        assert_eq!(stream_of("POST", "/api/session/abc/stream"), None);
        assert_eq!(stream_of("GET", "/api/session/abc/send"), None);
        assert_eq!(stream_of("GET", "/api/session/../stream"), None);
        assert_eq!(stream_of("GET", "/api/session//stream"), None);
    }

    #[test]
    fn dot_segments() {
        assert_eq!(remove_dot_segments("/api/site/x/../../etc/passwd"), "/api/etc/passwd");
        assert_eq!(remove_dot_segments("/api/./status"), "/api/status");
        assert_eq!(remove_dot_segments("/a/%2E%2e/b"), "/b");
        assert_eq!(remove_dot_segments("/a/b/.."), "/a/");
        assert_eq!(remove_dot_segments("/"), "/");
        assert_eq!(remove_dot_segments("/api/board"), "/api/board");
    }

    #[test]
    fn queries() {
        assert_eq!(
            parse_query("repo=%2Ftmp%2Fa+b&x"),
            vec![("repo".into(), "/tmp/a b".into()), ("x".into(), "".into())]
        );
    }
}

//! `server/cloud.js`: k0 Cloud — the account, the session file, keys, and the rows going up and
//! coming down. The only file that talks to the cloud: everything that leaves this machine for it
//! goes through the few functions below, and every request through `app.run.http` (Supabase over
//! plain HTTPS, no client library).
//!
//! The address and the key are the public, publishable ones of cloud.js; `K0_CLOUD_URL` and
//! `K0_CLOUD_KEY` replace them, `K0_CLOUD_FILE` moves the session file, and `K0_CLOUD=off`
//! (`app.cfg.cloud` false) switches all of it off. Tests point the app at a stand-in with
//! [`use_endpoint`] rather than through the environment, which every test thread shares.
//!
//! Node's module-level `saved`, `online`, `lastError`, `pending` and `providersSeen` live in
//! [`State`]. The routes `GET /api/cloud`, `POST /api/cloud/login|logout|sync`,
//! `GET|POST /api/cloud/move` ([`api`], index.js `cloudApi`) and `GET /auth/callback`
//! ([`auth_callback`], index.js `authCallback`) are here too.

use crate::App;
use crate::api::{Res, body_obj, send};
use crate::http::{Reply, Req};
use crate::services::run::HttpReq;
use crate::services::sync;
use base64::Engine;
use k0_core::journal;
use k0_core::js::{self, Row};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

const DEFAULT_URL: &str = "https://pegjzrbsogextluajmjm.supabase.co";
const DEFAULT_KEY: &str = "sb_publishable_Q-kGvSLvbsxiFikQxO1UEA_QiDsCamH";

/// The two ways in. A third is a decision, not a line of code.
pub const PROVIDERS: [&str; 2] = ["github", "google"];

const TIMEOUT: Duration = Duration::from_millis(8000);
const KEY_TIMEOUT: Duration = Duration::from_millis(2500);

/// What cloud.js keeps at module level.
#[derive(Default)]
pub struct State {
    /// `saved` and `savedAt`: the session file as last read, and its mtime then.
    saved: Mutex<Option<(Row, f64)>>,
    /// `online` (null until the first request) and `lastError`.
    heard: Mutex<(Option<bool>, Option<String>)>,
    /// `pending`: the verifier of the sign-in started last, and when.
    pending: Mutex<Option<(String, i64)>>,
    /// `providersSeen`.
    providers_seen: Mutex<Option<(Vec<String>, i64)>>,
    /// For tests: the endpoint and key instead of the environment's.
    endpoint: Mutex<Option<(String, String)>>,
}

/// A failed request, the way cloud.js throws it: a message, maybe an HTTP status, and whether the
/// cloud could not be reached at all.
#[derive(Debug, Clone, PartialEq)]
pub struct CloudError {
    pub message: String,
    pub status: Option<u16>,
    pub offline: bool,
}

impl CloudError {
    pub fn new(message: impl Into<String>) -> CloudError {
        CloudError { message: message.into(), status: None, offline: false }
    }
}

impl From<k0_core::Error> for CloudError {
    fn from(e: k0_core::Error) -> Self {
        CloudError::new(e.0)
    }
}

pub type CloudResult<T> = Result<T, CloudError>;

/// For tests: talk to `url` with `key` instead of the environment's endpoint.
pub fn use_endpoint(app: &App, url: &str, key: &str) {
    *app.svc.cloud.endpoint.lock().unwrap() = Some((url.to_string(), key.to_string()));
}

/// `enabled()`: `K0_CLOUD` is not `off`.
pub fn enabled(app: &App) -> bool {
    app.cfg.cloud
}

fn base(app: &App) -> String {
    let url = match &*app.svc.cloud.endpoint.lock().unwrap() {
        Some((u, _)) => u.clone(),
        None => std::env::var("K0_CLOUD_URL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| DEFAULT_URL.into()),
    };
    url.trim_end_matches('/').to_string()
}

fn api_key(app: &App) -> String {
    match &*app.svc.cloud.endpoint.lock().unwrap() {
        Some((_, k)) => k.clone(),
        None => std::env::var("K0_CLOUD_KEY").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| DEFAULT_KEY.into()),
    }
}

/// `FILE`: where the sign-in is kept, beside the database, readable by its owner only.
pub fn file(app: &App) -> PathBuf {
    std::env::var("K0_CLOUD_FILE")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| app.cfg.k0_home.join("cloud.json"))
}

// ── What is kept on disk ─────────────────────────────────────────────────────

fn mtime(app: &App) -> f64 {
    std::fs::metadata(file(app))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// A version 4 UUID, as `crypto.randomUUID()` writes it.
pub fn random_uuid() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::getrandom(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// `load()`: the session file, read again whenever it changed on disk (a sign-in finished by
/// another k0 process is seen without a restart), with a machine id made on first use.
fn load(app: &App) -> Row {
    let st = &app.svc.cloud;
    let mut saved = st.saved.lock().unwrap();
    if let Some((s, at)) = saved.as_ref() {
        if *at == mtime(app) {
            return s.clone();
        }
    }
    let mut s = match std::fs::read_to_string(file(app)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        Some(Value::Object(m)) => m,
        _ => Row::new(),
    };
    let mut at = mtime(app);
    if !js::opt_truthy(s.get("machine")) {
        s.insert("machine".into(), random_uuid().into());
        at = write_file(app, &s).unwrap_or(at);
    }
    *saved = Some((s.clone(), at));
    s
}

/// Writes the file with mode 0600 (said again with chmod: `mode` only applies to a new file).
/// A sign-in that cannot be written down is an annoyance, not a reason for the board to stop.
fn write_file(app: &App, s: &Row) -> Option<f64> {
    let f = file(app);
    if let Some(dir) = f.parent() {
        std::fs::create_dir_all(dir).ok()?;
    }
    let text = js::stringify_pretty(&Value::Object(s.clone()), 2);
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let mut h = open.open(&f).ok()?;
    std::io::Write::write_all(&mut h, text.as_bytes()).ok()?;
    // On Windows the file is private by being under the person's own profile.
    #[cfg(unix)]
    std::fs::set_permissions(&f, std::os::unix::fs::PermissionsExt::from_mode(0o600)).ok()?;
    Some(mtime(app))
}

/// `load()`, a change, `store()`.
fn change(app: &App, f: impl FnOnce(&mut Row)) -> Row {
    let mut s = load(app);
    f(&mut s);
    let mut saved = app.svc.cloud.saved.lock().unwrap();
    let at = write_file(app, &s).unwrap_or(0.0);
    *saved = Some((s.clone(), at));
    s
}

/// `reset()`, for the tests: forget what was read, so the next call reads the file again.
pub fn reset(app: &App) {
    let st = &app.svc.cloud;
    *st.saved.lock().unwrap() = None;
    *st.heard.lock().unwrap() = (None, None);
    *st.pending.lock().unwrap() = None;
}

/// `machine()`: this machine's id in the cloud, made once and kept in the session file.
pub fn machine(app: &App) -> String {
    js::str_or_empty(load(app).get("machine"))
}

// ── Being online ─────────────────────────────────────────────────────────────

fn heard(app: &App, ok: bool, error: Option<&str>) {
    let was = std::mem::replace(&mut *app.svc.cloud.heard.lock().unwrap(), (Some(ok), if ok { None } else { error.map(String::from) }));
    // Only when it changes: with no network it is asked every few seconds.
    match (was.0, ok) {
        (Some(true) | None, false) => journal::note_in(&app.cfg.k0_home, "k0 Cloud does not answer", ""),
        (Some(false), true) => journal::note_in(&app.cfg.k0_home, "k0 Cloud answers again", ""),
        _ => {}
    }
}

#[derive(Default)]
struct Opts {
    body: Option<Value>,
    token: Option<String>,
    timeout: Option<Duration>,
    prefer: Option<&'static str>,
}

/// `request()`: one call to the cloud. The answer's JSON (or its text when it is not JSON, or
/// null when empty); a refusal carries the cloud's own sentence and the status.
fn request(app: &App, method: &str, url: &str, o: Opts) -> CloudResult<Value> {
    let mut req = HttpReq::new(method, url).header("apikey", api_key(app)).header("accept", "application/json");
    if o.body.is_some() {
        req = req.header("content-type", "application/json");
    }
    if let Some(t) = &o.token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    if let Some(p) = o.prefer {
        req = req.header("prefer", p);
    }
    if let Some(b) = &o.body {
        req = req.body(js::stringify(b).into_bytes());
    }
    req = req.timeout(o.timeout.unwrap_or(TIMEOUT));
    let res = match app.run.http(&req) {
        Ok(r) => r,
        Err(_) => {
            heard(app, false, Some("k0 Cloud cannot be reached."));
            return Err(CloudError { message: "offline".into(), status: None, offline: true });
        }
    };
    heard(app, true, None);
    let text = res.text();
    let data = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::String(text.clone()))
    };
    if !res.ok() {
        let said = ["message", "msg", "error_description", "error"]
            .iter()
            .find_map(|k| data.as_object().and_then(|m| m.get(*k)).filter(|v| js::truthy(v)).map(js::to_string));
        return Err(CloudError {
            message: said.unwrap_or_else(|| format!("HTTP {}", res.status)),
            status: Some(res.status),
            offline: false,
        });
    }
    Ok(data)
}

// ── Signing in ───────────────────────────────────────────────────────────────
// The browser signs in on Supabase's page and then GitHub's or Google's; k0 never sees a password.
// What comes back is a one-time code, traded for a session with the secret half of a pair made
// before the browser was sent off (PKCE): a code that leaked on the way back is worth nothing.

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// `URLSearchParams` text: `application/x-www-form-urlencoded`, as the WHATWG URL spec writes it.
pub fn form_encode(pairs: &[(&str, &str)]) -> String {
    let enc = |s: &str| {
        let mut out = String::new();
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => out.push(b as char),
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    };
    pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

/// `loginUrl(provider, redirect)`: where to send the browser. `redirect` is k0's own callback page
/// on this machine.
pub fn login_url(app: &App, provider: &str, redirect: &str) -> Result<String, String> {
    if !PROVIDERS.contains(&provider) {
        return Err(format!("Sign in with {}.", PROVIDERS.join(" or ")));
    }
    let mut raw = [0u8; 48];
    let _ = getrandom::getrandom(&mut raw);
    let verifier = b64url(&raw);
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    *app.svc.cloud.pending.lock().unwrap() = Some((verifier, js::now()));
    let q = form_encode(&[
        ("provider", provider),
        ("redirect_to", redirect),
        ("code_challenge", &challenge),
        ("code_challenge_method", "s256"),
    ]);
    Ok(format!("{}/auth/v1/authorize?{q}", base(app)))
}

/// `finishLogin(code)`: the code came back. Trade it for a session, and find out who this is and
/// whether they are in.
pub fn finish_login(app: &App, code: &str) -> CloudResult<Value> {
    let verifier = {
        let mut p = app.svc.cloud.pending.lock().unwrap();
        match p.take() {
            Some((v, at)) if js::now() - at <= 15 * 60_000 => v,
            _ => return Err(CloudError::new("This sign-in has expired. Start it again from k0.")),
        }
    };
    let data = request(
        app,
        "POST",
        &format!("{}/auth/v1/token?grant_type=pkce", base(app)),
        Opts { body: Some(json!({"auth_code": code, "code_verifier": verifier})), ..Default::default() },
    )?;
    keep(app, &data)?;
    refresh_me(app)?;
    Ok(status(app))
}

/// `keep(data)`: the session the cloud handed out, written down.
fn keep(app: &App, data: &Value) -> CloudResult<()> {
    let Value::Object(d) = data else {
        return Err(CloudError::new(format!(
            "Cannot read properties of {} (reading 'access_token')",
            if data.is_null() { "null" } else { "undefined" }
        )));
    };
    let expires_at = {
        let at = d.get("expires_at").map(js::to_number).unwrap_or(f64::NAN);
        if at.is_nan() || at == 0.0 {
            let inn = d.get("expires_in").filter(|v| js::truthy(v)).map(js::to_number).unwrap_or(3600.0);
            (js::now() / 1000) as f64 + inn
        } else {
            at
        }
    };
    change(app, |s| {
        let mut session = Row::new();
        for k in ["access_token", "refresh_token"] {
            if let Some(v) = d.get(k) {
                session.insert(k.into(), v.clone());
            }
        }
        session.insert("expires_at".into(), js::num(expires_at));
        s.insert("session".into(), Value::Object(session));
    });
    Ok(())
}

fn session(app: &App) -> Row {
    match load(app).get("session") {
        Some(Value::Object(m)) => m.clone(),
        _ => Row::new(),
    }
}

/// `token()`: one good for at least another minute, refreshed first when it is about to run out.
fn token(app: &App) -> CloudResult<Option<String>> {
    let s = session(app);
    if !js::opt_truthy(s.get("refresh_token")) {
        return Ok(None);
    }
    let expires = s.get("expires_at").map(js::to_number).unwrap_or(f64::NAN);
    if js::opt_truthy(s.get("access_token")) && expires * 1000.0 - js::now() as f64 > 60_000.0 {
        return Ok(Some(js::str_or_empty(s.get("access_token"))));
    }
    let asked = request(
        app,
        "POST",
        &format!("{}/auth/v1/token?grant_type=refresh_token", base(app)),
        Opts { body: Some(json!({"refresh_token": s.get("refresh_token").cloned().unwrap_or(Value::Null)})), ..Default::default() },
    )
    .and_then(|data| keep(app, &data).map(|_| data));
    match asked {
        Ok(data) => Ok(data.get("access_token").filter(|v| !v.is_null()).map(js::to_string)),
        Err(err) => {
            // Offline is not signed out; a refusal is — the session was revoked or expired for good.
            if !err.offline && matches!(err.status, Some(400..=499)) {
                forget(app);
            }
            Err(err)
        }
    }
}

fn authed(app: &App, method: &str, pathname: &str, mut o: Opts) -> CloudResult<Value> {
    let Some(t) = token(app)? else {
        return Err(CloudError { message: "Not signed in.".into(), status: Some(401), offline: false });
    };
    o.token = Some(t);
    request(app, method, &format!("{}{pathname}", base(app)), o)
}

fn forget(app: &App) {
    change(app, |s| {
        s.shift_remove("session");
        s.shift_remove("me");
        s.shift_remove("pulled");
    });
}

/// `refreshMe()`: who this is, whether they have been let in, and where their rows go.
pub fn refresh_me(app: &App) -> CloudResult<Value> {
    let me = authed(app, "POST", "/rest/v1/rpc/k0_me", Opts { body: Some(json!({})), ..Default::default() })?;
    let me = if js::truthy(&me) { me } else { Value::Null };
    change(app, |s| {
        s.insert("me".into(), me.clone());
    });
    Ok(me)
}

/// `logout()`: forgotten here at once; the cloud is told when it can be, and lets the token
/// expire on its own when it cannot.
pub fn logout(app: &App) -> Value {
    let t = session(app).get("access_token").filter(|v| js::truthy(v)).map(js::to_string);
    forget(app);
    if let Some(t) = t {
        let _ = request(
            app,
            "POST",
            &format!("{}/auth/v1/logout", base(app)),
            Opts { token: Some(t), body: Some(json!({})), ..Default::default() },
        );
    }
    status(app)
}

// ── What the board shows about it ────────────────────────────────────────────

/// `linked()`.
pub fn linked(app: &App) -> bool {
    enabled(app) && js::opt_truthy(session(app).get("refresh_token"))
}

/// `me()`: null unless linked.
pub fn me(app: &App) -> Value {
    if !linked(app) {
        return Value::Null;
    }
    load(app).get("me").filter(|v| js::truthy(v)).cloned().unwrap_or(Value::Null)
}

/// `approved()`.
pub fn approved(app: &App) -> bool {
    js::opt_truthy(me(app).get("approved"))
}

/// How this computer stands with k0 Cloud, without asking it: `off` (switched off here), `out` (not
/// signed in), `waiting` (signed in, not let in yet), `in`, or `unknown`: signed in, and k0 Cloud
/// has not said who it is yet.
pub fn account(app: &App) -> &'static str {
    if !enabled(app) {
        "off"
    } else if !linked(app) {
        "out"
    } else if me(app).is_null() {
        "unknown"
    } else if approved(app) {
        "in"
    } else {
        "waiting"
    }
}

/// `workspace()`.
pub fn workspace(app: &App) -> Value {
    me(app).get("workspace").filter(|v| js::truthy(v)).cloned().unwrap_or(Value::Null)
}

/// `status()`.
pub fn status(app: &App) -> Value {
    let m = me(app);
    let pick = |k: &str| m.get(k).cloned().unwrap_or(Value::Null);
    let (online, error) = app.svc.cloud.heard.lock().unwrap().clone();
    json!({
        "enabled": enabled(app),
        "linked": linked(app),
        "email": pick("email"),
        "name": pick("name"),
        "avatar_url": pick("avatar_url"),
        "approved": js::truthy(&pick("approved")),
        "is_admin": js::truthy(&pick("is_admin")),
        "online": online,
        "error": error,
    })
}

/// `providers()`: which ways in are switched on in the cloud, asked again every ten minutes at
/// most. Null when it was never heard.
pub fn providers(app: &App) -> Value {
    if let Some((list, at)) = app.svc.cloud.providers_seen.lock().unwrap().as_ref() {
        if js::now() - at < 10 * 60_000 {
            return json!(list);
        }
    }
    match request(app, "GET", &format!("{}/auth/v1/settings", base(app)), Opts::default()) {
        Ok(data) => {
            let list: Vec<String> = PROVIDERS
                .iter()
                .filter(|p| data.get("external").and_then(|e| e.get(**p)).map(js::truthy).unwrap_or(false))
                .map(|p| p.to_string())
                .collect();
            *app.svc.cloud.providers_seen.lock().unwrap() = Some((list.clone(), js::now()));
            json!(list)
        }
        Err(_) => app.svc.cloud.providers_seen.lock().unwrap().as_ref().map(|(l, _)| json!(l)).unwrap_or(Value::Null),
    }
}

// ── The next number ──────────────────────────────────────────────────────────

/// `nextKey()`: the next K number for this account, or `None` when it cannot be had right now —
/// not signed in, not let in, or no answer within a couple of seconds. `None` is not an error: the
/// story is made with a provisional key and the sync gives it its real one later.
///
/// Called by the router while it holds the database, as index.js awaits it there: it never
/// touches the database itself, and gives up after `KEY_TIMEOUT` (plus the token's refresh, when
/// one is due, as in Node).
pub fn next_key(app: &App) -> Option<i64> {
    if !linked(app) || !approved(app) || workspace(app).is_null() {
        return None;
    }
    let n = authed(
        app,
        "POST",
        "/rest/v1/rpc/k0_next_key",
        Opts { body: Some(json!({"ws": workspace(app)})), timeout: Some(KEY_TIMEOUT), ..Default::default() },
    )
    .ok()?;
    let f = n.as_f64()?;
    (js::is_integer(f) && f > 0.0).then_some(f as i64)
}

/// `reserveKeys(upto)`: moves the cloud's counter past numbers this machine already holds.
pub fn reserve_keys(app: &App, upto: i64) -> CloudResult<Value> {
    authed(
        app,
        "POST",
        "/rest/v1/rpc/k0_reserve_keys",
        Opts { body: Some(json!({"ws": workspace(app), "upto": upto})), ..Default::default() },
    )
}

/// The next T number for this account, or `None` like [`next_key`]: the ticket then waits with a
/// provisional one.
pub fn next_ticket(app: &App) -> Option<i64> {
    if !linked(app) || !approved(app) || workspace(app).is_null() {
        return None;
    }
    let opts = Opts { body: Some(json!({"ws": workspace(app)})), timeout: Some(KEY_TIMEOUT), ..Default::default() };
    authed(app, "POST", "/rest/v1/rpc/k0_next_ticket", opts).ok()?.as_i64().filter(|n| *n > 0)
}

/// Moves the tickets' counter past numbers this machine holds and answers the next one, without
/// taking it. A cloud older than tickets answers 404.
pub fn reserve_tickets(app: &App, upto: i64) -> CloudResult<i64> {
    let opts = Opts { body: Some(json!({"ws": workspace(app), "upto": upto})), ..Default::default() };
    let n = authed(app, "POST", "/rest/v1/rpc/k0_reserve_tickets", opts)?;
    n.as_i64().ok_or_else(|| CloudError::new("k0 Cloud did not say the next ticket number."))
}

/// The number of every ticket the cloud has, by uid, whichever machine sent it.
pub fn ticket_numbers(app: &App) -> CloudResult<HashMap<String, i64>> {
    const PAGE: usize = 500;
    let mut out = HashMap::new();
    let mut since = 0;
    loop {
        let q = form_encode(&[
            ("select", "uid,data,seq"),
            ("workspace_id", &format!("eq.{}", js::to_string(&workspace(app)))),
            ("kind", "eq.ticket"),
            ("seq", &format!("gt.{since}")),
            ("order", "seq.asc"),
            ("limit", &PAGE.to_string()),
        ]);
        let Value::Array(rows) = authed(app, "GET", &format!("/rest/v1/records?{q}"), Opts::default())? else {
            return Err(CloudError::new("k0 Cloud did not say which tickets it has."));
        };
        for r in &rows {
            if let Some(n) = r["data"]["key_num"].as_i64().filter(|n| *n > 0) {
                out.insert(js::str_or_empty(r.get("uid")), n);
            }
        }
        // The cloud may answer fewer than it was asked for: only an empty page is the end.
        match rows.last().and_then(|r| r["seq"].as_i64()) {
            Some(n) if n > since => since = n,
            _ => return Ok(out),
        }
    }
}

/// A file a client attached, as it is stored: `path` is where the cloud keeps it.
pub fn attachment(app: &App, path: &str) -> CloudResult<Vec<u8>> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
        return Err(CloudError::new("This file is not where k0 Cloud keeps files."));
    }
    let Some(t) = token(app)? else {
        return Err(CloudError { message: "Not signed in.".into(), status: Some(401), offline: false });
    };
    let safe = parts.iter().map(|p| form_encode(&[("", p)])[1..].replace('+', "%20")).collect::<Vec<_>>().join("/");
    let req = HttpReq::new("GET", format!("{}/storage/v1/object/authenticated/{ATTACHMENTS}/{safe}", base(app)))
        .header("apikey", api_key(app))
        .header("authorization", format!("Bearer {t}"))
        .timeout(FILE_TIMEOUT);
    match app.run.http(&req) {
        Ok(r) if r.ok() => Ok(r.body),
        Ok(r) => Err(CloudError { message: format!("k0 Cloud did not give this file (HTTP {}).", r.status), status: Some(r.status), offline: false }),
        Err(_) => Err(CloudError { message: "offline".into(), status: None, offline: true }),
    }
}

/// Calls one of the cloud's functions as whoever is signed in.
pub fn rpc(app: &App, function: &str, body: Value) -> CloudResult<Value> {
    authed(app, "POST", &format!("/rest/v1/rpc/{function}"), Opts { body: Some(body), ..Default::default() })
}

/// Sends a file to where the cloud said it goes. One that is there already is not sent again.
pub fn send_attachment(app: &App, path: &str, mime: &str, bytes: &[u8]) -> CloudResult<()> {
    let Some(t) = token(app)? else {
        return Err(CloudError { message: "Not signed in.".into(), status: Some(401), offline: false });
    };
    let req = HttpReq::new("POST", format!("{}/storage/v1/object/{ATTACHMENTS}/{path}", base(app)))
        .header("apikey", api_key(app))
        .header("authorization", format!("Bearer {t}"))
        .header("content-type", mime)
        .body(bytes)
        .timeout(FILE_TIMEOUT);
    match app.run.http(&req) {
        Ok(r) if r.ok() => Ok(()),
        // Storage answers 400, with 409 in the words, for a file that has arrived before.
        Ok(r) if r.status == 409 || r.json().is_ok_and(|v| v["statusCode"] == "409" || v["error"] == "Duplicate") => Ok(()),
        Ok(r) => Err(CloudError { message: format!("k0 Cloud did not take the file (HTTP {}).", r.status), status: Some(r.status), offline: false }),
        Err(_) => Err(CloudError { message: "offline".into(), status: None, offline: true }),
    }
}

/// The bucket clients' files are kept in.
const ATTACHMENTS: &str = "ticket-attachments";
const FILE_TIMEOUT: Duration = Duration::from_secs(60);

// ── Rows ─────────────────────────────────────────────────────────────────────

/// `push(rows)`: sends rows, each `{kind, uid, data, deleted, changed_at}`.
pub fn push(app: &App, rows: &[Value]) -> CloudResult<usize> {
    if rows.is_empty() {
        return Ok(0);
    }
    let ws = workspace(app);
    let machine = machine(app);
    let body: Vec<Value> = rows
        .iter()
        .map(|r| {
            let data = r.get("data").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| json!({}));
            let changed_at = r.get("changed_at").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| json!(js::now()));
            json!({
                "workspace_id": ws,
                "kind": r.get("kind").cloned().unwrap_or(Value::Null),
                "uid": r.get("uid").cloned().unwrap_or(Value::Null),
                "data": data,
                "deleted": js::opt_truthy(r.get("deleted")),
                "changed_at": changed_at,
                "machine": machine,
            })
        })
        .collect();
    let n = body.len();
    authed(
        app,
        "POST",
        "/rest/v1/records?on_conflict=workspace_id,kind,uid",
        Opts { body: Some(Value::Array(body)), prefer: Some("resolution=merge-duplicates,return=minimal"), ..Default::default() },
    )?;
    Ok(n)
}

/// `pull(since, limit)`: what other machines wrote since `since`, oldest first.
pub fn pull(app: &App, since: f64, limit: usize) -> CloudResult<Vec<Value>> {
    let since = if since.is_nan() { 0.0 } else { since };
    let q = form_encode(&[
        ("select", "kind,uid,data,deleted,changed_at,seq"),
        ("workspace_id", &format!("eq.{}", js::to_string(&workspace(app)))),
        ("seq", &format!("gt.{}", js::number_text(since))),
        ("machine", &format!("neq.{}", machine(app))),
        ("order", "seq.asc"),
        ("limit", &limit.to_string()),
    ]);
    let data = authed(app, "GET", &format!("/rest/v1/records?{q}"), Opts::default())?;
    Ok(match data {
        Value::Array(a) => a,
        _ => vec![],
    })
}

/// `pulledTo()`: how far this machine has read, kept with the sign-in.
pub fn pulled_to(app: &App) -> f64 {
    let n = load(app).get("pulled").map(js::to_number).unwrap_or(f64::NAN);
    if n.is_nan() { 0.0 } else { n }
}

/// `setPulledTo(seq)`.
pub fn set_pulled_to(app: &App, seq: &Value) {
    let n = js::to_number(seq);
    let n = if n.is_nan() { 0.0 } else { n };
    change(app, |s| {
        s.insert("pulled".into(), js::num(n));
    });
}

// ── Stories left from outside ────────────────────────────────────────────────

/// The stories waiting for these repositories, kept for this machine while it writes them.
pub fn take_deposits(app: &App, projects: &[&str]) -> CloudResult<Vec<Value>> {
    let data = authed(
        app,
        "POST",
        "/rest/v1/rpc/k0_take_deposits",
        Opts { body: Some(json!({"ws": workspace(app), "machine": machine(app), "projects": projects})), ..Default::default() },
    )?;
    Ok(match data {
        Value::Array(a) => a,
        _ => vec![],
    })
}

/// This one is on the board: the cloud says so to whoever left it, and drops its text.
pub fn deposit_done(app: &App, id: &Value) -> CloudResult<()> {
    authed(
        app,
        "POST",
        "/rest/v1/rpc/k0_deposit_done",
        Opts { body: Some(json!({"ws": workspace(app), "deposit": id})), ..Default::default() },
    )
    .map(|_| ())
}

// ── The routes ───────────────────────────────────────────────────────────────

/// `callbackFor(req)`: where the browser comes back after signing in — this machine, on the name
/// it used to get here.
fn callback_for(req: &Req) -> String {
    format!("http://{}/auth/callback", req.host)
}

/// `cloudApi`: `/api/cloud...`.
pub fn api(app: &App, req: &Req, action: Option<&str>) -> Res {
    let m = req.method.as_str();
    if action.is_none() && m == "GET" {
        let mut s = match sync::status(app) {
            Value::Object(o) => o,
            _ => Map::new(),
        };
        s.insert("providers".into(), if enabled(app) { providers(app) } else { json!([]) });
        return send(200, Value::Object(s));
    }
    if action == Some("login") && m == "POST" {
        let body = body_obj(&req.body()?, "provider")?;
        if !enabled(app) {
            return send(400, json!({"error": "k0 Cloud is switched off on this machine."}));
        }
        let provider = body.get("provider").filter(|v| js::truthy(v)).map(js::to_string).unwrap_or_default();
        return match login_url(app, &provider, &callback_for(req)) {
            Ok(url) => send(200, json!({"url": url})),
            Err(e) => send(400, json!({"error": e})),
        };
    }
    if action == Some("logout") && m == "POST" {
        sync::detach(app);
        return send(200, logout(app));
    }
    if action == Some("sync") && m == "POST" {
        return send(200, sync::round(app));
    }
    // Moving a board that existed before its owner signed in: the preview, and then the move.
    if action == Some("move") && m == "GET" {
        return match sync::move_plan(app) {
            Ok(v) => send(200, v),
            Err(e) => send(503, json!({"error": e.message})),
        };
    }
    if action == Some("move") && m == "POST" {
        return match sync::do_move(app) {
            Ok(v) => send(200, v),
            Err(e) => send(400, json!({"error": e.message})),
        };
    }
    send(404, json!({"error": "No such endpoint"}))
}

fn escape(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// What the browser says when it comes back. It stands by itself: k0's window is another program,
/// and there is nothing here to go to.
fn page(title: &str, line: &str) -> Reply {
    let html = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{title} · k0</title>\n\
         <style>:root{{color-scheme:light dark}}body{{font:17px/1.55 system-ui,sans-serif;max-width:560px;margin:18vh auto 0;padding:0 24px}}h1{{font-size:26px}}</style>\n\
         <main><h1>{title}</h1><p>{line}</p></main></html>"
    );
    Reply::raw(
        200,
        vec![
            ("content-type".into(), "text/html; charset=utf-8".into()),
            ("cache-control".into(), "no-store".into()),
        ],
        html.into_bytes(),
    )
}

/// `authCallback`: `GET /auth/callback?code=|error=`, the page the browser lands on after GitHub or
/// Google. It trades the code for a session, links the board, starts a round without waiting for
/// it, and sends the browser to the board — or says in a sentence what went wrong.
pub fn auth_callback(app: &App, req: &Req) -> Reply {
    let param = |k: &str| req.param(k).filter(|v| !v.is_empty());
    if let Some(failed) = param("error_description").or_else(|| param("error")) {
        return page("Not signed in", &escape(failed));
    }
    let Some(code) = param("code") else {
        return page(
            "Not signed in",
            "The sign-in came back without anything to sign in with. Start it again from k0.",
        );
    };
    match finish_login(app, code) {
        Ok(_) => {
            sync::attach(app);
            let me = app.arc();
            std::thread::spawn(move || {
                sync::round(&me);
            });
            if approved(app) {
                page("You are signed in", "Close this page and go back to k0: it goes on by itself.")
            } else {
                page(
                    "You are signed in",
                    "Accounts are opened one at a time, and yours is waiting. Close this page: k0 goes on by itself as soon as it is open.",
                )
            }
        }
        Err(e) => page("Not signed in", &escape(&e.message)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_params_are_encoded_like_url_search_params() {
        assert_eq!(
            form_encode(&[("redirect_to", "http://k0.localhost:4319/auth/callback"), ("a b", "x*y~")]),
            "redirect_to=http%3A%2F%2Fk0.localhost%3A4319%2Fauth%2Fcallback&a+b=x*y%7E"
        );
    }

    #[test]
    fn a_uuid_looks_like_one() {
        let u = random_uuid();
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "4");
        assert!("89ab".contains(&u[19..20]));
    }

    #[test]
    fn the_challenge_is_the_s256_of_the_verifier() {
        // RFC 7636, appendix B.
        let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(b64url(&Sha256::digest(v.as_bytes())), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
}

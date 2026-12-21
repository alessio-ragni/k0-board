//! The server over a real socket: the guard, gzip, the desk's long poll and the backlog door —
//! on a scratch home and a port of its own, never 4319.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

fn start() -> u16 {
    let dir = std::env::temp_dir().join(format!("k0-http-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("home/repo/.git")).unwrap();
    let port = 47000 + (std::process::id() % 15000) as u16;
    let cfg = k0_server::Config {
        port,
        k0_home: dir.join("k0"),
        db: dir.join("k0/k0.db"),
        config: dir.join("k0/config.json"),
        home: dir.join("home"),
        root: dir.clone(),
        cloud: false,
        installed: false,
    };
    // A fake runner: with the real one, starting the server would run caffeinate and pmset.
    std::thread::spawn(move || {
        let h = k0_server::start_with(cfg, k0_server::services::run::Fake::new()).unwrap();
        h.wait();
    });
    let until = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < until, "the server did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    port
}

fn ask(port: u16, method: &str, path: &str, headers: &[(&str, String)], body: &str) -> (u16, String, Vec<u8>) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        req += &format!("{k}: {v}\r\n");
    }
    req += "\r\n";
    req += body;
    s.write_all(req.as_bytes()).unwrap();
    let mut out = vec![];
    s.read_to_end(&mut out).unwrap();
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&out[..split]).to_string();
    let code = head[9..12].parse().unwrap();
    (code, head.to_lowercase(), out[split + 4..].to_vec())
}

#[test]
fn over_a_socket() {
    let port = start();
    let host = || ("Host", format!("127.0.0.1:{port}"));

    let (code, _, body) = ask(port, "GET", "/api/status", &[("Host", "evil.example".into())], "");
    assert_eq!(code, 403);
    assert_eq!(body, b"k0 only answers to its own address on this machine.");
    let (code, _, _) = ask(port, "GET", "/api/status", &[host(), ("Origin", "http://evil.example".into())], "");
    assert_eq!(code, 403);

    let (code, head, body) = ask(port, "GET", "/api/status", &[host()], "");
    assert_eq!(code, 200);
    assert!(head.contains("content-type: application/json; charset=utf-8"));
    assert!(head.contains("cache-control: no-store"));
    assert!(head.contains("x-k0-engine: rust"));
    assert_eq!(String::from_utf8(body).unwrap(), r#"{"urgent":null,"waiting":[],"mode":"away","engine":"rust"}"#);

    let repo = std::env::temp_dir().join(format!("k0-http-{}/home/repo", std::process::id()));
    for i in 0..12 {
        let b = format!(
            r#"{{"project_path": "{}", "title": "Story {i}", "description": "A description long enough to grow the answer past four kilobytes, so that it goes out zipped"}}"#,
            repo.display()
        );
        let (code, _, _) = ask(port, "POST", "/api/backlog/story", &[host()], &b);
        assert_eq!(code, 200);
    }
    let (_, head, zipped) = ask(port, "GET", "/api/board", &[host(), ("Accept-Encoding", "gzip, br".into())], "");
    assert!(head.contains("content-encoding: gzip"), "{head}");
    let mut plain = String::new();
    flate2::read::GzDecoder::new(&zipped[..]).read_to_string(&mut plain).unwrap();
    assert!(plain.contains("\"stamp\":"));
    let (_, head, _) = ask(port, "GET", "/api/status", &[host(), ("Accept-Encoding", "gzip".into())], "");
    assert!(!head.contains("content-encoding"), "small answers go out as they are");

    let started = Instant::now();
    let (code, _, body) = ask(port, "GET", "/api/desk/next?wait=300", &[host()], "");
    assert_eq!(code, 200);
    assert_eq!(body, br#"{"orders":[]}"#);
    assert!(started.elapsed() >= Duration::from_millis(280), "it waited");

    let (code, _, body) = ask(port, "POST", "/api/backlog/story", &[host()], "{\"title\": ");
    assert_eq!(code, 500);
    assert_eq!(String::from_utf8(body).unwrap(), r#"{"error":"Unexpected end of JSON input"}"#);
    let (code, _, body) = ask(port, "GET", "/api/usage", &[host()], "");
    assert_eq!(code, 200, "the usage page answers from the database");
    assert!(String::from_utf8(body).unwrap().starts_with("{\"from\":"));
    let (code, _, body) = ask(port, "GET", "/index.html", &[host()], "");
    assert_eq!((code, body.as_slice()), (404, b"Not found".as_slice()));
}

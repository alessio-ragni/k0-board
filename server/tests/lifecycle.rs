//! Embedding k0: `start` on a scratch home with a fake runner, a request over the socket, a
//! clean `shutdown`.

use std::io::{Read, Write};
use std::net::TcpStream;

#[test]
fn starts_answers_and_stops() {
    let dir = k0_server::testing::temp_dir("lifecycle");
    let fake = k0_server::services::run::Fake::new();
    let h = k0_server::start_with(k0_server::Config::scratch(&dir), fake.clone()).unwrap();
    let port = h.port();
    assert!(port >= 1024);
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(s, "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    assert!(out.starts_with("HTTP/1.1 200"), "{out}");
    h.shutdown();
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "nothing listens after shutdown");
    let _ = std::fs::remove_dir_all(dir);
}

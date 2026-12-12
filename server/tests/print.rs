//! `GET /api/file/pdf` over a real socket: the browser (a fake that writes down the address it
//! was handed) prints a page this same server serves, and that page is the document laid out for
//! paper. On a scratch home and a free port, never 4319; nothing real is run.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use k0_server::services::run::{Fake, Output};

fn ask(port: u16, path: &str) -> (u16, String, Vec<u8>) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).unwrap();
    let mut out = vec![];
    s.read_to_end(&mut out).unwrap();
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&out[..split]).to_lowercase();
    (head[9..12].parse().unwrap(), head, out[split + 4..].to_vec())
}

#[test]
fn the_pdf_prints_a_page_this_server_serves() {
    let dir = std::env::temp_dir().join(format!("k0-print-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("home/notes");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::create_dir_all(repo.join("docs")).unwrap();
    std::fs::write(
        repo.join("docs/plan.md"),
        "---\ntitle: The Plan\n---\nWhy we do it.\n\n## Steps\n\n1. one\n2. two\n\n```sh\ncurl -s http://127.0.0.1:4319/api/status\n```\n\n![shot](shot.png)\n",
    )
    .unwrap();
    std::fs::write(repo.join("docs/shot.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    std::fs::write(repo.join("run.sh"), "echo 'a < b'\n").unwrap();

    let fake = Fake::new();
    let printed = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = printed.clone();
    fake.on_run(move |c| {
        if c.program != "fake-chrome" {
            return None;
        }
        let out = c.args.iter().find_map(|a| a.strip_prefix("--print-to-pdf="))?;
        seen.lock().unwrap().push(c.args.last().unwrap().clone());
        std::fs::write(out, b"%PDF-1.4 fake").unwrap();
        std::fs::write(format!("{out}.log"), "13 bytes written to file\n").unwrap();
        Some(Output::success(""))
    });
    let h = k0_server::start_with(k0_server::Config::scratch(&dir), fake).unwrap();
    *h.app.svc.pdf.browser.lock().unwrap() = Some("fake-chrome".into());
    let port = h.port();
    assert!(port != 4319 && port != 0);
    let root = repo.to_string_lossy().into_owned();
    let enc = |s: &str| k0_server::services::files::form_encode(s);

    let (code, head, body) = ask(port, &format!("/api/file/pdf?repo={}&path=docs/plan.md", enc(&root)));
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    assert_eq!(body, b"%PDF-1.4 fake");
    assert!(head.contains("content-type: application/pdf"));
    assert!(head.contains("filename=\"the plan.pdf\""), "{head}");

    let url = printed.lock().unwrap().last().cloned().unwrap();
    let path = url.strip_prefix(&format!("http://127.0.0.1:{port}")).expect("the page is on this server");
    assert!(path.starts_with("/files.html?"), "{path}");
    let (code, head, page) = ask(port, path);
    let page = String::from_utf8(page).unwrap();
    assert_eq!(code, 200, "{page}");
    assert!(head.contains("content-type: text/html; charset=utf-8"));
    assert!(head.contains("x-k0-engine: rust"));
    assert!(head.contains("content-security-policy: default-src 'none'"));
    assert!(page.starts_with("<!doctype html>"));
    assert!(page.contains("<title>The Plan</title>"));
    assert!(page.contains("<h1>The Plan</h1>") && page.contains("<h2>Steps</h2>"));
    assert!(page.contains("<ol>") && page.contains("<li>two</li>"));
    assert!(page.contains("<pre><code class=\"language-sh\">curl -s"));
    assert!(page.contains("size: A4") && page.contains("@bottom-center") && page.contains("counter(page)"));
    assert!(page.contains("ui-monospace"), "code is monospaced");
    assert!(!page.contains("<script") && !page.contains("<link"), "self-contained");
    // The picture next to the document comes from this server, inside the repository.
    let img = format!("/api/file/raw?repo={}&path=docs%2Fshot.png", enc(&root));
    assert!(page.contains(&img.replace('&', "&amp;")), "{page}");
    let (code, head, _) = ask(port, &img);
    assert_eq!(code, 200);
    assert!(head.contains("content-type: image/png"));

    // Any text file: monospaced, escaped, under its own name.
    let (code, _, _) = ask(port, &format!("/api/file/pdf?repo={}&path=run.sh", enc(&root)));
    assert_eq!(code, 200);
    let url = printed.lock().unwrap().last().cloned().unwrap();
    let (_, _, page) = ask(port, url.strip_prefix(&format!("http://127.0.0.1:{port}")).unwrap());
    let page = String::from_utf8(page).unwrap();
    assert!(page.contains("<title>run.sh</title>"));
    assert!(page.contains("<pre class=\"plain\">echo 'a &lt; b'"));

    // The same guard as every file route.
    let (code, _, _) = ask(port, &format!("/files.html?repo={}&f=../../etc/passwd", enc(&root)));
    assert_eq!(code, 400);
    let (code, _, _) = ask(port, "/files.html?repo=%2Fetc&f=passwd");
    assert_eq!(code, 400, "a folder k0 does not know");
    let (code, _, _) = ask(port, &format!("/files.html?repo={}&f=docs/shot.png", enc(&root)));
    assert_eq!(code, 400, "only documents");
    let (code, _, _) = ask(port, &format!("/files.html?repo={}&f=nope.md", enc(&root)));
    assert_eq!(code, 404);
    let (code, _, _) = ask(port, "/index.html");
    assert_eq!(code, 404, "still no web board");

    h.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

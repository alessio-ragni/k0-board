//! Plain HTTP to k0 on the loopback address, the way `engine/src/board.rs` does it: HTTP/1.0, the
//! answer ends when the connection does. Every call here is what a button on the web board sends.

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::{Value, json};

/// A refusal: the sentence, and the decisions it is about when there are any.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub said: String,
    pub violations: Vec<(String, String)>,
}

impl Refused {
    /// The sentence with the broken decisions named in it, one to a line.
    pub fn told(&self) -> String {
        if self.violations.is_empty() {
            return self.said.clone();
        }
        let list: Vec<String> = self.violations.iter().map(|(l, t)| format!("{l} — {t}")).collect();
        format!("{}\n\n{}", self.said, list.join("\n"))
    }
}

impl From<String> for Refused {
    fn from(said: String) -> Self {
        Refused { said, violations: vec![] }
    }
}

#[derive(Clone, Debug)]
pub struct Client {
    pub port: u16,
}

pub type Reply = Result<Value, Refused>;

impl Client {
    pub fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        if method != "GET" && k0_engine::board::only_looking() {
            return Err(k0_engine::board::ONLY_LOOKING.to_string().into());
        }
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(800))
            .map_err(|_| Refused::from("k0 is not running on this computer".to_string()))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
        let body = body.map(Value::to_string).unwrap_or_default();
        let request = format!(
            "{method} {path} HTTP/1.0\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port,
            body.len()
        );
        let failed = |e: std::io::Error| Refused::from(format!("k0 did not answer: {e}"));
        stream.write_all(request.as_bytes()).map_err(failed)?;
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).map_err(failed)?;
        let split = answer
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or_else(|| Refused::from("k0 answered something unreadable".to_string()))?;
        let head = String::from_utf8_lossy(&answer[..split]);
        let ok = head.split_whitespace().nth(1).is_some_and(|code| code.starts_with('2'));
        let json: Value = serde_json::from_slice(&answer[split + 4..]).unwrap_or(Value::Null);
        if ok {
            return Ok(json);
        }
        Err(Refused {
            said: json["error"].as_str().map(str::to_string).unwrap_or_else(|| "Something went wrong".into()),
            violations: json["violations"]
                .as_array()
                .map(|v| {
                    v.iter()
                        .map(|x| (x["label"].as_str().unwrap_or_default().into(), x["text"].as_str().unwrap_or_default().into()))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    pub fn board(&self, since: &str) -> Reply {
        let path = if since.is_empty() { "/api/board".to_string() } else { format!("/api/board?since={}", encode(since)) };
        self.call("GET", &path, None)
    }

    pub fn projects(&self) -> Reply {
        self.call("GET", "/api/projects", None)
    }

    pub fn patch_story(&self, id: i64, body: Value) -> Reply {
        self.call("PATCH", &format!("/api/story/{id}"), Some(&body))
    }

    pub fn patch_backlog_story(&self, id: i64, body: Value) -> Reply {
        self.call("PATCH", &format!("/api/backlog/story/{id}"), Some(&body))
    }

    pub fn create_story(&self, title: &str, project: &str) -> Reply {
        self.call("POST", "/api/story", Some(&json!({ "title": title, "project_path": project })))
    }

    pub fn delete_story(&self, id: i64) -> Reply {
        self.call("DELETE", &format!("/api/story/{id}"), None)
    }

    pub fn close_story(&self, id: i64, downstream: bool) -> Reply {
        self.call("POST", &format!("/api/story/{id}/close"), Some(&json!({ "downstream": downstream })))
    }

    pub fn close_terminals(&self, project: &str, all: bool) -> Reply {
        self.call("POST", "/api/projects/close-terminals", Some(&json!({ "project_path": project, "all": all })))
    }

    pub fn create_epic(&self, project: &str, title: &str) -> Reply {
        self.call("POST", "/api/backlog/epic", Some(&json!({ "project_path": project, "title": title })))
    }

    pub fn arrow(&self, from: i64, to: i64, what: Option<&str>) -> Reply {
        let mut body = json!({ "story_id": from, "depends_on": to });
        if let Some(what) = what {
            body[what] = json!(true);
        }
        self.call("POST", "/api/backlog/dependency", Some(&body))
    }

    pub fn server(&self, path: &str, action: &str) -> Reply {
        self.call("POST", "/api/server", Some(&json!({ "path": path, "action": action })))
    }

    pub fn mode(&self, mode: &str) -> Reply {
        self.call("POST", "/api/mode", Some(&json!({ "mode": mode })))
    }

    pub fn story_view(&self, id: i64) -> Reply {
        self.call("GET", &format!("/api/backlog/story/{id}"), None)
    }

    pub fn story_live(&self, id: i64) -> Reply {
        self.call("GET", &format!("/api/backlog/story/{id}/live"), None)
    }

    pub fn epic_view(&self, id: i64) -> Reply {
        self.call("GET", &format!("/api/backlog/epic/{id}"), None)
    }

    pub fn epic_live(&self, id: i64) -> Reply {
        self.call("GET", &format!("/api/backlog/epic/{id}/live"), None)
    }

    pub fn tick(&self, check: i64, pass: bool) -> Reply {
        let body = json!({ "state": if pass { "pass" } else { "todo" }, "by": "user" });
        self.call("PATCH", &format!("/api/backlog/check/{check}"), Some(&body))
    }

    pub fn roadmap(&self, repo: &str) -> Reply {
        self.call("GET", &format!("/api/backlog/roadmap?repo={}", encode(repo)), None)
    }

    pub fn tickets(&self, repo: &str) -> Reply {
        let only = if repo.is_empty() { String::new() } else { format!("?repo={}", encode(repo)) };
        self.call("GET", &format!("/api/tickets{only}"), None)
    }

    pub fn ticket(&self, key: &str) -> Reply {
        self.call("GET", &format!("/api/tickets/{}", encode(key)), None)
    }

    pub fn whereabouts(&self, id: i64) -> Reply {
        self.call("GET", &format!("/api/backlog/story/{id}/whereabouts"), None)
    }

    pub fn listing(&self, repo: &str) -> Reply {
        self.call("GET", &format!("/api/backlog?repo={}", encode(repo)), None)
    }
}

pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

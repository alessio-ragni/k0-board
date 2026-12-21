//! The k0 board, when there is one running on this machine.
//!
//! Plain HTTP to the loopback address and nowhere else. K0 Desk reads the stories, tells k0 which
//! session a story is being worked on in, and asks it to open a terminal. It uses what k0 already
//! answers, so k0 does not have to know that this program exists.

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::{Value, json};

use crate::between::Peer;

#[derive(Clone, Debug, PartialEq)]
pub struct Story {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub state: String,
    pub prompt: String,
    pub project: String,
    pub project_path: String,
    pub session_id: Option<String>,
    pub alive: bool,
    /// Claude is in the middle of something in there: not a moment to move it.
    pub busy: bool,
    /// k0's word for where the session stands: `IDLE` is the only one a session can be moved in.
    pub status: String,
    /// The window k0 knows it by: a Terminal window, or `desk:<session>` for one of ours.
    pub window: String,
    pub touched: i64,
}

impl Story {
    /// The name its session goes by: the same one k0 gives a terminal, `K42-Fix-The-Thing`.
    pub fn session_name(&self) -> String {
        let title = self.title.split_whitespace().collect::<Vec<_>>().join("-");
        if self.key.is_empty() { title } else { format!("{}-{title}", self.key) }
    }
}

/// Something k0 wants done with a window. See k0's `server/desk.js`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
    pub id: u64,
    /// `open`, `focus`, `close`, `draft`, `send`, `rename` or `relay`.
    pub kind: String,
    pub session: String,
    pub story: Option<i64>,
    pub cwd: String,
    pub resume: bool,
    pub mode: String,
    pub name: String,
    /// Put in the box and not sent.
    pub draft: String,
    /// Sent as soon as the window is there.
    pub send: String,
    pub text: String,
    /// What to do to the session (`relay`): see `relay::Op`.
    pub op: Value,
}

impl From<&Value> for Order {
    fn from(o: &Value) -> Self {
        let text = |k: &str| o[k].as_str().unwrap_or_default().to_string();
        Order {
            id: o["id"].as_u64().unwrap_or_default(),
            kind: text("kind"),
            session: text("session"),
            story: o["story"].as_i64(),
            cwd: text("cwd"),
            resume: o["resume"] == true,
            mode: text("mode"),
            name: text("name"),
            draft: text("draft"),
            send: text("send"),
            text: text("text"),
            op: o["op"].clone(),
        }
    }
}

/// A window, as k0 is told about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub session: String,
    /// `awake`, `asleep`, or `stopped` for one whose Claude went away halfway.
    pub state: &'static str,
    pub name: String,
    pub cwd: String,
    pub updated_at: i64,
}

/// What is said to whatever tries to change something while only looking.
pub const ONLY_LOOKING: &str = "this is a trial: it only looks";

/// A trial (`app/examples/trial.rs`) shows the window over the k0 somebody is working in: it reads
/// everything and changes nothing, whatever is pressed in it.
pub fn only_looking() -> bool {
    std::env::var_os("K0_ONLY_LOOKS").is_some_and(|v| v == "1")
}

#[derive(Clone, Debug)]
pub struct Board {
    port: u16,
}

impl Default for Board {
    fn default() -> Self {
        let port = std::env::var("K0_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(4319);
        Board { port }
    }
}

impl Board {
    pub fn at(port: u16) -> Self {
        Board { port }
    }

    /// The stories still open, the most recently touched first.
    pub fn stories(&self) -> Result<Vec<Story>, String> {
        let board = self.call("GET", "/api/board", None, Duration::from_secs(15))?;
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let mut stories: Vec<Story> = board["stories"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["state"] != "Done")
            .map(|s| Story {
                id: s["id"].as_i64().unwrap_or_default(),
                key: text(&s["key"]),
                title: text(&s["title"]),
                state: text(&s["state"]),
                prompt: text(&s["prompt"]),
                project: text(&s["project_name"]),
                project_path: text(&s["project_path"]),
                session_id: s["session_id"].as_str().map(str::to_string),
                alive: s["session_alive"] == 1 || s["session_alive"] == true,
                busy: matches!(s["status"].as_str(), Some("WORKING" | "PLANNING")),
                status: text(&s["status"]),
                window: s["terminal_window_id"].as_str().map(str::to_string).unwrap_or_default(),
                touched: s["updated_at"].as_i64().unwrap_or_default(),
            })
            .collect();
        stories.sort_by_key(|s| (!s.alive, std::cmp::Reverse(s.touched)));
        Ok(stories)
    }

    /// Ties a running session to its story, so the note on the board follows it. `repo` is the
    /// folder the session works in: the story moves to that repository, its key unchanged.
    pub fn attach(&self, story: i64, session_id: &str, repo: &str) -> Result<(), String> {
        // k0 wants to know what the session was opened to do, and has no word for "just opened".
        // This one has the same effect on the note: it goes to Working, as it does from Start.
        let body = json!({ "session_id": session_id, "command": "k0-work", "repo": repo });
        self.call("POST", &format!("/api/backlog/story/{story}/attach"), Some(&body), Duration::from_secs(15)).map(drop)
    }

    /// Opens the story in a terminal, the way its button on the board does.
    pub fn terminal(&self, story: i64, resume: bool) -> Result<(), String> {
        let what = if resume { "resume" } else { "start" };
        // Named, so that k0 opens a terminal even when its sessions open here.
        let body = json!({ "terminal": "system" });
        // k0 answers only once Claude is up in there, which can take most of a minute.
        self.call("POST", &format!("/api/story/{story}/{what}"), Some(&body), Duration::from_secs(60)).map(drop)
    }

    /// Opens the story wherever k0 opens sessions — here, when K0 Desk is its terminal. The window
    /// arrives as an order, not as the answer to this.
    pub fn start(&self, story: i64, resume: bool) -> Result<(), String> {
        let what = if resume { "resume" } else { "start" };
        self.call("POST", &format!("/api/story/{story}/{what}"), Some(&json!({})), Duration::from_secs(60)).map(drop)
    }

    /// A number put on a picture at this moment (milliseconds). True when somebody is dictating: k0
    /// then writes it among the words said around it. `fresh` is false for one more stroke of a mark
    /// k0 has already been told of.
    pub fn pointed(&self, n: usize, at: i64, fresh: bool) -> Result<bool, String> {
        let body = json!({ "n": n, "at": at, "fresh": fresh });
        Ok(self.call("POST", "/api/dictate/marks", Some(&body), Duration::from_secs(2))?["listening"] == true)
    }

    /// A number taken off its picture: it is no longer written among the words.
    pub fn not_pointed(&self, n: usize) -> Result<(), String> {
        self.call("POST", "/api/dictate/marks", Some(&json!({ "n": n, "gone": true })), Duration::from_secs(2)).map(drop)
    }

    /// Whether k0 opens its sessions in K0 Desk.
    pub fn desk_enabled(&self) -> Result<bool, String> {
        Ok(self.call("GET", "/api/desk", None, Duration::from_secs(5))?["enabled"] == true)
    }

    /// The orders k0 has for K0 Desk, waiting up to `wait` for the first.
    pub fn orders(&self, wait: Duration) -> Result<Vec<Order>, String> {
        let path = format!("/api/desk/next?wait={}", wait.as_millis());
        let answer = self.call("GET", &path, None, wait + Duration::from_secs(10))?;
        Ok(answer["orders"].as_array().into_iter().flatten().map(Order::from).collect())
    }

    pub fn answer(&self, order: u64, ok: bool, error: Option<&str>) -> Result<(), String> {
        let body = json!({ "id": order, "ok": ok, "error": error });
        self.call("POST", "/api/desk/answer", Some(&body), Duration::from_secs(5)).map(drop)
    }

    /// The windows open here, so k0 knows a session asleep in one is not over.
    pub fn report(&self, windows: &[Held]) -> Result<(), String> {
        let list: Vec<Value> = windows
            .iter()
            .map(|w| json!({ "session": w.session, "state": w.state, "name": w.name, "cwd": w.cwd, "updatedAt": w.updated_at }))
            .collect();
        self.call("POST", "/api/desk/report", Some(&json!({ "windows": list })), Duration::from_secs(5)).map(drop)
    }

    /// Closes the terminal the story is in. k0 itself refuses when Claude is working there.
    pub fn close_terminal(&self, story: i64) -> Result<(), String> {
        self.call("POST", &format!("/api/story/{story}/close"), Some(&json!({})), Duration::from_secs(30)).map(drop)
    }

    /// Has k0 carry out `op` on the session it runs. `cwd`, `name` and `story` are what k0 needs to
    /// open the session's tab when it has none.
    pub fn relay(
        &self,
        session: &str,
        op: &crate::relay::Op,
        cwd: &str,
        name: &str,
        story: Option<i64>,
    ) -> Result<(), String> {
        let body = json!({ "op": op.to_json(), "cwd": cwd, "name": name, "story": story });
        self.call("POST", &format!("/api/session/{session}/send"), Some(&body), Duration::from_secs(40)).map(drop)
    }

    /// Tells k0 that the person put two sessions in touch, with these words: from now on they may
    /// write to each other, `between::MOST` messages in all.
    pub fn link(&self, from: &Peer, to: &Peer, words: &str) -> Result<(), String> {
        let side = |p: &Peer| json!({ "id": p.id, "name": p.name, "cwd": p.cwd, "story": p.story });
        let body = json!({ "from": side(from), "to": side(to), "words": words });
        self.call("POST", &format!("/api/session/{}/link", from.id), Some(&body), Duration::from_secs(10)).map(drop)
    }

    /// Listens to a session k0 runs: `on` gets every event, the first being `hello`, until the
    /// connection ends or `on` says to stop. Returns why it ended.
    pub fn listen(&self, session: &str, mut on: impl FnMut(Value) -> bool) -> String {
        use std::io::BufRead as _;
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(800)) else {
            return "k0 is not running on this computer".into();
        };
        // k0 says something at least every 15 seconds: much longer than that, it has gone.
        let _ = stream.set_read_timeout(Some(crate::relay::QUIET));
        let request = format!(
            "GET /api/session/{session}/stream HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAccept: text/event-stream\r\nConnection: close\r\n\r\n",
            self.port
        );
        if let Err(e) = stream.write_all(request.as_bytes()) {
            return format!("k0 did not answer: {e}");
        }
        let mut lines = std::io::BufReader::new(stream).lines();
        match lines.next() {
            Some(Ok(status)) if status.split_whitespace().nth(1) == Some("200") => {}
            Some(Ok(status)) => return format!("k0 refused to stream: {status}"),
            _ => return "k0 did not answer".into(),
        }
        for line in lines {
            let Ok(line) = line else { return "k0 went quiet".into() };
            // k0's beat: a chance to find out that nobody here is listening any more.
            if line.starts_with(':') {
                if !on(Value::Null) {
                    return String::new();
                }
                continue;
            }
            let Some(data) = line.strip_prefix("data: ") else { continue };
            let Ok(event) = serde_json::from_str::<Value>(data) else { continue };
            if !on(event) {
                return String::new();
            }
        }
        "k0 closed the stream".into()
    }

    fn call(&self, method: &str, path: &str, body: Option<&Value>, patience: Duration) -> Result<Value, String> {
        if method != "GET" && only_looking() {
            return Err(ONLY_LOOKING.into());
        }
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(800))
            .map_err(|_| "k0 is not running on this computer".to_string())?;
        let _ = stream.set_read_timeout(Some(patience));
        let body = body.map(Value::to_string).unwrap_or_default();
        // HTTP/1.0: the answer ends when the connection does, and nothing arrives in chunks.
        let request = format!(
            "{method} {path} HTTP/1.0\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port,
            body.len()
        );
        let failed = |e: std::io::Error| format!("k0 did not answer: {e}");
        stream.write_all(request.as_bytes()).map_err(failed)?;
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).map_err(failed)?;
        let split = answer.windows(4).position(|w| w == b"\r\n\r\n").ok_or("k0 answered something unreadable")?;
        let head = String::from_utf8_lossy(&answer[..split]);
        let ok = head.split_whitespace().nth(1).is_some_and(|code| code.starts_with('2'));
        let json: Value = serde_json::from_slice(&answer[split + 4..]).unwrap_or(Value::Null);
        if ok {
            Ok(json)
        } else {
            Err(json["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("k0 refused {path}")))
        }
    }
}

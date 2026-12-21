//! Who one talks with in the car: a Claude that is kept warm on this Mac while somebody drives.
//!
//! The small model at low effort, with no tools, on the person's own subscription, and with none of
//! their settings, skills or hooks: it answers in well under a second or two, which a new process each
//! time would not. It is told what is in front of the driver and what they said, and answers with what
//! to say and what it thinks they want. It never does anything: the shared core (`mobile/core/src/
//! car.rs`) decides what of it is done, and asks for a clear yes itself.

use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::App;
use crate::api::{Res, send};
use crate::services::{dictate, writer};

const SYSTEM: &str = include_str!("drive.txt");
/// Longer than this and the car says what it would have said without it.
const PATIENCE: Duration = Duration::from_secs(6);
/// A long drive would make it slower and slower: it starts afresh, what matters comes with each turn.
const TURNS: usize = 40;
const IDLE: Duration = Duration::from_secs(10 * 60);

struct Live {
    child: Child,
    to: ChildStdin,
    from: Receiver<Value>,
    turns: usize,
    last: Instant,
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
pub struct Drive {
    live: Mutex<Option<Live>>,
}

fn begin(app: &App) -> Result<Live, String> {
    let claude = writer::claude(app).ok_or("Claude Code is not on this Mac.")?;
    let mut cmd = Command::new(claude);
    cmd.args(["-p", "--safe-mode", "--model", "haiku", "--effort", "low", "--tools", "", "--no-session-persistence"])
        .args(["--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--system-prompt", SYSTEM])
        .current_dir(&app.cfg.root)
        .env("PATH", k0_engine::launch::search_path())
        // The subscription, never tokens on a key.
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("CLAUDECODE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = k0_engine::launch::quiet(&mut cmd).spawn().map_err(|e| format!("Claude Code would not start: {e}"))?;
    let (Some(to), Some(out)) = (child.stdin.take(), child.stdout.take()) else { return Err("Claude Code would not talk.".into()) };
    let (tx, from) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line)
                && v["type"] == "result"
                && tx.send(v).is_err()
            {
                return;
            }
        }
    });
    Ok(Live { child, to, from, turns: 0, last: Instant::now() })
}

/// The car is there: whoever answers and whoever writes down what is said are woken now.
pub fn warm(app: &App) -> Res {
    dictate::warm(app);
    let mut live = app.svc.mobile.drive.live.lock().unwrap();
    if live.is_none() {
        *live = Some(begin(app)?);
        drop(live);
        let weak = app.weak();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(30));
                let Some(app) = weak.upgrade() else { return };
                let mut live = app.svc.mobile.drive.live.lock().unwrap();
                if live.as_ref().is_none_or(|l| l.last.elapsed() > IDLE) || app.stopping.load(std::sync::atomic::Ordering::SeqCst) {
                    *live = None;
                    return;
                }
            }
        });
    }
    send(200, json!({"ok": true}))
}

pub fn over(app: &App) -> Res {
    *app.svc.mobile.drive.live.lock().unwrap() = None;
    send(200, json!({"ok": true}))
}

/// `{said, state}` → `{say, lang, do}`.
pub fn turn(app: &App, body: &Value) -> Res {
    if body["said"].as_str().is_none_or(|s| s.trim().is_empty()) {
        return send(400, json!({"error": "Nothing was said."}));
    }
    let mut slot = app.svc.mobile.drive.live.lock().unwrap();
    if slot.as_ref().is_some_and(|l| l.turns >= TURNS) {
        *slot = None;
    }
    if slot.is_none() {
        *slot = Some(begin(app)?);
    }
    let out = ask(slot.as_mut().unwrap(), body);
    match out {
        Ok(v) => send(200, v),
        Err(why) => {
            // Whatever it was about to say would be taken for the next answer.
            *slot = None;
            drop(slot);
            super::jot(app, &format!("drive: {why}"));
            send(504, json!({"error": why}))
        }
    }
}

fn ask(live: &mut Live, body: &Value) -> Result<Value, String> {
    let said = json!({"said": body["said"], "lang": body["lang"], "state": body["state"]}).to_string();
    let line = json!({"type": "user", "message": {"role": "user", "content": said}});
    live.last = Instant::now();
    live.turns += 1;
    writeln!(live.to, "{line}").and_then(|_| live.to.flush()).map_err(|_| "Claude Code went away.")?;
    let v = live.from.recv_timeout(PATIENCE).map_err(|_| "Claude did not answer in time.")?;
    if v["is_error"] == true {
        return Err(v["result"].as_str().unwrap_or("Claude could not answer.").chars().take(200).collect());
    }
    read(v["result"].as_str().unwrap_or_default()).ok_or_else(|| "Claude answered something the car cannot read.".into())
}

/// The object in what it wrote, whatever it put around it, and nothing of it that is not known.
pub fn read(text: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(text.get(text.find('{')?..=text.rfind('}')?)?).ok()?;
    let s = |v: &Value| v.as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    let mut act = json!({"kind": s(&v["do"]["kind"])});
    for k in ["key", "text", "title", "repo", "type"] {
        if let Some(t) = v["do"][k].as_str().filter(|t| !t.trim().is_empty()) {
            act[k] = t.trim().into();
        }
    }
    Some(json!({"say": s(&v["say"]), "lang": if v["lang"] == "en" { "en" } else { "it" }, "do": act}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_claude_writes_around_its_answer_is_left_out() {
        let v = read("```json\n{\"say\": \"Two  files.\", \"lang\": \"en\", \"do\": {\"kind\": \"none\", \"cmd\": \"rm\"}}\n```").unwrap();
        assert_eq!(v, json!({"say": "Two files.", "lang": "en", "do": {"kind": "none"}}));
        assert_eq!(read("I approved it."), None);
    }

    #[cfg(unix)]
    #[test]
    fn one_claude_answers_every_turn_and_one_that_dies_is_started_again() {
        use std::os::unix::fs::PermissionsExt as _;
        let s = crate::testing::scratch("mobile-drive");
        let bin = s.home().join("claude");
        // Says its own number, so that the same one is seen to answer twice; "die" kills it.
        std::fs::write(&bin, "#!/bin/sh\nwhile read -r l; do case \"$l\" in *die*) exit 1;; esac; echo '{\"type\":\"system\"}'; echo \"{\\\"type\\\":\\\"result\\\",\\\"result\\\":\\\"{\\\\\\\"say\\\\\\\":\\\\\\\"$$\\\\\\\",\\\\\\\"lang\\\\\\\":\\\\\\\"it\\\\\\\",\\\\\\\"do\\\\\\\":{\\\\\\\"kind\\\\\\\":\\\\\\\"none\\\\\\\"}}\\\"}\"; done\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        *s.app.svc.writer.claude.lock().unwrap() = Some(bin.to_string_lossy().into_owned());
        let said = |t: &str| {
            let r = turn(&s.app, &json!({"said": t, "state": {}})).unwrap();
            (r.code, serde_json::from_slice::<Value>(&r.body).unwrap()["say"].clone())
        };
        let (code, one) = said("ciao");
        assert_eq!(code, 200);
        assert_eq!(said("ancora"), (200, one.clone()), "the same one, still warm");
        assert_eq!(said("die").0, 504);
        let (code, other) = said("ciao");
        assert!(code == 200 && other != one, "another took its place");
        assert_eq!(said(" ").0, 400);
        over(&s.app).unwrap();
    }
}

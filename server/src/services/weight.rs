//! What k0 itself adds to what Claude uses: the question of somebody who asks whether working in
//! k0 eats into their week.
//!
//! It is read off the transcripts Claude Code keeps, over the last seven days, like the rest of
//! the Usage page: no model is asked. Three things in them are k0's own and would not be there
//! with Claude Code alone:
//!
//! - **what is always there**: the names and descriptions of the `k0-*` skills, and the rule of the
//!   closing summary, read again with every answer;
//! - **what is opened**: the text of a `k0-*` skill once it runs, what Claude writes to ask the
//!   board something and what the board answers, read again until the conversation is summarised;
//! - **the rounds made for it**: an answer whose only doing was to talk to the board, whole.
//!
//! Every token weighs what it costs (one read from the cache a tenth of a fresh one, one written
//! five times as much), so the share is of the allowance and not of a count. Nothing is counted
//! twice: a round made for k0 is counted whole, and not again for what it carried. What it cannot
//! say is what k0 saves — work not done again leaves no line anywhere — so it never claims to.
//! `docs/weight.md` has the method and the first figures.

use crate::App;
use crate::services::{sessions, watcher};
use k0_core::js;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::BufRead as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

const DAY: i64 = 86_400_000;
/// How far back it looks, in days.
const SPAN: i64 = 7;
/// How many characters make a token, about: English and code, as these texts are.
const CHARS: f64 = 3.7;

/// What was added up, in tokens weighed by their price.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weight {
    /// Everything Claude used.
    pub all: f64,
    pub always: f64,
    pub opened: f64,
    pub rounds: f64,
}

impl Weight {
    fn add(&mut self, o: Weight) {
        self.all += o.all;
        self.always += o.always;
        self.opened += o.opened;
        self.rounds += o.rounds;
    }

    pub fn to_json(&self, at: i64) -> Value {
        let share = |v: f64| if self.all > 0. { js::num(v / self.all) } else { json!(0) };
        json!({
            "share": share(self.always + self.opened + self.rounds), "always": share(self.always),
            "opened": share(self.opened), "rounds": share(self.rounds), "days": SPAN, "at": at,
        })
    }
}

/// How much a token of a model weighs beside one of the largest.
fn model_weight(model: &str) -> f64 {
    match model {
        m if m.contains("haiku") => 0.2,
        m if m.contains("sonnet") => 0.6,
        _ => 1.,
    }
}

/// A command that talks to k0: its API on this computer, or its own program.
fn talks_to_k0(command: &str) -> bool {
    ["/api/backlog", "/api/story", "/api/session", "/api/tickets"].iter().any(|p| command.contains(p)) || command.contains("k0-board ")
}

/// The length of k0's own lines in the list of skills a conversation is given.
fn own_lines(listing: &str) -> usize {
    listing.lines().filter(|l| l.starts_with("- k0-")).map(str::len).sum()
}

fn length(content: &Value) -> usize {
    match content {
        Value::String(s) => s.len(),
        Value::Array(blocks) => blocks.iter().map(|b| b["text"].as_str().map_or(0, str::len)).sum(),
        _ => 0,
    }
}

/// One round of Claude: its blocks come in lines of their own, with the same id.
#[derive(Default)]
struct Round {
    id: String,
    at: i64,
    usage: Value,
    model: String,
    for_k0: usize,
    for_others: usize,
    /// What it wrote to the board, in characters.
    written: usize,
    /// What it was given of k0's own, in characters: the conversation as it was when it began.
    always: usize,
    carried: usize,
}

/// A transcript, read from its beginning: what is carried along has to be known.
struct Reader {
    since: i64,
    /// The closing rule, for a conversation k0 started.
    rule: usize,
    skills: usize,
    carried: usize,
    asked: HashSet<String>,
    round: Round,
    /// Counted already, in this file or in the one it was resumed from.
    seen: HashSet<String>,
    out: Weight,
}

impl Reader {
    fn close_round(&mut self) {
        let r = std::mem::take(&mut self.round);
        if r.id.is_empty() || r.at < self.since || !r.usage.is_object() || !self.seen.insert(r.id.clone()) {
            return;
        }
        let n = |v: &Value| v.as_f64().unwrap_or(0.);
        let made = &r.usage["cache_creation"];
        let (short, long) = if made.is_object() {
            (n(&made["ephemeral_5m_input_tokens"]), n(&made["ephemeral_1h_input_tokens"]))
        } else {
            (n(&r.usage["cache_creation_input_tokens"]), 0.)
        };
        let (fresh, read, written) = (n(&r.usage["input_tokens"]), n(&r.usage["cache_read_input_tokens"]), n(&r.usage["output_tokens"]));
        let model = model_weight(&r.model);
        let taken = fresh + short * 1.25 + long * 2. + read * 0.1;
        let whole = model * (taken + written * 5.);
        self.out.all += whole;
        if r.for_k0 > 0 && r.for_others == 0 {
            self.out.rounds += whole;
            return;
        }
        let tokens = fresh + short + long + read;
        if tokens <= 0. {
            return;
        }
        // What a token of this conversation weighed in this round, fresh or read again.
        let each = model * taken / tokens;
        self.out.always += each * r.always as f64 / CHARS;
        self.out.opened += each * r.carried as f64 / CHARS + model * 5. * r.written as f64 / CHARS;
    }

    fn line(&mut self, line: &str) {
        let matters = line.contains("\"assistant\"")
            || line.contains("skill_listing")
            || line.contains("compact_boundary")
            || line.contains("/skills/k0-")
            || (!self.asked.is_empty() && line.contains("tool_result"));
        if !matters {
            return;
        }
        let Ok(o) = serde_json::from_str::<Value>(line) else { return };
        if o["subtype"] == "compact_boundary" {
            self.close_round();
            self.carried = 0;
            return;
        }
        if o["attachment"]["type"] == "skill_listing" {
            let own = own_lines(o["attachment"]["content"].as_str().unwrap_or_default());
            // The first list is whole; a later one says only what has changed.
            self.skills = if o["attachment"]["isInitial"] == true { own } else { self.skills.max(own) };
            return;
        }
        let content = &o["message"]["content"];
        match o["type"].as_str() {
            // It does not end the round: with several tools at once the answers come in between.
            Some("user") => {
                if let Value::Array(blocks) = content {
                    for b in blocks {
                        let text = b["text"].as_str().unwrap_or_default();
                        if text.starts_with("Base directory for this skill:") && text.lines().next().is_some_and(|l| l.contains("/skills/k0-")) {
                            self.carried += text.len();
                        }
                        if b["tool_use_id"].as_str().is_some_and(|id| self.asked.remove(id)) {
                            self.carried += length(&b["content"]);
                        }
                    }
                }
            }
            Some("assistant") => {
                let id = o["requestId"].as_str().or(o["message"]["id"].as_str()).unwrap_or_default();
                if id != self.round.id {
                    self.close_round();
                    self.round.id = id.to_string();
                    self.round.always = self.skills + self.rule;
                    self.round.carried = self.carried;
                }
                self.round.at = o["timestamp"].as_str().and_then(js::parse_date).unwrap_or(0);
                self.round.usage = o["message"]["usage"].clone();
                self.round.model = o["message"]["model"].as_str().unwrap_or_default().to_string();
                for b in content.as_array().into_iter().flatten().filter(|b| b["type"] == "tool_use") {
                    let input = &b["input"];
                    let own_skill = b["name"] == "Skill" && input["skill"].as_str().is_some_and(|s| s.trim_start_matches('/').starts_with("k0-"));
                    let command = input["command"].as_str().unwrap_or_default();
                    if own_skill || talks_to_k0(command) {
                        self.round.for_k0 += 1;
                        self.round.written += command.len();
                        self.carried += command.len();
                        self.asked.extend(b["id"].as_str().map(str::to_string));
                    } else {
                        self.round.for_others += 1;
                    }
                }
            }
            _ => {}
        }
    }
}

/// One transcript, from `since` on.
fn read_file(file: &Path, since: i64, rule: usize, seen: &mut HashSet<String>) -> Weight {
    let Ok(opened) = std::fs::File::open(file) else { return Weight::default() };
    let mut r = Reader {
        since,
        rule,
        skills: 0,
        carried: 0,
        asked: HashSet::new(),
        round: Round::default(),
        seen: std::mem::take(seen),
        out: Weight::default(),
    };
    for line in std::io::BufReader::with_capacity(1 << 20, opened).split(b'\n').map_while(Result::ok) {
        r.line(&String::from_utf8_lossy(&line));
    }
    r.close_round();
    *seen = r.seen;
    r.out
}

/// Work on k0 itself is not use of k0: its sessions talk about the board all day.
fn is_k0(repo: &Path) -> bool {
    repo.join("skills/k0-work/SKILL.md").is_file()
}

fn files(dir: &Path, since: i64, depth: usize, out: &mut Vec<PathBuf>) {
    for (name, kind) in watcher::read_dir_sorted(dir).unwrap_or_default() {
        let path = dir.join(&name);
        if kind.is_dir() && depth < 5 {
            files(&path, since, depth + 1, out);
        } else if name.ends_with(".jsonl") {
            let fresh = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            if fresh.is_some_and(|t| t.as_millis() as i64 >= since) {
                out.push(path);
            }
        }
    }
}

/// The folder a transcript was written in, from its first lines.
fn cwd_of(file: &Path) -> Option<String> {
    let opened = std::fs::File::open(file).ok()?;
    std::io::BufReader::new(opened)
        .split(b'\n')
        .map_while(Result::ok)
        .take(40)
        .find_map(|l| serde_json::from_slice::<Value>(&l).ok().and_then(|v| v["cwd"].as_str().map(str::to_string)))
}

/// The last seven days, whole.
pub fn measure(app: &App, root: &Path, now: i64) -> Weight {
    let since = now - SPAN * DAY;
    let mut found = vec![];
    files(root, since, 0, &mut found);
    let (mut repos, mut seen, mut out) = (HashMap::new(), HashSet::new(), Weight::default());
    for file in found {
        // A worktree is its repository, and may be gone by now.
        let cwd = cwd_of(&file).map(|c| c.split("/.claude/worktrees/").next().unwrap_or(&c).to_string());
        let repo = cwd.and_then(|c| sessions::repo_of(&c, &mut repos, &app.cfg.home).or(Some(c)));
        if repo.is_some_and(|r| is_k0(Path::new(&r))) {
            continue;
        }
        // An agent has neither the skills nor the rule: what it was given is in its own transcript.
        let agent = file.components().any(|c| c.as_os_str() == "subagents");
        out.add(read_file(&file, since, if agent { 0 } else { k0_engine::closing::CLOSING.len() }, &mut seen));
    }
    out
}

fn kept(app: &App) -> PathBuf {
    app.cfg.k0_home.join("cache/weight.json")
}

/// What was measured last, for the Usage page; null before the first time.
pub fn last(app: &App) -> Value {
    std::fs::read(kept(app)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

/// Measures again when the last time is a day old. It reads a week of transcripts, gigabytes for
/// some: once a day, on a thread of its own, some minutes after k0 has started.
pub fn start(app: &App) {
    let weak = app.weak();
    std::thread::spawn(move || {
        let mut wait = Duration::from_secs(180);
        loop {
            let until = std::time::Instant::now() + wait;
            while std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(500));
                if !weak.upgrade().is_some_and(|app| !app.stopping.load(std::sync::atomic::Ordering::SeqCst)) {
                    return;
                }
            }
            let Some(app) = weak.upgrade() else { return };
            let now = js::now();
            if now - last(&app)["at"].as_i64().unwrap_or(0) >= DAY {
                let said = measure(&app, &watcher::projects_dir(&app), now).to_json(now);
                let file = kept(&app);
                let _ = std::fs::create_dir_all(file.parent().expect("in a folder"));
                let _ = std::fs::write(file, said.to_string());
            }
            wait = Duration::from_secs(1800);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(id: &str, read: u64, tools: Value) -> String {
        json!({ "type": "assistant", "requestId": id, "timestamp": "2026-12-17T10:00:00.000Z", "message": { "role": "assistant", "model": "claude-opus-5-5",
            "usage": { "input_tokens": 0, "cache_read_input_tokens": read, "output_tokens": 0 }, "content": tools } }).to_string()
    }

    fn told(id: &str, text: &str) -> String {
        json!({ "type": "user", "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": id, "content": text }] } }).to_string()
    }

    fn weigh(lines: &[String], rule: usize) -> Weight {
        let file = std::env::temp_dir().join(format!("k0-weight-{}-{:?}.jsonl", std::process::id(), std::thread::current().id()));
        std::fs::write(&file, lines.join("\n")).unwrap();
        let out = read_file(&file, 0, rule, &mut HashSet::new());
        std::fs::remove_file(file).unwrap();
        out
    }

    fn bash(id: &str, command: &str) -> Value {
        json!([{ "type": "tool_use", "id": id, "name": "Bash", "input": { "command": command } }])
    }

    #[test]
    fn claude_alone_weighs_nothing_of_k0() {
        let w = weigh(&[round("r1", 1000, bash("t1", "ls")), told("t1", "a file"), round("r2", 1000, json!([]))], 0);
        assert_eq!(w, Weight { all: 200., ..Weight::default() });
    }

    #[test]
    fn what_is_always_there_and_what_is_opened() {
        let listing = json!({ "type": "attachment", "attachment": { "type": "skill_listing", "isInitial": true, "content": format!("- k0-done: {}\n- other: {}", "x".repeat(361), "y".repeat(999)) } }).to_string();
        let skill = json!({ "type": "user", "message": { "role": "user", "content": [{ "type": "text", "text": format!("Base directory for this skill: /h/skills/k0-done\n{}", "z".repeat(322)) }] } }).to_string();
        let w = weigh(&[listing, round("r1", 1000, bash("t1", "ls")), skill, round("r2", 1000, json!([]))], 0);
        // 372 characters are about a hundred tokens, each a tenth: ten for each of the two rounds.
        assert!((w.always - 2. * 372. / CHARS * 0.1).abs() < 1e-9, "{w:?}");
        assert!((w.opened - 371. / CHARS * 0.1).abs() < 0.2, "only from when it was opened: {w:?}");
        assert_eq!(w.rounds, 0.);
    }

    #[test]
    fn a_round_made_for_the_board_is_counted_whole_and_once() {
        let ask = "curl http://127.0.0.1:4319/api/backlog";
        let lines = [round("r1", 1000, bash("t1", ask)), round("r1", 1000, json!([])), told("t1", &"b".repeat(370)), round("r2", 1000, json!([]))];
        let w = weigh(&lines, 0);
        assert_eq!((w.all, w.rounds), (200., 100.));
        assert!((w.opened - (370 + ask.len()) as f64 / CHARS * 0.1).abs() < 1e-9, "the answer, in the round after: {w:?}");
        // The same call beside other work: only what it carries.
        let mut both = bash("t1", ask);
        both.as_array_mut().unwrap().push(bash("t2", "cargo test")[0].clone());
        assert_eq!(weigh(&[round("r1", 1000, both)], 0).rounds, 0.);
    }

    #[test]
    fn answers_in_the_middle_do_not_end_a_round() {
        let lines = [round("r1", 1000, bash("t1", "k0-board done")), told("t1", "ok"), round("r1", 1000, bash("t2", "cargo test"))];
        let w = weigh(&lines, 0);
        assert_eq!((w.all, w.rounds), (100., 0.), "two tools at once, one of them not k0's");
    }

    #[test]
    fn a_summary_lets_go_of_what_was_opened() {
        let cut = json!({ "type": "system", "subtype": "compact_boundary" }).to_string();
        let w = weigh(&[round("r1", 1000, bash("t1", "k0-board done")), told("t1", &"b".repeat(3700)), cut, round("r2", 1000, json!([]))], 0);
        assert_eq!((w.opened, w.rounds), (0., 100.));
    }
}

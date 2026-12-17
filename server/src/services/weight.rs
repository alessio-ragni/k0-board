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
//! twice: a round made for k0 is counted whole, and not again for what it carried. What the small
//! model that writes the Log used is added from what it reported itself ([`spent`]).
//!
//! The rounds and the Log are what Claude Code wrote down, token by token. Of the other two it says
//! how long the text is and not how many tokens it made, so the length of a token is taken from the
//! same conversations: how much they grew when only k0 had added to them.
//!
//! It is kept day by day, because Claude Code throws old transcripts away. What it cannot say is
//! what k0 saves — work not done again leaves no line anywhere — so it never claims to.
//! `docs/weight.md` has the method and the figures.

use crate::App;
use crate::services::{changelog::start_of_day, sessions, update, watcher};
use k0_core::js;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

const DAY: i64 = 86_400_000;
const HOUR: i64 = 3_600_000;
/// How many days the headline adds up.
const SPAN: usize = 7;
/// How far back the first look goes: about as long as Claude Code keeps a conversation.
const FIRST: i64 = 30;
/// How many days are kept, and how many the page is given.
const KEPT: usize = 400;
const SHOWN: usize = 30;
/// What k0 wants to weigh at most.
pub const TARGET: f64 = 0.01;
/// How many characters make a token, until the conversations have said it: between the 2.2 of what
/// the board answers and the 2.8 of a skill, counted by Claude itself.
const CHARS: f64 = 2.5;
/// How many times a conversation has to have said it, and how long a text has to be to say it.
const ENOUGH: usize = 20;
const LONG: usize = 1000;

/// What a piece of the weight is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Always,
    Opened,
    /// Rounds, by what they were for.
    Skill,
    Read,
    Write,
    Log,
    Tree,
    Close,
}

pub const PARTS: [(Part, &str); 8] = [
    (Part::Always, "always"),
    (Part::Opened, "opened"),
    (Part::Skill, "skill"),
    (Part::Read, "read"),
    (Part::Write, "write"),
    (Part::Log, "log"),
    (Part::Tree, "worktree"),
    (Part::Close, "close"),
];

impl Part {
    /// Whether it is what Claude Code wrote down, and not worked out from the length of a text.
    pub fn measured(self) -> bool {
        !matches!(self, Part::Always | Part::Opened)
    }
}

/// What was added up, in tokens weighed by their price.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weight {
    /// Everything Claude used.
    pub all: f64,
    parts: [f64; PARTS.len()],
}

impl Weight {
    pub fn of(&self, part: Part) -> f64 {
        self.parts[part as usize]
    }

    fn put(&mut self, part: Part, v: f64) {
        self.parts[part as usize] += v;
    }

    pub fn k0(&self) -> f64 {
        self.parts.iter().sum()
    }

    /// A part of it, or k0 whole, beside everything Claude used.
    pub fn share(&self, v: f64) -> f64 {
        if self.all > 0. { v / self.all } else { 0. }
    }

    pub fn add(&mut self, o: &Weight) {
        self.all += o.all;
        self.parts.iter_mut().zip(o.parts).for_each(|(a, b)| *a += b);
    }
}

/// One day, from midnight to midnight where the person is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    pub at: i64,
    /// The k0 that was running, when it was k0 that measured it on the day.
    pub version: Option<String>,
    pub weight: Weight,
}

impl Day {
    fn to_json(&self) -> Value {
        let parts: serde_json::Map<String, Value> = PARTS.iter().map(|(p, name)| (name.to_string(), js::num(self.weight.of(*p)))).collect();
        json!({ "at": self.at, "version": self.version, "all": js::num(self.weight.all), "parts": parts })
    }

    fn from(v: &Value) -> Option<Day> {
        let mut weight = Weight { all: v["all"].as_f64()?, ..Weight::default() };
        for (p, name) in PARTS {
            weight.put(p, v["parts"][name].as_f64().unwrap_or(0.));
        }
        Some(Day { at: v["at"].as_i64()?, version: v["version"].as_str().map(str::to_string), weight })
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

/// What a call to k0 was for, read off the command.
fn purpose(command: &str) -> Part {
    let has = |words: &[&str]| words.iter().any(|w| command.contains(w));
    if has(&["/finish", "k0-board done"]) {
        Part::Close
    } else if has(&["backlog/worktree"]) {
        Part::Tree
    } else if has(&["PATCH", "/decision", "/round", "/plan", "/check", "/verify", "/uat", "/dependency"]) {
        Part::Write
    } else if has(&["/log"]) {
        Part::Log
    } else if has(&["POST", "DELETE", " -d ", "--data"]) && !has(&["/brief/"]) {
        Part::Write
    } else {
        Part::Read
    }
}

/// What a round cost, whole, and what each of the tokens it was given did.
fn cost(usage: &Value, model: &str) -> (f64, f64, f64) {
    let n = |v: &Value| v.as_f64().unwrap_or(0.);
    let made = &usage["cache_creation"];
    let (short, long) = if made.is_object() {
        (n(&made["ephemeral_5m_input_tokens"]), n(&made["ephemeral_1h_input_tokens"]))
    } else {
        (n(&usage["cache_creation_input_tokens"]), 0.)
    };
    let (fresh, read, written) = (n(&usage["input_tokens"]), n(&usage["cache_read_input_tokens"]), n(&usage["output_tokens"]));
    let taken = model_weight(model) * (fresh + short * 1.25 + long * 2. + read * 0.1);
    (taken + model_weight(model) * written * 5., taken, fresh + short + long + read)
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
    for_k0: Vec<Part>,
    for_others: usize,
    /// What it wrote to the board, in characters.
    written: usize,
    /// What it was given of k0's own, in characters: the conversation as it was when it began.
    always: usize,
    carried: usize,
    /// What k0 alone had added since the round before.
    grown: usize,
    /// The first one after `/k0-done`, which closes the story as it opens.
    closing: bool,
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
    /// How many tokens the conversation had, and what k0 alone has added since: what says how
    /// long a token is.
    before: Option<f64>,
    grown: usize,
    closing: bool,
    out: Found,
}

/// What the transcripts said: each day in two halves, the second in characters still, until it is
/// known how long a token is.
#[derive(Default)]
struct Found {
    days: BTreeMap<i64, (Weight, f64, f64)>,
    /// Characters to a token, each time a conversation said it.
    said: Vec<f64>,
}

impl Found {
    /// How long a token is in these texts: the middle of what the conversations said.
    fn chars(&self) -> f64 {
        let mut said = self.said.clone();
        if said.len() < ENOUGH {
            return CHARS;
        }
        said.sort_by(f64::total_cmp);
        said[said.len() / 2].clamp(1.5, 6.)
    }

    fn days(self) -> Vec<Day> {
        let chars = self.chars();
        let whole = |(at, (mut weight, always, opened)): (i64, (Weight, f64, f64))| {
            weight.put(Part::Always, always / chars);
            weight.put(Part::Opened, opened / chars);
            Day { at, version: None, weight }
        };
        self.days.into_iter().map(whole).collect()
    }
}

impl Reader {
    fn close_round(&mut self) {
        let r = std::mem::take(&mut self.round);
        let before = self.before.take();
        if r.id.is_empty() || r.at < self.since || !r.usage.is_object() || !self.seen.insert(r.id.clone()) {
            return;
        }
        let (whole, taken, tokens) = cost(&r.usage, &r.model);
        // Only k0 had added to the conversation since the round before: it says how long a token is.
        if let Some(before) = before.filter(|b| r.grown >= LONG && tokens > *b) {
            self.out.said.push(r.grown as f64 / (tokens - before));
        }
        // With nothing left to ask, the goodbye is the round that closing costs.
        let only_k0 = (!r.for_k0.is_empty() || r.closing) && r.for_others == 0;
        self.before = only_k0.then(|| tokens + r.usage["output_tokens"].as_f64().unwrap_or(0.));
        let day = self.out.days.entry(start_of_day(r.at)).or_default();
        day.0.all += whole;
        if only_k0 {
            // Several things at once are one round: it goes to the one it was most for.
            let order = [Part::Close, Part::Tree, Part::Write, Part::Skill, Part::Read, Part::Log];
            let part = order.into_iter().find(|p| r.for_k0.contains(p)).unwrap_or(Part::Close);
            day.0.put(part, whole);
            return;
        }
        if tokens <= 0. {
            return;
        }
        // What a token of this conversation weighed in this round, fresh or read again.
        let each = taken / tokens;
        day.1 += each * r.always as f64;
        day.2 += each * r.carried as f64 + model_weight(&r.model) * 5. * r.written as f64;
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
            self.before = None;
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
                            self.grown += text.len();
                            self.closing = text.lines().next().is_some_and(|l| l.contains("/skills/k0-done"));
                        }
                        if b["tool_use_id"].as_str().is_some_and(|id| self.asked.remove(id)) {
                            let long = length(&b["content"]);
                            self.carried += long;
                            self.grown += long;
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
                    self.round.grown = std::mem::take(&mut self.grown);
                    self.round.closing = std::mem::take(&mut self.closing);
                }
                self.round.at = o["timestamp"].as_str().and_then(js::parse_date).unwrap_or(0);
                self.round.usage = o["message"]["usage"].clone();
                self.round.model = o["message"]["model"].as_str().unwrap_or_default().to_string();
                for b in content.as_array().into_iter().flatten().filter(|b| b["type"] == "tool_use") {
                    let input = &b["input"];
                    let own_skill = b["name"] == "Skill" && input["skill"].as_str().is_some_and(|s| s.trim_start_matches('/').starts_with("k0-"));
                    let command = input["command"].as_str().unwrap_or_default();
                    if own_skill || talks_to_k0(command) {
                        self.round.for_k0.push(if own_skill { Part::Skill } else { purpose(command) });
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
fn read_file(file: &Path, since: i64, rule: usize, seen: &mut HashSet<String>, out: &mut Found) {
    let Ok(opened) = std::fs::File::open(file) else { return };
    let mut r = Reader {
        since,
        rule,
        skills: 0,
        carried: 0,
        asked: HashSet::new(),
        round: Round::default(),
        seen: std::mem::take(seen),
        before: None,
        grown: 0,
        closing: false,
        out: std::mem::take(out),
    };
    for line in std::io::BufReader::with_capacity(1 << 20, opened).split(b'\n').map_while(Result::ok) {
        r.line(&String::from_utf8_lossy(&line));
    }
    r.close_round();
    *seen = r.seen;
    *out = r.out;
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

/// Each day since `since`, oldest first, with what the small model used (`ledger`).
pub fn measure(app: &App, root: &Path, ledger: &Path, since: i64) -> Vec<Day> {
    let mut found = vec![];
    files(root, since, 0, &mut found);
    let (mut repos, mut seen, mut out) = (HashMap::new(), HashSet::new(), Found::default());
    for file in found {
        // A worktree is its repository, and may be gone by now.
        let cwd = cwd_of(&file).map(|c| c.split("/.claude/worktrees/").next().unwrap_or(&c).to_string());
        let repo = cwd.and_then(|c| sessions::repo_of(&c, &mut repos, &app.cfg.home).or(Some(c)));
        if repo.is_some_and(|r| is_k0(Path::new(&r))) {
            continue;
        }
        // An agent has neither the skills nor the rule: what it was given is in its own transcript.
        let agent = file.components().any(|c| c.as_os_str() == "subagents");
        read_file(&file, since, if agent { 0 } else { k0_engine::closing::CLOSING.len() }, &mut seen, &mut out);
    }
    for line in std::fs::read_to_string(ledger).unwrap_or_default().lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let at = v["at"].as_i64().unwrap_or(0);
        if at >= since {
            let (whole, ..) = cost(&v["usage"], v["model"].as_str().unwrap_or_default());
            let day = out.days.entry(start_of_day(at)).or_default();
            day.0.all += whole;
            day.0.put(Part::Log, whole);
        }
    }
    out.days()
}

/// The last seven days that were measured, added up.
pub fn week(days: &[Day], now: i64) -> Weight {
    let from = start_of_day(now - (SPAN as i64 - 1) * DAY);
    let mut out = Weight::default();
    days.iter().filter(|d| d.at >= from).for_each(|d| out.add(&d.weight));
    out
}

/// Where what the small model used is written down: it leaves no transcript.
pub fn ledger(home: &Path) -> PathBuf {
    home.join("weight-log.jsonl")
}

/// Writes down what one answer of the small model used, as Claude Code reported it. Work on k0
/// itself is not use of k0, here as above.
pub fn spent(app: &App, at: i64, repo: &str, model: &str, usage: &Value) {
    if is_k0(Path::new(repo)) {
        return;
    }
    let line = json!({ "at": at, "model": model, "usage": usage });
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(ledger(&app.cfg.k0_home)) {
        let _ = writeln!(file, "{line}");
    }
}

fn kept(app: &App) -> PathBuf {
    app.cfg.k0_home.join("weight-days.json")
}

/// The days kept, oldest first, and when they were last looked at.
fn history(app: &App) -> (Vec<Day>, i64) {
    let v: Value = std::fs::read(kept(app)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    (v["days"].as_array().into_iter().flatten().filter_map(Day::from).collect(), v["at"].as_i64().unwrap_or(0))
}

/// What was measured, for the Usage page; null before the first time.
pub fn last(app: &App) -> Value {
    let (days, at) = history(app);
    if days.is_empty() {
        return Value::Null;
    }
    let week = week(&days, js::now());
    let share = |w: &Weight, v: f64| js::num(w.share(v));
    let mut parts: Vec<(Part, &str)> = PARTS.to_vec();
    parts.sort_by(|a, b| week.of(b.0).total_cmp(&week.of(a.0)));
    json!({
        "share": share(&week, week.k0()), "target": TARGET, "days": SPAN, "at": at,
        "parts": parts.iter().map(|(p, name)| json!({ "id": name, "share": share(&week, week.of(*p)), "measured": p.measured() })).collect::<Vec<_>>(),
        "by_day": days.iter().skip(days.len().saturating_sub(SHOWN)).map(|d| json!({ "at": d.at, "share": share(&d.weight, d.weight.k0()), "version": d.version })).collect::<Vec<_>>(),
    })
}

/// Puts what was just measured in the place of the same days; the days before stay as they were,
/// because their transcripts may be gone. Today is of the k0 that is running.
fn joined(mut old: Vec<Day>, new: Vec<Day>, since: i64, now: i64) -> Vec<Day> {
    let versions: HashMap<i64, Option<String>> = old.iter().map(|d| (d.at, d.version.clone())).collect();
    old.retain(|d| d.at < since);
    let today = start_of_day(now);
    old.extend(new.into_iter().filter(|d| d.at >= since).map(|d| Day {
        version: if d.at == today { Some(update::VERSION.to_string()) } else { versions.get(&d.at).cloned().flatten() },
        ..d
    }));
    old.drain(..old.len().saturating_sub(KEPT));
    old
}

/// Looks again at today and yesterday, or at everything there is the first time.
pub fn look(app: &App, now: i64) {
    let (old, _) = history(app);
    // The days k0 was off are looked at too.
    let from = old.last().map_or(now - FIRST * DAY, |d| d.at.min(now) - DAY).max(now - FIRST * DAY);
    let since = start_of_day(from);
    let new = measure(app, &watcher::projects_dir(app), &ledger(&app.cfg.k0_home), since);
    let days = joined(old, new, since, now);
    let said = json!({ "at": now, "days": days.iter().map(Day::to_json).collect::<Vec<_>>() });
    // Beside it first and then in its place: half a file would lose the days for good.
    let file = kept(app);
    let half = file.with_extension("json.new");
    if std::fs::write(&half, said.to_string()).is_ok() {
        let _ = std::fs::rename(half, file);
    }
}

/// Looks once an hour, on a thread of its own, some minutes after k0 has started.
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
            if now - history(&app).1 >= HOUR {
                look(&app, now);
            }
            wait = Duration::from_secs(600);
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

    /// The one day these lines are of.
    fn weigh(lines: &[String], rule: usize) -> Weight {
        let file = std::env::temp_dir().join(format!("k0-weight-{}-{:?}.jsonl", std::process::id(), std::thread::current().id()));
        std::fs::write(&file, lines.join("\n")).unwrap();
        let mut out = Found::default();
        read_file(&file, 0, rule, &mut HashSet::new(), &mut out);
        std::fs::remove_file(file).unwrap();
        out.days().first().map(|d| d.weight).unwrap_or_default()
    }

    /// What the rounds made only for k0 came to, whatever they were for.
    fn rounds(w: &Weight) -> f64 {
        PARTS.iter().filter(|(p, _)| p.measured()).map(|(p, _)| w.of(*p)).sum()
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
        let skill = json!({ "type": "user", "message": { "role": "user", "content": [{ "type": "text", "text": format!("Base directory for this skill: /h/skills/k0-work\n{}", "z".repeat(322)) }] } }).to_string();
        let w = weigh(&[listing, round("r1", 1000, bash("t1", "ls")), skill, round("r2", 1000, json!([]))], 0);
        // 372 characters are about a hundred tokens, each a tenth: ten for each of the two rounds.
        assert!((w.of(Part::Always) - 2. * 372. / CHARS * 0.1).abs() < 1e-9, "{w:?}");
        assert!((w.of(Part::Opened) - 371. / CHARS * 0.1).abs() < 0.2, "only from when it was opened: {w:?}");
        assert_eq!(rounds(&w), 0.);
    }

    #[test]
    fn a_round_made_for_the_board_is_counted_whole_and_once() {
        let ask = "curl http://127.0.0.1:4319/api/backlog";
        let lines = [round("r1", 1000, bash("t1", ask)), round("r1", 1000, json!([])), told("t1", &"b".repeat(370)), round("r2", 1000, json!([]))];
        let w = weigh(&lines, 0);
        assert_eq!((w.all, rounds(&w)), (200., 100.));
        assert!((w.of(Part::Opened) - (370 + ask.len()) as f64 / CHARS * 0.1).abs() < 1e-9, "the answer, in the round after: {w:?}");
        // The same call beside other work: only what it carries.
        let mut both = bash("t1", ask);
        both.as_array_mut().unwrap().push(bash("t2", "cargo test")[0].clone());
        assert_eq!(rounds(&weigh(&[round("r1", 1000, both)], 0)), 0.);
    }

    #[test]
    fn answers_in_the_middle_do_not_end_a_round() {
        let lines = [round("r1", 1000, bash("t1", "k0-board done")), told("t1", "ok"), round("r1", 1000, bash("t2", "cargo test"))];
        let w = weigh(&lines, 0);
        assert_eq!((w.all, rounds(&w)), (100., 0.), "two tools at once, one of them not k0's");
    }

    #[test]
    fn a_summary_lets_go_of_what_was_opened() {
        let cut = json!({ "type": "system", "subtype": "compact_boundary" }).to_string();
        let w = weigh(&[round("r1", 1000, bash("t1", "k0-board done")), told("t1", &"b".repeat(3700)), cut, round("r2", 1000, json!([]))], 0);
        assert_eq!((w.of(Part::Opened), rounds(&w)), (0., 100.));
    }

    #[test]
    fn what_a_round_was_for() {
        let url = "curl http://127.0.0.1:4319/api/backlog";
        for (command, part) in [
            (format!("{url}/brief?pid=1&key=K4"), Part::Read),
            (format!("{url}?repo=/r -o /tmp/all.json"), Part::Read),
            (format!("{url}/story/4/log -X POST -d @log.json"), Part::Log),
            (format!("{url}/story/4/decision -X POST -d @one.json; {url}/story/4/log -X POST -d @log.json"), Part::Write),
            (format!("{url}/story/4 -X PATCH -d '{{}}'"), Part::Write),
            (format!("{url}/worktree -X POST -d '{{}}'"), Part::Tree),
            (format!("{url}/finish -X POST -d '{{}}'"), Part::Close),
            ("k0-board done --by me".to_string(), Part::Close),
        ] {
            assert_eq!(purpose(&command), part, "{command}");
        }
        let w = weigh(&[round("r1", 1000, bash("t1", &format!("{url}/finish -X POST")))], 0);
        assert_eq!((w.of(Part::Close), w.k0()), (100., 100.));
    }

    #[test]
    fn the_goodbye_after_a_done_is_what_closing_costs() {
        let opened = |skill: &str| json!({ "type": "user", "message": { "role": "user", "content": [{ "type": "text", "text": format!("Base directory for this skill: /h/skills/{skill}\nClose it") }] } }).to_string();
        let w = weigh(&[opened("k0-done"), round("r1", 1000, json!([])), round("r2", 1000, json!([]))], 0);
        assert_eq!((w.of(Part::Close), w.all), (100., 200.), "the first one after it, and no other");
        assert_eq!(weigh(&[opened("k0-work"), round("r1", 1000, json!([]))], 0).of(Part::Close), 0., "the others begin work of their own");
        assert_eq!(weigh(&[opened("k0-done"), round("r1", 1000, bash("t", "git status"))], 0).of(Part::Close), 0.);
    }

    #[test]
    fn the_conversation_says_how_long_a_token_is() {
        let mut out = Found::default();
        // What the board answered was 2,000 characters, and the conversation grew by 500 tokens.
        let lines: Vec<String> = (0..ENOUGH)
            .flat_map(|n| {
                let (a, b, t) = (format!("a{n}"), format!("b{n}"), format!("t{n}"));
                [round(&a, 1000, bash(&t, "curl http://127.0.0.1:4319/api/backlog")), told(&t, &"x".repeat(2000)), round(&b, 1500, json!([]))]
            })
            .collect();
        let file = std::env::temp_dir().join(format!("k0-weight-said-{}.jsonl", std::process::id()));
        std::fs::write(&file, lines.join("\n")).unwrap();
        read_file(&file, 0, 0, &mut HashSet::new(), &mut out);
        std::fs::remove_file(file).unwrap();
        assert_eq!((out.said.len(), out.chars()), (ENOUGH, 4.));
        out.said.pop();
        assert_eq!(out.chars(), CHARS, "said too few times to go by");
    }

    fn day(at: i64, all: f64, close: f64, version: Option<&str>) -> Day {
        let mut weight = Weight { all, ..Weight::default() };
        weight.put(Part::Close, close);
        Day { at, version: version.map(str::to_string), weight }
    }

    #[test]
    fn a_day_stays_when_its_transcripts_are_gone() {
        let now = js::parse_date("2026-12-17T12:00:00.000Z").unwrap();
        let today = start_of_day(now);
        let (yesterday, before) = (start_of_day(today - DAY / 2), start_of_day(today - 2 * DAY + DAY / 2));
        let old = vec![day(before, 100., 5., Some("1.2.0")), day(yesterday, 10., 1., Some("1.2.0"))];
        let all = joined(old, vec![day(yesterday, 200., 2., None), day(today, 50., 1., None)], yesterday, now);
        assert_eq!(all, [day(before, 100., 5., Some("1.2.0")), day(yesterday, 200., 2., Some("1.2.0")), day(today, 50., 1., Some(update::VERSION))]);
        assert_eq!(all.iter().map(|d| Day::from(&d.to_json()).unwrap()).collect::<Vec<_>>(), all, "kept as it was");
        let w = week(&all, now);
        assert_eq!((w.all, w.k0()), (350., 8.));
        assert_eq!(week(&all, now + 6 * DAY).all, 50., "seven days, today among them");
    }

    #[test]
    fn the_small_model_is_counted_once() {
        let dir = std::env::temp_dir().join(format!("k0-weight-small-{}", std::process::id()));
        let app = App::open_with(crate::Config::scratch(&dir), crate::services::run::Fake::new()).unwrap();
        std::fs::create_dir_all(&app.cfg.k0_home).unwrap();
        let now = js::now();
        let used = json!({ "input_tokens": 1000, "output_tokens": 100 });
        spent(&app, now, "/no/such/repository", "claude-haiku-5-5", &used);
        // k0's own repository is making k0, not using it.
        let own = dir.join("own");
        std::fs::create_dir_all(own.join("skills/k0-work")).unwrap();
        std::fs::write(own.join("skills/k0-work/SKILL.md"), "").unwrap();
        spent(&app, now, &own.to_string_lossy(), "claude-haiku-5-5", &used);
        let days = measure(&app, &dir.join("no-transcripts"), &ledger(&app.cfg.k0_home), now - DAY);
        assert_eq!(days.len(), 1);
        assert!((days[0].weight.of(Part::Log) - 300.).abs() < 1e-9 && (days[0].weight.all - 300.).abs() < 1e-9, "{days:?}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

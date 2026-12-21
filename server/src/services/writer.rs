//! `server/writer.js`: the `claude -p` jobs that write the ChangeLog and What's New.
//!
//! k0 works out the facts on its own and hands them to the Claude Code already on this machine
//! for the prose: `claude -p /<skill> --output-format text`, the facts on standard input, run in
//! `app.cfg.root` where the skill lives. No key, no request leaving the machine from k0 itself.
//!
//! One job per key (a ChangeLog window, What's New in one language at one level). Within a key one
//! run at a time; each run has a number and only the current run of its key may record anything.
//! At most three think at once — the oldest running one steps aside for a fourth — and at most
//! eight answers are kept. The child is watched on a thread of its own that holds the app weakly.
use crate::App;
use crate::services::run::{Child, Cmd, SIGTERM, SpawnOpts, which};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// `TIMEOUT`: three minutes is the whole patience.
pub const TIMEOUT: Duration = Duration::from_secs(3 * 60);
const MAX_OUTPUT: usize = 1 << 20;
const MAX_JOBS: usize = 8;
const MAX_RUNNING: usize = 3;

struct Job {
    id: u64,
    key: String,
    running: bool,
    text: Option<String>,
    error: Option<String>,
    child: Option<Child>,
}

/// The jobs in the order a JavaScript `Map` keeps them: a key set again keeps its place, a key
/// deleted and set again goes to the end.
#[derive(Default)]
struct Jobs {
    list: Vec<Job>,
    runs: u64,
}

impl Jobs {
    fn get(&self, key: &str) -> Option<&Job> {
        self.list.iter().find(|j| j.key == key)
    }
    fn set(&mut self, job: Job) {
        match self.list.iter_mut().find(|j| j.key == job.key) {
            Some(slot) => *slot = job,
            None => self.list.push(job),
        }
    }
    fn running(&self) -> usize {
        self.list.iter().filter(|j| j.running).count()
    }
}

pub struct State {
    jobs: Mutex<Jobs>,
    /// A test seam standing where `K0_CLAUDE` stands: the executable named outright.
    pub claude: Mutex<Option<String>>,
    /// `TIMEOUT`, shorter in tests.
    pub timeout: Mutex<Duration>,
}

impl Default for State {
    fn default() -> State {
        State { jobs: Mutex::default(), claude: Mutex::new(None), timeout: Mutex::new(TIMEOUT) }
    }
}

/// `CLAUDE()`: the executable named by the test seam or `K0_CLAUDE` (a path that is not there
/// counts as not there), else `claude` looked for in the usual places and along `PATH`.
pub fn claude(app: &App) -> Option<String> {
    let named = app.svc.writer.claude.lock().unwrap().clone().or_else(|| std::env::var("K0_CLAUDE").ok());
    if let Some(named) = named.filter(|n| !n.is_empty()) {
        return Path::new(&named).exists().then_some(named);
    }
    if cfg!(windows) {
        return k0_engine::launch::find_claude().map(|p| p.to_string_lossy().into_owned());
    }
    let home = &app.cfg.home;
    let c = [
        home.join(".local/bin/claude").to_string_lossy().into_owned(),
        home.join(".claude/local/claude").to_string_lossy().into_owned(),
        "/opt/homebrew/bin/claude".into(),
        "/usr/local/bin/claude".into(),
    ];
    let c: Vec<&str> = c.iter().map(String::as_str).collect();
    which("claude", &c)
}

/// `skillFile(skill)`: `<root>/.claude/skills/<skill>/SKILL.md` as in old k0, or — this
/// repository keeps them there — `<root>/skills/<skill>/SKILL.md`.
fn skill_file(app: &App, skill: &str) -> Option<PathBuf> {
    [app.cfg.root.join(".claude/skills").join(skill), app.cfg.root.join("skills").join(skill)]
        .into_iter()
        .map(|d| d.join("SKILL.md"))
        .find(|f| f.exists())
}

/// `NAMED`: `/^[a-z0-9][a-z0-9-]{0,63}$/`.
fn named(skill: &str) -> bool {
    let b = skill.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// `capability(skill)`: whether the write-up can happen at all and, if not, why — a sentence for
/// the page.
pub fn capability(app: &App, skill: &str) -> Value {
    if !named(skill) {
        return json!({"can": false, "why": format!("{skill} is not the name of a skill.")});
    }
    if claude(app).is_none() {
        return json!({"can": false, "why": "Claude Code is not on this machine, so there is nobody here to write the summary."});
    }
    if skill_file(app, skill).is_none() {
        return json!({"can": false, "why": format!("The {skill} skill is missing from this copy of k0.")});
    }
    json!({"can": true, "why": null})
}

fn state_of(jobs: &Jobs, key: &str) -> Value {
    match jobs.get(key) {
        None => json!({"running": false, "text": null, "error": null}),
        Some(j) => json!({"running": j.running, "text": j.text, "error": j.error}),
    }
}

/// `state(key)`: what the page is waiting for. A key nobody asked about is simply not running.
pub fn state(app: &App, key: &str) -> Value {
    state_of(&app.svc.writer.jobs.lock().unwrap(), key)
}

/// `makeRoom(incoming)`: the oldest finished answers go, never a running one.
fn make_room(jobs: &mut Jobs, incoming: &str) {
    let ceiling = if jobs.get(incoming).is_some() { MAX_JOBS } else { MAX_JOBS - 1 };
    let mut i = 0;
    while i < jobs.list.len() {
        if jobs.list.len() <= ceiling {
            return;
        }
        if !jobs.list[i].running {
            jobs.list.remove(i);
        } else {
            i += 1;
        }
    }
}

/// `retireOldest()`: the oldest run still going gives up its place — dropped first, then told to
/// stop, so its own ending finds nothing under its key.
fn retire_oldest(app: &App, jobs: &mut Jobs) -> bool {
    let Some(i) = jobs.list.iter().position(|j| j.running) else { return false };
    let job = jobs.list.remove(i);
    if let Some(c) = job.child {
        let _ = app.run.signal(c.pid() as i32, SIGTERM);
    }
    true
}

/// `run(skill, key, payload)`: starts `claude -p /<skill>` for a key, unless that key is already
/// running or already answered. What comes back is read with `state(key)`.
pub fn run(app: &App, skill: &str, key: &str, payload: &str) -> Value {
    let mut jobs = app.svc.writer.jobs.lock().unwrap();
    if let Some(held) = jobs.get(key) {
        if held.running || held.text.is_some() {
            return state_of(&jobs, key);
        }
    }
    make_room(&mut jobs, key);
    let can = capability(app, skill);
    if can["can"] != true {
        jobs.runs += 1;
        let id = jobs.runs;
        let why = can["why"].as_str().map(String::from);
        jobs.set(Job { id, key: key.into(), running: false, text: None, error: why, child: None });
        return state_of(&jobs, key);
    }
    while jobs.running() >= MAX_RUNNING {
        if !retire_oldest(app, &mut jobs) {
            break;
        }
    }
    jobs.runs += 1;
    let id = jobs.runs;
    let cmd = Cmd::new(claude(app).unwrap_or_default())
        .args(["-p".to_string(), format!("/{skill}"), "--output-format".into(), "text".into()])
        .cwd(&app.cfg.root)
        .stdin(payload.as_bytes().to_vec());
    match app.run.spawn(&cmd, &SpawnOpts { capture: true, ..Default::default() }) {
        Err(e) => {
            jobs.set(Job {
                id,
                key: key.into(),
                running: false,
                text: None,
                error: Some(format!("Claude Code would not start: {e}")),
                child: None,
            });
        }
        Ok(child) => {
            jobs.set(Job { id, key: key.into(), running: true, text: None, error: None, child: Some(child.clone()) });
            watch(app, key.to_string(), id, child);
        }
    }
    state_of(&jobs, key)
}

/// Records the end of THIS run, once: a run that is no longer its key's current one, or that has
/// already ended, records nothing.
fn finish(app: &App, key: &str, id: u64, text: Option<String>, error: Option<String>) {
    let mut jobs = app.svc.writer.jobs.lock().unwrap();
    if let Some(j) = jobs.list.iter_mut().find(|j| j.key == key) {
        if j.id == id && j.running {
            j.running = false;
            j.child = None;
            j.text = text;
            j.error = error;
        }
    }
}

/// The thread that waits for one run: its end, or the timeout. It holds the app weakly and ends
/// when the app is gone or stopping.
fn watch(app: &App, key: String, id: u64, child: Child) {
    let weak = app.weak();
    let started = Instant::now();
    std::thread::spawn(move || {
        loop {
            {
                let Some(app) = weak.upgrade() else { return };
                if app.stopping.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                if let Some(out) = child.try_wait() {
                    let mut stdout = out.stdout;
                    stdout.truncate(MAX_OUTPUT);
                    let text = k0_core::js::trim(&String::from_utf8_lossy(&stdout)).to_string();
                    if out.code == Some(0) && !text.is_empty() {
                        finish(&app, &key, id, Some(text), None);
                    } else {
                        let err = String::from_utf8_lossy(&out.stderr).into_owned();
                        let last = k0_core::js::trim(&err).rsplit('\n').next().unwrap_or("").to_string();
                        let why = if last.is_empty() { "The summary came back empty.".to_string() } else { last };
                        finish(&app, &key, id, None, Some(why));
                    }
                    return;
                }
                if started.elapsed() >= *app.svc.writer.timeout.lock().unwrap() {
                    let _ = app.run.signal(child.pid() as i32, SIGTERM);
                    finish(&app, &key, id, None, Some("The summary took too long to write and was given up on.".into()));
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    });
}

/// `writer.stop()`: every job still running is stopped (on the way out), and the jobs forgotten.
pub fn stop(app: &App) {
    let mut jobs = app.svc.writer.jobs.lock().unwrap();
    for j in &jobs.list {
        if let Some(c) = &j.child {
            let _ = app.run.signal(c.pid() as i32, SIGTERM);
        }
    }
    jobs.list.clear();
}

#[cfg(test)]
mod tests;

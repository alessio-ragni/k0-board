//! `server/watcher.js`: Claude Code's live sessions (`~/.claude/sessions/<pid>.json`) and the
//! transcripts they write under `~/.claude/projects`. Read only, with one exception: the name of
//! a session that has finished is appended to its transcript (`writeName`).
//!
//! `followTerminal` and `deriveStatus` live in `tick.rs`, next to the loop that calls them.

use crate::App;
use k0_core::finish::Live;
use k0_core::js::{self, Row};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What `scanTranscript` keeps per session between rounds: `scans` of watcher.js.
#[derive(Default)]
pub struct State {
    scans: Mutex<HashMap<String, Scan>>,
}

/// State read from one transcript, kept incrementally: on the first look the whole file is read,
/// then only the new part. It has to work this way because the `permission-mode` line is written
/// when the mode changes, and in a long session it would fall outside any window on the end of
/// the file.
#[derive(Default, Clone, Debug)]
struct Scan {
    offset: u64,
    /// `permissionMode`: `None` is null; a value that is not a string is kept as something that
    /// can never read as `plan`.
    permission_mode: Option<String>,
    /// `pending`: tool-use id → tool name, in insertion order (a JavaScript `Map`).
    pending: Vec<(String, String)>,
    /// The last line, possibly still half written: picked up again next round. Kept as bytes so
    /// a character cut in two by the read is joined back whole.
    tail: Vec<u8>,
    /// The file has been read to its end once: what comes from now on is news.
    primed: bool,
    steps: Steps,
}

/// `SLUG_MAX`.
const SLUG_MAX: usize = 200;

/// `PROJECTS_DIR`: `~/.claude/projects`.
pub fn projects_dir(app: &App) -> PathBuf {
    app.cfg.claude_dir().join("projects")
}

/// `SESSIONS_DIR`: `~/.claude/sessions`.
pub fn sessions_dir(app: &App) -> PathBuf {
    app.cfg.claude_dir().join("sessions")
}

/// `projectSlug(cwd)`: exactly the slug Claude Code names the transcript directory with. Every
/// non-alphanumeric character becomes `-` (counted in UTF-16 units, as JavaScript does), and above
/// 200 characters the name is cut and closed with a hash of the original path.
///   `/home/you/my-project` → `-home-you-my-project`
pub fn project_slug(cwd: &str) -> String {
    let units: Vec<u16> = cwd.encode_utf16().collect();
    let s: String = units
        .iter()
        .map(|&u| if u < 128 && (u as u8).is_ascii_alphanumeric() { u as u8 as char } else { '-' })
        .collect();
    if s.len() <= SLUG_MAX {
        return s;
    }
    let mut h: i32 = 0;
    for &u in &units {
        h = (h.wrapping_shl(5)).wrapping_sub(h).wrapping_add(u as i32);
    }
    format!("{}-{}", &s[..SLUG_MAX], radix36((h as i64).unsigned_abs()))
}

/// `n.toString(36)` for a non-negative integer.
fn radix36(mut n: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".into();
    }
    let mut out = vec![];
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

/// `transcriptPath(cwd, sessionId)` under a given projects directory.
pub fn transcript_path_in(projects: &Path, cwd: &str, session_id: &str) -> PathBuf {
    projects.join(project_slug(cwd)).join(format!("{session_id}.jsonl"))
}

/// `transcriptPath(cwd, sessionId)`.
pub fn transcript_path(app: &App, cwd: &str, session_id: &str) -> PathBuf {
    transcript_path_in(&projects_dir(app), cwd, session_id)
}

/// The names in a directory, sorted the way libuv's `scandir` hands them to `fs.readdirSync`.
/// `None` when the directory cannot be read.
pub(crate) fn read_dir_sorted(dir: &Path) -> Option<Vec<(String, std::fs::FileType)>> {
    let mut out: Vec<(String, std::fs::FileType)> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((e.file_name().to_string_lossy().into_owned(), e.file_type().ok()?)))
        .collect();
    out.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    Some(out)
}

/// `findTranscript(sessionId, ...cwds)` under a given projects directory.
pub fn find_transcript_in(projects: &Path, session_id: &str, cwds: &[Option<&str>]) -> Option<PathBuf> {
    for cwd in cwds.iter().flatten() {
        if cwd.is_empty() {
            continue;
        }
        let file = transcript_path_in(projects, cwd, session_id);
        if file.exists() {
            return Some(file);
        }
    }
    for (d, _) in read_dir_sorted(projects)? {
        let file = projects.join(d).join(format!("{session_id}.jsonl"));
        if file.exists() {
            return Some(file);
        }
    }
    None
}

/// `findTranscript(sessionId, ...cwds)`: where the transcript of a session really is.
///
/// Usually under the slug of the directory the session was started in — but a session that moved
/// into a worktree writes under the worktree's slug from then on, and the story only knows the
/// repository. So the hints are tried first, cheaply, and when none of them has the file the whole
/// projects directory is read once: one `readdir` per rename, never on the per-second scan.
pub fn find_transcript(app: &App, session_id: &str, cwds: &[Option<&str>]) -> Option<PathBuf> {
    find_transcript_in(&projects_dir(app), session_id, cwds)
}

/// `renameSession(story, name)`: changes the name of a session that has already ended, so that
/// renaming a story makes the new name show up in the list of sessions you can resume. Only on a
/// closed session: a live process holds the file open and would put the old name back on its next
/// turn. `false` when there is no transcript to write to.
pub fn rename_session(app: &App, story: &Row, name: &str) -> bool {
    let Some(sid) = story.get("session_id").filter(|v| js::truthy(v)).map(js::to_string) else {
        // `findTranscript(undefined, …)` looks for `undefined.jsonl`, which is never there.
        return false;
    };
    let Some(file) = find_transcript(app, &sid, &[js::s(story, "work_path"), js::s(story, "project_path")]) else {
        return false;
    };
    write_name(&file, &sid, name);
    true
}

/// `writeName(file, sessionId, name)`: the two lines Claude Code writes for itself at the end of
/// the transcript on every turn — the last one wins, so all this does is write another copy.
pub fn write_name(file: &Path, session_id: &str, name: &str) {
    let a = json!({"type": "custom-title", "customTitle": name, "sessionId": session_id});
    let b = json!({"type": "agent-name", "agentName": name, "sessionId": session_id});
    let text = format!("{}\n{}\n", js::stringify(&a), js::stringify(&b));
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(file) {
        let _ = f.write_all(text.as_bytes());
    }
}

/// `TAIL`: how much of the end of a transcript is read to find the name it goes by.
const TAIL: u64 = 64 * 1024;

/// `transcriptName(file)`: the name a transcript goes by now — the last `custom-title` near its
/// end — or `None` when there is none there. A transcript whose tail has none is simply named
/// again, which costs two lines and nothing else.
pub fn transcript_name(file: &Path) -> Option<String> {
    let mut f = std::fs::File::open(file).ok()?;
    let size = f.metadata().ok()?.len();
    let len = size.min(TAIL);
    f.seek(SeekFrom::Start(size - len)).ok()?;
    let mut buf = Vec::with_capacity(len as usize);
    f.take(len).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    for line in text.split('\n').rev() {
        if !line.contains("\"custom-title\"") {
            continue;
        }
        // The first line of the tail is usually cut in half: not this one, then.
        let Ok(o) = serde_json::from_str::<Value>(line) else { continue };
        if o.get("type").and_then(Value::as_str) == Some("custom-title") {
            if let Some(Value::String(t)) = o.get("customTitle") {
                return Some(t.clone());
            }
        }
    }
    None
}

/// `transcriptIndex()` under a given projects directory.
pub fn transcript_index_in(projects: &Path) -> HashMap<String, PathBuf> {
    let mut index = HashMap::new();
    let Some(dirs) = read_dir_sorted(projects) else { return index };
    for (d, _) in dirs {
        let Some(files) = read_dir_sorted(&projects.join(&d)) else { continue };
        for (f, _) in files {
            if let Some(id) = f.strip_suffix(".jsonl") {
                index.entry(id.to_string()).or_insert_with(|| projects.join(&d).join(&f));
            }
        }
    }
    index
}

/// `transcriptIndex()`: every transcript on the machine by session id, read in one pass over the
/// projects directory — for when every story's sessions are brought into line at once.
pub fn transcript_index(app: &App) -> HashMap<String, PathBuf> {
    transcript_index_in(&projects_dir(app))
}

/// `true` for a name like `/^\d+\.json$/`.
fn session_file_name(f: &str) -> bool {
    f.strip_suffix(".json").map(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).unwrap_or(false)
}

/// One session file as `readLiveSessions` keeps it.
pub fn live_of(v: &Value) -> Option<Live> {
    let sid = v.get("sessionId").filter(|x| js::truthy(x))?;
    let text = |k: &str| v.get(k).and_then(Value::as_str).map(String::from);
    let int = |k: &str| v.get(k).and_then(Value::as_f64).map(|f| f as i64);
    Some(Live {
        session_id: js::to_string(sid),
        pid: v.get("pid").and_then(Value::as_f64).filter(|f| js::is_integer(*f)).map(|f| f as i64),
        status: text("status").unwrap_or_default(),
        cwd: text("cwd"),
        proc_start: text("procStart"),
        updated_at: int("updatedAt"),
        status_updated_at: int("statusUpdatedAt"),
        waiting_for: text("waitingFor"),
        name: text("name"),
    })
}

/// `readLiveSessions()` without the K0 Desk half (`tick::live_sessions` adds it): every
/// `~/.claude/sessions/<pid>.json` whose process is still alive, by session id.
///
/// `status` is busy | shell | idle | waiting; with waiting, `waitingFor` says why. `shell` is a
/// turn that ended with a background command still running.
pub fn read_live_sessions(app: &App) -> HashMap<String, Live> {
    let mut map = HashMap::new();
    let dir = sessions_dir(app);
    let Some(files) = read_dir_sorted(&dir) else { return map };
    for (f, _) in files {
        if !session_file_name(&f) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(dir.join(&f)) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        let Some(live) = live_of(&v) else { continue };
        // `isAlive(s.pid)`: no pid, or a pid that is not a whole number, is not alive.
        if !live.pid.map(|p| app.run.alive(p)).unwrap_or(false) {
            continue;
        }
        map.insert(live.session_id.clone(), live);
    }
    map
}

/// `WATCHED_TOOLS`.
const WATCHED_TOOLS: [&str; 2] = ["ExitPlanMode", "AskUserQuestion"];

/// How much of a conversation is kept for the Log of a step, in characters.
const STRETCH: usize = 12_000;

/// Claude's list of steps as its transcript tells it, and what it has said and done since the last
/// one was over: what the Log is written from (`services::logbook`).
#[derive(Default, Clone, Debug)]
struct Steps {
    /// Number, words, whether it is done.
    list: Vec<(String, String, bool)>,
    /// A change to the list whose answer has not come: tool-use id → the number, or the words of a
    /// step whose number is still to be given.
    asked: Vec<(String, Asked)>,
    stretch: String,
    over: Vec<String>,
}

#[derive(Clone, Debug)]
enum Asked {
    New(String),
    Done(String),
    Gone(String),
}

/// A step, or more than one, that Claude has just finished.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Over {
    pub done: Vec<String>,
    pub left: Vec<String>,
    /// What was said and done on the way, the last part of it when it is long.
    pub stretch: String,
}

impl Steps {
    fn tell(&mut self, who: &str, text: &str, most: usize) {
        let text = js::trim(text);
        if text.is_empty() {
            return;
        }
        let cut: String = text.chars().take(most).collect();
        self.stretch.push_str(&format!("{who}{cut}\n"));
        if self.stretch.len() > STRETCH * 2 {
            let mut from = self.stretch.len() - STRETCH;
            while !self.stretch.is_char_boundary(from) {
                from += 1;
            }
            self.stretch.drain(..from);
        }
    }

    fn used(&mut self, id: &str, name: &str, input: &Value) {
        let text = |k: &str| input[k].as_str().unwrap_or_default().to_string();
        match name {
            "TaskCreate" => self.asked.push((id.into(), Asked::New(text("subject")))),
            "TaskUpdate" => {
                let task = input["taskId"].as_str().map(str::to_string).unwrap_or_else(|| input["taskId"].to_string());
                match input["status"].as_str() {
                    Some("completed") => self.asked.push((id.into(), Asked::Done(task))),
                    Some("deleted") => self.asked.push((id.into(), Asked::Gone(task))),
                    _ => {}
                }
            }
            "Edit" | "Write" | "NotebookEdit" => self.tell(&format!("{name} "), &(text("file_path") + &text("notebook_path")), 300),
            "Bash" => {
                let what = if text("description").is_empty() { text("command") } else { text("description") };
                self.tell("Ran: ", &what, 200);
            }
            _ => {}
        }
    }

    fn answered(&mut self, id: &str, block: &Value) {
        let Some(at) = self.asked.iter().position(|(k, _)| k == id) else { return };
        let (_, what) = self.asked.remove(at);
        if block["is_error"] == true {
            return;
        }
        match what {
            Asked::New(words) => {
                // "Task #3 created successfully: …": the number is only in the answer.
                let said = match &block["content"] {
                    Value::String(s) => s.clone(),
                    other => other[0]["text"].as_str().unwrap_or_default().to_string(),
                };
                let n: String = said.split_once('#').map(|(_, r)| r.chars().take_while(char::is_ascii_digit).collect()).unwrap_or_default();
                if n.is_empty() {
                    return;
                }
                // A number used again: Claude Code has started a new list.
                if self.list.iter().any(|(k, ..)| *k == n) {
                    self.list.clear();
                }
                self.list.push((n, words, false));
            }
            Asked::Done(n) => {
                if let Some(step) = self.list.iter_mut().find(|(k, _, done)| *k == n && !done) {
                    step.2 = true;
                    self.over.push(step.1.clone());
                }
            }
            Asked::Gone(n) => self.list.retain(|(k, ..)| *k != n),
        }
    }

    fn take(&mut self) -> Option<Over> {
        if self.over.is_empty() {
            return None;
        }
        let mut stretch = std::mem::take(&mut self.stretch);
        if stretch.len() > STRETCH {
            let mut from = stretch.len() - STRETCH;
            while !stretch.is_char_boundary(from) {
                from += 1;
            }
            stretch.drain(..from);
        }
        Some(Over {
            done: std::mem::take(&mut self.over),
            left: self.list.iter().filter(|s| !s.2).map(|s| s.1.clone()).collect(),
            stretch,
        })
    }
}

/// A JavaScript `Map` key from a JSON value: `undefined` and the value's own text kept apart.
fn key_of(v: Option<&Value>) -> String {
    match v {
        None => "\u{0}undefined".into(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => format!("\u{0}{}", js::stringify(other)),
    }
}

impl Scan {
    /// `applyLine(scan, line)`.
    fn apply_line(&mut self, line: &str) {
        if js::trim(line).is_empty() {
            return;
        }
        let Ok(d) = serde_json::from_str::<Value>(line) else { return };
        if d.get("type").and_then(Value::as_str) == Some("permission-mode") {
            if let Some(m) = d.get("permissionMode").filter(|m| js::truthy(m)) {
                self.permission_mode = Some(m.as_str().map(String::from).unwrap_or_else(|| "\u{0}".into()));
                return;
            }
        }
        // An agent's own lines are not the session's: its steps are its own.
        let own = d["isSidechain"] != true;
        let claude = d["type"] == "assistant";
        if let (true, "user", Some(said)) = (own, d["type"].as_str().unwrap_or_default(), d["message"]["content"].as_str()) {
            self.steps.tell("The user: ", said, 500);
        }
        let Some(content) = d.get("message").and_then(|m| m.get("content")).and_then(Value::as_array) else {
            return;
        };
        for c in content {
            let ty = c.get("type").and_then(Value::as_str);
            if own {
                match ty {
                    Some("text") if claude => self.steps.tell("Claude: ", c["text"].as_str().unwrap_or_default(), 1500),
                    Some("tool_use") => self.steps.used(c["id"].as_str().unwrap_or_default(), c["name"].as_str().unwrap_or_default(), &c["input"]),
                    Some("tool_result") => self.steps.answered(c["tool_use_id"].as_str().unwrap_or_default(), c),
                    _ => {}
                }
            }
            if ty == Some("tool_use") {
                if let Some(name) = c.get("name").and_then(Value::as_str).filter(|n| WATCHED_TOOLS.contains(n)) {
                    let id = key_of(c.get("id"));
                    match self.pending.iter_mut().find(|(k, _)| *k == id) {
                        Some(slot) => slot.1 = name.to_string(),
                        None => self.pending.push((id, name.to_string())),
                    }
                    continue;
                }
            }
            if ty != Some("tool_result") || !c.get("tool_use_id").map(js::truthy).unwrap_or(false) {
                continue;
            }
            let id = key_of(c.get("tool_use_id"));
            let was = self.pending.iter().position(|(k, _)| *k == id).map(|i| self.pending.remove(i).1);
            // Plan approved: leave plan mode straight away, without waiting for the
            // `permission-mode` line that only arrives on the next turn. If the plan was rejected
            // instead, we stay in planning.
            if was.as_deref() == Some("ExitPlanMode") {
                if let Some(Value::String(text)) = c.get("content") {
                    if text.contains("approved your plan") {
                        self.permission_mode = Some("auto".into());
                    }
                }
            }
        }
    }

    /// `summarise(scan)`: `(planMode, pendingPlan, pendingAsk)`.
    fn summarise(&self) -> (bool, bool, bool) {
        (
            self.permission_mode.as_deref() == Some("plan"),
            self.pending.iter().any(|(_, n)| n == "ExitPlanMode"),
            self.pending.iter().any(|(_, n)| n == "AskUserQuestion"),
        )
    }

    /// Reads what was added to `file` since the last look.
    fn advance(&mut self, file: &Path) {
        let Ok(size) = std::fs::metadata(file).map(|m| m.len()) else { return };
        // File recreated or truncated: start over.
        if size < self.offset {
            *self = Scan::default();
        }
        if size == self.offset {
            return;
        }
        let Ok(mut f) = std::fs::File::open(file) else { return };
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return;
        }
        let mut buf = Vec::with_capacity((size - self.offset) as usize);
        if f.take(size - self.offset).read_to_end(&mut buf).is_err() {
            return;
        }
        self.offset = size;
        let mut chunk = std::mem::take(&mut self.tail);
        chunk.extend_from_slice(&buf);
        let mut parts: Vec<&[u8]> = chunk.split(|b| *b == b'\n').collect();
        // The last line may still be half written: we pick it up again next round.
        let tail = parts.pop().unwrap_or_default().to_vec();
        for line in parts {
            self.apply_line(&String::from_utf8_lossy(line));
        }
        self.tail = tail;
        // What was over before k0 first looked was over for somebody else: it is in the Log already,
        // or it never will be.
        if !self.primed {
            self.primed = true;
            self.steps.over.clear();
            self.steps.stretch.clear();
        }
    }
}

/// `scanTranscript(cwd, sessionId)`: `(planMode, pendingPlan, pendingAsk)`.
pub fn scan_transcript(app: &App, cwd: &str, session_id: &str) -> (bool, bool, bool) {
    let file = transcript_path(app, cwd, session_id);
    let mut scans = app.svc.watcher.scans.lock().unwrap();
    let scan = scans.entry(session_id.to_string()).or_default();
    scan.advance(&file);
    scan.summarise()
}

/// The steps a session has finished since this was last asked, once they have been read by
/// [`scan_transcript`]; nothing when there are none.
pub fn steps_over(app: &App, session_id: &str) -> Option<Over> {
    app.svc.watcher.scans.lock().unwrap().get_mut(session_id)?.steps.take()
}

/// `forgetSession(sessionId)`: the deliberate goodbye — a story deleted, a terminal closed.
pub fn forget_session(app: &App, session_id: &str) {
    app.svc.watcher.scans.lock().unwrap().remove(session_id);
}

/// `forgetDeadSessions(live)`: lets go of every session that is not running any more. A session
/// that simply ends gets no goodbye, and one entry per session ever watched stayed behind. Losing
/// the offset of a session that comes back is not a loss: the next scan reads the file from the
/// top, as the first scan of any session does.
pub fn forget_dead_sessions(app: &App, live: &HashMap<String, Live>) {
    app.svc.watcher.scans.lock().unwrap().retain(|sid, _| live.contains_key(sid));
}

/// How many sessions `scanTranscript` is keeping state for (for tests).
pub fn watched(app: &App) -> usize {
    app.svc.watcher.scans.lock().unwrap().len()
}

/// `conversationSaved(story)`: whether there is a conversation on disk for a Resume to pick up.
/// Claude Code writes a session's transcript only once its first message is sent; `claude
/// --resume` on an id with nothing behind it answers "No conversation found".
pub fn conversation_saved(app: &App, story: &Row) -> bool {
    let Some(sid) = story.get("session_id").filter(|v| js::truthy(v)).map(js::to_string) else {
        return false;
    };
    find_transcript(app, &sid, &[js::s(story, "work_path"), js::s(story, "project_path")]).is_some()
}

/// `resumeFindsItRunning(story, live, resuming)`: whether a Resume pressed on this story should
/// bring up the terminal that is already there rather than open a second one on the same
/// conversation. Only a finished story can be asked this with its process still running.
pub fn resume_finds_it_running(story: &Row, live: &HashMap<String, Live>, resuming: bool) -> bool {
    resuming
        && js::t(story, "completed_at")
        && js::t(story, "session_id")
        && story.get("session_id").map(|v| live.contains_key(&js::to_string(v))).unwrap_or(false)
}

/// `busy(status)`: something is really running behind this status.
pub fn busy(status: Option<&str>) -> bool {
    matches!(status, Some("WORKING") | Some("PLANNING"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::scratch;

    #[test]
    fn a_step_that_is_over() {
        let used = |id: &str, name: &str, input: Value| json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}});
        let said = |id: &str, text: &str, wrong: bool| json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": text, "is_error": wrong}]}});
        let file = std::env::temp_dir().join(format!("k0-steps-{}.jsonl", std::process::id()));
        let write = |lines: &[Value]| {
            let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&file).unwrap();
            f.write_all(text.as_bytes()).unwrap();
        };
        let _ = std::fs::remove_file(&file);
        let mut scan = Scan::default();
        write(&[
            used("a", "TaskCreate", json!({"subject": "Measure"})), said("a", "Task #1 created successfully: Measure", false),
            used("b", "TaskCreate", json!({"subject": "Draw"})), said("b", "Task #2 created successfully: Draw", false),
            used("c", "TaskUpdate", json!({"taskId": "1", "status": "completed"})), said("c", "Updated task #1 status", false),
        ]);
        scan.advance(&file);
        assert_eq!(scan.steps.take(), None, "over before k0 looked");
        write(&[
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "The page is drawn."}]}}),
            json!({"type": "assistant", "isSidechain": true, "message": {"content": [{"type": "text", "text": "An agent speaks."}]}}),
            used("d", "Edit", json!({"file_path": "app/src/pages.rs", "old_string": "a", "new_string": "b"})),
            used("e", "TaskUpdate", json!({"taskId": "2", "status": "completed"})),
        ]);
        scan.advance(&file);
        assert_eq!(scan.steps.take(), None, "not before its answer");
        write(&[said("e", "Updated task #2 status", false), used("f", "TaskUpdate", json!({"taskId": "2", "status": "completed"})), said("f", "Updated", false)]);
        scan.advance(&file);
        let over = scan.steps.take().expect("a step is over");
        assert_eq!((over.done.as_slice(), over.left.len()), (["Draw".to_string()].as_slice(), 0));
        assert_eq!(over.stretch, "Claude: The page is drawn.\nEdit app/src/pages.rs\n");
        assert_eq!(scan.steps.take(), None, "told once");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn slugs() {
        // `test/states.test.mjs`: get this wrong and the board finds nothing at all.
        assert_eq!(project_slug("/home/you/My_Project"), "-home-you-My-Project", "slug with an underscore");
        assert_eq!(project_slug("/home/you/client-site"), "-home-you-client-site", "slug with dashes");
        assert_eq!(project_slug("/home/you/example-site.com"), "-home-you-example-site-com", "slug with a dot");
        assert_eq!(
            project_slug("/home/you/data-import/.claude-worktrees/fix-parser"),
            "-home-you-data-import--claude-worktrees-fix-parser",
            "slug of a worktree"
        );
        // A very long slug: truncated with a hash. The hash below is computed the way the test
        // computes it, independently of `project_slug`.
        let long = format!("/home/you/{}", "x".repeat(300));
        let mut h: i32 = 0;
        for c in long.chars() {
            h = h.wrapping_mul(31).wrapping_add(c as i32);
        }
        let s = project_slug(&long);
        assert_eq!(s.len(), 200 + 1 + radix36((h as i64).unsigned_abs()).len(), "a very long slug: truncated with a hash");
        assert!(s.starts_with("-home-you-xxx"));
        // Every UTF-16 unit is a dash: an accented letter one, an emoji two.
        assert_eq!(project_slug("/a/è😀"), "-a----");
        assert_eq!(radix36(0), "0");
        assert_eq!(radix36(35), "z");
        assert_eq!(radix36(36), "10");
    }

    /// The transcript lines `states.test.mjs` writes.
    fn mode(m: &str) -> Value {
        json!({"type": "permission-mode", "permissionMode": m})
    }
    fn use_(name: &str, id: &str) -> Value {
        json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": name, "id": id}]}})
    }
    fn result(id: &str, content: &str) -> Value {
        json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": content}]}})
    }

    #[test]
    fn the_transcript_is_read_incrementally() {
        let sc = scratch("scan");
        let cwd = "/tmp/k0-test-cwd";
        let file = transcript_path(&sc.app, cwd, "s1");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let append = |v: &Value, newline: bool| {
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&file).unwrap();
            write!(f, "{}{}", js::stringify(v), if newline { "\n" } else { "" }).unwrap();
        };
        assert_eq!(scan_transcript(&sc.app, cwd, "s1"), (false, false, false), "no file: nothing");
        append(&mode("plan"), true);
        assert_eq!(scan_transcript(&sc.app, cwd, "s1"), (true, false, false), "plan mode");
        append(&use_("ExitPlanMode", "tu1"), true);
        assert_eq!(scan_transcript(&sc.app, cwd, "s1"), (true, true, false), "a plan pending");
        // Half a line: not read until it is whole.
        let half = js::stringify(&result("tu1", "User has approved your plan."));
        {
            let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
            f.write_all(&half.as_bytes()[..20]).unwrap();
        }
        assert_eq!(scan_transcript(&sc.app, cwd, "s1"), (true, true, false), "half a line changes nothing");
        {
            let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
            f.write_all(&half.as_bytes()[20..]).unwrap();
            f.write_all(b"\n").unwrap();
        }
        assert_eq!(scan_transcript(&sc.app, cwd, "s1"), (false, false, false), "approved: out of plan mode at once");
        append(&use_("AskUserQuestion", "q1"), true);
        assert_eq!(scan_transcript(&sc.app, cwd, "s1"), (false, false, true), "a question pending");
        // Truncated: read again from the top.
        std::fs::write(&file, format!("{}\n", js::stringify(&mode("plan")))).unwrap();
        assert_eq!(scan_transcript(&sc.app, cwd, "s1"), (true, false, false), "truncated: started over");
        // Forgetting.
        assert_eq!(watched(&sc.app), 1);
        forget_dead_sessions(&sc.app, &HashMap::new());
        assert_eq!(watched(&sc.app), 0, "a session not running any more is let go");
        scan_transcript(&sc.app, cwd, "s1");
        forget_session(&sc.app, "s1");
        assert_eq!(watched(&sc.app), 0);
    }

    #[test]
    fn live_sessions_are_read_from_their_files() {
        let sc = scratch("live");
        let dir = sessions_dir(&sc.app);
        std::fs::create_dir_all(&dir).unwrap();
        // The shape Claude Code writes, with made-up values.
        let file = |pid: i64, sid: &str, status: &str| {
            json!({
                "pid": pid, "sessionId": sid, "cwd": "/tmp/somewhere", "startedAt": 1_765_540_000_000i64,
                "procStart": "Sat Dec 12 12:50:09 2026", "version": "9.9.9", "kind": "interactive",
                "entrypoint": "cli", "name": "Some-Name", "updatedAt": 1_765_540_001_000i64,
                "status": status, "statusUpdatedAt": 1_765_540_002_000i64, "waitingFor": "input needed"
            })
        };
        std::fs::write(dir.join("101.json"), js::stringify(&file(101, "alive-1", "waiting"))).unwrap();
        std::fs::write(dir.join("102.json"), js::stringify(&file(102, "dead-1", "busy"))).unwrap();
        std::fs::write(dir.join("103.json"), "{ half written").unwrap();
        std::fs::write(dir.join("104.json"), js::stringify(&json!({"pid": 104}))).unwrap();
        std::fs::write(dir.join("101.abcdef.key"), "secret").unwrap();
        std::fs::write(dir.join("x105.json"), js::stringify(&file(105, "named-wrong", "idle"))).unwrap();
        sc.fake.on_signal(|pid, sig| if sig == 0 && (pid == 101 || pid == 104 || pid == 105) { Some(Ok(())) } else { None });
        let live = read_live_sessions(&sc.app);
        assert_eq!(live.len(), 1, "only the live one with a session id: {:?}", live.keys());
        let s = &live["alive-1"];
        assert_eq!(s.pid, Some(101));
        assert_eq!(s.status, "waiting");
        assert_eq!(s.waiting_for.as_deref(), Some("input needed"));
        assert_eq!(s.proc_start.as_deref(), Some("Sat Dec 12 12:50:09 2026"));
        assert_eq!(s.cwd.as_deref(), Some("/tmp/somewhere"));
        assert_eq!(s.name.as_deref(), Some("Some-Name"));
        assert_eq!(s.updated_at, Some(1_765_540_001_000));
        // Liveness asked with signal 0, never anything else.
        assert!(sc.fake.calls().iter().all(|c| matches!(c, crate::services::run::Call::Signal(_, 0))));
    }

    #[test]
    fn names_in_transcripts() {
        let sc = scratch("names");
        let cwd = "/tmp/k0-test-cwd";
        let file = transcript_path(&sc.app, cwd, "n1");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, format!("{}\n", js::stringify(&mode("normal")))).unwrap();
        assert_eq!(transcript_name(&file), None, "a transcript with no name in it reads as none");
        assert_eq!(transcript_name(Path::new("/nowhere/at/all.jsonl")), None, "a transcript that is not there");
        let story: Row = json!({"id": 1, "session_id": "n1", "project_path": cwd}).as_object().unwrap().clone();
        assert!(rename_session(&sc.app, &story, "Rename-Test"), "rename done");
        let text = std::fs::read_to_string(&file).unwrap();
        let rows: Vec<Value> = text.trim().split('\n').rev().take(2).map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(
            js::stringify(&rows[1]),
            r#"{"type":"custom-title","customTitle":"Rename-Test","sessionId":"n1"}"#,
            "second to last row: custom-title, in Claude Code's own shape"
        );
        assert_eq!(js::stringify(&rows[0]), r#"{"type":"agent-name","agentName":"Rename-Test","sessionId":"n1"}"#);
        assert_eq!(transcript_name(&file).as_deref(), Some("Rename-Test"));
        assert_eq!(scan_transcript(&sc.app, cwd, "n1"), (false, false, false), "the status is still readable");
        let ghost: Row = json!({"id": 2, "session_id": "nope", "project_path": cwd}).as_object().unwrap().clone();
        assert!(!rename_session(&sc.app, &ghost, "Whatever"), "a transcript that does not exist: does nothing");

        // Moved into a worktree.
        let work = format!("{cwd}/.claude/worktrees/fix-parser");
        let wfile = transcript_path(&sc.app, &work, "wt01");
        std::fs::create_dir_all(wfile.parent().unwrap()).unwrap();
        std::fs::write(&wfile, "{}\n").unwrap();
        assert_eq!(find_transcript(&sc.app, "wt01", &[Some(&work), Some(cwd)]), Some(wfile.clone()), "from the work path");
        assert_eq!(find_transcript(&sc.app, "wt01", &[]), Some(wfile.clone()), "with no hint at all");
        assert_eq!(find_transcript(&sc.app, "wt01", &[None, Some("/nowhere"), Some(&work)]), Some(wfile.clone()));
        assert_eq!(find_transcript(&sc.app, "wt99", &[Some(cwd)]), None, "nothing anywhere");
        assert!(rename_session(&sc.app, &story_with(&[("session_id", "wt01"), ("project_path", cwd)]), "Moved-Again"));
        assert_eq!(transcript_name(&wfile).as_deref(), Some("Moved-Again"), "and so does one that forgot its work path");
        assert_eq!(transcript_index(&sc.app).get("n1"), Some(&file), "the index finds every transcript");
    }

    fn story_with(kv: &[(&str, &str)]) -> Row {
        kv.iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string()))).collect()
    }

    #[test]
    fn busy_statuses() {
        assert!(busy(Some("WORKING")), "working is not to be closed");
        assert!(busy(Some("PLANNING")), "planning is not to be closed");
        assert!(!busy(Some("IDLE")), "your turn can be closed");
        assert!(!busy(Some("ASK")), "a question waiting can be closed");
        assert!(!busy(Some("PLANNED")), "a plan waiting can be closed");
        assert!(!busy(Some("BACKLOG")), "a story with nothing running has nothing to close");
    }
}

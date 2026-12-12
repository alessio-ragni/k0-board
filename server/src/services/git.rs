//! `server/git.js`: the only place that talks to git, and the history.
//!
//! It answers one question — is what is in here safe, or is it still hanging somewhere? — and it
//! never fetches: it only looks at what the local git already knows about the remotes, which for
//! "did I push it?" is exact, instant, and never touches the network.
//!
//! The marks are read off the watching loop's thread: `watch` starts a reading in the background
//! for whatever is due, and whoever asks for a state (`state_of`, the board) gets what is in the
//! cache. The board never stalls on git.

use crate::App;
use crate::services::files::parse_changed;
use crate::services::run::{Cmd, Output, which};
use k0_core::js::{self, Row};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

/// `gitPath()`: where git is on this machine, or None. `worktree.rs` uses the same one.
pub fn git_path() -> Option<String> {
    which("git", &["/usr/bin/git", "/usr/local/bin/git", "C:\\Program Files\\Git\\cmd\\git.exe"])
}

fn available() -> bool {
    git_path().is_some()
}

/// `OPTS.timeout`.
const OPTS: Duration = Duration::from_millis(4000);
/// How long a reading is worth before it is taken again.
const TTL: i64 = 30_000;
/// The repositories that are only in the last column: rarely, and a few at a time.
const SLOW_TTL: i64 = 60_000;
const SLOW_BATCH: usize = 4;
/// Past that there is no point knowing: the big number is the alarm.
const MAX_UNPUSHED: usize = 200;
/// `LOG_OPTS.timeout`: a month of a busy repository.
const LOG_TIMEOUT: Duration = Duration::from_millis(15000);
const MAX_LOG: usize = 400;
const MAX_DIRTY: usize = 60;

const FIELD: char = '\x1f';
const RECORD: char = '\x1e';

/// What `read(dir)` finds: the branch, how many files are touched, whether there is a remote at
/// all, and the commits not on any remote (newest first).
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub branch: Option<String>,
    pub dirty: i64,
    pub remote: bool,
    pub unpushed: Option<i64>,
    pub shas: Vec<String>,
}

struct Entry {
    at: i64,
    running: bool,
    value: Option<Reading>,
    /// Which reading is in flight, so one that lands after its entry was dropped and made again
    /// does not write over the newer one.
    token: u64,
}

#[derive(Default)]
pub struct State {
    /// path → { at, running, value }
    cache: Mutex<HashMap<String, Entry>>,
    /// Remotes never change: read once per directory and kept.
    remotes: Mutex<HashMap<String, bool>>,
    /// When each reading was taken, kept for a minute.
    taken: Mutex<VecDeque<i64>>,
    authors: Mutex<HashMap<String, String>>,
    tokens: Mutex<u64>,
}

fn git(app: &App, args: &[&str], timeout: Duration) -> Output {
    match git_path() {
        Some(g) => app.run.run(&Cmd::new(g).args(args.iter().copied()).timeout(timeout)),
        None => Output { error: Some("spawn null ENOENT".into()), ..Default::default() },
    }
}

/// `path.basename(p)`.
pub fn basename(p: &str) -> String {
    let t = p.trim_end_matches('/');
    t.rsplit('/').next().unwrap_or("").to_string()
}

fn has_git(dir: &str) -> bool {
    !dir.is_empty() && Path::new(dir).join(".git").exists()
}

// ── Reading ──────────────────────────────────────────────────────────────────

/// `parseStatus(out)`: the branch and how many files are touched, from `status --porcelain=v2
/// --branch`. `#` lines are branch information; every other line is a file.
pub fn parse_status(out: &str) -> (Option<String>, i64) {
    let mut branch = None;
    let mut dirty = 0;
    for line in out.split('\n') {
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            if let Some(b) = line.strip_prefix("# branch.head ") {
                if !b.is_empty() && !b.contains(['\r', '\u{2028}', '\u{2029}']) && b != "(detached)" {
                    branch = Some(b.to_string());
                }
            }
            continue;
        }
        dirty += 1;
    }
    (branch, dirty)
}

/// `sessionShare(shas, headAtStart)`: how many of the unpushed commits arrived after the session
/// started. Null when it cannot be known.
pub fn session_share(shas: &[String], head_at_start: Option<&str>) -> Value {
    if shas.is_empty() {
        return 0.into();
    }
    let Some(h) = head_at_start.filter(|h| !h.is_empty()) else { return Value::Null };
    shas.iter().position(|s| s == h).unwrap_or(shas.len()).into()
}

fn has_remote(app: &App, dir: &str) -> bool {
    if let Some(r) = app.svc.git.remotes.lock().unwrap().get(dir) {
        return *r;
    }
    let o = git(app, &["-C", dir, "remote"], OPTS);
    let yes = o.ok() && !js::trim(&o.text()).is_empty();
    app.svc.git.remotes.lock().unwrap().insert(dir.to_string(), yes);
    yes
}

fn lines(out: &str) -> Vec<String> {
    out.split('\n').filter(|l| !l.is_empty()).map(String::from).collect()
}

/// `read(dir)`: status, the unpushed list and whether there is a remote, the three at once.
fn read(app: &App, dir: &str) -> Option<Reading> {
    // No `.git` here: not a repository, or a worktree that has been destroyed.
    if !has_git(dir) {
        return None;
    }
    app.svc.git.taken.lock().unwrap().push_back(js::now());
    let max = format!("--max-count={MAX_UNPUSHED}");
    let (st, list, remote) = std::thread::scope(|s| {
        let a = s.spawn(|| git(app, &["--no-optional-locks", "-C", dir, "status", "--porcelain=v2", "--branch"], OPTS));
        let b = s.spawn(|| {
            git(app, &["--no-optional-locks", "-C", dir, "rev-list", &max, "HEAD", "--not", "--remotes"], OPTS)
        });
        let c = s.spawn(|| has_remote(app, dir));
        (a.join().ok(), b.join().ok(), c.join().unwrap_or(false))
    });
    let st = st.filter(Output::ok)?;
    let list = list.filter(Output::ok).map(|o| lines(&o.text())).unwrap_or_default();
    let (branch, dirty) = parse_status(&st.text());
    let shas = if remote { list } else { vec![] };
    Some(Reading { branch, dirty, remote, unpushed: if remote { Some(shas.len() as i64) } else { None }, shas })
}

/// `recent()`: readings started in the last minute.
pub fn recent(app: &App) -> Value {
    let since = js::now() - 60_000;
    let mut t = app.svc.git.taken.lock().unwrap();
    while t.front().is_some_and(|at| *at < since) {
        t.pop_front();
    }
    t.len().into()
}

/// `schedule(dir)`: a reading in the background, its answer kept in the cache.
fn schedule(app: &App, cache: &mut HashMap<String, Entry>, dir: &str) {
    let token = {
        let mut t = app.svc.git.tokens.lock().unwrap();
        *t += 1;
        *t
    };
    let e = cache.entry(dir.to_string()).or_insert(Entry { at: 0, running: false, value: None, token });
    e.running = true;
    e.token = token;
    let me = app.weak();
    let dir = dir.to_string();
    std::thread::spawn(move || {
        let Some(app) = me.upgrade() else { return };
        let value = read(&app, &dir);
        if let Some(e) = app.svc.git.cache.lock().unwrap().get_mut(&dir) {
            if e.token == token {
                e.value = value;
                e.at = js::now();
                e.running = false;
            }
        }
    });
}

/// Reads again if it is time. Whether it really started something, to count the budget.
fn due(app: &App, cache: &mut HashMap<String, Entry>, dir: &str, ttl: i64) -> bool {
    if let Some(e) = cache.get(dir) {
        if e.running || js::now() - e.at < ttl {
            return false;
        }
    }
    schedule(app, cache, dir);
    true
}

fn dedup(list: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    list.iter().filter(|d| !d.is_empty() && seen.insert(d.as_str())).cloned().collect()
}

/// `watch(dirs, slow, eager)`: the directories that matter right now. Refreshes the stale ones
/// among `eager`, a few of the `slow` ones per round, and forgets the ones no longer wanted.
/// Waits for nothing.
pub fn watch(app: &App, dirs: &[String], slow: &[String], eager: &[String]) {
    if !available() {
        return;
    }
    let hot = dedup(dirs);
    let hot_set: HashSet<&str> = hot.iter().map(String::as_str).collect();
    let cold: Vec<String> = dedup(slow).into_iter().filter(|d| !hot_set.contains(d.as_str())).collect();
    let wanted: HashSet<&str> = hot.iter().chain(cold.iter()).map(String::as_str).collect();
    let mut cache = app.svc.git.cache.lock().unwrap();
    cache.retain(|k, _| wanted.contains(k.as_str()));
    for dir in dedup(eager) {
        if hot_set.contains(dir.as_str()) {
            due(app, &mut cache, &dir, TTL);
        }
    }
    let mut budget = SLOW_BATCH;
    for dir in &cold {
        if budget == 0 {
            break;
        }
        if due(app, &mut cache, dir, SLOW_TTL) {
            budget -= 1;
        }
    }
}

/// `stateOf(dir)`: what is known about this directory right now.
pub fn reading(app: &App, dir: &str) -> Option<Reading> {
    if dir.is_empty() {
        return None;
    }
    app.svc.git.cache.lock().unwrap().get(dir).and_then(|e| e.value.clone())
}

/// `publicGit(s)`: the board just wants the count.
fn public(r: &Reading) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    m.insert("branch".into(), r.branch.clone().map(Value::from).unwrap_or(Value::Null));
    m.insert("dirty".into(), r.dirty.into());
    m.insert("unpushed".into(), r.unpushed.map(Value::from).unwrap_or(Value::Null));
    m.insert("remote".into(), r.remote.into());
    m
}

/// `publicGit(stateOf(dir))`: `{branch, dirty, unpushed, remote}` or null.
pub fn state_of(app: &App, dir: &str) -> Value {
    reading(app, dir).map(|r| Value::Object(public(&r))).unwrap_or(Value::Null)
}

/// `storyGit(story)` of index.js. A session with a worktree of its own has a working tree of its
/// own, and that is its truth; the others share the repository's, and there only the commits made
/// since the session started (from `head_at_start`) belong to it.
pub fn story_git(app: &App, story: &Row) -> Value {
    let work = js::s(story, "work_path").filter(|w| !w.is_empty());
    let project = js::s(story, "project_path").unwrap_or("");
    let own = match work {
        Some(w) if w != project => reading(app, w),
        _ => None,
    };
    if let Some(o) = own {
        let mut m = public(&o);
        m.insert("own".into(), true.into());
        m.insert("where".into(), basename(work.unwrap()).into());
        m.insert("mine".into(), o.unpushed.map(Value::from).unwrap_or(Value::Null));
        return Value::Object(m);
    }
    let Some(repo) = reading(app, project) else { return Value::Null };
    let mut m = public(&repo);
    m.insert("own".into(), false.into());
    m.insert("where".into(), Value::Null);
    m.insert("mine".into(), session_share(&repo.shas, js::s(story, "head_at_start")));
    Value::Object(m)
}

/// `head(dir)`: where HEAD is at this moment.
pub fn head(app: &App, dir: &str) -> Option<String> {
    if !available() {
        return None;
    }
    let o = git(app, &["--no-optional-locks", "-C", dir, "rev-parse", "HEAD"], OPTS);
    if !o.ok() {
        return None;
    }
    Some(js::trim(&o.text()).to_string()).filter(|s| !s.is_empty())
}

// ── The history ──────────────────────────────────────────────────────────────

/// `parseLog(out)`: the commits out of `log --format=%H␟%aI␟%s␟%b␞`, newest first.
pub fn parse_log(out: &str) -> Vec<Value> {
    let mut commits = vec![];
    for record in out.split(RECORD) {
        let r = record.trim_start_matches(js::is_js_space_pub);
        if r.is_empty() {
            continue;
        }
        let mut f = r.split(FIELD);
        let sha = f.next().unwrap_or("");
        let at = f.next();
        let subject = f.next().unwrap_or("");
        let body = f.next().unwrap_or("");
        if sha.is_empty() || subject.is_empty() {
            continue;
        }
        commits.push(json!({"sha": sha, "at": at, "subject": subject, "body": strip_trailers(body)}));
    }
    commits
}

const TRAILERS: [&str; 6] =
    ["co-authored-by", "signed-off-by", "claude-session", "reviewed-by", "acked-by", "change-id"];

fn is_trailer(l: &str) -> bool {
    let low = l.to_lowercase();
    TRAILERS.iter().any(|t| {
        low.strip_prefix(t)
            .and_then(|r| r.strip_prefix(':'))
            .and_then(|r| r.chars().next())
            .is_some_and(js::is_js_space_pub)
    })
}

fn is_generated(l: &str) -> bool {
    let rest = match l.strip_prefix('🤖') {
        Some(r) => r.trim_start_matches(js::is_js_space_pub),
        None => l,
    };
    rest.to_lowercase().starts_with("generated with [")
}

/// `stripTrailers(body)`: the part of a commit message a person wrote for another person.
pub fn strip_trailers(body: &str) -> String {
    let mut kept = vec![];
    for line in body.split('\n') {
        let l = js::trim(line);
        if is_trailer(l) || is_generated(l) {
            continue;
        }
        // The bare session link that follows the signature, on a line of its own.
        if let Some(rest) = l.strip_prefix("https://claude.ai/code/session_") {
            if !rest.is_empty() && !rest.chars().any(js::is_js_space_pub) {
                continue;
            }
        }
        kept.push(line);
    }
    js::trim(&kept.join("\n")).to_string()
}

/// `authorEmail(dir)`: only ever the argument of `--author`, never an answer or a file.
fn author_email(app: &App, dir: &str) -> String {
    if let Some(e) = app.svc.git.authors.lock().unwrap().get(dir) {
        return e.clone();
    }
    let o = git(app, &["-C", dir, "config", "user.email"], OPTS);
    let email = if o.ok() { js::trim(&o.text()).to_string() } else { String::new() };
    app.svc.git.authors.lock().unwrap().insert(dir.to_string(), email.clone());
    email
}

/// `history(dir, {from, to})`: what you committed in the window across every branch, merges left
/// out, and whether each one is out — `{commits: [{sha, at, subject, body, online}], remote,
/// unpushedTotal}`, or null without git or a repository.
pub fn history(app: &App, dir: &str, from: f64, to: f64) -> Value {
    if !available() || !has_git(dir) {
        return Value::Null;
    }
    let email = author_email(app, dir);
    let mut args: Vec<String> = [
        "--no-optional-locks",
        "-C",
        dir,
        "log",
        "--branches",
        "--no-merges",
        &format!("--max-count={MAX_LOG}"),
        &format!("--since={}", js::iso(from as i64)),
        &format!("--until={}", js::iso(to as i64)),
        &format!("--format=%H{FIELD}%aI{FIELD}%s{FIELD}%b{RECORD}"),
    ]
    .map(String::from)
    .to_vec();
    if !email.is_empty() {
        args.push(format!("--author={email}"));
    }
    let max = format!("--max-count={MAX_UNPUSHED}");
    let (log, list, remote) = std::thread::scope(|s| {
        let a = s.spawn(|| {
            let o = app.run.run(&Cmd::new(git_path().unwrap_or_default()).args(args.iter().cloned()).timeout(LOG_TIMEOUT));
            if o.ok() { o.text() } else { String::new() }
        });
        let b = s.spawn(|| {
            let o = git(app, &["--no-optional-locks", "-C", dir, "rev-list", &max, "--branches", "--not", "--remotes"], OPTS);
            if o.ok() { lines(&o.text()) } else { vec![] }
        });
        let c = s.spawn(|| has_remote(app, dir));
        (a.join().unwrap_or_default(), b.join().unwrap_or_default(), c.join().unwrap_or(false))
    });
    let unpushed: HashSet<String> = if remote { list.into_iter().collect() } else { HashSet::new() };
    let commits: Vec<Value> = parse_log(&log)
        .into_iter()
        .map(|mut c| {
            let online = if remote { Value::Bool(!unpushed.contains(c["sha"].as_str().unwrap_or(""))) } else { Value::Null };
            c.as_object_mut().unwrap().insert("online".into(), online);
            c
        })
        .collect();
    json!({"commits": commits, "remote": remote, "unpushedTotal": if remote { unpushed.len() } else { 0 }})
}

/// `dirtyFiles(dir)` as paths.
pub fn dirty_paths(app: &App, dir: &str) -> Vec<String> {
    if !available() || !has_git(dir) {
        return vec![];
    }
    let o = git(app, &["--no-optional-locks", "-C", dir, "status", "--porcelain=v2", "-z"], OPTS);
    if !o.ok() {
        return vec![];
    }
    parse_changed(&o.text()).into_iter().take(MAX_DIRTY).collect()
}

/// `dirtyFiles(dir)`: the files left hanging in the working tree, by path, relative to the
/// repository (strings, as git.js gives them).
pub fn dirty_files(app: &App, dir: &str) -> Vec<Value> {
    dirty_paths(app, dir).into_iter().map(Value::from).collect()
}

fn mtime_ms(p: &Path) -> Option<f64> {
    let d = std::fs::metadata(p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(d.as_secs() as f64 * 1000.0 + d.subsec_nanos() as f64 / 1e6)
}

/// `lastChange(dir)`: when the repository last moved, in milliseconds — its newest commit, or a
/// file edited since and not committed. `.k0/` is left out of both. 0 without git.
pub fn last_change(app: &App, dir: &str) -> f64 {
    if !available() {
        return 0.0;
    }
    let o = git(app, &["--no-optional-locks", "-C", dir, "log", "-1", "--format=%ct", "--", ".", ":(exclude).k0"], OPTS);
    let committed = if o.ok() {
        let n = js::str_to_number(js::trim(&o.text())) * 1000.0;
        if n.is_nan() { 0.0 } else { n }
    } else {
        0.0
    };
    let mut newest = committed;
    for f in dirty_paths(app, dir) {
        if f == ".k0" || f.starts_with(".k0/") {
            continue;
        }
        let full = Path::new(dir).join(&f);
        match mtime_ms(&full) {
            Some(m) => newest = newest.max(m),
            // A deleted file has no time of its own: its folder's moved when it went.
            None => {
                if let Some(m) = full.parent().and_then(mtime_ms) {
                    newest = newest.max(m);
                }
            }
        }
    }
    newest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::run::Output;

    #[test]
    fn the_status_line() {
        let out = "# branch.oid abc\n# branch.head main\n# branch.upstream origin/main\n1 .M N... 100644 100644 100644 a b x.rs\n? new.txt\n";
        assert_eq!(parse_status(out), (Some("main".into()), 2));
        assert_eq!(parse_status("# branch.head (detached)\n"), (None, 0), "a detached head is no branch");
        assert_eq!(parse_status(""), (None, 0));
    }

    #[test]
    fn the_sessions_share() {
        let shas: Vec<String> = ["c", "b", "a"].map(String::from).to_vec();
        assert_eq!(session_share(&[], Some("a")), json!(0), "nothing unpushed is nothing");
        assert_eq!(session_share(&shas, None), Value::Null, "without a start it cannot be known");
        assert_eq!(session_share(&shas, Some("a")), json!(2), "the ones before the start are the session's");
        assert_eq!(session_share(&shas, Some("z")), json!(3), "a start already pushed makes them all the session's");
    }

    // The git parts of changelog.test.mjs.
    #[test]
    fn the_log_and_its_trailers() {
        let out = format!(
            "abc{FIELD}2026-01-02T03:04:05+01:00{FIELD}feat: one{FIELD}Why it matters.\n\nCo-Authored-By: Claude <noreply@anthropic.com>\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\nhttps://claude.ai/code/session_123\n{RECORD}\ndef{FIELD}2026-01-01T00:00:00Z{FIELD}fix: two{FIELD}{RECORD}\n{FIELD}{FIELD}{FIELD}{RECORD}"
        );
        let c = parse_log(&out);
        assert_eq!(c.len(), 2, "a record with no sha is no commit");
        assert_eq!(c[0]["sha"], "abc");
        assert_eq!(c[0]["at"], "2026-01-02T03:04:05+01:00");
        assert_eq!(c[0]["body"], "Why it matters.", "the signature and the session link go");
        assert_eq!(c[1]["body"], "", "an empty body is not a failure");
        assert_eq!(strip_trailers("Signed-off-by: x\nReviewed-By: y\nkept"), "kept");
        assert_eq!(strip_trailers("co-authored-by:x"), "co-authored-by:x", "a trailer needs its space");
        assert_eq!(strip_trailers(""), "");
    }

    #[test]
    fn the_marks_from_the_cache() {
        let s = crate::testing::scratch("git-marks");
        let repo = s.repo("site");
        s.fake.answer(
            &format!("{} --no-optional-locks -C {repo} status", git_path().unwrap()),
            Output::success("# branch.head main\n1 x\n"),
        );
        s.fake.answer(&format!("{} --no-optional-locks -C {repo} rev-list", git_path().unwrap()), Output::success("c3\nc2\nc1\n"));
        s.fake.answer(&format!("{} -C {repo} remote", git_path().unwrap()), Output::success("origin\n"));
        assert_eq!(state_of(&s.app, &repo), Value::Null, "nothing is known before the first reading");
        watch(&s.app, &[repo.clone()], &[], &[repo.clone()]);
        for _ in 0..200 {
            if reading(&s.app, &repo).is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(state_of(&s.app, &repo), json!({"branch": "main", "dirty": 1, "unpushed": 3, "remote": true}));
        assert_eq!(recent(&s.app), json!(1));
        let mut story = Row::new();
        story.insert("project_path".into(), repo.clone().into());
        story.insert("head_at_start".into(), "c2".into());
        assert_eq!(
            story_git(&s.app, &story),
            json!({"branch": "main", "dirty": 1, "unpushed": 3, "remote": true, "own": false, "where": null, "mine": 1})
        );
        // Watched again at once: fresh enough, nothing is asked.
        let n = s.fake.lines().len();
        watch(&s.app, &[repo.clone()], &[], &[repo.clone()]);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(s.fake.lines().len(), n, "a reading half a minute old is not taken again");
        // Not wanted any more: forgotten.
        watch(&s.app, &[], &[], &[]);
        assert_eq!(state_of(&s.app, &repo), Value::Null);
        // A directory with no `.git` costs nothing.
        let plain = s.home().join("plain").to_string_lossy().into_owned();
        std::fs::create_dir_all(&plain).unwrap();
        watch(&s.app, &[plain.clone()], &[], &[plain.clone()]);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(state_of(&s.app, &plain), Value::Null);
        assert_eq!(recent(&s.app), json!(1), "and is not counted as a reading");
    }

    #[test]
    fn the_history_and_the_dirty_files() {
        let s = crate::testing::scratch("git-history");
        let repo = s.repo("site");
        let g = git_path().unwrap();
        s.fake.answer(&format!("{g} -C {repo} config user.email"), Output::success("me@example.invalid\n"));
        s.fake.answer(
            &format!("{g} --no-optional-locks -C {repo} log --branches"),
            Output::success(format!("aaa{FIELD}2026-01-02T00:00:00Z{FIELD}feat: out{FIELD}{RECORD}\nbbb{FIELD}2026-01-03T00:00:00Z{FIELD}fix: here{FIELD}{RECORD}")),
        );
        s.fake.answer(&format!("{g} --no-optional-locks -C {repo} rev-list"), Output::success("bbb\n"));
        s.fake.answer(&format!("{g} -C {repo} remote"), Output::success("origin\n"));
        s.fake.answer(&format!("{g} --no-optional-locks -C {repo} status --porcelain=v2 -z"), Output::success("? a.txt\0? .k0/x.md\0"));
        let h = history(&s.app, &repo, 0.0, 86_400_000.0);
        assert_eq!(h["remote"], true);
        assert_eq!(h["unpushedTotal"], 1);
        assert_eq!(h["commits"][0]["online"], true);
        assert_eq!(h["commits"][1]["online"], false);
        assert_eq!(h["commits"][1].as_object().unwrap().keys().collect::<Vec<_>>(), ["sha", "at", "subject", "body", "online"]);
        let log = s.fake.lines().into_iter().find(|l| l.contains(" log ")).unwrap();
        assert!(log.contains("--since=1970-01-01T00:00:00.000Z --until=1970-01-02T00:00:00.000Z"));
        assert!(log.ends_with("--author=me@example.invalid"), "only your own commits");
        assert_eq!(dirty_files(&s.app, &repo), vec![json!("a.txt"), json!(".k0/x.md")]);
        assert_eq!(history(&s.app, &s.home().to_string_lossy(), 0.0, 1.0), Value::Null, "no repository, no history");
    }
}

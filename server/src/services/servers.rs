//! `server/servers.js`: the dev server a project runs while you work on it — the globe in a
//! column heading.
//!
//! It OUTLIVES THE SESSION and k0 itself (started detached, deliberately absent from shutdown).
//! It is NEVER ASKED whether it is up: up is "the process is alive and the system says it holds a
//! TCP port". And it is HONEST ABOUT WHAT IT DID NOT START: a server typed into a terminal is
//! recognised by the directory it works from and governed like the rest.
//!
//! The machine is read (lsof, the process table) every few seconds only while the board is being
//! looked at, on a thread of its own; the board answers out of the last reading.

use crate::App;
use crate::api::{Res, body_obj, send};
use crate::http::Req;
use crate::services::machine::{self, Kids, subtree};
use crate::services::platform::listeners;
use crate::services::platform::metrics::{PidMap, Proc};
use crate::services::run::{SIGKILL, SIGTERM, SpawnOpts};
use k0_core::Db;
use k0_core::db::bind;
use k0_core::js::{self, Row};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// How long a server gets to open a port before k0 stops calling it "starting".
const GRACE: f64 = 90_000.0;
/// Ports the kernel hands out for outgoing connections: never what a dev server was asked for.
const EPHEMERAL: i64 = 49152;
/// How long a reading of the machine's sockets stays good for.
const TTL: Duration = Duration::from_millis(4000);
/// How long a glance at the board counts for.
const ATTENTION: i64 = 15_000;
/// How far up a process's ancestry to look for the top of a dev server.
const MAX_DEPTH: usize = 12;
/// A repository that grows a `dev` script waits at most this long for its globe.
const DETECT_TTL: i64 = 30_000;

/// `detectCommand(pkg)`: `{script, command}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub script: String,
    pub command: String,
}

/// What a reading found for one repository: `{root, pids, port, adopted}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub root: i64,
    pub pids: Vec<i64>,
    pub port: Option<i64>,
    pub adopted: bool,
}

/// A `dev_server` row: what k0 started.
#[derive(Clone, Debug, PartialEq)]
pub struct DevRow {
    pub project_path: String,
    pub pid: i64,
    pub command: String,
    pub started_at: f64,
}

struct Snap {
    #[allow(dead_code)]
    at: i64,
    by_repo: Vec<(String, Found)>,
}

#[derive(Default)]
pub struct State {
    watching: AtomicI64,
    /// The repositories currently on the board.
    watched: Mutex<Vec<String>>,
    snap: Mutex<Option<Snap>>,
    /// A reading in flight: a second asker WAITS for it rather than skipping.
    sampling: Mutex<bool>,
    sampled: Condvar,
    pumping: AtomicBool,
    detected: Mutex<HashMap<String, (i64, Option<Command>)>>,
}

// ── Deciding whether a repository has a server at all ─────────────────────────

/// `detectCommand(pkg)`: `dev`, else `serve`, out of package.json — never `start` (k0's own
/// package.json has only `start`, and a globe on k0 would launch a second k0). The command is
/// always `npm run <script>`.
pub fn detect_command(pkg: &Value) -> Option<Command> {
    let scripts = pkg.as_object()?.get("scripts")?;
    let scripts = scripts.as_object()?;
    for script in ["dev", "serve"] {
        if let Some(Value::String(s)) = scripts.get(script) {
            if !js::trim(s).is_empty() {
                return Some(Command { script: script.into(), command: format!("npm run {script}") });
            }
        }
    }
    None
}

/// `commandFor(repo)`, cached for half a minute.
pub fn command_for(app: &App, repo: &str) -> Option<Command> {
    let mut d = app.svc.servers.detected.lock().unwrap();
    if let Some((at, c)) = d.get(repo) {
        if js::now() - at < DETECT_TTL {
            return c.clone();
        }
    }
    let command = std::fs::read_to_string(Path::new(repo).join("package.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| detect_command(&v));
    d.insert(repo.to_string(), (js::now(), command.clone()));
    command
}

// ── The pure decisions ───────────────────────────────────────────────────────

/// `pickPort(ports)`: the lowest that is not ephemeral.
pub fn pick_port(ports: &[i64]) -> Option<i64> {
    ports.iter().copied().filter(|p| *p > 0 && *p < EPHEMERAL).min()
}

/// `urlFor(port)`.
pub fn url_for(port: Option<i64>) -> Option<String> {
    port.filter(|p| *p != 0).map(|p| format!("http://localhost:{p}"))
}

/// `phaseOf({...})`: off, starting, up or failed, from facts only.
pub fn phase_of(started: bool, running: bool, port: Option<i64>, started_at: Option<f64>, now: f64, sampled: bool) -> &'static str {
    if port.is_some_and(|p| p != 0) {
        return "up";
    }
    if running {
        if !sampled {
            return "starting";
        }
        return if now - started_at.unwrap_or(now) > GRACE { "failed" } else { "starting" };
    }
    if started { "failed" } else { "off" }
}

/// `logPathFor(repo)`: `<k0_home>/logs/dev-<name>-<sha1 of the path, 8>.log`.
pub fn log_path_for(app: &App, repo: &str) -> PathBuf {
    let short: String = sha1_smol::Sha1::from(repo).digest().to_string().chars().take(8).collect();
    let mut name = String::new();
    for c in crate::services::git::basename(repo).chars() {
        if c.is_ascii_alphanumeric() || "._-".contains(c) {
            name.push(c);
        } else {
            name.push_str(&"-".repeat(c.len_utf16()));
        }
    }
    if name.is_empty() {
        name = "repo".into();
    }
    app.cfg.k0_home.join("logs").join(format!("dev-{name}-{short}.log"))
}

/// `isInside(dir, repo)`, a whole segment at a time, either slash.
pub fn is_inside(dir: Option<&str>, repo: Option<&str>) -> bool {
    let (Some(dir), Some(repo)) = (dir.filter(|d| !d.is_empty()), repo.filter(|r| !r.is_empty())) else {
        return false;
    };
    if dir == repo {
        return true;
    }
    let base = repo.trim_end_matches(['/', '\\']);
    dir.starts_with(base) && matches!(dir.as_bytes().get(base.len()), Some(b'/') | Some(b'\\'))
}

/// `lastLine(text, limit)`: the last thing the log said, colour codes out, cut with `…`.
pub fn last_line(text: &str, limit: usize) -> String {
    let lines: Vec<String> = text
        .split('\n')
        .map(|l| js::trim(&strip_colours(l)).to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let line = lines.last().cloned().unwrap_or_default();
    let units: Vec<u16> = line.encode_utf16().collect();
    if units.len() > limit {
        format!("{}…", String::from_utf16_lossy(&units[..limit - 1]))
    } else {
        line
    }
}

/// `/\x1b\[[0-9;]*m/g`.
fn strip_colours(l: &str) -> String {
    let mut out = String::new();
    let mut rest = l;
    while let Some(at) = rest.find("\x1b[") {
        let after = &rest[at + 2..];
        let n = after.find(|c: char| !(c.is_ascii_digit() || c == ';')).unwrap_or(after.len());
        if after[n..].starts_with('m') {
            out.push_str(&rest[..at]);
            rest = &after[n + 1..];
        } else {
            out.push_str(&rest[..at + 1]);
            rest = &rest[at + 1..];
        }
    }
    out.push_str(rest);
    out
}

/// `logTail(file, bytes)`: the end of a log without reading the whole thing.
pub fn log_tail(file: &Path, bytes: u64) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(file) else { return String::new() };
    let Ok(size) = f.metadata().map(|m| m.len()) else { return String::new() };
    let from = size.saturating_sub(bytes);
    let mut buf = vec![];
    if f.seek(SeekFrom::Start(from)).is_err() || f.take(bytes.min(size - from)).read_to_end(&mut buf).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&buf).into_owned()
}

// ── Who is whose ─────────────────────────────────────────────────────────────

/// `ancestry(procs, pid, self)`: every process between `pid` and the top, itself included,
/// stopping at k0 and at init.
pub fn ancestry(procs: &PidMap<Proc>, pid: i64, me: i64) -> Vec<i64> {
    let mut chain = vec![];
    let mut cur = pid;
    let mut i = 0;
    while i < MAX_DEPTH && cur > 1 && cur != me {
        chain.push(cur);
        let parent = procs.get(cur).map(|p| p.ppid).unwrap_or(0);
        if parent == 0 || parent == cur {
            break;
        }
        cur = parent;
        i += 1;
    }
    chain
}

/// `strayPids(ports, procs, kids, self)`: the listeners that are not k0 or its children.
pub fn stray_pids(ports: &PidMap<Vec<i64>>, procs: &PidMap<Proc>, kids: &Kids, me: i64) -> Vec<i64> {
    let mine: HashSet<i64> = if procs.is_empty() { [me].into() } else { subtree(kids, me).into_iter().collect() };
    ports.keys().filter(|p| !mine.contains(p)).collect()
}

/// Everything `attribute` decides from.
pub struct Facts<'a> {
    pub ports: &'a PidMap<Vec<i64>>,
    pub procs: &'a PidMap<Proc>,
    pub kids: &'a Kids,
    pub cwds: &'a PidMap<String>,
    pub rows: &'a [DevRow],
    pub repos: &'a [String],
    pub is_alive: &'a dyn Fn(i64) -> bool,
    pub can_adopt: bool,
    pub me: i64,
}

/// `attribute(facts)`: which server belongs to which repository — the whole of the deciding, with
/// none of the asking. A remembered pid is only believed while it still runs the command it was
/// started with; a server typed by hand belongs to the repository its listener works from, and its
/// top is the highest ancestor still working from inside it.
pub fn attribute(f: &Facts) -> Vec<(String, Found)> {
    let mut by_repo: Vec<(String, Found)> = vec![];
    let set = |by: &mut Vec<(String, Found)>, k: &str, v: Found| match by.iter_mut().find(|(r, _)| r == k) {
        Some(e) => e.1 = v,
        None => by.push((k.to_string(), v)),
    };
    for row in f.rows {
        if !(f.is_alive)(row.pid) {
            continue;
        }
        if !f.procs.is_empty() && !f.procs.get(row.pid).map(|p| p.cmd.as_str()).unwrap_or("").contains(&row.command) {
            continue;
        }
        let pids = if f.procs.contains(row.pid) { subtree(f.kids, row.pid) } else { vec![row.pid] };
        let mut held = vec![];
        for pid in &pids {
            for port in f.ports.get(*pid).into_iter().flatten() {
                if !held.contains(port) {
                    held.push(*port);
                }
            }
        }
        set(&mut by_repo, &row.project_path, Found { root: row.pid, pids, port: pick_port(&held), adopted: false });
    }
    if !f.can_adopt {
        return by_repo;
    }
    let strays = stray_pids(f.ports, f.procs, f.kids, f.me);
    let open: Vec<&String> = f.repos.iter().filter(|r| !by_repo.iter().any(|(k, _)| k == *r)).collect();
    for repo in open {
        let mut best: Option<Found> = None;
        for pid in &strays {
            if !is_inside(f.cwds.get(*pid).map(String::as_str), Some(repo)) {
                continue;
            }
            let Some(port) = pick_port(f.ports.get(*pid).map(Vec::as_slice).unwrap_or(&[])) else { continue };
            if best.as_ref().is_some_and(|b| b.port.unwrap_or(0) <= port) {
                continue;
            }
            let chain = ancestry(f.procs, *pid, f.me);
            let root =
                chain.iter().rev().find(|p| is_inside(f.cwds.get(**p).map(String::as_str), Some(repo))).copied().unwrap_or(*pid);
            let pids = if f.procs.is_empty() { chain } else { subtree(f.kids, root) };
            best = Some(Found { root, pids, port: Some(port), adopted: true });
        }
        if let Some(b) = best {
            set(&mut by_repo, repo, b);
        }
    }
    by_repo
}

// ── The rows ─────────────────────────────────────────────────────────────────

fn to_row(r: &Row) -> DevRow {
    DevRow {
        project_path: js::s(r, "project_path").unwrap_or("").to_string(),
        pid: js::i(r, "pid").unwrap_or(0),
        command: js::s(r, "command").unwrap_or("").to_string(),
        started_at: js::f(r, "started_at"),
    }
}

/// `getDevServer(projectPath)`, with db.js's SQL.
pub fn get_dev_server(db: &Db, repo: &str) -> Option<DevRow> {
    let p = bind(&json!(repo), 1).ok()?;
    db.get("SELECT project_path, pid, command, started_at FROM dev_server WHERE project_path = ?", &[p])
        .ok()
        .flatten()
        .map(|r| to_row(&r))
}

/// `setDevServer(projectPath, {pid, command, startedAt})`.
pub fn set_dev_server(db: &Db, repo: &str, pid: i64, command: &str, started_at: i64) -> k0_core::Result<()> {
    db.run(
        "
    INSERT INTO dev_server (project_path, pid, command, started_at) VALUES (?, ?, ?, ?)
    ON CONFLICT(project_path) DO UPDATE SET
      pid = excluded.pid, command = excluded.command, started_at = excluded.started_at
  ",
        &[bind(&json!(repo), 1)?, bind(&json!(pid), 2)?, bind(&json!(command), 3)?, bind(&json!(started_at), 4)?],
    )?;
    Ok(())
}

/// `clearDevServer(projectPath)`.
pub fn clear_dev_server(db: &Db, repo: &str) -> k0_core::Result<()> {
    db.run("DELETE FROM dev_server WHERE project_path = ?", &[bind(&json!(repo), 1)?])?;
    Ok(())
}

fn list_rows(db: &Db) -> Vec<DevRow> {
    db.list_dev_servers().map(|v| v.iter().map(to_row).collect()).unwrap_or_default()
}

// ── Reading the machine ──────────────────────────────────────────────────────

fn me() -> i64 {
    std::process::id() as i64
}

fn caps(app: &App) -> (bool, bool, bool) {
    let c = listeners::capabilities(app);
    (c["run"] == true, c["ports"] == true, c["adopt"] == true)
}

/// `touch(repos)`: somebody is looking at the board, and at these repositories.
pub fn touch(app: &App, repos: &[String]) {
    let st = &app.svc.servers;
    st.watching.store(js::now(), Ordering::SeqCst);
    *st.watched.lock().unwrap() = repos.to_vec();
    let first = st.snap.lock().unwrap().is_none();
    machine::pump(app, |a| &a.svc.servers.pumping, looked_at, cycle, TTL, first);
}

fn looked_at(app: &App) -> bool {
    js::now() - app.svc.servers.watching.load(Ordering::SeqCst) <= ATTENTION
}

/// `cycle()`: a reading, but only while somebody is looking.
fn cycle(app: &App) {
    if looked_at(app) {
        sample(app);
    }
}

/// `sample()`: one reading at a time; whoever asks while one is running waits for it.
fn sample(app: &App) {
    let st = &app.svc.servers;
    let mut g = st.sampling.lock().unwrap();
    if *g {
        while *g {
            g = st.sampled.wait(g).unwrap();
        }
        return;
    }
    *g = true;
    drop(g);
    read(app);
    *st.sampling.lock().unwrap() = false;
    st.sampled.notify_all();
}

/// `read()`: the asking — listeners, the process table machine.rs already sampled, the rows, and
/// the working directories of the processes that could still be somebody's server.
fn read(app: &App) {
    let (_, ports_ok, can_adopt) = caps(app);
    let ports = if ports_ok { listeners::listeners(app) } else { PidMap::new() };
    let t = machine::tree(app);
    let empty_p = PidMap::new();
    let empty_k = Kids::new();
    let (procs, kids) = t.as_ref().map(|s| (&s.procs, &s.kids)).unwrap_or((&empty_p, &empty_k));
    let rows = list_rows(&app.db.lock().unwrap());
    let watched = app.svc.servers.watched.lock().unwrap().clone();
    let mut cwds = PidMap::new();
    if can_adopt {
        let strays = stray_pids(&ports, procs, kids, me());
        let claimed: HashSet<&str> = rows.iter().map(|r| r.project_path.as_str()).collect();
        if !strays.is_empty() && watched.iter().any(|r| !claimed.contains(r.as_str())) {
            let mut ask: Vec<i64> = vec![];
            for pid in &strays {
                for p in ancestry(procs, *pid, me()) {
                    if !ask.contains(&p) {
                        ask.push(p);
                    }
                }
            }
            cwds = listeners::cwds(app, &ask);
        }
    }
    let alive = |pid: i64| app.run.alive(pid);
    let by_repo = attribute(&Facts {
        ports: &ports,
        procs,
        kids,
        cwds: &cwds,
        rows: &rows,
        repos: &watched,
        is_alive: &alive,
        can_adopt,
        me: me(),
    });
    *app.svc.servers.snap.lock().unwrap() = Some(Snap { at: js::now(), by_repo });
}

/// `reconcile()`: throws away, once on the way up, the rows whose process is long gone.
pub fn reconcile(app: &App) {
    let db = app.db.lock().unwrap();
    for row in list_rows(&db) {
        if row.pid != 0 && app.run.alive(row.pid) {
            continue;
        }
        let _ = clear_dev_server(&db, &row.project_path);
    }
}

fn found(app: &App, repo: &str) -> Option<Found> {
    app.svc.servers.snap.lock().unwrap().as_ref()?.by_repo.iter().find(|(r, _)| r == repo).map(|(_, f)| f.clone())
}

// ── What the board is told ───────────────────────────────────────────────────

/// `stateOf(repo)`: everything the globe needs, or null when the repository has no way to start a
/// server. Takes the database because the board calls it with the database held.
pub fn state_of(app: &App, db: &Db, repo: &str) -> Value {
    let Some(command) = command_for(app, repo) else { return Value::Null };
    let found = found(app, repo);
    let sampled = app.svc.servers.snap.lock().unwrap().is_some();
    let row = get_dev_server(db, repo);
    let up = found.is_some() || row.as_ref().is_some_and(|r| app.run.alive(r.pid));
    let port = found.as_ref().and_then(|f| f.port);
    let phase = phase_of(row.is_some(), up, port, row.as_ref().map(|r| r.started_at), js::now() as f64, sampled);
    let log = log_path_for(app, repo);
    let (run, ports, adopt) = caps(app);
    let pid = found.as_ref().map(|f| f.root).or(row.as_ref().map(|r| r.pid));
    let error = if phase == "failed" { Value::from(last_line(&log_tail(&log, 4096), 200)) } else { Value::Null };
    json!({
        "state": phase,
        "port": port,
        "url": url_for(port),
        "command": row.as_ref().map(|r| r.command.clone()).unwrap_or(command.command),
        "script": command.script,
        "adopted": found.as_ref().is_some_and(|f| f.adopted),
        "pid": pid,
        "log": log.to_string_lossy(),
        "error": error,
        "can": {"run": run, "ports": ports, "adopt": adopt},
    })
}

fn state_now(app: &App, repo: &str) -> Value {
    let db = app.db.lock().unwrap();
    state_of(app, &db, repo)
}

// ── Turning it on and off ────────────────────────────────────────────────────

/// `start(repo)`: detached, in a login shell, its output truncated into its own log.
pub fn start(app: &App, repo: &str) -> Result<Value, String> {
    let (run, _, _) = caps(app);
    if !run {
        return Err("k0 cannot start dev servers on this machine.".into());
    }
    let command = command_for(app, repo).ok_or("This repository has no `dev` or `serve` script to run.")?;
    if !Path::new(repo).exists() {
        return Err("That directory is not there any more.".into());
    }
    let existing = state_now(app, repo);
    if existing["state"] == "up" || existing["state"] == "starting" {
        return Ok(existing);
    }
    let log = log_path_for(app, repo);
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Truncated, not appended: what matters is why THIS run failed.
    std::fs::write(&log, format!("$ {}\n  in {repo}\n  at {}\n\n", command.command, js::iso(js::now())))
        .map_err(|e| e.to_string())?;
    let (file, args) = listeners::shell(&command.command);
    let cmd = crate::services::run::Cmd::new(file).args(args).cwd(repo);
    match app.run.spawn(&cmd, &SpawnOpts { detached: true, log: Some(log.clone()), capture: false }) {
        Ok(child) => {
            let db = app.db.lock().unwrap();
            set_dev_server(&db, repo, child.pid() as i64, &command.command, js::now()).map_err(|e| e.0)?;
        }
        Err(e) => {
            // Nobody is left to hear a failed spawn: the log is where the reason goes.
            if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&log) {
                let _ = write!(f, "\nk0 could not start it: {e}\n");
            }
        }
    }
    *app.svc.servers.snap.lock().unwrap() = None;
    let mut watched = app.svc.servers.watched.lock().unwrap().clone();
    if !watched.iter().any(|r| r == repo) {
        watched.push(repo.to_string());
    }
    touch(app, &watched);
    Ok(state_now(app, repo))
}

/// `stop(repo)`: read the machine first and kill only what that reading found; SIGTERM, three
/// seconds of patience, then SIGKILL. The row goes unconditionally.
pub fn stop(app: &App, repo: &str) -> Value {
    let st = &app.svc.servers;
    st.watching.store(js::now(), Ordering::SeqCst);
    {
        let mut w = st.watched.lock().unwrap();
        if !w.iter().any(|r| r == repo) {
            w.push(repo.to_string());
        }
    }
    sample(app);
    let found = found(app, repo);
    let _ = clear_dev_server(&app.db.lock().unwrap(), repo);
    let Some(found) = found else {
        *st.snap.lock().unwrap() = None;
        return state_now(app, repo);
    };
    listeners::stop(app, found.root, &found.pids, SIGTERM);
    let deadline = std::time::Instant::now() + Duration::from_millis(3000);
    while std::time::Instant::now() < deadline && app.run.alive(found.root) {
        std::thread::sleep(Duration::from_millis(150));
    }
    if app.run.alive(found.root) {
        listeners::stop(app, found.root, &found.pids, SIGKILL);
    }
    *st.snap.lock().unwrap() = None;
    sample(app);
    state_now(app, repo)
}

/// `restart(repo)`: off, then on.
pub fn restart(app: &App, repo: &str) -> Result<Value, String> {
    stop(app, repo);
    start(app, repo)
}

/// `forget()`, for the tests.
pub fn forget(app: &App) {
    let st = &app.svc.servers;
    *st.snap.lock().unwrap() = None;
    st.watching.store(0, Ordering::SeqCst);
    st.watched.lock().unwrap().clear();
    st.detected.lock().unwrap().clear();
}

/// `POST /api/server`: `{path, action}`. The repository goes through the same allowlist as the
/// file viewer — a directory k0 already knows, or nothing.
pub fn api(app: &App, req: &Req) -> Res {
    let b = body_obj(&req.body()?, "path")?;
    let repo = {
        let db = app.db.lock().unwrap();
        app.projects.root_of(&db, js::s(&b, "path").unwrap_or("")).map_err(|e| e.0)?
    };
    let Some(repo) = repo else { return send(404, json!({"error": "k0 does not know that repository."})) };
    match js::s(&b, "action") {
        Some("start") => send(200, start(app, &repo)?),
        Some("stop") => send(200, stop(app, &repo)),
        Some("restart") => send(200, restart(app, &repo)?),
        _ => send(400, json!({"error": "That is not something a server can be asked to do."})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::run::{Call, Output};

    // ── Which repositories get a globe ──
    #[test]
    fn which_repositories_get_a_globe() {
        let c = |v: Value| detect_command(&v).map(|c| c.command);
        assert_eq!(c(json!({"scripts": {"dev": "vite", "serve": "x"}})).as_deref(), Some("npm run dev"), "dev is the one");
        assert_eq!(c(json!({"scripts": {"serve": "http-server"}})).as_deref(), Some("npm run serve"));
        assert_eq!(c(json!({"scripts": {"start": "node server/index.js"}})), None, "start is never chosen");
        assert_eq!(c(json!({"name": "x"})), None, "nor does a package with no scripts");
        assert_eq!(c(json!({"scripts": {"dev": "   "}})), None, "nor an empty script");
        assert_eq!(c(json!({"scripts": {"dev": 12}})), None, "nor a script that is not a string");
        assert_eq!(c(Value::Null), None, "nor nothing at all");
        assert_eq!(c(json!({"scripts": "dev"})), None, "nor a scripts field that is not an object");
        assert_eq!(c(json!({"scripts": {"dev": "velite && node x.mjs && vite"}})).as_deref(), Some("npm run dev"));
    }

    // ── Which port to show ──
    #[test]
    fn which_port_to_show() {
        assert_eq!(pick_port(&[5173, 24678, 4321]), Some(4321), "the lowest one");
        assert_eq!(pick_port(&[3000]), Some(3000));
        assert_eq!(pick_port(&[51000, 60123]), None, "ephemeral ports are not offers");
        assert_eq!(pick_port(&[51000, 4321]), Some(4321));
        assert_eq!(pick_port(&[]), None, "nothing listening is null, not zero");
        assert_eq!(pick_port(&[0]), None, "a port out of range is not a port");
        assert_eq!(url_for(Some(4321)).as_deref(), Some("http://localhost:4321"));
        assert_eq!(url_for(None), None);
    }

    // ── The four states ──
    #[test]
    fn the_four_states() {
        let now = 1_700_000_000_000f64;
        assert_eq!(phase_of(false, false, None, None, now, true), "off");
        assert_eq!(phase_of(true, true, Some(4321), Some(now - 1000.0), now, true), "up");
        assert_eq!(phase_of(true, true, None, Some(now - 2000.0), now, true), "starting");
        assert_eq!(phase_of(true, false, None, Some(now - 2000.0), now, true), "failed", "started, and gone");
        assert_eq!(phase_of(false, true, Some(3000), None, now, true), "up", "an adopted server needs no row");
        assert_eq!(phase_of(false, true, None, Some(now - 89_000.0), now, true), "starting", "still starting at 89 seconds");
        assert_eq!(phase_of(false, true, None, Some(now - 91_000.0), now, true), "failed", "given up at 91");
        assert_eq!(phase_of(false, true, Some(3000), Some(now - 500_000.0), now, true), "up");
        assert_eq!(phase_of(false, true, None, Some(now - 3_600_000.0), now, false), "starting", "nothing read yet is not a verdict");
        assert_eq!(phase_of(false, true, None, Some(now - 3_600_000.0), now, true), "failed");
    }

    #[test]
    fn which_server_belongs_to_which_repository() {
        fn s(x: &str) -> Option<&str> { Some(x) }
        assert!(is_inside(s("/Users/you/site"), s("/Users/you/site")));
        assert!(is_inside(s("/Users/you/site/src"), s("/Users/you/site")));
        assert!(!is_inside(s("/Users/you/site-old"), s("/Users/you/site")), "a neighbour that merely starts the same");
        assert!(!is_inside(s("/tmp"), s("/Users/you/site")));
        assert!(!is_inside(None, s("/Users/you/site")));
        assert!(!is_inside(s("/Users/you/site"), None));
        assert!(is_inside(s("C:\\w\\site\\src"), s("C:\\w\\site")), "a Windows path, inside");
        assert!(!is_inside(s("C:\\w\\site-old"), s("C:\\w\\site")));
        assert!(is_inside(s("/Users/you/site/src"), s("/Users/you/site/")), "a trailing slash changes nothing");
    }

    #[test]
    fn where_the_log_goes_and_what_a_failure_says() {
        let sc = crate::testing::scratch("servers-log");
        let app = &sc.app;
        let name = |p: &str| log_path_for(app, p).file_name().unwrap().to_string_lossy().into_owned();
        assert!(name("/Users/you/my-site").starts_with("dev-my-site-"));
        assert_ne!(log_path_for(app, "/a/site"), log_path_for(app, "/b/site"), "two repositories never share a file");
        assert_ne!(log_path_for(app, "/Users/you/my_site"), log_path_for(app, "/Users/you/my-site"));
        assert_eq!(log_path_for(app, "/a/site"), log_path_for(app, "/a/site"));
        assert!(log_path_for(app, "/a/site").starts_with(app.cfg.k0_home.join("logs")));

        assert_eq!(last_line("starting\nError: port 4321 is taken\n", 200), "Error: port 4321 is taken");
        assert_eq!(last_line("the reason\n\n\n", 200), "the reason");
        assert_eq!(last_line("\x1b[31mError: nope\x1b[0m", 200), "Error: nope", "colour codes are stripped");
        assert_eq!(last_line("", 200), "");
        let long = last_line(&"x".repeat(400), 200);
        assert_eq!(long.encode_utf16().count(), 200);
        assert!(long.ends_with('…'), "the cut is marked");

        let file = sc.dir.join("a.log");
        std::fs::write(&file, "first\nsecond\nthird\n").unwrap();
        assert_eq!(js::trim(&log_tail(&file, 4096)).split('\n').count(), 3, "a small log is read whole");
        std::fs::write(&file, format!("buried\n{}\nthe last word\n", "y".repeat(9000))).unwrap();
        let tail = log_tail(&file, 64);
        assert!(tail.len() <= 64);
        assert_eq!(last_line(&tail, 200), "the last word");
        assert!(!tail.contains("buried"));
        assert_eq!(log_tail(&sc.dir.join("nope.log"), 4096), "");
        std::fs::write(sc.dir.join("e.log"), "").unwrap();
        assert_eq!(log_tail(&sc.dir.join("e.log"), 4096), "");
    }

    fn machine() -> (PidMap<Proc>, Kids, PidMap<Vec<i64>>, PidMap<String>) {
        let mut procs = PidMap::new();
        for (pid, ppid, cmd) in [
            (1, 0, "/sbin/launchd"),
            (100, 1, "node server/index.js"),
            (110, 100, "lsof -nP -iTCP"),
            (200, 1, "/bin/zsh -lc npm run dev"),
            (210, 200, "npm run dev"),
            (220, 210, "node vite"),
            (300, 1, "-zsh"),
            (310, 300, "npm run dev"),
            (320, 310, "node next dev"),
        ] {
            procs.insert(pid, Proc { ppid, rss: 0.0, cpu: 0.0, cmd: cmd.into() });
        }
        let kids: Kids = [(0, vec![1]), (1, vec![100, 200, 300]), (100, vec![110]), (200, vec![210]), (210, vec![220]), (300, vec![310]), (310, vec![320])]
            .into_iter()
            .collect();
        let mut ports = PidMap::new();
        ports.insert(100, vec![4319]);
        ports.insert(220, vec![4321, 24678]);
        ports.insert(320, vec![3000]);
        let mut cwds = PidMap::new();
        for (p, d) in [(200, "/w/site"), (210, "/w/site"), (220, "/w/site"), (300, "/w/you"), (310, "/w/shop"), (320, "/w/shop")] {
            cwds.insert(p, d.to_string());
        }
        (procs, kids, ports, cwds)
    }

    fn row(path: &str, pid: i64) -> DevRow {
        DevRow { project_path: path.into(), pid, command: "npm run dev".into(), started_at: 0.0 }
    }

    fn get<'a>(by: &'a [(String, Found)], k: &str) -> Option<&'a Found> {
        by.iter().find(|(r, _)| r == k).map(|(_, f)| f)
    }

    fn sorted(v: &[i64]) -> Vec<i64> {
        let mut v = v.to_vec();
        v.sort();
        v
    }

    // ── Which server belongs to which repository, in full ──
    #[test]
    fn attribution_in_full() {
        let (procs, kids, ports, cwds) = machine();
        let rows = vec![row("/w/site", 200)];
        let repos: Vec<String> = ["/w/site", "/w/shop", "/w/quiet"].map(String::from).to_vec();
        let yes = |_: i64| true;
        let facts = |rows: &[DevRow], repos: &[String], procs: &PidMap<Proc>, cwds: &PidMap<String>, ports: &PidMap<Vec<i64>>, alive: &dyn Fn(i64) -> bool, adopt: bool| {
            attribute(&Facts { ports, procs, kids: &kids, cwds, rows, repos, is_alive: alive, can_adopt: adopt, me: 100 })
        };
        let by = facts(&rows, &repos, &procs, &cwds, &ports, &yes, true);
        let mut keys: Vec<&str> = by.iter().map(|(k, _)| k.as_str()).collect();
        keys.sort();
        assert_eq!(keys, ["/w/shop", "/w/site"], "both servers are found");
        let site = get(&by, "/w/site").unwrap();
        assert_eq!(site.port, Some(4321), "the port of the one k0 started is its grandchild's");
        assert!(!site.adopted);
        assert_eq!(site.root, 200);
        assert_eq!(sorted(&site.pids), [200, 210, 220]);
        let shop = get(&by, "/w/shop").unwrap();
        assert_eq!(shop.port, Some(3000));
        assert!(shop.adopted);
        assert_eq!(shop.root, 310, "the climb stops before the terminal's shell");
        assert_eq!(sorted(&shop.pids), [310, 320]);

        let mut cw = cwds.clone();
        cw.insert(100, "/w/k0".into());
        cw.insert(110, "/w/k0".into());
        assert!(get(&facts(&[], &["/w/k0".into()], &procs, &cw, &ports, &yes, true), "/w/k0").is_none(), "k0 never adopts itself");

        let mut p2 = procs.clone();
        p2.insert(900, Proc { ppid: 1, rss: 0.0, cpu: 0.0, cmd: "/usr/bin/some-other-program".into() });
        let quiet = vec![row("/w/quiet", 900)];
        assert!(get(&facts(&quiet, &repos, &p2, &cwds, &ports, &yes, true), "/w/quiet").is_none(), "a recycled pid is not believed");
        let not900 = |p: i64| p != 900;
        assert!(get(&facts(&quiet, &repos, &procs, &cwds, &ports, &not900, true), "/w/quiet").is_none(), "nor a dead one");

        let by = facts(&[], &repos, &procs, &cwds, &ports, &yes, true);
        let site = get(&by, "/w/site").unwrap();
        assert_eq!((site.port, site.adopted, site.root), (Some(4321), true, 200), "a forgotten server is found again anyway");

        let none = PidMap::new();
        let by = facts(&rows, &["/w/site".into()], &procs, &cwds, &none, &yes, true);
        assert_eq!(get(&by, "/w/site").unwrap().port, None, "a server still coming up is known, with no port");

        let by = facts(&rows, &repos, &procs, &cwds, &ports, &yes, false);
        assert_eq!(by.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["/w/site"], "without adoption only k0's own");

        assert!(get(&facts(&[], &["/w/sit".into()], &procs, &cwds, &ports, &yes, true), "/w/sit").is_none(), "a near-miss is not a match");

        // Climbing to the top of a server
        assert_eq!(ancestry(&procs, 320, 100), [320, 310, 300]);
        assert_eq!(ancestry(&PidMap::new(), 999, 100), [999]);
        assert_eq!(ancestry(&procs, 110, 100), [110], "the climb stops at k0 itself");
        assert_eq!(ancestry(&procs, 200, 100), [200], "and it stops at init");

        // Who is worth asking about
        assert_eq!(sorted(&stray_pids(&ports, &procs, &kids, 100)), [220, 320]);
        assert_eq!(sorted(&stray_pids(&ports, &PidMap::new(), &Kids::new(), 100)), [220, 320]);
    }

    // ── The record of intent ──
    #[test]
    fn the_record_of_intent() {
        let sc = crate::testing::scratch("servers-rows");
        let db = sc.app.db.lock().unwrap();
        assert_eq!(get_dev_server(&db, "/a/site"), None);
        set_dev_server(&db, "/a/site", 4242, "npm run dev", 1).unwrap();
        assert_eq!(get_dev_server(&db, "/a/site").unwrap().pid, 4242);
        assert_eq!(get_dev_server(&db, "/a/site").unwrap().command, "npm run dev");
        set_dev_server(&db, "/a/site", 4343, "npm run dev", 2).unwrap();
        assert_eq!(db.list_dev_servers().unwrap().len(), 1, "starting again replaces");
        assert_eq!(get_dev_server(&db, "/a/site").unwrap().pid, 4343);
        set_dev_server(&db, "/b/site", 5555, "npm run serve", 1).unwrap();
        assert_eq!(db.list_dev_servers().unwrap().len(), 2);
        clear_dev_server(&db, "/a/site").unwrap();
        assert_eq!(get_dev_server(&db, "/a/site"), None);
        assert_eq!(get_dev_server(&db, "/b/site").unwrap().pid, 5555);
        clear_dev_server(&db, "/nowhere").unwrap();
        assert_eq!(db.list_dev_servers().unwrap().len(), 1);
    }

    // ── A repository with nothing to run ──
    #[test]
    fn a_repository_with_nothing_to_run() {
        let sc = crate::testing::scratch("servers-state");
        let empty = sc.dir.join("empty").to_string_lossy().into_owned();
        assert_eq!(state_now(&sc.app, &empty), Value::Null);
        let repo = sc.dir.join("site");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
        let r = repo.to_string_lossy().into_owned();
        let st = state_now(&sc.app, &r);
        assert_eq!(st["state"], "off");
        assert_eq!(st["command"], "npm run dev");
        assert_eq!(st["url"], Value::Null);
        assert_eq!(
            st.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["state", "port", "url", "command", "script", "adopted", "pid", "log", "error", "can"]
        );
        forget(&sc.app);
        std::fs::write(repo.join("package.json"), r#"{"scripts":{"build":"vite build"}}"#).unwrap();
        assert_eq!(state_now(&sc.app, &r), Value::Null, "and it loses the globe if the script goes");
    }

    /// The route, start and stop, on the fake machine: a login shell spawned detached with its log,
    /// the row written, then the group signalled because the server leads it.
    #[test]
    fn the_route_starts_and_stops() {
        let sc = crate::testing::scratch("servers-route");
        let repo = sc.repo("site");
        std::fs::write(Path::new(&repo).join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
        assert_eq!(sc.call("POST", "/api/server", Some(json!({"path": "/nowhere", "action": "start"}))).0, 404);
        {
            let db = sc.app.db.lock().unwrap();
            db.create_story(k0_core::db::NewStory { title: "x".into(), project_path: repo.clone(), ..Default::default() }).unwrap();
        }
        let (code, v) = sc.call("POST", "/api/server", Some(json!({"path": repo, "action": "fly"})));
        assert_eq!((code, v["error"].as_str()), (400, Some("That is not something a server can be asked to do.")));
        // Whatever k0 spawns is alive; ps says it leads its own group.
        let alive = std::sync::Arc::new(Mutex::new(HashSet::<i32>::new()));
        let a2 = alive.clone();
        sc.fake.on_signal(move |pid, sig| {
            let mut a = a2.lock().unwrap();
            if sig == 0 {
                return Some(if a.contains(&pid) { Ok(()) } else { Err(3) });
            }
            if pid < 0 {
                a.remove(&-pid);
            }
            Some(Ok(()))
        });
        let (code, v) = sc.call("POST", "/api/server", Some(json!({"path": repo, "action": "start"})));
        assert_eq!(code, 200, "{v}");
        let spawn = sc.fake.calls().into_iter().find_map(|c| if let Call::Spawn(c, o) = c { Some((c, o)) } else { None }).unwrap();
        assert_eq!(spawn.0.args, ["-lc", "npm run dev"]);
        assert_eq!(spawn.0.cwd.as_deref(), Some(Path::new(&repo)));
        assert!(spawn.1.detached);
        let pid = get_dev_server(&sc.app.db.lock().unwrap(), &repo).unwrap().pid;
        let log = std::fs::read_to_string(log_path_for(&sc.app, &repo)).unwrap();
        assert!(log.starts_with(&format!("$ npm run dev\n  in {repo}\n")));
        // It was not alive: the globe is red.
        assert_eq!(v["state"], "failed");
        alive.lock().unwrap().insert(pid as i32);
        sc.fake.answer("/bin/ps -o pgid=", Output::success(format!("{pid}\n")));
        let (code, v) = sc.call("POST", "/api/server", Some(json!({"path": repo, "action": "stop"})));
        assert_eq!(code, 200);
        assert!(sc.fake.calls().contains(&Call::Signal(-(pid as i32), SIGTERM)), "the whole group is told");
        assert_eq!(v["state"], "off");
        assert_eq!(get_dev_server(&sc.app.db.lock().unwrap(), &repo), None, "the row goes");
        assert!(!sc.fake.lines().iter().any(|l| l.contains("npm") && !l.contains("-lc")), "nothing but the shell");
    }

    #[test]
    fn reconcile_forgets_the_dead() {
        let sc = crate::testing::scratch("servers-reconcile");
        set_dev_server(&sc.app.db.lock().unwrap(), "/a", 4242, "npm run dev", 1).unwrap();
        reconcile(&sc.app);
        assert_eq!(sc.app.db.lock().unwrap().list_dev_servers().unwrap().len(), 0);
    }
}

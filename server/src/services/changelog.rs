//! `server/changelog.js` and `recapFor` of index.js: what happened in a period, across every
//! repository — read from git and from `session_event` when somebody asks, never stored. This
//! gathers; the prose is `writer.rs`'s.
//!
//! `git::history` and `git::dirty_files` are read the way git.js returns them — `history`:
//! `{commits, remote, unpushedTotal}` or null; `dirtyFiles`: relative paths.
use crate::App;
use crate::api::{Res, send};
use crate::http::Req;
use crate::services::{git, writer};
use k0_core::js::{self, Row};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Mutex;

const DAY: i64 = 24 * 60 * 60 * 1000;
/// How far back "the last day you worked" is willing to look.
const LOOKBACK: i64 = 30 * DAY;
/// Git processes at once.
const CONCURRENCY: usize = 4;
/// `[Unreleased]` lives at the top; the rest is history.
const CHANGELOG_HEAD: usize = 64 * 1024;
/// `RECAP_TTL`: a recap is held for a minute while the page polls its write-up.
const RECAP_TTL: i64 = 60_000;

pub const CHANGELOG_SKILL: &str = "k0-changelog";
pub const PERIODS: [&str; 4] = ["today", "yesterday", "week", "month"];

/// `recap` of index.js.
#[derive(Clone)]
pub struct Recap {
    pub period: String,
    pub at: i64,
    pub key: String,
    pub public: Value,
    pub payload: String,
}

#[derive(Default)]
pub struct State {
    recap: Mutex<Option<Recap>>,
}

/// `startOfDay(t)`: local midnight, where the person is.
pub fn start_of_day(t: i64) -> i64 {
    // SAFETY: localtime_r/mktime on a value of our own.
    unsafe {
        let secs = t.div_euclid(1000) as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        #[cfg(unix)]
        let failed = libc::localtime_r(&secs, &mut tm).is_null();
        #[cfg(windows)]
        let failed = libc::localtime_s(&mut tm, &secs) != 0;
        if failed {
            return t - t.rem_euclid(DAY);
        }
        tm.tm_hour = 0;
        tm.tm_min = 0;
        tm.tm_sec = 0;
        tm.tm_isdst = -1;
        mktime(&mut tm) * 1000
    }
}

/// `mktime(3)`: a local time, in seconds since the epoch.
///
/// # Safety
/// `tm` is a plain struct of integers; the C runtime only reads and normalises it.
pub(crate) unsafe fn mktime(tm: &mut libc::tm) -> i64 {
    #[cfg(unix)]
    {
        unsafe { libc::mktime(tm) as i64 }
    }
    #[cfg(windows)]
    {
        unsafe extern "C" {
            /// The C runtime's `mktime`, which the `libc` crate does not declare on Windows.
            fn _mktime64(tm: *mut libc::tm) -> i64;
        }
        unsafe { _mktime64(tm) }
    }
}

/// A window of time: `{period, from, to}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub period: String,
    pub from: i64,
    pub to: i64,
}

/// `windowFor(period, now)`: the four windows in local time; `last` (and anything else) is None.
pub fn window_for(period: &str, now: i64) -> Option<Window> {
    let today = start_of_day(now);
    let tomorrow = today + DAY;
    let (from, to) = match period {
        "today" => (today, tomorrow),
        "yesterday" => (today - DAY, today),
        "week" => (today - 6 * DAY, tomorrow),
        "month" => (today - 29 * DAY, tomorrow),
        _ => return None,
    };
    Some(Window { period: period.into(), from, to })
}

/// `lastActiveDay(stamps, now)`: the most recent day with anything in it, never one in the future.
pub fn last_active_day(stamps: &[f64], now: i64) -> Option<i64> {
    stamps
        .iter()
        .filter(|t| t.is_finite() && **t <= now as f64)
        .fold(None, |best: Option<f64>, t| Some(best.map_or(*t, |b| b.max(*t))))
        .map(|t| start_of_day(t.floor() as i64))
}

/// `unreleasedSection(md)`: the lines under `[Unreleased]` up to the next heading as deep or
/// deeper, or None when there are none.
pub fn unreleased_section(md: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = md.split('\n').collect();
    let is_unreleased = |l: &str| {
        let hashes = l.len() - l.trim_start_matches('#').len();
        if !(1..=3).contains(&hashes) {
            return false;
        }
        let rest = l[hashes..].trim_start_matches(js::is_js_space_pub);
        let rest = rest.strip_prefix('[').unwrap_or(rest);
        rest.get(..10).is_some_and(|w| w.eq_ignore_ascii_case("unreleased"))
    };
    let start = lines.iter().position(|l| is_unreleased(l))?;
    let depth = lines[start].len() - lines[start].trim_start_matches('#').len();
    let mut out = vec![];
    for line in &lines[start + 1..] {
        let h = line.len() - line.trim_start_matches('#').len();
        if h > 0 && line[h..].starts_with(js::is_js_space_pub) && h <= depth {
            break;
        }
        let t = js::trim(line);
        if !t.is_empty() {
            out.push(t.to_string());
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn len(r: &Value, k: &str) -> usize {
    r.get(k).and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0)
}

/// `isActive(repo)`: something happened in the window — a commit, a file saved, a story moved.
pub fn is_active(repo: &Value) -> bool {
    len(repo, "commits") > 0 || len(repo, "dirty") > 0 || len(repo, "stories") > 0
}

/// `narrow(repos, from, to)`: only what falls inside the window, and only the repositories left
/// with something.
pub fn narrow(repos: Vec<Value>, from: i64, to: i64) -> Vec<Value> {
    let inside = |t: f64| t.is_finite() && t >= from as f64 && t < to as f64;
    let keep = |r: &mut Value, k: &str, at: &dyn Fn(&Value) -> f64| {
        if let Some(Value::Array(a)) = r.get_mut(k) {
            a.retain(|x| inside(at(x)));
        }
    };
    repos
        .into_iter()
        .map(|mut r| {
            keep(&mut r, "commits", &|c| {
                c.get("at").and_then(|a| a.as_str()).and_then(js::parse_date).map(|t| t as f64).unwrap_or(f64::NAN)
            });
            keep(&mut r, "dirty", &|f| f.get("at").map(js::to_number).unwrap_or(f64::NAN));
            keep(&mut r, "stories", &|c| c.get("touched").map(js::to_number).unwrap_or(f64::NAN));
            r
        })
        .filter(is_active)
        .collect()
}

/// `totals(repos)`: the one-line arithmetic the page and the writer both need.
pub fn totals(repos: &[Value]) -> Value {
    let (mut commits, mut online, mut local, mut dirty, mut open, mut done) = (0, 0, 0, 0, 0, 0);
    for r in repos {
        commits += len(r, "commits");
        for c in r["commits"].as_array().into_iter().flatten() {
            match c.get("online") {
                Some(Value::Bool(true)) => online += 1,
                Some(Value::Bool(false)) => local += 1,
                _ => {}
            }
        }
        dirty += len(r, "dirty");
        for c in r["stories"].as_array().into_iter().flatten() {
            if js::opt_truthy(c.get("done")) { done += 1 } else { open += 1 }
        }
    }
    json!({"repositories": repos.len(), "commits": commits, "online": online, "local": local, "dirty": dirty, "storiesOpen": open, "storiesDone": done})
}

fn unreleased_of(dir: &str) -> Option<Vec<String>> {
    use std::io::Read;
    let mut f = std::fs::File::open(Path::new(dir).join("CHANGELOG.md")).ok()?;
    let mut buf = vec![0u8; CHANGELOG_HEAD];
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    unreleased_section(&String::from_utf8_lossy(&buf[..n]))
}

/// `stampDirty(dir, paths)`: when each hanging file was last saved; vanished ones are skipped.
fn stamp_dirty(dir: &str, paths: &[String]) -> Vec<Value> {
    paths
        .iter()
        .filter_map(|rel| {
            let meta = std::fs::metadata(Path::new(dir).join(rel)).ok()?;
            Some(json!({"path": rel, "at": js::num(crate::services::files::mtime_ms(&meta))}))
        })
        .collect()
}

/// `git.history` as git.js shapes it: `(commits, remote, unpushedTotal)`, or None without git.
fn history(app: &App, dir: &str, from: i64, to: i64) -> Option<(Vec<Value>, Value, Value)> {
    let h: Value = git::history(app, dir, from as f64, to as f64).into();
    match h {
        Value::Object(m) => Some((
            m.get("commits").and_then(|c| c.as_array()).cloned().unwrap_or_default(),
            m.get("remote").cloned().unwrap_or(Value::Bool(false)),
            m.get("unpushedTotal").cloned().unwrap_or(json!(0)),
        )),
        Value::Array(a) => Some((a, Value::Bool(false), json!(0))),
        _ => None,
    }
}

/// `git.dirtyFiles` as git.js shapes it: relative paths.
fn dirty_files(app: &App, dir: &str) -> Vec<String> {
    let d: Value = git::dirty_files(app, dir).into();
    d.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| match x {
            Value::String(s) => Some(s.clone()),
            Value::Object(o) => o.get("path").and_then(|p| p.as_str()).map(String::from),
            _ => None,
        })
        .collect()
}

fn repo_of(app: &App, path: &str, from: i64, to: i64, stories: &[Row]) -> Option<Value> {
    let (commits, remote, unpushed) = history(app, path, from, to)?;
    let dirty = dirty_files(app, path);
    let commits: Vec<Value> = commits
        .iter()
        .map(|c| {
            let sha: String = c.get("sha").and_then(|s| s.as_str()).unwrap_or("").chars().take(7).collect();
            json!({
                "sha": sha,
                "at": c.get("at").cloned().unwrap_or(Value::Null),
                "subject": c.get("subject").cloned().unwrap_or(Value::Null),
                "body": c.get("body").cloned().unwrap_or(Value::Null),
                "online": c.get("online").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let stories: Vec<Value> = stories
        .iter()
        .map(|c| {
            let description = c.get("description").filter(|d| js::truthy(d)).cloned().unwrap_or_else(|| "".into());
            json!({
                "title": js::or_null(c, "title"),
                "description": description,
                "status": js::or_null(c, "status"),
                "touched": js::or_null(c, "touched"),
                "done": js::s(c, "status") == Some("COMPLETED"),
            })
        })
        .collect();
    Some(json!({
        "name": k0_core::projects::project_name(path),
        "path": path,
        "remote": remote,
        "unpushedTotal": unpushed,
        "commits": commits,
        "dirty": stamp_dirty(path, &dirty),
        "dirtyTotal": dirty.len(),
        "unreleased": unreleased_of(path),
        "stories": stories,
    }))
}

/// `gather(from, to)`: every repository with git, four at a time, with its commits, hanging
/// files, unreleased lines and the stories that moved. The database is held only to read.
fn gather(app: &App, from: i64, to: i64) -> Result<Vec<Value>, String> {
    let (projects, events) = {
        let db = app.db.lock().unwrap();
        let projects: Vec<String> = app
            .projects
            .list(&db)
            .map_err(crate::api::e)?
            .into_iter()
            .map(|p| p.path)
            .filter(|p| Path::new(p).join(".git").exists())
            .collect();
        (projects, db.events_between(from, to).map_err(crate::api::e)?)
    };
    let by_repo = |p: &str| -> Vec<Row> { events.iter().filter(|e| js::s(e, "project_path") == Some(p)).cloned().collect() };
    let out: Vec<Mutex<Option<Value>>> = projects.iter().map(|_| Mutex::new(None)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..CONCURRENCY.min(projects.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(p) = projects.get(i) else { break };
                    *out[i].lock().unwrap() = repo_of(app, p, from, to, &by_repo(p));
                }
            });
        }
    });
    Ok(out.into_iter().filter_map(|m| m.into_inner().unwrap()).collect())
}

/// `facts(period, now)`: `{period, from, to, repos, totals}`. `last` scans the lookback once and
/// settles on the last day that had anything in it (today, when nothing did).
pub fn facts(app: &App, period: &str, now: i64) -> Result<Value, String> {
    let wanted = window_for(period, now);
    let scan = wanted.clone().unwrap_or(Window {
        period: "last".into(),
        from: start_of_day(now) - LOOKBACK,
        to: start_of_day(now) + DAY,
    });
    let gathered = gather(app, scan.from, scan.to)?;
    let (mut from, mut to) = (scan.from, scan.to);
    if wanted.is_none() {
        let mut stamps = vec![];
        for r in &gathered {
            for c in r["commits"].as_array().into_iter().flatten() {
                stamps.push(c["at"].as_str().and_then(js::parse_date).map(|t| t as f64).unwrap_or(f64::NAN));
            }
            for f in r["dirty"].as_array().into_iter().flatten() {
                stamps.push(js::to_number(&f["at"]));
            }
            for c in r["stories"].as_array().into_iter().flatten() {
                stamps.push(js::to_number(&c["touched"]));
            }
        }
        from = last_active_day(&stamps, now).unwrap_or_else(|| start_of_day(now));
        to = from + DAY;
    }
    let mut repos = narrow(gathered, from, to);
    repos.sort_by(|a, b| {
        len(b, "commits").cmp(&len(a, "commits")).then_with(|| {
            k0_core::projects::locale_compare(a["name"].as_str().unwrap_or(""), b["name"].as_str().unwrap_or(""))
        })
    });
    let totals = totals(&repos);
    Ok(json!({"period": scan.period, "from": from, "to": to, "repos": repos, "totals": totals}))
}

/// `recapFor(raw, {fresh})` of index.js: the facts of a period, held for a minute — and, while the
/// page polls a write-up (`fresh = false`), for as long as it polls.
pub fn recap_for(app: &App, raw: Option<&str>, fresh: bool) -> Result<Recap, String> {
    let period = raw.filter(|p| PERIODS.contains(p)).unwrap_or("last").to_string();
    if let Some(r) = app.svc.changelog.recap.lock().unwrap().as_ref() {
        if r.period == period && (!fresh || js::now() - r.at < RECAP_TTL) {
            return Ok(r.clone());
        }
    }
    let data = facts(app, &period, js::now())?;
    let from = data["from"].as_i64().unwrap_or(0);
    let to = data["to"].as_i64().unwrap_or(0);
    let repositories: Vec<Value> = data["repos"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let commits: Vec<Value> = r["commits"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| json!({"at": c["at"], "subject": c["subject"], "body": c["body"], "online": c["online"]}))
                .collect();
            let files: Vec<Value> = r["dirty"].as_array().into_iter().flatten().map(|f| f["path"].clone()).collect();
            json!({
                "name": r["name"],
                "commits": commits,
                "unpushed_total": r["unpushedTotal"],
                "uncommitted_files": files,
                "unreleased_changelog": r["unreleased"],
                "stories": r["stories"],
            })
        })
        .collect();
    let payload = json!({
        "period": data["period"],
        "from": js::iso(from),
        "to": js::iso(to),
        "totals": data["totals"],
        "repositories": repositories,
    });
    let recap = Recap {
        key: format!("{}:{}:{}", data["period"].as_str().unwrap_or(""), from, to),
        period,
        at: js::now(),
        payload: js::stringify_pretty(&payload, 2),
        public: data,
    };
    *app.svc.changelog.recap.lock().unwrap() = Some(recap.clone());
    Ok(recap)
}

/// `GET /api/changelog?period=`, `GET|POST /api/changelog/write`.
pub fn api(app: &App, req: &Req, id_raw: Option<&str>) -> Res {
    let period = req.param("period");
    match (id_raw, req.method.as_str()) {
        (None, "GET") => {
            let r = recap_for(app, period, true)?;
            let mut out = r.public.as_object().cloned().unwrap_or_default();
            out.insert("writer".into(), writer::capability(app, CHANGELOG_SKILL));
            send(200, Value::Object(out))
        }
        (Some("write"), "POST") => {
            let r = recap_for(app, period, false)?;
            send(200, writer::run(app, CHANGELOG_SKILL, &r.key, &r.payload))
        }
        (Some("write"), "GET") => {
            let r = recap_for(app, period, false)?;
            send(200, writer::state(app, &r.key))
        }
        _ => send(404, json!({"error": "No such endpoint"})),
    }
}

#[cfg(test)]
mod tests;

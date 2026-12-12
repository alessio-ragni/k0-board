//! `server/update.js` and `whatsNew`, `language`, `LEVELS` of index.js: which version is running,
//! the jump since the last one seen, and the changelog as data for What's New.
//!
//! The version is the one K0 Desk was built as. Nothing here asks npm or opens a socket: the app
//! itself looks for new releases (its updater), and tells this server what it found through
//! [`tell`]. `POST /api/update/check` and the board's `latest` say what the updater knows; a
//! server running alone, with no updater, says "no update". What old k0 last heard from npm (pref
//! `update.latest`) is still read and shown when the updater has nothing to say.
use crate::App;
use crate::api::{Res, send};
use crate::http::Req;
use crate::services::writer;
use k0_core::Db;
use k0_core::js;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

/// The version this engine reports: the one K0 Desk was built as (the workspace's), which
/// continues old k0's numbering, so old k0 and K0 Desk taking turns on the same database never
/// see a jump backwards.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the app's updater last said: `{latest, ready, at}`, or nothing yet.
static UPDATER: std::sync::RwLock<Option<Value>> = std::sync::RwLock::new(None);

/// The app's updater says what it knows: the newest release it found (`latest`), whether it is
/// downloaded and checked, ready for a restart (`ready`), and when it asked (`at`, ms).
pub fn tell(latest: Option<&str>, ready: bool, at: i64) {
    *UPDATER.write().unwrap() = Some(json!({"latest": latest, "ready": ready, "at": at}));
}

/// What the updater knows, if it said anything.
pub fn told() -> Option<Value> {
    UPDATER.read().unwrap().clone()
}

pub const WHATSNEW_SKILL: &str = "k0-whatsnew";
/// `LEVELS` of index.js.
pub const LEVELS: [&str; 3] = ["plain", "normal", "nerd"];

#[derive(Default)]
pub struct State {}

/// `version()`.
pub fn version(_app: &App) -> Option<String> {
    Some(VERSION.to_string())
}

struct Parts {
    core: [f64; 3],
    pre: String,
}

fn parts(v: &str) -> Option<Parts> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([0-9]+)\.([0-9]+)\.([0-9]+)(?:-([0-9A-Za-z.-]+))?$").unwrap());
    let m = RE.captures(js::trim(v))?;
    let n = |i: usize| m[i].parse::<f64>().unwrap_or(f64::NAN);
    Some(Parts { core: [n(1), n(2), n(3)], pre: m.get(4).map(|x| x.as_str().to_string()).unwrap_or_default() })
}

/// `compareVersions(a, b)`: enough of semver to order two k0 versions; anything unreadable on
/// either side orders as equal.
pub fn compare_versions(a: &str, b: &str) -> i32 {
    let (Some(x), Some(y)) = (parts(a), parts(b)) else { return 0 };
    for i in 0..3 {
        if x.core[i] != y.core[i] {
            return if x.core[i] < y.core[i] { -1 } else { 1 };
        }
    }
    if x.pre == y.pre {
        return 0;
    }
    if x.pre.is_empty() {
        return 1;
    }
    if y.pre.is_empty() {
        return -1;
    }
    if x.pre < y.pre { -1 } else { 1 }
}

/// `jump()`: `{from, to}` when the running version differs from `update.last_seen`, or None. A
/// board that never recorded one has just been installed: the version is written down instead.
pub fn jump(app: &App, db: &Db) -> Option<(String, String)> {
    let to = version(app)?;
    let from = db.get_pref("update.last_seen").ok().flatten().filter(|s| !s.is_empty());
    let Some(from) = from else {
        let _ = db.set_pref("update.last_seen", &to);
        return None;
    };
    if from == to { None } else { Some((from, to)) }
}

fn jump_json(j: Option<(String, String)>) -> Value {
    j.map(|(from, to)| json!({"from": from, "to": to})).unwrap_or(Value::Null)
}

/// `seen()`: the user has seen what changed; the mark goes by agreeing with what is running.
pub fn seen(app: &App, db: &Db) -> Option<String> {
    let to = version(app);
    if let Some(t) = &to {
        let _ = db.set_pref("update.last_seen", t);
    }
    to
}

/// `enabled()`: `updateCheck` in the settings file.
pub fn enabled(app: &App) -> bool {
    app.settings.read().update_check
}

/// `read()` of update.js: what npm last said to old k0 (`update.latest`).
fn read(db: &Db) -> (Option<String>, f64) {
    let raw = db.get_pref("update.latest").ok().flatten().unwrap_or_default();
    let raw = if raw.is_empty() { "{}".to_string() } else { raw };
    match serde_json::from_str::<Value>(&raw) {
        Ok(Value::Object(m)) => {
            let v = m.get("version").and_then(|v| v.as_str()).map(String::from);
            let at = m.get("at").map(js::to_number).filter(|n| !n.is_nan() && *n != 0.0).unwrap_or(0.0);
            (v, at)
        }
        _ => (None, 0.0),
    }
}

/// `latest()`: the newest version the app's updater found, or else the last answer npm gave old
/// k0, or null — also when the check is switched off.
pub fn latest(app: &App, db: &Db) -> Value {
    if !enabled(app) {
        return Value::Null;
    }
    if let Some(known) = told() {
        let Some(v) = known["latest"].as_str() else { return Value::Null };
        let newer = compare_versions(v, VERSION) > 0;
        return json!({"version": v, "at": known["at"], "newer": newer, "ready": known["ready"]});
    }
    let (Some(v), at) = read(db) else { return Value::Null };
    let newer = version(app).is_some_and(|now| compare_versions(&v, &now) > 0);
    json!({"version": v, "at": js::num(at), "newer": newer})
}

/// `update.check()`, hourly from the watching loop: asks nobody — the app's updater does the
/// asking (see the module's comment).
pub fn check(_app: &App) {}

/// `{version, jump, latest}` for the board.
pub fn board_part(app: &App, db: &Db) -> Value {
    json!({"version": version(app), "jump": jump_json(jump(app, db)), "latest": latest(app, db)})
}

// ── The changelog, as data ───────────────────────────────────────────────────

/// One version of `CHANGELOG.md`.
#[derive(Clone, Debug)]
pub struct Entry {
    pub version: String,
    pub date: Option<String>,
    pub intro: String,
    /// In the file's order; the same heading twice is one section.
    pub sections: Vec<(String, Vec<String>)>,
}

impl Entry {
    pub fn to_json(&self) -> Value {
        let mut s = Map::new();
        for (k, v) in &self.sections {
            s.insert(k.clone(), json!(v));
        }
        json!({"version": self.version, "date": self.date, "intro": self.intro, "sections": s})
    }
}

/// K0 Desk's own changelog, as it was when this was built.
const BUILT_CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

/// `readChangelog()`: `<root>/CHANGELOG.md` when there is one, or else the one this was built with.
pub fn read_changelog(app: &App) -> String {
    std::fs::read(app.cfg.root.join("CHANGELOG.md"))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_else(|_| BUILT_CHANGELOG.to_string())
}

/// `parseChangelog(text)`: newest first; a wrapped entry is one line; reference links at the
/// foot belong to nobody.
pub fn parse_changelog(text: &str) -> Vec<Entry> {
    static HEADING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^##\s+\[?([^\]]+?)\]?\s*(?:[-–—]\s*([0-9]{4}-[0-9]{2}-[0-9]{2}))?\s*$").unwrap()
    });
    static SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^###\s+(.+?)\s*$").unwrap());
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[[^\]]+\]:\s").unwrap());
    static BULLET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[-*]\s+(.*)$").unwrap());
    let mut entries: Vec<Entry> = vec![];
    let mut intros: Vec<Vec<String>> = vec![];
    // The section being filled, and whether its last line still takes wrapped lines.
    let mut section: Option<usize> = None;
    let mut open = false;
    for raw in text.split('\n') {
        let line = js::trim_end(raw);
        if let Some(h) = HEADING.captures(line) {
            entries.push(Entry {
                version: js::trim(&h[1]).to_string(),
                date: h.get(2).map(|d| d.as_str().to_string()),
                intro: String::new(),
                sections: vec![],
            });
            intros.push(vec![]);
            section = None;
            open = false;
            continue;
        }
        let Some(entry) = entries.last_mut() else { continue };
        let intro = intros.last_mut().unwrap();
        if let Some(sub) = SECTION.captures(line) {
            let name = sub[1].to_string();
            let i = match entry.sections.iter().position(|(k, _)| *k == name) {
                Some(i) => i,
                None => {
                    entry.sections.push((name, vec![]));
                    entry.sections.len() - 1
                }
            };
            section = Some(i);
            open = false;
            continue;
        }
        if LINK.is_match(line) {
            open = false;
            continue;
        }
        if let (Some(item), Some(i)) = (BULLET.captures(line), section) {
            entry.sections[i].1.push(item[1].to_string());
            open = true;
            continue;
        }
        if js::trim(line).is_empty() {
            open = false;
            if section.is_none() && !intro.is_empty() {
                intro.push(String::new());
            }
            continue;
        }
        if open && raw.starts_with(js::is_js_space_pub) {
            if let Some(last) = section.and_then(|i| entry.sections[i].1.last_mut()) {
                last.push(' ');
                last.push_str(js::trim(line));
            }
            continue;
        }
        if section.is_none() {
            intro.push(js::trim(line).to_string());
        }
    }
    for (e, intro) in entries.iter_mut().zip(intros) {
        e.intro = js::trim(&intro.join("\n")).to_string();
    }
    entries
}

/// `entriesBetween(from, to, text)`: everything after `from` up to and including `to`; a missing
/// end is open; a pair the wrong way round is the stretch between them; `[Unreleased]` never.
pub fn entries_between(from: Option<&str>, to: Option<&str>, text: &str) -> Vec<Entry> {
    let mut low = from.filter(|v| parts(v).is_some()).map(String::from);
    let mut high = to.filter(|v| parts(v).is_some()).map(String::from);
    if let (Some(l), Some(h)) = (&low, &high) {
        if compare_versions(l, h) > 0 {
            std::mem::swap(&mut low, &mut high);
        }
    }
    parse_changelog(text)
        .into_iter()
        .filter(|e| parts(&e.version).is_some())
        .filter(|e| low.as_deref().is_none_or(|l| compare_versions(&e.version, l) > 0))
        .filter(|e| high.as_deref().is_none_or(|h| compare_versions(&e.version, h) <= 0))
        .collect()
}

// ── What's New ───────────────────────────────────────────────────────────────

/// `language(raw)`: a language tag, or `en`. It goes into a job key and a prompt.
pub fn language(raw: Option<&str>) -> String {
    let l = raw.unwrap_or("").to_lowercase();
    if (2..=3).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_lowercase()) { l } else { "en".into() }
}

/// `whatsNew(asked)` of index.js: `{from, to, latest, entries, writer}`. `asked` counts only when
/// the changelog really has a version by that name.
pub fn whats_new(app: &App, asked: Option<&str>) -> Value {
    let text = read_changelog(app);
    let to = version(app);
    let (from, latest) = {
        let db = app.db.lock().unwrap();
        let seen = db.get_pref("update.last_seen").ok().flatten();
        let asked = asked.filter(|a| !a.is_empty());
        let known = asked.is_some_and(|a| parse_changelog(&text).iter().any(|e| e.version == a));
        let from = if known { asked.map(String::from) } else { jump(app, &db).map(|(f, _)| f).or(seen) };
        (from, latest(app, &db))
    };
    let span = from.as_deref().is_some_and(|f| !f.is_empty() && Some(f) != to.as_deref());
    let entries: Vec<Value> = if span {
        entries_between(from.as_deref(), to.as_deref(), &text).iter().map(Entry::to_json).collect()
    } else {
        entries_between(None, to.as_deref(), &text).iter().take(1).map(Entry::to_json).collect()
    };
    json!({
        "from": from,
        "to": to,
        "latest": latest.get("version").cloned().unwrap_or(Value::Null),
        "entries": entries,
        "writer": writer::capability(app, WHATSNEW_SKILL),
    })
}

/// `GET /api/whatsnew`, `GET|POST /api/whatsnew/write`, `POST /api/whatsnew/seen`,
/// `POST /api/update/check`.
pub fn api(app: &App, req: &Req, resource: &str, id_raw: Option<&str>) -> Res {
    let m = req.method.as_str();
    if resource == "update" {
        // Never npm: what the app's updater knows, in the shape old k0 answered with.
        let known = told();
        let latest = known.as_ref().and_then(|k| k["latest"].as_str()).filter(|v| compare_versions(v, VERSION) > 0);
        let mut answer = json!({"latest": latest, "version": version(app)});
        if let Some(k) = known {
            answer["ready"] = k["ready"].clone();
            answer["checked_at"] = k["at"].clone();
        }
        return send(200, answer);
    }
    match (id_raw, m) {
        (None, "GET") => send(200, whats_new(app, None)),
        (Some("write"), "GET" | "POST") => {
            let facts = whats_new(app, req.param("from"));
            let lang = language(req.param("lang"));
            let level = req.param("level").filter(|l| LEVELS.contains(l)).unwrap_or("normal").to_string();
            let s = |v: &Value| v.as_str().unwrap_or("").to_string();
            let key = format!("whatsnew:{}:{}:{lang}:{level}", s(&facts["from"]), s(&facts["to"]));
            if m == "GET" {
                return send(200, writer::state(app, &key));
            }
            let payload = json!({"from": facts["from"], "to": facts["to"], "lang": lang, "level": level, "entries": facts["entries"]});
            send(200, writer::run(app, WHATSNEW_SKILL, &key, &js::stringify_pretty(&payload, 2)))
        }
        (Some("seen"), "POST") => {
            let db = app.db.lock().unwrap();
            send(200, json!({"version": seen(app, &db)}))
        }
        _ => send(404, json!({"error": "No such endpoint"})),
    }
}

#[cfg(test)]
mod tests;

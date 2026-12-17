//! Epics, stories, tasks, decisions, arrows, order: `server/backlog.js`. Everything a skill could
//! work out for itself is worked out here instead, in the same words.

use crate::db::{Db, Result, THEMES, is_parked};
use crate::finish::check_state;
use crate::js::{self, Row};
use crate::projects::project_name;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet, VecDeque};

fn obj(v: Value) -> Row {
    match v {
        Value::Object(m) => m,
        _ => Row::new(),
    }
}

/// The answer every door gives when the backlog is switched off.
pub fn off() -> Value {
    json!({
        "enabled": false,
        "epics": [],
        "stories": [],
        "story": null,
        "waiting_for": [],
        "blocked": [],
        "why": "The k0 backlog is switched off. Delete the \"backlog\" line from ~/.k0/config.json to have it back."
    })
}

/// `/^K?(\d+)$/` on the trimmed text.
pub fn key_number(key: Option<&Value>) -> Option<f64> {
    let s = js::str_or_empty(key);
    let t = js::trim(&s);
    let d = t.strip_prefix('K').unwrap_or(t);
    if !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()) { d.parse::<f64>().ok() } else { None }
}

pub fn epic_by_key(db: &Db, repo: &str, key: Option<&Value>) -> Result<Option<Row>> {
    match key_number(key) {
        Some(n) => db.get_epic_by_key(repo, n),
        None => Ok(None),
    }
}

pub fn story_by_key(db: &Db, repo: &str, key: Option<&Value>) -> Result<Option<Row>> {
    match key_number(key) {
        Some(n) => db.get_story_by_key(repo, n),
        None => Ok(None),
    }
}

pub fn story_anywhere(db: &Db, key: Option<&Value>) -> Result<Option<Row>> {
    match key_number(key) {
        Some(n) => db.get_story_by_key_anywhere(n),
        None => Ok(None),
    }
}

/// `backlogRepo(raw)`.
pub fn backlog_repo(db: &Db, raw: Option<&Value>) -> Result<Option<String>> {
    let Some(dir) = raw.and_then(|v| v.as_str()) else { return Ok(None) };
    if dir.is_empty() || !dir.starts_with('/') {
        return Ok(None);
    }
    if !db.stories_of_project(dir)?.is_empty() || !db.list_epics(Some(dir))?.is_empty() {
        return Ok(Some(dir.to_string()));
    }
    let ok = std::fs::metadata(dir).map(|m| m.is_dir()).unwrap_or(false) && std::path::Path::new(dir).join(".git").exists();
    Ok(if ok { Some(dir.to_string()) } else { None })
}

// ── Arrows ───────────────────────────────────────────────────────────────────

fn reach(id: i64, edges: &[(i64, i64)], back: bool) -> Vec<i64> {
    let mut next: HashMap<i64, Vec<i64>> = HashMap::new();
    for &(a, b) in edges {
        next.entry(a).or_default().push(b);
        if back {
            next.entry(b).or_default().push(a);
        }
    }
    let mut seen = HashSet::from([id]);
    let mut queue = VecDeque::from([id]);
    let mut found = vec![];
    while let Some(at) = queue.pop_front() {
        for &n in next.get(&at).map(|v| v.as_slice()).unwrap_or(&[]) {
            if seen.insert(n) {
                found.push(n);
                queue.push_back(n);
            }
        }
    }
    found
}

pub fn downstream_of(db: &Db, id: i64) -> Result<Vec<i64>> {
    Ok(reach(id, &db.all_dependencies()?, false))
}

pub fn chain_of(db: &Db, id: i64) -> Result<Vec<i64>> {
    Ok(reach(id, &db.all_dependencies()?, true))
}

pub fn linked_view(db: &Db, id: i64) -> Result<Value> {
    let Some(story) = db.get_story(id)? else { return Ok(Value::Null) };
    let sid = js::i(&story, "id").unwrap_or(id);
    let edges = db.all_dependencies()?;
    let mut ids = vec![sid];
    for n in reach(sid, &edges, true) {
        if !ids.contains(&n) {
            ids.push(n);
        }
    }
    let mut stories = vec![];
    for n in ids {
        if let Some(s) = db.get_story(n)? {
            stories.push(s);
        }
    }
    let key_of: HashMap<i64, Value> = stories.iter().map(|s| (js::i(s, "id").unwrap_or(0), js::or_null(s, "key"))).collect();
    let down: HashSet<i64> = reach(sid, &edges, false).into_iter().collect();
    let mut out_stories = vec![];
    for s in stories.iter().filter(|s| js::i(s, "id") != Some(sid)) {
        let n = js::i(s, "id").unwrap_or(0);
        let last = db.list_log(n)?.last().map(|l| js::or_null(l, "text")).unwrap_or(Value::from(""));
        let repo = js::s(s, "project_path").unwrap_or("");
        out_stories.push(json!({
            "id": n,
            "key": js::or_null(s, "key"),
            "title": js::or_null(s, "title"),
            "repo": js::or_null(s, "project_path"),
            "repo_name": project_name(repo),
            "state": js::or_null(s, "state"),
            "status": js::or_null(s, "session_status"),
            "session_alive": js::t(s, "session_alive"),
            "downstream": down.contains(&n),
            "last_log": last,
        }));
    }
    let edges: Vec<Value> = edges
        .iter()
        .filter(|(a, b)| key_of.contains_key(a) && key_of.contains_key(b))
        .map(|(a, b)| json!({"from": key_of[a], "to": key_of[b]}))
        .collect();
    Ok(json!({
        "story": {"id": sid, "key": js::or_null(&story, "key"), "title": js::or_null(&story, "title")},
        "edges": edges,
        "stories": out_stories,
    }))
}

/// The outcome of drawing an arrow: Ok, or a status and a sentence.
pub enum Link {
    Ok,
    No(u16, String),
}

/// `link(from, on, {remove, flip})`.
pub fn link(db: &Db, from: Option<&Row>, on: Option<&Row>, remove: bool, flip: bool) -> Result<Link> {
    let (Some(from), Some(on)) = (from, on) else {
        return Ok(Link::No(404, "One of those stories is not on the board".into()));
    };
    let (f, o) = (js::i(from, "id").unwrap_or(0), js::i(on, "id").unwrap_or(0));
    if remove {
        db.remove_dependency(f, o)?;
        return Ok(Link::Ok);
    }
    if f == o {
        return Ok(Link::No(400, "A story cannot wait for itself".into()));
    }
    let (waits, target) = if flip { (o, f) } else { (f, o) };
    if flip {
        db.remove_dependency(f, o)?;
    }
    if let Some(road) = db.dependency_loop(waits, target)? {
        if flip {
            db.add_dependency(f, o)?;
        }
        let mut keys = vec![];
        for n in road {
            keys.push(db.get_story(n)?.and_then(|s| js::s(&s, "key").map(String::from)).unwrap_or("?".into()));
        }
        let how = if keys.len() == 2 { format!("{} already waits on {}", keys[0], keys[1]) } else { format!("{} already", keys.join(" waits on ")) };
        return Ok(Link::No(409, format!("{how}: this arrow would leave them waiting on each other for ever")));
    }
    db.add_dependency(waits, target)?;
    Ok(Link::Ok)
}

// ── What a story looks like from outside ─────────────────────────────────────

fn session_of(story: &Row) -> Value {
    if !js::t(story, "session_row_id") {
        return Value::Null;
    }
    json!({
        "id": js::or_null(story, "session_row_id"),
        "session_id": js::or_null(story, "session_id"),
        "alive": js::t(story, "session_alive"),
        "status": js::or_null(story, "session_status"),
        "work_path": js::or_null(story, "work_path"),
        "terminal_window_id": js::or_null(story, "terminal_window_id"),
        "auto_send": js::t(story, "auto_send"),
        "auto_closed": js::t(story, "auto_closed"),
        "started_at": js::or_null(story, "session_started_at"),
        "ended_at": js::or_null(story, "session_ended_at"),
        "opened_with": js::or_null(story, "opened_with"),
        "close_asked_at": js::or_null(story, "close_asked_at"),
        "close_asked_by": js::or_null(story, "close_asked_by"),
    })
}

fn or_empty(row: &Row, k: &str) -> Value {
    match row.get(k) {
        None | Some(Value::Null) => Value::from(""),
        Some(v) => v.clone(),
    }
}

fn dep_view(d: &Row) -> Value {
    json!({"id": js::or_null(d, "id"), "key": js::or_null(d, "key"), "title": js::or_null(d, "title"), "state": js::or_null(d, "state")})
}

pub fn public_story(db: &Db, story: &Row) -> Result<Value> {
    let id = js::i(story, "id").unwrap_or(0);
    let epic = match js::i(story, "epic_id").filter(|e| *e != 0) {
        Some(e) => db.get_epic(e)?,
        None => None,
    };
    let parent = match js::i(story, "parent_story_id").filter(|e| *e != 0) {
        Some(p) => db.get_story(p)?,
        None => None,
    };
    let deps = db.dependencies_of(id)?;
    let decisions = db.effective_decisions(id)?;
    let checks = db.list_check_items(id)?;
    let violations = db.open_violations(id)?;
    let standing = decisions.iter().filter(|d| !js::t(d, "superseded_by")).count();
    let mut m = Row::new();
    m.insert("id".into(), js::or_null(story, "id"));
    m.insert("key".into(), js::or_null(story, "key"));
    m.insert("title".into(), js::or_null(story, "title"));
    m.insert("description".into(), or_empty(story, "description"));
    m.insert("body".into(), or_empty(story, "body"));
    m.insert("prompt".into(), or_empty(story, "prompt"));
    m.insert("state".into(), js::or_null(story, "state"));
    m.insert("state_reason".into(), js::or_null(story, "state_reason"));
    m.insert("starred".into(), js::t(story, "starred").into());
    m.insert("keep_alive".into(), js::t(story, "keep_alive").into());
    m.insert("lang".into(), or_empty(story, "lang"));
    m.insert("color".into(), js::or_null(story, "color"));
    m.insert("type".into(), or_empty(story, "type"));
    m.insert("module".into(), or_empty(story, "module"));
    m.insert("epic_key".into(), epic.as_ref().map(|e| js::or_null(e, "key")).unwrap_or(Value::Null));
    m.insert("epic_title".into(), epic.as_ref().map(|e| js::or_null(e, "title")).unwrap_or(Value::Null));
    m.insert("parent_key".into(), parent.as_ref().map(|e| js::or_null(e, "key")).unwrap_or(Value::Null));
    m.insert("project_path".into(), js::or_null(story, "project_path"));
    m.insert("project_name".into(), project_name(js::s(story, "project_path").unwrap_or("")).into());
    m.insert("deps".into(), Value::Array(deps.iter().map(dep_view).collect()));
    m.insert("blocked".into(), deps.iter().any(|d| js::s(d, "state") != Some("Done")).into());
    m.insert("decisions_total".into(), decisions.len().into());
    m.insert("decisions_open".into(), standing.into());
    m.insert("checks_total".into(), checks.len().into());
    m.insert("checks_passed".into(), checks.iter().filter(|c| js::s(c, "state") == Some("pass")).count().into());
    m.insert("violations_open".into(), violations.len().into());
    m.insert("session".into(), session_of(story));
    m.insert("git".into(), Value::Null);
    m.insert("sort_hint".into(), js::or_null(story, "sort_hint"));
    m.insert("created_at".into(), js::or_null(story, "created_at"));
    m.insert("updated_at".into(), js::or_null(story, "updated_at"));
    m.insert("completed_at".into(), js::or_null(story, "completed_at"));
    m.insert("status_since".into(), js::or_null(story, "status_since"));
    m.insert("state_since".into(), js::or_null(story, "state_since"));
    m.insert("next_step".into(), next_step(db, story, Some(standing > 0))?);
    m.insert("action".into(), session_action(story, standing > 0));
    Ok(Value::Object(m))
}

fn top_level(stories: Vec<Row>) -> Vec<Row> {
    stories.into_iter().filter(|s| !js::t(s, "parent_story_id")).collect()
}

/// An epic's progress over its stories: a postponed or discarded one is neither left to do nor
/// done, so it is not counted at all.
fn progress_of(stories: &[Row]) -> Value {
    let counted: Vec<&Row> = stories.iter().filter(|s| !is_parked(js::s(s, "state"))).collect();
    json!({"done": counted.iter().filter(|s| js::s(s, "state") == Some("Done")).count(), "total": counted.len()})
}

fn round_head(rounds: &[Row]) -> Value {
    match rounds.last() {
        Some(r) => json!({"n": js::or_null(r, "n"), "estimated_total": js::or_null(r, "estimated_total")}),
        None => Value::Null,
    }
}

pub fn public_epic(db: &Db, epic: &Row) -> Result<Value> {
    let id = js::i(epic, "id").unwrap_or(0);
    let stories = top_level(db.stories_of_epic(id)?);
    let rounds = db.list_rounds(None, Some(id))?;
    let decisions = db.list_epic_decisions(id)?;
    Ok(json!({
        "id": js::or_null(epic, "id"),
        "key": js::or_null(epic, "key"),
        "title": js::or_null(epic, "title"),
        "body": or_empty(epic, "body"),
        "state": js::or_null(epic, "state"),
        "state_reason": js::or_null(epic, "state_reason"),
        "lang": or_empty(epic, "lang"),
        "project_path": js::or_null(epic, "project_path"),
        "project_name": project_name(js::s(epic, "project_path").unwrap_or("")),
        "sort_hint": js::or_null(epic, "sort_hint"),
        "round": round_head(&rounds),
        "decisions_total": decisions.len(),
        "decisions_open": decisions.iter().filter(|d| !js::t(d, "superseded_by")).count(),
        "progress": progress_of(&stories),
    }))
}

/// `listing(repo, epicKey)`; the caller has already checked the switch.
pub fn listing(db: &Db, repo: &str, epic_key: Option<&Value>) -> Result<Value> {
    let mut epics = vec![];
    for e in db.list_epics(Some(repo))? {
        epics.push(public_epic(db, &e)?);
    }
    let asked = epic_key.map(js::truthy).unwrap_or(false);
    let wanted = if asked { epic_by_key(db, repo, epic_key)? } else { None };
    let rows = if asked {
        match &wanted {
            Some(w) => db.stories_of_epic(js::i(w, "id").unwrap_or(-1))?,
            None => db.stories_of_epic(-1)?,
        }
    } else {
        db.stories_of_project(repo)?
    };
    let mut stories = vec![];
    for s in &rows {
        stories.push(public_story(db, s)?);
    }
    Ok(json!({
        "enabled": true,
        "repo": repo,
        "repo_name": project_name(repo),
        "epic": match &wanted { Some(w) => public_epic(db, w)?, None => Value::Null },
        "epics": epics,
        "stories": stories,
    }))
}

fn round_view(r: &Row) -> Value {
    json!({
        "n": js::or_null(r, "n"),
        "estimated_total": js::or_null(r, "estimated_total"),
        "question": js::or_null(r, "question"),
        "answer": js::or_null(r, "answer"),
        "at": js::or_null(r, "at"),
    })
}

fn decision_view(d: &Row) -> Value {
    json!({
        "id": js::or_null(d, "id"),
        "n": js::or_null(d, "n"),
        "label": js::or_null(d, "label"),
        "owner": js::or_null(d, "owner"),
        "text": js::or_null(d, "text"),
        "source": js::or_null(d, "source"),
        "kind": js::or_null(d, "kind"),
        "theme": js::or_null(d, "theme"),
        "later_key": js::or_null(d, "later_key"),
        "later_state": js::or_null(d, "later_state"),
        "superseded_by": js::or_null(d, "superseded_by"),
        "at": js::or_null(d, "at"),
    })
}

fn runs_of(db: &Db, id: i64) -> Result<Vec<Value>> {
    // (run, at, kept, violated, na)
    let mut runs: Vec<(f64, f64, i64, i64, i64)> = vec![];
    for c in db.list_decision_checks(id)? {
        let run = js::f(&c, "run");
        let at = js::f(&c, "at");
        let i = match runs.iter().position(|r| r.0 == run) {
            Some(i) => i,
            None => {
                runs.push((run, at, 0, 0, 0));
                runs.len() - 1
            }
        };
        match js::s(&c, "verdict") {
            Some("kept") => runs[i].2 += 1,
            Some("violated") => runs[i].3 += 1,
            Some("na") => runs[i].4 += 1,
            _ => {}
        }
        runs[i].1 = runs[i].1.max(at);
    }
    runs.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    Ok(runs
        .into_iter()
        .map(|(run, at, kept, violated, na)| json!({"run": js::num(run), "at": js::num(at), "kept": kept, "violated": violated, "na": na}))
        .collect())
}

pub fn story_view(db: &Db, id: i64) -> Result<Value> {
    let Some(story) = db.get_story(id)? else { return Ok(Value::Null) };
    let epic = match js::i(&story, "epic_id").filter(|e| *e != 0) {
        Some(e) => db.get_epic(e)?,
        None => None,
    };
    let epic_rounds = match &epic {
        Some(e) => db.list_rounds(None, js::i(e, "id"))?.iter().map(round_view).collect(),
        None => vec![],
    };
    let violations: Vec<Value> = db
        .open_violations(id)?
        .iter()
        .map(|v| {
            json!({"decision_id": js::or_null(v, "decision_id"), "label": js::or_null(v, "label"), "text": js::or_null(v, "decision_text"), "evidence": js::or_null(v, "evidence")})
        })
        .collect();
    let log: Vec<Value> = db
        .list_log(id)?
        .iter()
        .map(|l| json!({"at": js::or_null(l, "at"), "session_id": js::or_null(l, "session_id"), "text": js::or_null(l, "text")}))
        .collect();
    Ok(json!({
        "story": public_story(db, &story)?,
        "epic": match &epic { Some(e) => public_epic(db, e)?, None => Value::Null },
        "rounds": db.list_rounds(Some(id), None)?.iter().map(round_view).collect::<Vec<_>>(),
        "decisions": db.effective_decisions(id)?.iter().map(decision_view).collect::<Vec<_>>(),
        "epic_rounds": epic_rounds,
        "checks": db.list_check_items(id)?,
        "runs": runs_of(db, id)?,
        "latest_run": db.latest_run(id)?,
        "violations": violations,
        "blocks": db.dependents_of(id)?.iter().map(dep_view).collect::<Vec<_>>(),
        "plan": or_empty(&story, "plan"),
        "log": log,
        "tickets": db.tickets_of_story(id)?,
        "uat": db.uat_summary(id)?,
        "sessions": db.list_sessions(id)?,
        "session": session_of(&story),
    }))
}

/// How many lines of the Log a brief carries: where the last session got to, not the whole tale.
const BRIEF_LOG: usize = 12;

/// Everything a session needs to start on a story, in one answer and nothing else: what is empty
/// is left out, and so is what only the board draws. A skill reads it once, instead of the list of
/// every story and then the story: each answer is read again by Claude with every step that follows.
pub fn brief(db: &Db, id: i64) -> Result<Value> {
    let whole = story_view(db, id)?;
    let Some(story) = whole["story"].as_object() else { return Ok(Value::Null) };
    let mut out = Map::new();
    let mut put = |k: &str, v: Value| {
        let empty = match &v {
            Value::Null => true,
            Value::String(s) => s.is_empty(),
            Value::Array(a) => a.is_empty(),
            _ => false,
        };
        if !empty {
            out.insert(k.into(), v);
        }
    };
    for k in ["id", "key", "title", "state", "state_reason", "project_path", "body", "prompt"] {
        put(k, story.get(k).cloned().unwrap_or(Value::Null));
    }
    let few = |v: &Value, keys: &[&str]| -> Value {
        Value::Object(keys.iter().filter(|k| !v[**k].is_null() && v[**k] != "").map(|k| (k.to_string(), v[*k].clone())).collect())
    };
    let list = |v: &Value, keys: &[&str]| -> Value { v.as_array().into_iter().flatten().map(|x| few(x, keys)).collect::<Vec<_>>().into() };
    if whole["epic"].is_object() {
        put("epic", few(&whole["epic"], &["id", "key", "title", "state"]));
    }
    put("plan", whole["plan"].clone());
    // The ones still standing: what was superseded binds nobody.
    let standing: Vec<Value> = whole["decisions"].as_array().into_iter().flatten().filter(|d| !js::truthy(&d["superseded_by"])).cloned().collect();
    put("decisions", list(&Value::Array(standing), &["id", "label", "kind", "text", "later_key"]));
    put("rounds", list(&whole["rounds"], &["n", "estimated_total", "question", "answer"]));
    put("waits_on", db.dependencies_of(id)?.iter().map(|d| few(&dep_view(d), &["key", "title", "state"])).collect::<Vec<_>>().into());
    put("checks", list(&whole["checks"], &["id", "n", "text", "state", "evidence"]));
    put("latest_run", whole["latest_run"].clone());
    put("runs", whole["runs"].clone());
    put("violations", list(&whole["violations"], &["decision_id", "label", "text", "evidence"]));
    let log: Vec<Value> = whole["log"].as_array().cloned().unwrap_or_default();
    let from = log.len().saturating_sub(BRIEF_LOG);
    put("log", list(&Value::Array(log[from..].to_vec()), &["at", "text"]));
    if from > 0 {
        put("log_before", from.into());
    }
    put("uat", whole["uat"].clone());
    if whole["session"].is_object() {
        put("session", whole["session"].clone());
    }
    Ok(Value::Object(out))
}

pub fn epic_view(db: &Db, id: i64) -> Result<Value> {
    let Some(epic) = db.get_epic(id)? else { return Ok(Value::Null) };
    let mut stories = vec![];
    for s in db.stories_of_epic(id)? {
        stories.push(public_story(db, &s)?);
    }
    Ok(json!({
        "epic": public_epic(db, &epic)?,
        "rounds": db.list_rounds(None, Some(id))?.iter().map(round_view).collect::<Vec<_>>(),
        "decisions": db.epic_decisions(id)?.iter().map(decision_view).collect::<Vec<_>>(),
        "stories": stories,
    }))
}

pub fn epic_live(db: &Db, id: i64) -> Result<Value> {
    let Some(epic) = db.get_epic(id)? else { return Ok(Value::Null) };
    Ok(json!({
        "state": js::or_null(&epic, "state"),
        "round": round_head(&db.list_rounds(None, Some(id))?),
        "decisions": db.list_epic_decisions(id)?.iter().filter(|d| !js::t(d, "superseded_by")).count(),
        "stories": db.stories_of_epic(id)?.len(),
        "updated_at": js::or_null(&epic, "updated_at"),
    }))
}

pub fn live_view(db: &Db, id: i64) -> Result<Value> {
    let Some(story) = db.get_story(id)? else { return Ok(Value::Null) };
    Ok(json!({
        "state": js::or_null(&story, "state"),
        "round": round_head(&db.list_rounds(Some(id), None)?),
        "decisions": db.effective_decisions(id)?.iter().filter(|d| !js::t(d, "superseded_by")).count(),
        "checks_passed": db.list_check_items(id)?.iter().filter(|c| js::s(c, "state") == Some("pass")).count(),
        "latest_run": db.latest_run(id)?,
        "session": session_of(&story),
        "updated_at": js::or_null(&story, "updated_at"),
    }))
}

// ── The roadmap of a repository ──────────────────────────────────────────────

const TLDR_LIMIT: usize = 200;

/// What follows the word TLDR (or TL;DR) at the start of `s`, any case, or None.
fn after_tldr(s: &str) -> Option<&str> {
    for word in ["tl;dr", "tldr"] {
        if s.get(..word.len()).map(|p| p.eq_ignore_ascii_case(word)).unwrap_or(false) {
            return Some(&s[word.len()..]);
        }
    }
    None
}

fn cut(s: &str) -> String {
    let t = js::trim(s);
    if t.chars().count() <= TLDR_LIMIT {
        return t.to_string();
    }
    let short: String = t.chars().take(TLDR_LIMIT - 1).collect();
    format!("{}…", js::trim_end(&short))
}

/// A story in one line: what a `TLDR:` line says (bold or not), or the line under a `## TLDR`
/// heading, or else the first line of the text that is neither blank nor a heading (a heading
/// says what a part is about, not what the story does).
pub fn tldr(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').map(js::trim).collect();
    let next_line = |from: usize| lines.iter().skip(from).find(|l| !l.is_empty()).map(|l| cut(l));
    for (i, line) in lines.iter().enumerate() {
        if line.starts_with('#') {
            let words = js::trim(line.trim_start_matches('#')).trim_matches(|c: char| c == '*' || c == '_' || c == ':');
            if after_tldr(words) == Some("") {
                if let Some(t) = next_line(i + 1) {
                    return t;
                }
            }
            continue;
        }
        let bare = line.trim_start_matches(|c: char| c == '*' || c == '_');
        let Some(rest) = after_tldr(bare) else { continue };
        let rest = rest.trim_start_matches(|c: char| c == '*' || c == '_');
        let Some(said) = rest.strip_prefix(':') else { continue };
        let said = js::trim(said.trim_start_matches(|c: char| c == '*' || c == '_'));
        if !said.is_empty() {
            return cut(said);
        }
        if let Some(t) = next_line(i + 1) {
            return t;
        }
    }
    lines.iter().find(|l| !l.is_empty() && !l.starts_with('#')).map(|l| cut(l)).or_else(|| next_line(0)).unwrap_or_default()
}

/// The keys of the stories `id` waits on, and whether any of them is not Done yet.
fn waits_on(db: &Db, id: i64) -> Result<(Vec<Value>, bool)> {
    let deps = db.dependencies_of(id)?;
    let blocked = deps.iter().any(|d| js::s(d, "state") != Some("Done"));
    Ok((deps.iter().map(|d| js::or_null(d, "key")).collect(), blocked))
}

/// The stories in an order that never puts one before a story it waits on, and otherwise keeps
/// the order they came in (the board's: `sort_hint`, then id). Only arrows between these stories
/// count. A ring cannot be drawn on the board; if one were there anyway, the first story left goes
/// next rather than none.
fn in_dependency_order(stories: Vec<Row>, edges: &[(i64, i64)]) -> Vec<Row> {
    let ids: Vec<i64> = stories.iter().map(|s| js::i(s, "id").unwrap_or(0)).collect();
    let inside: HashSet<i64> = ids.iter().copied().collect();
    let mut waits: HashMap<i64, Vec<i64>> = HashMap::new();
    for &(a, b) in edges {
        if a != b && inside.contains(&a) && inside.contains(&b) {
            waits.entry(a).or_default().push(b);
        }
    }
    let mut placed: HashSet<i64> = HashSet::new();
    let mut order: Vec<usize> = vec![];
    while order.len() < ids.len() {
        let free = |i: &usize| !placed.contains(&ids[*i]);
        let ready = (0..ids.len())
            .filter(free)
            .find(|i| waits.get(&ids[*i]).map(|w| w.iter().all(|d| placed.contains(d))).unwrap_or(true));
        let Some(i) = ready.or_else(|| (0..ids.len()).find(free)) else { break };
        placed.insert(ids[i]);
        order.push(i);
    }
    let mut slots: Vec<Option<Row>> = stories.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| slots[i].take()).collect()
}

/// The standing decisions of an epic, labelled `K7·D3`, of one kind.
fn standing_of_kind(decisions: &[Row], kind: &str) -> Vec<Row> {
    decisions
        .iter()
        .filter(|d| !js::t(d, "superseded_by") && js::s(d, "kind").unwrap_or("rule") == kind)
        .cloned()
        .collect()
}

fn out_view(d: &Row) -> Value {
    json!({
        "id": js::or_null(d, "id"),
        "label": js::or_null(d, "label"),
        "text": js::or_null(d, "text"),
        "later_key": js::or_null(d, "later_key"),
        "later_state": js::or_null(d, "later_state"),
    })
}

/// What an epic left out, as its standing out decisions say.
fn epic_out(db: &Db, epic_id: i64) -> Result<Vec<Value>> {
    Ok(standing_of_kind(&db.epic_decisions(epic_id)?, "out").iter().map(out_view).collect())
}

/// One stage of the roadmap: an open epic, its stories in the order they can be done, what it
/// leaves out and what it decided about each theme.
fn roadmap_epic(db: &Db, epic: &Row, edges: &[(i64, i64)]) -> Result<Value> {
    let id = js::i(epic, "id").unwrap_or(0);
    let all = top_level(db.stories_of_epic(id)?);
    let progress = progress_of(&all);
    let live: Vec<Row> = all.into_iter().filter(|s| !is_parked(js::s(s, "state"))).collect();
    let mut stories = vec![];
    for s in in_dependency_order(live, edges) {
        let sid = js::i(&s, "id").unwrap_or(0);
        let (deps, blocked) = waits_on(db, sid)?;
        let body = js::str_or_empty(s.get("body"));
        let line = if js::trim(&body).is_empty() { tldr(&js::str_or_empty(s.get("description"))) } else { tldr(&body) };
        // The status of its session, or null when it has never had one.
        let session_status = if js::t(&s, "session_id") { js::or_null(&s, "session_status") } else { Value::Null };
        stories.push(json!({
            "id": sid,
            "key": js::or_null(&s, "key"),
            "title": js::or_null(&s, "title"),
            "tldr": line,
            "state": js::or_null(&s, "state"),
            "deps": deps,
            "blocked": blocked,
            "session_status": session_status,
            "session_alive": js::t(&s, "session_alive"),
        }));
    }
    let decisions = db.epic_decisions(id)?;
    let theme_rows = standing_of_kind(&decisions, "theme");
    let themes: Vec<Value> = THEMES
        .iter()
        .map(|t| {
            let said: Vec<Value> = theme_rows
                .iter()
                .filter(|d| js::s(d, "theme") == Some(*t))
                .map(|d| json!({"label": js::or_null(d, "label"), "text": js::or_null(d, "text")}))
                .collect();
            json!({"theme": t, "decisions": said})
        })
        .collect();
    Ok(json!({
        "id": js::or_null(epic, "id"),
        "key": js::or_null(epic, "key"),
        "title": js::or_null(epic, "title"),
        "why": or_empty(epic, "body"),
        "state": js::or_null(epic, "state"),
        "sort_hint": js::or_null(epic, "sort_hint"),
        "progress": progress,
        "stories": stories,
        "out": standing_of_kind(&decisions, "out").iter().map(out_view).collect::<Vec<_>>(),
        "themes": themes,
    }))
}

/// `GET /api/backlog/roadmap?repo=`: every open epic of a repository in the board's order, and
/// everything in it that was postponed or discarded, with the reason.
pub fn roadmap(db: &Db, repo: &str) -> Result<Value> {
    let edges = db.all_dependencies()?;
    let all_epics = db.list_epics(Some(repo))?;
    let mut epics = vec![];
    let mut out_epics = vec![];
    for e in &all_epics {
        let state = js::s(e, "state");
        if state == Some("Open") {
            epics.push(roadmap_epic(db, e, &edges)?);
        } else if is_parked(state) {
            out_epics.push(json!({
                "id": js::or_null(e, "id"),
                "key": js::or_null(e, "key"),
                "title": js::or_null(e, "title"),
                "state": js::or_null(e, "state"),
                "reason": js::or_null(e, "state_reason"),
            }));
        }
    }
    let mut out_stories = vec![];
    for s in db.stories_of_project(repo)? {
        if !is_parked(js::s(&s, "state")) {
            continue;
        }
        let epic_key = match js::i(&s, "epic_id").filter(|e| *e != 0) {
            Some(e) => match all_epics.iter().find(|x| js::i(x, "id") == Some(e)) {
                Some(x) => js::or_null(x, "key"),
                None => db.get_epic(e)?.map(|x| js::or_null(&x, "key")).unwrap_or(Value::Null),
            },
            None => Value::Null,
        };
        out_stories.push(json!({
            "id": js::or_null(&s, "id"),
            "key": js::or_null(&s, "key"),
            "title": js::or_null(&s, "title"),
            "state": js::or_null(&s, "state"),
            "reason": js::or_null(&s, "state_reason"),
            "epic_key": epic_key,
        }));
    }
    Ok(json!({
        "repo": repo,
        "repo_name": project_name(repo),
        "epics": epics,
        "out": {"epics": out_epics, "stories": out_stories},
    }))
}

fn neighbour(d: &Row) -> Value {
    let path = js::s(d, "project_path").unwrap_or("");
    json!({
        "id": js::or_null(d, "id"),
        "key": js::or_null(d, "key"),
        "title": js::or_null(d, "title"),
        "state": js::or_null(d, "state"),
        "project_path": js::or_null(d, "project_path"),
        "repo_name": project_name(path),
    })
}

/// The key of the story that handed this one over, from its text: the `- From: <repository> ·
/// <key> · session <name>` line of its `## Handover` part. None for a story nobody handed over, or
/// one sent by a session that was on no story.
pub fn handed_by(body: &str) -> Option<String> {
    let mut lines = body.lines().map(str::trim).skip_while(|l| *l != "## Handover").skip(1);
    let from = lines.by_ref().take_while(|l| !l.starts_with("## ")).find_map(|l| l.strip_prefix("- From:"))?;
    // The repository comes first, and may itself be called like a key.
    let key = from.split('·').skip(1).map(str::trim).find(|w| {
        w.strip_prefix('K').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })?;
    Some(key.to_string())
}

/// One end of a handover: the story, and what it is about.
fn handover_end(s: &Row) -> Value {
    let mut v = neighbour(s);
    v["tldr"] = tldr(js::s(s, "body").unwrap_or("")).into();
    v
}

/// Who handed this story over, and the stories it handed over itself, those still open first. Read
/// from the stories' text and not from the arrows: an arrow may be taken away, and one between two
/// repositories is not always a handover.
fn handovers(db: &Db, story: &Row) -> Result<Value> {
    let sid = js::i(story, "id").unwrap_or(0);
    let from = match handed_by(js::s(story, "body").unwrap_or("")) {
        Some(key) => story_anywhere(db, Some(&key.into()))?.filter(|s| js::i(s, "id") != Some(sid)),
        None => None,
    };
    let mine = js::s(story, "key").unwrap_or("");
    let mut to: Vec<Row> = db.handed_over()?;
    to.retain(|s| js::i(s, "id") != Some(sid) && handed_by(js::s(s, "body").unwrap_or("")).as_deref() == Some(mine));
    to.sort_by_key(|s| js::s(s, "state") == Some("Done") || is_parked(js::s(s, "state")));
    Ok(json!({
        "from": from.as_ref().map(handover_end),
        "to": to.iter().map(handover_end).collect::<Vec<_>>(),
    }))
}

/// `GET /api/backlog/story/:id/whereabouts`: where a story sits — its epic and how far that has
/// got, the stories it waits on and the ones waiting on it (in any repository), who handed it over
/// and what it handed over, and what its epic left out.
pub fn whereabouts(db: &Db, id: i64) -> Result<Value> {
    let Some(story) = db.get_story(id)? else { return Ok(Value::Null) };
    let sid = js::i(&story, "id").unwrap_or(id);
    let epic = match js::i(&story, "epic_id").filter(|e| *e != 0) {
        Some(e) => db.get_epic(e)?,
        None => None,
    };
    let (its_epic, out) = match &epic {
        Some(e) => {
            let eid = js::i(e, "id").unwrap_or(0);
            let view = json!({
                "id": eid,
                "key": js::or_null(e, "key"),
                "title": js::or_null(e, "title"),
                "why": or_empty(e, "body"),
                "state": js::or_null(e, "state"),
                "progress": progress_of(&top_level(db.stories_of_epic(eid)?)),
            });
            (view, epic_out(db, eid)?)
        }
        None => (Value::Null, vec![]),
    };
    let path = js::s(&story, "project_path").unwrap_or("");
    Ok(json!({
        "story": {
            "id": sid,
            "key": js::or_null(&story, "key"),
            "title": js::or_null(&story, "title"),
            "state": js::or_null(&story, "state"),
            "state_reason": js::or_null(&story, "state_reason"),
            "project_path": js::or_null(&story, "project_path"),
        },
        "repo_name": project_name(path),
        "epic": its_epic,
        "before": db.dependencies_of(sid)?.iter().map(neighbour).collect::<Vec<_>>(),
        "after": db.dependents_of(sid)?.iter().map(neighbour).collect::<Vec<_>>(),
        "handovers": handovers(db, &story)?,
        "out": out,
        "uat": db.uat_summary(sid)?,
    }))
}

// ── What to do now ───────────────────────────────────────────────────────────

/// `nextStep(story, {decided})`.
/// The k0 action that moves the story on, offered inside its own session whatever the session is
/// doing: `k0-discuss` before anything is decided, `k0-plan` once something is, `k0-work` once it
/// is planned (with Ultrawork beside it). None while it is worked on, checked, done or put aside.
pub fn session_action(story: &Row, decided: bool) -> Value {
    match js::s(story, "state").unwrap_or("") {
        "Backlog" if decided => "k0-plan".into(),
        "Backlog" => "k0-discuss".into(),
        "Discussed" => "k0-plan".into(),
        "Planned" => "k0-work".into(),
        _ => Value::Null,
    }
}

pub fn next_step(db: &Db, story: &Row, decided: Option<bool>) -> Result<Value> {
    if js::t(story, "session_alive") {
        return Ok(Value::Null);
    }
    let state = js::s(story, "state").unwrap_or("");
    if state == "Done" || state == "Review" || is_parked(Some(state)) {
        return Ok(Value::Null);
    }
    if js::t(story, "session_id") {
        return Ok(json!({"command": null, "label": "Resume", "action": "resume", "why": "Its terminal was closed. This picks the conversation up where it was."}));
    }
    Ok(match state {
        "Working" => Value::Null,
        "Planned" => json!({"command": "k0-work", "label": "Work", "why": "It has a plan and nothing has started it."}),
        "Discussed" => json!({"command": "k0-plan", "label": "Plan", "why": "It has been discussed and has no plan yet."}),
        "Backlog" => {
            let decided = match decided {
                Some(d) => d,
                None => db.effective_decisions(js::i(story, "id").unwrap_or(0))?.iter().any(|d| !js::t(d, "superseded_by")),
            };
            if decided {
                json!({"command": "k0-plan", "label": "Plan", "why": "Something has already been decided about it."})
            } else {
                json!({"command": "k0-discuss", "label": "Discuss", "why": "Nothing has been decided about it yet."})
            }
        }
        _ => Value::Null,
    })
}

/// `k0-ultracode` is Ultrawork's old name: a session that still says it is taken as Ultrawork.
pub const COMMANDS: [&str; 12] = [
    "k0-story", "k0-epic", "k0-discuss", "k0-split", "k0-plan", "k0-work", "k0-ultrawork", "k0-ultracode", "k0-verify", "k0-next",
    "k0-order", "k0-uat",
];

/// `commandPrompt(raw, key)`: `(prompt, name)` or the refusal.
pub fn command_prompt(raw: Option<&Value>, key: Option<&str>) -> std::result::Result<(String, String), String> {
    let s = js::str_or_empty(raw);
    let name = js::trim(&s).trim_start_matches('/').to_string();
    if !COMMANDS.contains(&name.as_str()) {
        let list = COMMANDS.iter().map(|c| format!("/{c}")).collect::<Vec<_>>().join(", ");
        return Err(format!("k0 does not start \"{name}\". The commands it can start are {list}."));
    }
    let prompt = match key {
        Some(k) if !k.is_empty() => format!("/{name} {k}"),
        _ => format!("/{name}"),
    };
    Ok((prompt, name))
}

pub const PERMISSION_MODES: [&str; 2] = ["plan", "bypassPermissions"];

pub fn permission_mode(raw: Option<&Value>) -> std::result::Result<String, String> {
    match raw {
        None | Some(Value::Null) => Ok("plan".into()),
        Some(Value::String(s)) if s.is_empty() => Ok("plan".into()),
        Some(Value::String(s)) if PERMISSION_MODES.contains(&s.as_str()) => Ok(s.clone()),
        Some(v) => Err(format!("A session can begin in {}, not \"{}\".", PERMISSION_MODES.join(" or "), js::to_string(v))),
    }
}

fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12].iter().zip(&parts).all(|(n, p)| p.len() == *n && p.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub enum Attach {
    Yes { session_id: String, command: String, already: bool },
    No(u16, String),
}

/// `attachRequest(storyId, body)`.
pub fn attach_request(db: &Db, story_id: i64, body: &Row) -> Result<Attach> {
    let raw = js::str_or_empty(body.get("session_id"));
    let session_id = js::trim(&raw).to_string();
    if !is_uuid(&session_id) {
        return Ok(Attach::No(400, "session_id has to be the id of a Claude Code session.".into()));
    }
    // Any command a session was started with is taken, not only the ten k0 starts itself: K0 Desk
    // opens sessions for any skill (`/branch-commit-push`, `/k0-plan K42`) and tells k0 which. The
    // name is the first word without its slash. Old k0 refused anything but its own ten; a bare word
    // that is not one of them (no slash) and a missing command are still refused the way it did.
    let raw_cmd = js::str_or_empty(body.get("command"));
    let first = js::trim(&raw_cmd).split_whitespace().next().unwrap_or("").trim_start_matches('/').to_string();
    let slashed = js::trim(&raw_cmd).starts_with('/');
    let (_, command) = if first.is_empty() || !slashed {
        match command_prompt(body.get("command"), None) {
            Ok(x) => x,
            Err(e) => return Ok(Attach::No(400, e)),
        }
    } else {
        (format!("/{first}"), first)
    };
    let current = db.current_session(story_id)?;
    if current.as_ref().and_then(|c| js::s(c, "session_id")) == Some(session_id.as_str()) {
        return Ok(Attach::Yes { session_id, command, already: true });
    }
    if let Some(holder) = db.story_of_session(&session_id)? {
        if holder != story_id && db.current_session(holder)?.as_ref().and_then(|c| js::s(c, "session_id")) == Some(session_id.as_str()) {
            let key = db.get_story(holder)?.and_then(|s| js::s(&s, "key").map(String::from)).unwrap_or("another story".into());
            return Ok(Attach::No(409, format!("That session is already on {key}.")));
        }
    }
    Ok(Attach::Yes { session_id, command, already: false })
}

const READINESS: [&str; 3] = ["Planned", "Discussed", "Backlog"];

fn days_since(at: f64) -> i64 {
    let at = if at.is_nan() { 0.0 } else { at };
    ((js::now() as f64 - at) / 86_400_000.0).floor() as i64
}

/// `next(repo)`; the caller has already checked the switch.
pub fn next(db: &Db, repo: &str) -> Result<Value> {
    // Put aside on purpose is not open: a postponed or discarded story is never the next thing.
    let all: Vec<Row> = db
        .stories_of_project(repo)?
        .into_iter()
        .filter(|s| js::s(s, "state") != Some("Done") && !is_parked(js::s(s, "state")))
        .collect();
    if all.is_empty() {
        return Ok(json!({"enabled": true, "story": null, "waiting_for": [], "blocked": [], "why": format!("There is nothing open in {}.", project_name(repo))}));
    }
    let split: HashSet<i64> = all.iter().filter_map(|s| js::i(s, "parent_story_id")).filter(|p| *p != 0).collect();
    struct C {
        story: Row,
        waiting: Vec<Row>,
        alive: bool,
        review: bool,
        pieces: bool,
    }
    let mut scored = vec![];
    for s in all {
        let id = js::i(&s, "id").unwrap_or(0);
        let waiting: Vec<Row> = db.dependencies_of(id)?.into_iter().filter(|d| js::s(d, "state") != Some("Done")).collect();
        scored.push(C {
            alive: js::t(&s, "session_alive"),
            review: js::s(&s, "state") == Some("Review"),
            pieces: split.contains(&id),
            waiting,
            story: s,
        });
    }
    let rank = |c: &C| -> [f64; 9] {
        let r = READINESS.iter().position(|x| Some(*x) == js::s(&c.story, "state")).unwrap_or(READINESS.len());
        let since = match c.story.get("status_since") {
            Some(v) if !v.is_null() => v.as_f64().unwrap_or(0.0),
            _ => 0.0,
        };
        [
            if c.alive { 0.0 } else { 1.0 },
            if c.review { 0.0 } else { 1.0 },
            if c.review { since } else { 0.0 },
            if c.pieces { 1.0 } else { 0.0 },
            if c.waiting.is_empty() { 0.0 } else { 1.0 },
            if js::t(&c.story, "starred") { 0.0 } else { 1.0 },
            r as f64,
            js::f(&c.story, "sort_hint"),
            js::f(&c.story, "id"),
        ]
    };
    scored.sort_by(|a, b| {
        let (x, y) = (rank(a), rank(b));
        for i in 0..x.len() {
            if x[i] != y[i] {
                return if x[i] < y[i] { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
            }
        }
        std::cmp::Ordering::Equal
    });
    let pick = &scored[0];
    let key = js::s(&pick.story, "key").unwrap_or("").to_string();
    let why = if pick.alive {
        format!("{key} has a session running: finish that before starting anything else.")
    } else if pick.review {
        let days = days_since(js::f(&pick.story, "status_since"));
        let sitting = if days >= 1 { format!(" and has been for {days} {}", if days == 1 { "day" } else { "days" }) } else { String::new() };
        format!("{key} is in Review{sitting} — one counter-check from done.")
    } else if !pick.waiting.is_empty() {
        let names = pick.waiting.iter().map(|d| js::s(d, "key").unwrap_or("")).collect::<Vec<_>>().join(", ");
        format!("Everything open here is waiting on something. {key} is the best of them, and it waits on {names}.")
    } else if js::t(&pick.story, "starred") {
        format!("{key} is starred, and nothing it depends on is outstanding.")
    } else if js::s(&pick.story, "state") == Some("Planned") {
        format!("{key} is planned and unblocked: it can be started now.")
    } else if js::s(&pick.story, "state") == Some("Discussed") {
        format!("{key} has been discussed and is waiting for a plan.")
    } else {
        format!("{key} is next in the order you put the board in, and nothing is blocking it.")
    };
    Ok(json!({
        "enabled": true,
        "story": public_story(db, &pick.story)?,
        "why": why,
        "waiting_for": pick.waiting.iter().map(|d| json!({"key": js::or_null(d, "key"), "title": js::or_null(d, "title"), "state": js::or_null(d, "state")})).collect::<Vec<_>>(),
        "blocked": scored.iter().filter(|c| !c.waiting.is_empty()).map(|c| json!({"key": js::or_null(&c.story, "key"), "title": js::or_null(&c.story, "title")})).collect::<Vec<_>>(),
    }))
}

// ── Moving a story to Done ───────────────────────────────────────────────────

pub fn verification(db: &Db, id: i64, code_changed_at: f64) -> Result<&'static str> {
    let standing: Vec<Row> = db.effective_decisions(id)?.into_iter().filter(|d| !js::t(d, "superseded_by")).collect();
    let checks = db.list_decision_checks(id)?;
    let checked = checks.iter().map(|c| js::f(c, "at")).fold(0.0, f64::max);
    let changed = standing.iter().map(|d| js::f(d, "at")).fold(code_changed_at, f64::max);
    Ok(check_state(standing.len(), checks.len(), checked, changed))
}

/// `mayFinish(id)` as JSON: `{ok, why, violations, closed_since}`.
pub fn may_finish(db: &Db, id: i64) -> Result<Value> {
    let open = db.open_violations(id)?;
    if open.is_empty() {
        return Ok(json!({"ok": true, "why": null, "violations": [], "closed_since": []}));
    }
    let run = open.iter().map(|v| js::f(v, "run")).fold(f64::NEG_INFINITY, f64::max);
    let at = open.iter().map(|v| { let a = js::f(v, "at"); if a.is_nan() { 0.0 } else { a } }).fold(f64::NEG_INFINITY, f64::max);
    let since = db.dependencies_finished_since(id, at)?;
    let finished = if since.is_empty() {
        String::new()
    } else {
        format!(
            " Since then {} {} been finished: if that is what it was waiting for, run the counter-check again.",
            since.iter().map(|s| format!("{} {}", js::s(s, "key").unwrap_or(""), js::to_string(&js::or_null(s, "title")))).collect::<Vec<_>>().join(", "),
            if since.len() == 1 { "has" } else { "have" }
        )
    };
    let n = if open.len() == 1 { "a decision".to_string() } else { format!("{} decisions", open.len()) };
    Ok(json!({
        "ok": false,
        "why": format!(
            "Held back by the counter-check, not by anything it waits on: run {} found {n} broken, and nothing has answered it since. Put it right and run the counter-check again, or supersede the decision if it is the decision that was wrong.{finished}",
            js::number_text(run)
        ),
        "violations": open.iter().map(|v| json!({"decision_id": js::or_null(v, "decision_id"), "label": js::or_null(v, "label"), "text": js::or_null(v, "decision_text")})).collect::<Vec<_>>(),
        "closed_since": since.iter().map(|s| json!({"key": js::or_null(s, "key"), "title": js::or_null(s, "title")})).collect::<Vec<_>>(),
    }))
}

pub fn row_of(v: Value) -> Row {
    obj(v)
}

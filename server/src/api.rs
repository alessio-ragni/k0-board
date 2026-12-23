//! The router: `api()`, `backlogApi()` and the board of `~/k0/server/index.js`, in the same order,
//! so a request that matched one branch there matches the same branch here.

use crate::App;
use crate::http::{Reply, Req};
use crate::services::{self, cloud, git, machine, mode, platform, servers, update, watcher};
use crate::tick;
use k0_core::backlog::{self, Attach, Link};
use k0_core::db::NewStory;
use k0_core::js::{self, Row};
use k0_core::projects::{locale_compare, on_disk, project_name};
use k0_core::{Db, journal, mirror, names};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub type Res = Result<Reply, String>;

pub fn send(code: u16, v: Value) -> Res {
    Ok(Reply::json(code, &v))
}

pub fn not_yet() -> Res {
    let (code, v) = services::not_yet();
    send(code, v)
}

/// `wrote(res, body, note)`: the answer, with the mirror's sentence when the copy failed.
pub fn wrote(body: Value, note: Option<String>) -> Res {
    match (body, note) {
        (Value::Object(mut m), Some(n)) => {
            m.insert("mirror".into(), n.into());
            send(200, Value::Object(m))
        }
        (b, _) => send(200, b),
    }
}

pub fn e(err: k0_core::Error) -> String {
    err.0
}

/// The `repo` an attaching session sent — the folder it works in — as the repository it belongs
/// to: a worktree counts as the repository it came from. `None` when it sent none, or the folder
/// is not there.
fn attach_repo(app: &App, body: &Row) -> Option<String> {
    let raw = js::s(body, "repo").map(js::trim).filter(|r| !r.is_empty())?.trim_end_matches('/').to_string();
    if !std::path::Path::new(&raw).is_dir() {
        return None;
    }
    services::sessions::repo_of(&raw, &mut Default::default(), &app.cfg.home)
}

fn row_or_null(r: Option<Row>) -> Value {
    r.map(Value::Object).unwrap_or(Value::Null)
}

/// The request's body as JavaScript reads properties off it. `null` throws when touched.
pub fn body_obj(v: &Value, first: &str) -> Result<Row, String> {
    match v {
        Value::Object(m) => Ok(m.clone()),
        Value::Null => Err(format!("Cannot read properties of null (reading '{first}')")),
        _ => Ok(Row::new()),
    }
}

/// `'completed' in body ? !!body.completed : false`.
fn closing(body: &Row) -> bool {
    body.get("completed").map(js::truthy).unwrap_or(false)
}

/// `!x?.trim()` for a title: `Ok(Some(trimmed))`, `Ok(None)` for a missing or blank one, and the
/// TypeError a value that is not a string throws.
/// A title in the body, put the way every title is kept (`Fix-The-Login`, six words at most):
/// `Err` holds the 400 that says why it cannot be.
fn fix_title(body: &mut Row) -> Result<(), Reply> {
    let Some(Value::String(raw)) = body.get("title") else { return Ok(()) };
    if js::trim(raw).is_empty() {
        return Ok(());
    }
    match names::story_title(raw) {
        Ok(t) => {
            body.insert("title".into(), t.into());
            Ok(())
        }
        Err(why) => Err(Reply::json(400, &json!({"error": why}))),
    }
}

fn title_of(body: &Row, name: &str) -> Result<Option<String>, String> {
    match body.get("title") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let t = js::trim(s);
            Ok(if t.is_empty() { None } else { Some(t.to_string()) })
        }
        Some(_) => Err(format!("{name}.title?.trim is not a function")),
    }
}

fn new_story(app: &App, body: &Row, title: String, project_path: String) -> NewStory {
    let pick = |k: &str| body.get(k).cloned();
    NewStory {
        title: title.into(),
        description: pick("description"),
        project_path,
        prompt: pick("prompt"),
        body: pick("body"),
        color: pick("color"),
        lang: pick("lang"),
        kind: pick("type"),
        module: pick("module"),
        cloud_key: cloud::next_key(app),
        ..Default::default()
    }
}

pub fn mirror_story(app: &App, db: &Db, id: i64) -> Option<String> {
    mirror::write_story(db, app.backlog_on(), id)
}

pub fn mirror_epic(app: &App, db: &Db, id: i64) -> Option<String> {
    mirror::write_epic(db, app.backlog_on(), id)
}

/// A story and everything split out of it, parents first.
fn family(db: &Db, story: Row, seen: &mut HashSet<i64>) -> Result<Vec<Row>, String> {
    let id = js::i(&story, "id").unwrap_or(0);
    if !seen.insert(id) {
        return Ok(vec![]);
    }
    let mut out = vec![story];
    for child in db.child_stories(id).map_err(e)? {
        out.extend(family(db, child, seen)?);
    }
    Ok(out)
}

/// Deleting a story from either door: its tasks and their files go with it.
fn delete_story(app: &App, db: &Db, story: Row) -> Res {
    let id = js::i(&story, "id").unwrap_or(0);
    let going = family(db, story, &mut HashSet::new())?;
    for s in &going {
        if let Some(sid) = js::s(s, "session_id").filter(|x| !x.is_empty()) {
            watcher::forget_session(app, sid);
        }
    }
    db.delete_story(id).map_err(e)?;
    services::names::forget(app, id);
    let gone = going
        .iter()
        .map(|s| mirror::remove_story(js::s(s, "key").unwrap_or(""), js::s(s, "project_path").unwrap_or("")))
        .find(|n| n.is_some())
        .flatten();
    let mut epics = vec![];
    for s in &going {
        if let Some(ep) = js::i(s, "epic_id").filter(|x| *x != 0) {
            if !epics.contains(&ep) {
                epics.push(ep);
            }
        }
    }
    let counted = epics.iter().map(|ep| mirror_epic(app, db, *ep)).find(|n| n.is_some()).flatten();
    wrote(json!({"ok": true}), gone.or(counted))
}

// ── The board ────────────────────────────────────────────────────────────────

const ORDER: [&str; 5] = ["ASK", "PLANNED", "IDLE", "WORKING", "PLANNING"];

/// `attention(all)`: `(urgent, waiting)`.
pub fn attention(all: &[Row]) -> (Value, Vec<Row>) {
    let live: Vec<&Row> = all
        .iter()
        .filter(|s| js::t(s, "session_id") && js::t(s, "session_alive") && !js::t(s, "completed_at"))
        .collect();
    let idx = |s: &Row| ORDER.iter().position(|o| Some(*o) == js::s(s, "status")).map(|i| i as i64).unwrap_or(-1);
    let since = |s: &Row| match s.get("status_since") {
        Some(v) if !v.is_null() => v.as_f64().unwrap_or(0.0),
        _ => 0.0,
    };
    let mut waiting: Vec<Row> = live
        .iter()
        .filter(|s| matches!(js::s(s, "status"), Some("ASK") | Some("PLANNED") | Some("IDLE")))
        .map(|s| (*s).clone())
        .collect();
    waiting
        .sort_by(|a, b| idx(a).cmp(&idx(b)).then(since(a).partial_cmp(&since(b)).unwrap_or(std::cmp::Ordering::Equal)));
    let busy = live.iter().find(|s| matches!(js::s(s, "status"), Some("WORKING") | Some("PLANNING")));
    let urgent = waiting
        .first()
        .map(|s| js::or_null(s, "status"))
        .or_else(|| busy.map(|s| js::or_null(s, "status")))
        .unwrap_or(Value::Null);
    (urgent, waiting)
}

fn board_story(
    app: &App,
    db: &Db,
    s: &Row,
    on: bool,
    decided: &HashSet<i64>,
    deps: &std::collections::HashMap<i64, Vec<Row>>,
    epics: &[Row],
) -> Result<Value, String> {
    let id = js::i(s, "id").unwrap_or(0);
    let mut m = Map::new();
    for k in [
        "id",
        "key",
        "title",
        "description",
        "prompt",
        "status",
        "state",
        "state_reason",
        "starred",
        "keep_alive",
        "type",
        "module",
        "sort_hint",
        "parent_story_id",
        "project_path",
    ] {
        m.insert(k.into(), js::or_null(s, k));
    }
    m.insert("project_name".into(), project_name(js::s(s, "project_path").unwrap_or("")).into());
    for k in ["work_path", "session_id", "session_alive", "auto_closed"] {
        m.insert(k.into(), js::or_null(s, k));
    }
    m.insert("close_asked".into(), js::t(s, "close_asked_at").into());
    m.insert("close_asked_by".into(), js::or_null(s, "close_asked_by"));
    m.insert("opened_with".into(), js::or_null(s, "opened_with"));
    for k in ["completed_at", "created_at", "updated_at", "status_since"] {
        m.insert(k.into(), js::or_null(s, k));
    }
    m.insert("git".into(), git::story_git(app, s));
    if on {
        let epic = js::i(s, "epic_id").and_then(|eid| epics.iter().find(|e| js::i(e, "id") == Some(eid)));
        let d = deps.get(&id).cloned().unwrap_or_default();
        m.insert("epic_key".into(), epic.map(|e| js::or_null(e, "key")).unwrap_or(Value::Null));
        m.insert("epic_title".into(), epic.map(|e| js::or_null(e, "title")).unwrap_or(Value::Null));
        m.insert("deps".into(), Value::Array(d.iter().cloned().map(Value::Object).collect()));
        m.insert("blocked".into(), d.iter().any(|x| js::s(x, "state") != Some("Done")).into());
        m.insert("next_step".into(), backlog::next_step(db, s, Some(decided.contains(&id))).map_err(e)?);
        m.insert("action".into(), backlog::session_action(s, decided.contains(&id)));
    }
    Ok(Value::Object(m))
}

fn board(app: &App, db: &Db, since: Option<&str>) -> Res {
    machine::touch(app);
    *app.pace.last_board.lock().unwrap() = js::now();
    tick::wake(app, tick::BUSY);
    let live = tick::live_sessions(app);
    let on = app.backlog_on();
    let all = db.list_stories().map_err(e)?;
    let all_epics = if on { db.list_epics(None).map_err(e)? } else { vec![] };
    let decided = if on { db.decided_stories().map_err(e)? } else { HashSet::new() };
    let deps = if on { db.dependencies_by_story().map_err(e)? } else { Default::default() };
    let rows = on_disk(all);
    let mut stories = vec![];
    for s in &rows {
        stories.push(board_story(app, db, s, on, &decided, &deps, &all_epics)?);
    }
    let mut loads = Map::new();
    for r in &rows {
        let pid = js::s(r, "session_id").and_then(|sid| live.get(sid)).and_then(|l| l.pid);
        if let Some(l) = machine::load_of(app, pid) {
            loads.insert(js::i(r, "id").unwrap_or(0).to_string(), l);
        }
    }
    let mut paths: Vec<String> = vec![];
    for s in &stories {
        let p = s["project_path"].as_str().unwrap_or("").to_string();
        if !paths.contains(&p) {
            paths.push(p);
        }
    }
    servers::touch(app, &paths);
    let labels = services::sync::labels_by_repo(app, db);
    let labels_of = |p: &str| labels.get(p).cloned().unwrap_or_default();
    let mut columns: Vec<(String, Value)> = paths
        .iter()
        .map(|p| (project_name(p), json!({"path": p, "name": project_name(p), "git": git::state_of(app, p), "server": servers::state_of(app, db, p), "modules": labels_of(p).modules, "types": labels_of(p).types()})))
        .collect();
    columns.sort_by(|a, b| locale_compare(&a.0, &b.0));
    let projects: Vec<Value> = app
        .projects
        .list(db)
        .map_err(e)?
        .into_iter()
        .filter(|p| p.known)
        .map(|p| {
            let mut m = p.to_json();
            m.insert("git".into(), git::state_of(app, &p.path));
            let labels = labels_of(p.path.as_str());
            m.insert("modules".into(), json!(labels.modules));
            m.insert("types".into(), json!(labels.types()));
            Value::Object(m)
        })
        .collect();
    let mut epics = vec![];
    for ep in on_disk(all_epics) {
        if let Value::Object(mut m) = backlog::public_epic(db, &ep).map_err(e)? {
            m.shift_remove("body");
            m.shift_remove("lang");
            epics.push(Value::Object(m));
        }
    }
    let settled = json!({
        "columns": columns.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
        "stories": stories,
        "projects": projects,
        "closeIdleAfterHours": js::num(app.settings.read().close_idle_terminals_after_hours),
        "platform": platform::report(app),
        "update": update::board_part(app, db),
        "backlog": on,
        "epics": epics,
        "types": db.all_types().map_err(e)?,
    });
    let stamp = {
        let mut h = sha1_smol::Sha1::new();
        h.update(js::stringify(&settled).as_bytes());
        base64url(&h.digest().bytes())
    };
    let on_board: HashSet<String> = stories.iter().filter_map(|s| s["session_id"].as_str().map(String::from)).collect();
    let outside = live.keys().filter(|k| !on_board.contains(*k)).count();
    let pids: Vec<i64> = live.values().filter_map(|s| s.pid).collect();
    let mut mach = machine::overview(app, &pids);
    mach.insert("alive".into(), live.len().into());
    mach.insert("outside".into(), outside.into());
    let mut k0 = machine::own(app);
    k0.insert("pace".into(), (*app.pace.pace.lock().unwrap()).into());
    k0.insert("git".into(), git::recent(app));
    k0.insert("sql".into(), json!({"kept": 0, "compiled": 0}));
    let board_rows: Vec<Row> = stories.iter().filter_map(|s| s.as_object().cloned()).collect();
    let living = json!({
        "loads": loads,
        "machine": mach,
        "k0": k0,
        "urgent": attention(&board_rows).0,
        "mode": mode::current(app, db),
        "lid": mode::lid(app),
        "reason": mode::reason(app, db),
        "now": js::now(),
    });
    let mut out = Map::new();
    if since.filter(|s| !s.is_empty()) == Some(stamp.as_str()) {
        out.insert("same".into(), true.into());
        out.insert("stamp".into(), stamp.into());
    } else {
        if let Value::Object(s) = settled {
            out.extend(s);
        }
        out.insert("stamp".into(), stamp.into());
    }
    if let Value::Object(l) = living {
        out.extend(l);
    }
    send(200, Value::Object(out))
}

fn base64url(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn status(app: &App, db: &Db) -> Res {
    let all = on_disk(db.list_stories().map_err(e)?);
    let (urgent, waiting) = attention(&all);
    let waiting: Vec<Value> = waiting
        .iter()
        .map(|c| {
            json!({
                "id": js::or_null(c, "id"),
                "title": js::or_null(c, "title"),
                "project": project_name(js::s(c, "project_path").unwrap_or("")),
                "status": js::or_null(c, "status"),
                "window": js::or_null(c, "terminal_window_id"),
            })
        })
        .collect();
    send(200, json!({"urgent": urgent, "waiting": waiting, "mode": mode::current(app, db), "engine": "rust"}))
}

// ── the relay ────────────────────────────────────────────────────────────────

/// What an app connected to k0 may ask of a session's Claude (see `relay.rs`).
pub const RELAY_OPS: [&str; 9] =
    ["say", "answer", "approve", "reject", "approve_plan", "stop", "mode", "model", "effort"];

/// `POST /api/session/:id/send`: carried out by k0 on the session's tab, opened and woken first
/// if there is none. Answered once k0 has done it, or with why it could not.
fn session_send(app: &App, session: &str, body: &Value) -> Res {
    let op = &body["op"];
    let kind = op["op"].as_str().unwrap_or_default();
    if session.is_empty() || !RELAY_OPS.contains(&kind) {
        return send(400, json!({"ok": false, "error": format!("Nothing k0 can do with “{kind}”")}));
    }
    on_the_tab(app, session, body)
}

/// Has the k0 app do `body.op` on the session's tab.
pub(crate) fn on_the_tab(app: &App, session: &str, body: &Value) -> Res {
    let op = &body["op"];
    if !app.desk.connected() {
        return send(503, json!({"ok": false, "error": "k0 is not open on this computer"}));
    }
    let mut payload = Map::new();
    payload.insert("session".into(), session.into());
    payload.insert("op".into(), op.clone());
    for key in ["cwd", "name", "story"] {
        if !body[key].is_null() {
            payload.insert(key.into(), body[key].clone());
        }
    }
    let out = app.desk.order("relay", payload, std::time::Duration::from_secs(30));
    if out["ok"] == true {
        // The tab may have been opened just now: the board has to know it is there, or closing
        // the story from the board would not find it.
        let db = app.db.lock().unwrap();
        if let Ok(Some(story)) = db.story_of_session(session) {
            let window = db.get_session_by_claude_id(session).ok().flatten();
            let empty = window.as_ref().is_none_or(|w| !js::t(w, "terminal_window_id"));
            if empty {
                let _ = db.set_terminal_window(story, Some(&crate::desk::handle_for(session)));
            }
        }
    }
    send(if out["ok"] == true { 200 } else { 502 }, out)
}

// ── api() ────────────────────────────────────────────────────────────────────

pub fn api(app: &App, req: &Req) -> Reply {
    match route(app, req) {
        Ok(r) => r,
        Err(msg) => {
            // The route and nothing after it: what follows is somebody's story or folder.
            let what = req.path.split('/').nth(2).unwrap_or("");
            journal::note_in(&app.cfg.k0_home, "k0 answered with an error", &format!("{} /api/{what}", req.method));
            Reply::json(500, &json!({"error": msg}))
        }
    }
}

fn route(app: &App, req: &Req) -> Res {
    let seg: Vec<&str> = req.path.split('/').filter(|s| !s.is_empty()).collect();
    let named = seg.get(1).copied();
    let id_raw = seg.get(2).copied();
    let action = seg.get(3).copied();
    let id = id_raw.map(js::str_to_number).unwrap_or(f64::NAN);
    let has_id = !id.is_nan() && id != 0.0;
    let resource = if named == Some("card") { Some("story") } else { named };
    let m = req.method.as_str();
    let get = m == "GET";
    let post = m == "POST";

    if resource == Some("board") && get {
        let db = app.db.lock().unwrap();
        return board(app, &db, req.param("since"));
    }
    if resource == Some("status") && get {
        return status(app, &app.db.lock().unwrap());
    }
    if resource == Some("desk") {
        if id_raw == Some("next") && get {
            let orders = app.desk.next(req.param("wait"));
            return send(200, json!({"orders": orders}));
        }
        if id_raw == Some("answer") && post {
            return send(200, app.desk.answer(&req.body()?));
        }
        if id_raw == Some("report") && post {
            return send(200, app.desk.report(&req.body()?));
        }
        if id_raw.is_none() && get {
            return send(
                200,
                json!({"enabled": app.settings.read().terminal == "k0-desk", "connected": app.desk.connected()}),
            );
        }
        return send(404, json!({"error": "Not found"}));
    }
    if resource == Some("cloud") {
        return services::cloud::api(app, req, id_raw);
    }
    if resource == Some("dictate") {
        return services::dictate::api(app, req, &seg);
    }
    if resource == Some("projects") && get {
        let db = app.db.lock().unwrap();
        let list: Vec<Value> = app.projects.list(&db).map_err(e)?.iter().map(|p| Value::Object(p.to_json())).collect();
        return send(200, Value::Array(list));
    }
    if resource == Some("setup") && id_raw.is_none() && (get || post) {
        return services::setup::api(app, req);
    }
    if resource == Some("report") && id_raw.is_none() && (get || post) {
        return services::report::api(app, req);
    }
    if resource == Some("spaces") && id_raw.is_none() && get {
        return send(200, services::sync::spaces(app).map_err(e)?);
    }
    if resource == Some("tickets") {
        return services::tickets::api(app, req, &seg);
    }
    if resource == Some("changelog") && ((id_raw.is_none() && get) || (id_raw == Some("write") && (post || get))) {
        return services::changelog::api(app, req, id_raw);
    }
    if resource == Some("usage") && get {
        return services::usage::api(app, req);
    }
    if resource == Some("whatsnew")
        && ((id_raw.is_none() && get) || (id_raw == Some("write") && (get || post)) || (id_raw == Some("seen") && post))
    {
        return services::update::api(app, req, "whatsnew", id_raw);
    }
    if resource == Some("update") && id_raw == Some("check") && post {
        return services::update::api(app, req, "update", id_raw);
    }
    if resource == Some("projects") && id_raw == Some("close-terminals") && post {
        return services::launcher::close_terminals_api(app, req);
    }
    if resource == Some("mobile") {
        return crate::mobile::local_api(app, req, &seg);
    }
    if resource == Some("session") && post && (action == Some("link") || matches!(id_raw, Some("tell" | "finish")) && action.is_none()) {
        return services::talks::api(app, req, id_raw.unwrap_or_default());
    }
    if resource == Some("session") && action == Some("send") && post {
        return session_send(app, id_raw.unwrap_or_default(), &req.body()?);
    }
    if resource == Some("backlog") {
        // The routes that reach the machine (a terminal opened, a worktree merged) can take many
        // seconds: they are answered without the database held, and take it themselves when
        // they need it.
        if app.backlog_on() {
            if let Some(r) = services::launcher::backlog_api(app, req, &seg) {
                return r;
            }
            if let Some(r) = services::worktree::backlog_api(app, req, &seg) {
                return r;
            }
        }
        let db = app.db.lock().unwrap();
        return backlog_api(app, &db, req, &seg);
    }
    if resource == Some("mode") && post {
        return services::mode::api(app, req);
    }
    if resource == Some("server") && post {
        return services::servers::api(app, req);
    }
    if resource == Some("windows") && id_raw == Some("relayout") && post {
        return services::launcher::relayout_api(app, req);
    }
    if resource == Some("site") && get {
        return services::files::site(app, req, &seg);
    }
    if resource == Some("commands") && id_raw == Some("recent") && get {
        return services::recent::api(app, req);
    }
    if resource == Some("sessions") && id_raw == Some("candidates") && get {
        return services::sessions::candidates_api(app, req);
    }
    if resource == Some("sessions") && id_raw == Some("import") && post {
        let db = app.db.lock().unwrap();
        return import_sessions(app, &db, &req.body()?);
    }
    if resource == Some("files") && ((id_raw == Some("exist") && post) || get) {
        return services::files::api(app, req, &seg);
    }
    if resource == Some("file") {
        return services::files::api(app, req, &seg);
    }
    if resource == Some("story") && post && id_raw.is_none() {
        let mut b = body_obj(&req.body()?, "title")?;
        if let Err(r) = fix_title(&mut b) {
            return Ok(r);
        }
        let db = app.db.lock().unwrap();
        let title = title_of(&b, "b")?;
        let path = b.get("project_path").filter(|v| js::truthy(v)).map(js::to_string);
        let (Some(title), Some(path)) = (title, path) else {
            return send(400, json!({"error": "Title and repository are required"}));
        };
        if let Some(why) = services::sync::labels_refusal(app, &db, &path, &b) {
            return send(400, json!({"error": why}));
        }
        let story = db.create_story(new_story(app, &b, title, path)).map_err(e)?;
        let id = js::i(&story, "id").unwrap_or(0);
        let note = mirror_story(app, &db, id);
        return wrote(Value::Object(story), note);
    }
    if resource == Some("story")
        && has_id
        && post
        && matches!(action, Some("focus") | Some("close") | Some("start") | Some("resume"))
    {
        return services::launcher::story_api(app, req, id, action.unwrap_or(""));
    }
    if resource == Some("story") && has_id {
        let db = app.db.lock().unwrap();
        let Some(story) = db.get_story_f(id).map_err(e)? else {
            return send(404, json!({"error": "Story not found"}));
        };
        let sid = js::i(&story, "id").unwrap_or(0);
        if m == "PATCH" {
            let mut b = body_obj(&req.body()?, "completed")?;
            if let Err(r) = fix_title(&mut b) {
                return Ok(r);
            }
            return patch_flat_story(app, &db, story, &b);
        }
        if m == "DELETE" {
            return delete_story(app, &db, story);
        }
        let _ = sid;
    }
    send(404, json!({"error": "No such endpoint"}))
}

/// The repository a story will be in once this request is through: the one it asks to move to,
/// or the one it is in. A type or module is checked against that one.
fn landing(body: &Row, here: &str) -> String {
    body.get("project_path").filter(|v| js::truthy(v)).map(js::to_string).unwrap_or_else(|| here.to_string())
}

/// `PATCH /api/story/:id`, the board's own door, Done button included.
fn patch_flat_story(app: &App, db: &Db, story: Row, b: &Row) -> Res {
    let id = js::i(&story, "id").unwrap_or(0);
    if let Some(why) = k0_core::db::reason_refusal("story", &story, b, &k0_core::db::STATES) {
        return send(400, json!({"error": why}));
    }
    let here = js::s(&story, "project_path").unwrap_or("").to_string();
    if let Some(why) = services::sync::labels_refusal(app, db, &landing(b, &here), b) {
        return send(400, json!({"error": why}));
    }
    let done = closing(b);
    let on = app.backlog_on();
    if (done || b.get("state").and_then(|v| v.as_str()) == Some("Done")) && on {
        let may = backlog::may_finish(db, id).map_err(e)?;
        if may["ok"] == false {
            return send(409, json!({"error": may["why"], "violations": may["violations"]}));
        }
    }
    let mut updated = db.patch_story(id, b).map_err(e)?;
    if done && js::t(&story, "session_id") {
        let live = tick::live_sessions(app);
        let pid = js::s(&story, "session_id").and_then(|s| live.get(s)).and_then(|l| l.pid);
        crate::services::launcher::close_terminal(app, js::s(&story, "terminal_window_id"), pid);
    }
    if b.contains_key("completed") {
        db.cancel_close(id).map_err(e)?;
        updated = db.set_completed(id, done).map_err(e)?;
    }
    let mut updated = updated.unwrap_or_default();
    if done && b.get("downstream").map(js::truthy).unwrap_or(false) {
        let (d, s) = over_downstream(app, db, id, false)?;
        updated.insert("done".into(), d);
        updated.insert("skipped".into(), s);
    }
    services::names::follow_name(app, db, &story, &updated);
    let left = if js::s(&updated, "project_path") == js::s(&story, "project_path") {
        None
    } else {
        mirror::remove_story(js::s(&story, "key").unwrap_or(""), js::s(&story, "project_path").unwrap_or(""))
    };
    let mut epics = vec![];
    for x in [js::i(&story, "epic_id"), js::i(&updated, "epic_id")].into_iter().flatten().filter(|x| *x != 0) {
        if !epics.contains(&x) {
            epics.push(x);
        }
    }
    for ep in epics {
        mirror_epic(app, db, ep);
    }
    let note = mirror_story(app, db, id).or(left);
    wrote(Value::Object(updated), note)
}

/// `overDownstream(id, act)` for Done (`close = false`) or Close (`close = true`).
pub(crate) fn over_downstream(app: &App, db: &Db, id: i64, close: bool) -> Result<(Value, Value), String> {
    let mut done = vec![];
    let mut skipped = vec![];
    for n in backlog::downstream_of(db, id).map_err(e)? {
        let Some(s) = db.get_story(n).map_err(e)? else { continue };
        let why: Option<Option<&str>> = if close {
            if !js::t(&s, "session_id") || !(js::t(&s, "session_alive") || js::t(&s, "terminal_window_id")) {
                None
            } else if watcher::busy(js::s(&s, "status")) {
                Some(Some("it is working"))
            } else {
                tick::close_story_session(app, db, &s, &tick::live_sessions(app));
                Some(None)
            }
        } else if js::t(&s, "completed_at") {
            None
        } else if app.backlog_on() && backlog::may_finish(db, n).map_err(e)?["ok"] == false {
            Some(Some("its last counter-check found a decision broken"))
        } else if js::t(&s, "session_id") && watcher::busy(js::s(&s, "status")) {
            Some(Some("it is working"))
        } else {
            tick::finish_story(app, db, &s, true);
            Some(None)
        };
        match why {
            None => {}
            Some(Some(w)) => {
                skipped.push(json!({"key": js::or_null(&s, "key"), "title": js::or_null(&s, "title"), "why": w}))
            }
            Some(None) => done.push(json!({"key": js::or_null(&s, "key"), "title": js::or_null(&s, "title")})),
        }
    }
    Ok((Value::Array(done), Value::Array(skipped)))
}

/// `POST /api/sessions/import`.
fn import_sessions(app: &App, db: &Db, body: &Value) -> Res {
    let b = body_obj(body, "items")?;
    let items = b.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut taken: HashSet<String> = db.session_ids().map_err(e)?.into_iter().collect();
    let mut stories = vec![];
    let mut skipped = vec![];
    let mut note: Option<String> = None;
    for it in items {
        let it = body_obj(&it, "title")?;
        let pick = |k: &str| match it.get(k) {
            Some(v) if js::truthy(v) => js::to_string(v),
            _ => String::new(),
        };
        let raw = js::trim(&pick("title")).to_string();
        let session_id = pick("session_id");
        let path = it.get("project_path").filter(|v| js::truthy(v)).cloned();
        let (Some(path), false, false) = (path, session_id.is_empty(), raw.is_empty()) else {
            skipped.push(json!({"session_id": if session_id.is_empty() { Value::Null } else { session_id.into() }, "why": "session, repository and title are all required"}));
            continue;
        };
        // The rule of every title: one too long is refused with the reason, never cut.
        let title = match names::story_title(&raw) {
            Ok(t) if t.is_empty() => names::title_name(&raw),
            Ok(t) => t,
            Err(why) => {
                skipped.push(json!({"session_id": session_id, "why": why}));
                continue;
            }
        };
        if taken.contains(&session_id) {
            skipped.push(json!({"session_id": session_id, "why": "already on the board"}));
            continue;
        }
        taken.insert(session_id.clone());
        let made = db
            .import_story(
                &title,
                js::trim(&pick("description")),
                &path,
                &session_id,
                js::opt_number(it.get("started_at")),
                js::opt_number(it.get("ended_at")),
                cloud::next_key(app),
            )
            .map_err(e)?;
        let said = mirror_story(app, db, js::i(&made, "id").unwrap_or(0));
        stories.push(Value::Object(made));
        if note.is_none() {
            note = said;
        }
    }
    tick::tick_locked(app, db);
    wrote(json!({"created": stories.len(), "skipped": skipped, "stories": stories}), note)
}

// ── backlogApi() ─────────────────────────────────────────────────────────────

fn no_repo() -> Res {
    send(400, json!({"error": "That is not a repository k0 can put a backlog in."}))
}

fn backlog_api(app: &App, db: &Db, req: &Req, seg: &[&str]) -> Res {
    if !app.backlog_on() {
        return send(200, backlog::off());
    }
    let kind = seg.get(2).copied();
    let second = seg.get(3).copied();
    let third = seg.get(4).copied();
    let id = second.map(js::str_to_number).unwrap_or(f64::NAN);
    let has_id = !id.is_nan() && id != 0.0;
    let m = req.method.as_str();
    let (get, post, patch, delete) = (m == "GET", m == "POST", m == "PATCH", m == "DELETE");
    if let (Some("brief" | "finish"), Some(session), None, true) = (kind, second, third, post) {
        return skill_opened(app, db, kind == Some("finish"), session, &req.raw_body.clone()?);
    }
    let body_v = if post || patch { req.body()? } else { Value::Object(Map::new()) };
    let on = app.backlog_on();

    if kind.is_none() && get {
        let Some(repo) = crate::services::setup::repo_of(app, db, req.param("repo").map(Value::from).as_ref()).map_err(e)? else {
            return no_repo();
        };
        let back = mirror::import_repo(db, &repo);
        if app.swept.lock().unwrap().insert(repo.clone()) {
            mirror::sync_repo(db, on, &repo);
        }
        let listing = backlog::listing(db, &repo, req.param("epic").map(Value::from).as_ref()).map_err(e)?;
        let restored = js::truthy(&back["stories"]) || js::truthy(&back["epics"]) || js::truthy(&back["error"]);
        let mut out = listing.as_object().cloned().unwrap_or_default();
        if restored {
            out.insert("restored".into(), back);
        }
        return send(200, Value::Object(out));
    }

    let body = body_obj(&body_v, "key");

    if kind == Some("finish") && second.is_none() && post {
        let body = body?;
        let mut story: Option<Row> = None;
        let mut asker: Option<String> = body.get("session_id").filter(|v| !v.is_null()).map(js::to_string);
        if body.get("key").map(js::truthy).unwrap_or(false) {
            let repo = crate::services::setup::repo_of(app, db, body.get("repo")).map_err(e)?;
            story = match &repo {
                Some(r) => backlog::story_by_key(db, r, body.get("key")).map_err(e)?,
                None => None,
            };
            if story.is_none() {
                let repo_text = match body.get("repo") {
                    Some(v) if js::truthy(v) => js::to_string(v),
                    _ => "that repository".into(),
                };
                return send(
                    404,
                    json!({"error": format!("There is no {} in {repo_text}", js::to_string(&body["key"])), "nothing": true}),
                );
            }
        }
        if body.get("pid").map(js::truthy).unwrap_or(false) {
            let found = k0_core::finish::session_of_pid(
                js::opt_number(body.get("pid")) as i64,
                &services::machine::parents(app),
                &tick::live_sessions(app),
            );
            if asker.is_none() {
                asker = found.clone();
            }
            if story.is_none() {
                let sid = match &found {
                    Some(f) => db.story_of_session(f).map_err(e)?,
                    None => None,
                };
                story = match sid {
                    Some(s) => db.get_story(s).map_err(e)?,
                    None => None,
                };
                if story.as_ref().map(|s| js::s(s, "session_id") != found.as_deref()).unwrap_or(false) {
                    story = None;
                }
                if story.is_none() {
                    let msg = if found.is_some() {
                        "This session is not on any story of the board."
                    } else {
                        "This is not running inside a Claude Code session k0 can see."
                    };
                    return send(404, json!({"error": msg, "nothing": true}));
                }
            }
        }
        let Some(story) = story else {
            return send(400, json!({"error": "Say which story: `key` with `repo`, or `pid`."}));
        };
        return finish_request(app, db, story, &body, asker.as_deref());
    }

    // One call instead of two or three: the story this session is on, or the one named.
    if kind == Some("brief") && second.is_none() && get {
        let on_it = match req.param("pid").map(js::str_to_number).filter(|p| *p > 0.0) {
            Some(pid) => k0_core::finish::session_of_pid(pid as i64, &services::machine::parents(app), &tick::live_sessions(app))
                .map(|sid| db.story_of_session(&sid).map_err(e))
                .transpose()?
                .flatten(),
            None => None,
        };
        let own = match on_it {
            Some(id) => db.get_story(id).map_err(e)?,
            None => None,
        };
        return brief_of(db, own, req.param("key").filter(|k| !k.is_empty()), req.param("repo"));
    }

    if kind == Some("next") && get {
        let Some(repo) = crate::services::setup::repo_of(app, db, req.param("repo").map(Value::from).as_ref()).map_err(e)? else {
            return no_repo();
        };
        return send(200, backlog::next(db, &repo).map_err(e)?);
    }

    if kind == Some("roadmap") && second.is_none() && get {
        if req.param("repo").map(|r| r.is_empty()).unwrap_or(true) {
            return send(400, json!({"error": "Say which repository: /api/backlog/roadmap?repo=<its path>."}));
        }
        let Some(repo) = crate::services::setup::repo_of(app, db, req.param("repo").map(Value::from).as_ref()).map_err(e)? else {
            return no_repo();
        };
        return send(200, backlog::roadmap(db, &repo).map_err(e)?);
    }

    // ── Epics ──
    if kind == Some("epic") && second.is_none() && post {
        let mut body = body?;
        if let Err(r) = fix_title(&mut body) {
            return Ok(r);
        }
        let repo = crate::services::setup::repo_of(app, db, body.get("project_path")).map_err(e)?;
        let title = title_of(&body, "body")?;
        let (Some(title), Some(repo)) = (title, repo) else {
            return send(400, json!({"error": "Title and a known repository are required"}));
        };
        let epic = db
            .create_epic(k0_core::db::NewEpic {
                title: title.into(),
                project_path: repo,
                body: body.get("body").cloned(),
                lang: body.get("lang").cloned(),
                cloud_key: cloud::next_key(app),
                ..Default::default()
            })
            .map_err(e)?;
        let eid = js::i(&epic, "id").unwrap_or(0);
        let note = mirror_epic(app, db, eid);
        return wrote(backlog::public_epic(db, &epic).map_err(e)?, note);
    }
    if kind == Some("epic") && has_id {
        let Some(epic) = db.get_epic_f(id).map_err(e)? else { return send(404, json!({"error": "Epic not found"})) };
        let eid = js::i(&epic, "id").unwrap_or(0);
        if third.is_none() && get {
            return send(200, backlog::epic_view(db, eid).map_err(e)?);
        }
        if third == Some("live") && get {
            return send(200, backlog::epic_live(db, eid).map_err(e)?);
        }
        if third.is_none() && patch {
            let mut body = body?;
            if let Err(r) = fix_title(&mut body) {
                return Ok(r);
            }
            if let Some(why) = k0_core::db::reason_refusal("epic", &epic, &body, &k0_core::db::EPIC_STATES) {
                return send(400, json!({"error": why}));
            }
            let after = db.patch_epic(eid, &body).map_err(e)?;
            let note = mirror_epic(app, db, eid);
            return wrote(backlog::public_epic(db, &after.unwrap_or_default()).map_err(e)?, note);
        }
        if third.is_none() && delete {
            let orphans: Vec<i64> = db.stories_of_epic(eid).map_err(e)?.iter().filter_map(|s| js::i(s, "id")).collect();
            db.delete_epic(eid).map_err(e)?;
            let gone =
                mirror::remove_epic(js::s(&epic, "key").unwrap_or(""), js::s(&epic, "project_path").unwrap_or(""));
            let rewritten = orphans.iter().map(|o| mirror_story(app, db, *o)).find(|n| n.is_some()).flatten();
            return wrote(json!({"ok": true}), gone.or(rewritten));
        }
        if third == Some("round") && post {
            let body = body?;
            if round_number(&body).is_none() {
                return send(400, json!({"error": "A round is numbered: send `n`, one or more."}));
            }
            let r = db.add_epic_round(eid, &body).map_err(e)?;
            let note = mirror_epic(app, db, eid);
            return wrote(row_or_null(r), note);
        }
        if third == Some("decision") && post {
            let mut body = body?;
            if js::trim(&js::str_or_empty(body.get("text"))).is_empty() {
                return send(400, json!({"error": "A decision has to say something"}));
            }
            if let Some(why) = decision_input(db, js::s(&epic, "project_path").unwrap_or(""), &mut body)? {
                return send(400, json!({"error": why}));
            }
            let d = db.add_epic_decision(eid, &body).map_err(e)?;
            let note = mirror_epic(app, db, eid);
            return wrote(Value::Object(d), note);
        }
    }

    // ── Stories ──
    if kind == Some("story") && second.is_none() && post {
        let mut body = body?;
        if let Err(r) = fix_title(&mut body) {
            return Ok(r);
        }
        let repo = crate::services::setup::repo_of(app, db, body.get("project_path")).map_err(e)?;
        let title = title_of(&body, "body")?;
        let (Some(title), Some(repo)) = (title, repo) else {
            return send(400, json!({"error": "Title and a known repository are required"}));
        };
        let epic_key = body.get("epic_key").filter(|v| js::truthy(v));
        let epic = match epic_key {
            Some(k) => backlog::epic_by_key(db, &repo, Some(k)).map_err(e)?,
            None => None,
        };
        if let (Some(k), None) = (epic_key, &epic) {
            return send(400, json!({"error": format!("There is no {} here", js::to_string(k))}));
        }
        let parent_key = body.get("parent_key").filter(|v| js::truthy(v));
        let parent = match parent_key {
            Some(k) => backlog::story_by_key(db, &repo, Some(k)).map_err(e)?,
            None => None,
        };
        if let (Some(k), None) = (parent_key, &parent) {
            return send(400, json!({"error": format!("There is no {} here", js::to_string(k))}));
        }
        if let Some(why) = services::sync::labels_refusal(app, db, &repo, &body) {
            return send(400, json!({"error": why}));
        }
        let mut n = new_story(app, &body, title, repo);
        n.epic_id =
            epic.as_ref().and_then(|x| js::i(x, "id")).or_else(|| parent.as_ref().and_then(|p| js::i(p, "epic_id")));
        n.parent_story_id = parent.as_ref().and_then(|p| js::i(p, "id"));
        let story = db.create_story(n).map_err(e)?;
        let sid = js::i(&story, "id").unwrap_or(0);
        let fresh = db.get_story(sid).map_err(e)?.unwrap_or_default();
        let answer = backlog::public_story(db, &fresh).map_err(e)?;
        let note = mirror_story(app, db, sid);
        return wrote(answer, note);
    }

    if kind == Some("story") && has_id {
        let Some(story) = db.get_story_f(id).map_err(e)? else { return send(404, json!({"error": "Story not found"})) };
        let sid = js::i(&story, "id").unwrap_or(0);
        if third.is_none() && get {
            return send(200, backlog::story_view(db, sid).map_err(e)?);
        }
        if third == Some("live") && get {
            return send(200, backlog::live_view(db, sid).map_err(e)?);
        }
        if third == Some("linked") && get {
            return send(200, backlog::linked_view(db, sid).map_err(e)?);
        }
        if third == Some("whereabouts") && get {
            return send(200, backlog::whereabouts(db, sid).map_err(e)?);
        }
        if third.is_none() && patch {
            return patch_backlog_story(app, db, story, body?);
        }
        if third.is_none() && delete {
            return delete_story(app, db, story);
        }
        if third == Some("attach") && post {
            let body = body?;
            return match backlog::attach_request(db, sid, &body).map_err(e)? {
                Attach::No(code, msg) => send(code, json!({"error": msg})),
                Attach::Yes { session_id, command, already } => {
                    // The story goes where the session taking it works, its key unchanged.
                    let moved = attach_repo(app, &body)
                        .filter(|r| Some(r.as_str()) != js::s(&story, "project_path"))
                        .map(|r| db.move_story_repo(sid, &r))
                        .transpose()
                        .map_err(e)?
                        .unwrap_or_default();
                    for (mid, from) in &moved {
                        if app.backlog_on() {
                            if let Some(key) = db.get_story(*mid).map_err(e)?.and_then(|s| js::s(&s, "key").map(String::from)) {
                                mirror::remove_story(&key, from);
                            }
                        }
                        if *mid != sid {
                            mirror_story(app, db, *mid);
                        }
                    }
                    if !already {
                        let left = services::launcher::take_over(app, db, sid, &session_id, Some(&command)).map_err(e)?;
                        services::launcher::close_leftover_later(app, left, &session_id);
                        tick::tick_locked(app, db);
                    }
                    let out = json!({"ok": true, "story": row_or_null(db.get_story(sid).map_err(e)?), "session": row_or_null(db.current_session(sid).map_err(e)?)});
                    let note = mirror_story(app, db, sid);
                    wrote(out, note)
                }
            };
        }
        if third == Some("round") && post {
            let body = body?;
            if round_number(&body).is_none() {
                return send(400, json!({"error": "A round is numbered: send `n`, one or more."}));
            }
            let r = db.add_round(sid, &body).map_err(e)?;
            let note = mirror_story(app, db, sid);
            return wrote(row_or_null(r), note);
        }
        if third == Some("decision") && post {
            let mut body = body?;
            if js::trim(&js::str_or_empty(body.get("text"))).is_empty() {
                return send(400, json!({"error": "A decision has to say something"}));
            }
            if let Some(why) = decision_input(db, js::s(&story, "project_path").unwrap_or(""), &mut body)? {
                return send(400, json!({"error": why}));
            }
            let d = db.add_decision(sid, &body).map_err(e)?;
            let note = mirror_story(app, db, sid);
            return wrote(Value::Object(d), note);
        }
        if third == Some("check") && post {
            let body = body?;
            let Some(items) = body.get("items").and_then(|v| v.as_array()) else {
                return send(
                    400,
                    json!({"error": "The checklist is sent whole, as `items`: [{ \"text\": \"…\" }]. An empty list clears it; sending nothing does not."}),
                );
            };
            let list = db.set_check_items(sid, items).map_err(e)?;
            let note = mirror_story(app, db, sid);
            return wrote(json!({"items": list}), note);
        }
        if third == Some("verify") && post {
            let body = body?;
            let run = js::opt_number(body.get("run"));
            let latest = db.latest_run(sid).map_err(e)?;
            if !js::is_integer(run) || run <= latest as f64 {
                return send(
                    409,
                    json!({"error": format!("Run {latest} is already recorded. The next one is {}.", latest + 1)}),
                );
            }
            let missing = db.unanswered(sid, body.get("results")).map_err(e)?;
            if !missing.is_empty() {
                let labels =
                    missing.iter().map(|d| js::s(d, "label").unwrap_or("").to_string()).collect::<Vec<_>>().join(", ");
                return send(
                    409,
                    json!({
                        "error": format!(
                            "A run answers every decision that is still standing. This one says nothing about {labels}. Look at {} and send the whole run again — `na` is a verdict, silence is not.",
                            if missing.len() == 1 { "it" } else { "them" }
                        ),
                        "missing": missing.iter().map(|d| json!({"decision_id": js::or_null(d, "id"), "label": js::or_null(d, "label"), "text": js::or_null(d, "text")})).collect::<Vec<_>>(),
                    }),
                );
            }
            let written = db.record_run_checks(sid, run, body.get("results")).map_err(e)?;
            let may = backlog::may_finish(db, sid).map_err(e)?;
            let note = mirror_story(app, db, sid);
            return wrote(json!({"run": js::num(run), "written": written, "violations": may["violations"]}), note);
        }
        if third == Some("uat") {
            return story_uat(app, db, sid, seg.get(5).copied(), get, post, patch, delete, || req.body());
        }
        if third == Some("finish") && post {
            let body = body?;
            let asker = body.get("session_id").filter(|v| !v.is_null()).map(js::to_string);
            return finish_request(app, db, story, &body, asker.as_deref());
        }
        if third == Some("plan") && post {
            let body = body?;
            db.set_plan(sid, body.get("text")).map_err(e)?;
            let s = db.get_story(sid).map_err(e)?.unwrap_or_default();
            let answer = backlog::public_story(db, &s).map_err(e)?;
            let note = mirror_story(app, db, sid);
            return wrote(answer, note);
        }
        if third == Some("log") && post {
            let body = body?;
            if js::trim(&js::str_or_empty(body.get("text"))).is_empty() {
                return send(400, json!({"error": "A log entry has to say something"}));
            }
            let log = db.add_log_entry(sid, &body).map_err(e)?;
            let note = mirror_story(app, db, sid);
            return wrote(json!({"log": log}), note);
        }
    }

    if kind == Some("decision") && has_id && patch {
        let body = body?;
        let Some(decision) = db.get_decision(id).map_err(e)? else {
            return send(404, json!({"error": "Decision not found"}));
        };
        let did = js::i(&decision, "id").unwrap_or(0);
        let by = body.get("superseded_by");
        let given = match by {
            None | Some(Value::Null) => false,
            Some(Value::String(s)) => !s.is_empty(),
            _ => true,
        };
        if given && !db.may_supersede(did, by.unwrap()).map_err(e)? {
            return send(
                400,
                json!({"error": "`superseded_by` is the row `id` of the decision that replaces this one, and it has to belong to the same story or epic. It is not `D3` and it is not the 3 in `D3`: use the `id` the new decision came back with when it was created."}),
            );
        }
        let after = db.supersede_decision(did, by).map_err(e)?;
        let note = match js::i(&decision, "story_id").filter(|x| *x != 0) {
            Some(s) => mirror_story(app, db, s),
            None => mirror_epic(app, db, js::i(&decision, "epic_id").unwrap_or(0)),
        };
        return wrote(row_or_null(after), note);
    }

    if kind == Some("uat") && second == Some("step") && patch {
        let step = third.and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
        let mut body = body?;
        let Some(story_id) = db.uat_step_story(step).map_err(e)? else {
            return send(404, json!({"error": "That step is in no UAT"}));
        };
        if let Some(shot) = body.get("shot").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            let Some(kept) = uat_picture(app, story_id, shot) else {
                let at = uat_pictures(app, story_id);
                return send(400, json!({"error": format!("A picture of this UAT is a file in {}.", at.display())}));
            };
            body.insert("shot".into(), kept.into());
        }
        return match db.patch_uat_step(step, &body).map_err(e)? {
            Ok(v) => {
                let note = mirror_story(app, db, story_id);
                wrote(v, note)
            }
            Err(why) if why.contains("accepted the risks") => send(409, json!({"error": why, "risks": true})),
            Err(why) => send(400, json!({"error": why})),
        };
    }

    if kind == Some("check") && has_id && patch {
        let body = body?;
        let Some(story_id) = db.check_item_story(id).map_err(e)? else {
            return send(404, json!({"error": "That line is not on any checklist"}));
        };
        let after = db.patch_check_item(id as i64, &body).map_err(e)?;
        let note = mirror_story(app, db, story_id);
        return wrote(row_or_null(after), note);
    }

    if kind == Some("dependency") && post {
        let body = body?;
        let named = |idk: &str, keyk: &str| -> Result<Option<Row>, String> {
            match body.get(idk) {
                Some(v) if !v.is_null() => db.get_story_f(js::to_number(v)).map_err(e),
                _ => backlog::story_anywhere(db, body.get(keyk)).map_err(e),
            }
        };
        let from = named("story_id", "story_key")?;
        let on_ = named("depends_on", "depends_on_key")?;
        let remove = body.get("remove").map(js::truthy).unwrap_or(false);
        let flip = body.get("flip").map(js::truthy).unwrap_or(false);
        match backlog::link(db, from.as_ref(), on_.as_ref(), remove, flip).map_err(e)? {
            Link::No(code, msg) => return send(code, json!({"error": msg})),
            Link::Ok => {}
        }
        let fid = js::i(from.as_ref().unwrap(), "id").unwrap_or(0);
        let note = mirror_story(app, db, fid);
        if flip {
            mirror_story(app, db, js::i(on_.as_ref().unwrap(), "id").unwrap_or(0));
        }
        let s = db.get_story(fid).map_err(e)?.unwrap_or_default();
        return wrote(backlog::public_story(db, &s).map_err(e)?, note);
    }

    send(404, json!({"error": "No such endpoint"}))
}

/// Where the pictures of a story's UAT are: on this computer only, never in the repository.
fn uat_pictures(app: &App, story: i64) -> std::path::PathBuf {
    app.cfg.k0_home.join("cache").join("uat").join(story.to_string())
}

/// How long the pictures of a UAT outlive the story they were taken for.
const PICTURES_KEPT: i64 = 30 * 86_400_000;

/// The pictures of the stories closed long ago go, and with them what nobody would look at again.
/// The UAT stays, with how every step went.
pub fn forget_old_pictures(app: &App, db: &Db) {
    for story in db.uats_with_old_pictures(js::now() - PICTURES_KEPT).unwrap_or_default() {
        let folder = uat_pictures(app, story);
        // Forgotten only once they are gone: a folder that would not go is tried again tomorrow.
        if !folder.exists() || std::fs::remove_dir_all(&folder).is_ok() {
            let _ = db.forget_uat_pictures(story);
        }
    }
}

/// A picture that really is in that folder, by its whole path; anything else is refused.
fn uat_picture(app: &App, story: i64, shot: &str) -> Option<String> {
    let folder = uat_pictures(app, story).canonicalize().ok()?;
    let file = folder.join(shot).canonicalize().ok()?;
    (file.starts_with(&folder) && file.is_file()).then(|| file.to_string_lossy().into_owned())
}

/// `/api/backlog/story/:id/uat` and, under it, `accept`.
#[allow(clippy::too_many_arguments)]
fn story_uat(app: &App, db: &Db, sid: i64, under: Option<&str>, get: bool, post: bool, patch: bool, delete: bool, body: impl Fn() -> Result<Value, String>) -> Res {
    let whole = |v: Value| -> Value {
        let mut v = v;
        if let Some(m) = v.as_object_mut() {
            m.insert("pictures".into(), uat_pictures(app, sid).to_string_lossy().into_owned().into());
        }
        v
    };
    let there = db.uat(sid).map_err(e)?;
    if under.is_none() && get {
        // None yet is an answer, not an error: the window asks for it over and over.
        return send(200, if there.is_null() { json!({"none": true}) } else { whole(there) });
    }
    let object = || -> Result<Row, String> { Ok(body()?.as_object().cloned().unwrap_or_default()) };
    if under.is_none() && post {
        return match db.set_uat(sid, &object()?).map_err(e)? {
            Ok(v) => wrote(whole(v), mirror_story(app, db, sid)),
            Err(why) => send(400, json!({"error": why})),
        };
    }
    if there.is_null() {
        return send(404, json!({"error": "This story has no UAT"}));
    }
    if under.is_none() && patch {
        return match db.set_uat_state(sid, &js::str_or_empty(object()?.get("state"))).map_err(e)? {
            Ok(v) => wrote(whole(v), mirror_story(app, db, sid)),
            Err(why) => send(400, json!({"error": why})),
        };
    }
    if under.is_none() && delete {
        db.remove_uat(sid).map_err(e)?;
        let _ = std::fs::remove_dir_all(uat_pictures(app, sid));
        return wrote(json!({"ok": true}), mirror_story(app, db, sid));
    }
    if under == Some("accept") && post {
        let yes = object()?.get("accepted").map(js::truthy).unwrap_or(true);
        let v = db.accept_uat(sid, yes.then(js::now)).map_err(e)?;
        return wrote(whole(v), mirror_story(app, db, sid));
    }
    send(404, json!({"error": "No such endpoint"}))
}

/// The `kind`, `theme` and `later_key` of a new decision, checked: the sentence that refuses them,
/// or None with `later_key` turned into `later_story_id`. The later story is looked for in the
/// repository of the story or epic the decision belongs to, as `epic_key` and `parent_key` are.
fn decision_input(db: &Db, repo: &str, body: &mut Row) -> Result<Option<String>, String> {
    if let Some(why) = k0_core::db::decision_refusal(body) {
        return Ok(Some(why));
    }
    if let Some(k) = body.get("later_key").filter(|v| js::truthy(v)).cloned() {
        let Some(later) = backlog::story_by_key(db, repo, Some(&k)).map_err(e)? else {
            return Ok(Some(format!("There is no {} here", js::to_string(&k))));
        };
        body.insert("later_story_id".into(), js::or_null(&later, "id"));
    }
    body.shift_remove("later_key");
    Ok(None)
}

fn round_number(body: &Row) -> Option<i64> {
    let n = js::opt_number(body.get("n"));
    if js::is_integer(n) && n > 0.0 { Some(n as i64) } else { None }
}

/// `PATCH /api/backlog/story/:id`.
fn patch_backlog_story(app: &App, db: &Db, story: Row, body: Row) -> Res {
    let id = js::i(&story, "id").unwrap_or(0);
    let repo = js::s(&story, "project_path").unwrap_or("").to_string();
    let mut fields = body;
    if let Err(r) = fix_title(&mut fields) {
        return Ok(r);
    }
    if fields.contains_key("epic_key") {
        let k = fields.get("epic_key").cloned().unwrap_or(Value::Null);
        let epic = if js::truthy(&k) { backlog::epic_by_key(db, &repo, Some(&k)).map_err(e)? } else { None };
        if js::truthy(&k) && epic.is_none() {
            return send(400, json!({"error": format!("There is no {} here", js::to_string(&k))}));
        }
        fields.insert("epic_id".into(), epic.as_ref().map(|x| js::or_null(x, "id")).unwrap_or(Value::Null));
        fields.shift_remove("epic_key");
    }
    if fields.contains_key("parent_key") {
        let k = fields.get("parent_key").cloned().unwrap_or(Value::Null);
        let parent = if js::truthy(&k) { backlog::story_by_key(db, &repo, Some(&k)).map_err(e)? } else { None };
        if js::truthy(&k) && parent.is_none() {
            return send(400, json!({"error": format!("There is no {} here", js::to_string(&k))}));
        }
        fields.insert("parent_story_id".into(), parent.as_ref().map(|x| js::or_null(x, "id")).unwrap_or(Value::Null));
        fields.shift_remove("parent_key");
    }
    if let Some(why) = k0_core::db::reason_refusal("story", &story, &fields, &k0_core::db::STATES) {
        return send(400, json!({"error": why}));
    }
    if let Some(why) = services::sync::labels_refusal(app, db, &landing(&fields, &repo), &fields) {
        return send(400, json!({"error": why}));
    }
    let done = closing(&fields);
    if fields.get("state").and_then(|v| v.as_str()) == Some("Done") || done {
        let may = backlog::may_finish(db, id).map_err(e)?;
        if may["ok"] == false {
            return send(409, json!({"error": may["why"], "violations": may["violations"]}));
        }
    }
    db.patch_story(id, &fields).map_err(e)?;
    if fields.contains_key("completed") {
        db.set_completed(id, done).map_err(e)?;
    }
    let after = db.get_story(id).map_err(e)?.unwrap_or_default();
    services::names::follow_name(app, db, &story, &after);
    let left = if js::s(&after, "project_path") == js::s(&story, "project_path") {
        None
    } else {
        mirror::remove_story(js::s(&story, "key").unwrap_or(""), &repo)
    };
    let mut epics = vec![];
    for x in [js::i(&story, "epic_id"), js::i(&after, "epic_id")].into_iter().flatten().filter(|x| *x != 0) {
        if !epics.contains(&x) {
            epics.push(x);
        }
    }
    for ep in epics {
        mirror_epic(app, db, ep);
    }
    let answer = backlog::public_story(db, &after).map_err(e)?;
    let note = mirror_story(app, db, id).or(left);
    wrote(answer, note)
}

/// The story named, or the session's own; an error the caller can answer with when it is neither.
/// The same number is in one repository only, as a rule; when it is not, this session's wins.
fn named_story(db: &Db, own: Option<Row>, key: Option<&str>, repo: Option<&str>) -> Result<Result<Row, (u16, Value)>, String> {
    let Some(key) = key else {
        return Ok(own.ok_or_else(|| (404, json!({"error": "This session is not on any story of the board: name one, with `key`.", "nothing": true}))));
    };
    let Some(n) = backlog::key_number(Some(&Value::from(key))) else {
        return Ok(Err((404, json!({"error": format!("\"{key}\" is not the key of a story"), "nothing": true}))));
    };
    let mut found: Vec<Row> = db.list_stories().map_err(e)?.into_iter().filter(|s| js::i(s, "key_num") == Some(n as i64)).collect();
    let here = repo.map(str::to_string).or(own.as_ref().and_then(|s| js::s(s, "project_path").map(str::to_string)));
    if found.len() > 1 {
        if let Some(i) = found.iter().position(|s| js::s(s, "project_path") == here.as_deref()) {
            found = vec![found.swap_remove(i)];
        }
    }
    Ok(match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err((404, json!({"error": format!("There is no {key} on the board"), "nothing": true}))),
        _ => Err((409, json!({"error": "More than one repository has that key: send `repo` too.", "repos": found.iter().map(|s| js::or_null(s, "project_path")).collect::<Vec<_>>()}))),
    })
}

fn brief_of(db: &Db, own: Option<Row>, key: Option<&str>, repo: Option<&str>) -> Res {
    match named_story(db, own, key, repo)? {
        Ok(s) => send(200, backlog::brief(db, js::i(&s, "id").unwrap_or(0)).map_err(e)?),
        Err((code, why)) => send(code, why),
    }
}

/// What was written after a command, as `/k0-done` understands it: a story, "now", and whether
/// there was anything else.
fn said_after(words: &str) -> (Option<String>, bool, bool) {
    let (mut key, mut now, mut more) = (None, false, false);
    for word in words.split_whitespace() {
        let bare = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        if bare.is_empty() && word.is_ascii() {
            continue;
        }
        let number = bare.strip_prefix(['K', 'k']).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        match number {
            Some(n) if key.is_none() => key = Some(format!("K{n}")),
            _ if matches!(bare.to_lowercase().as_str(), "now" | "subito") => now = true,
            _ => more = true,
        }
    }
    (key, now, more)
}

/// `POST /api/backlog/brief/:session` and `/api/backlog/finish/:session`: what a skill asks while
/// Claude Code is still opening it, so the answer is in its text and Claude has no round to make.
/// The session is in the address and what the person wrote after the command is the body, as it
/// is: the command in the skill has nothing in it that Claude Code would have to ask about.
fn skill_opened(app: &App, db: &Db, close: bool, session: &str, words: &str) -> Res {
    let own = match db.story_of_session(session).map_err(e)? {
        Some(id) => db.get_story(id).map_err(e)?.filter(|s| !close || js::s(s, "session_id") == Some(session)),
        None => None,
    };
    let (key, now, more) = said_after(words);
    if !close {
        return brief_of(db, own, key.as_deref(), None);
    }
    let story = match named_story(db, own, key.as_deref(), None)? {
        Ok(s) => s,
        Err((code, why)) => return send(code, why),
    };
    // Words it does not know may be a condition: it only looks, and Claude reads them.
    let dry = match (more, now) {
        (true, _) => json!(true),
        (_, true) => json!("unless-refused"),
        _ => json!("unless-ready"),
    };
    let body = json!({"by": "/k0-done", "dry": dry}).as_object().cloned().unwrap_or_default();
    finish_request(app, db, story, &body, Some(session))
}

/// `finishRequest(res, story, body, asker)`.
fn finish_request(app: &App, db: &Db, story: Row, body: &Row, asker: Option<&str>) -> Res {
    let id = js::i(&story, "id").unwrap_or(0);
    let repo = js::s(&story, "project_path").unwrap_or("").to_string();
    let check = backlog::verification(db, id, git::last_change(app, &repo)).map_err(e)?;
    let out = |mut extra: Map<String, Value>| -> Value {
        extra.insert("verified".into(), (check == "fresh").into());
        extra.insert("stale".into(), (check == "stale").into());
        extra.insert("key".into(), js::or_null(&story, "key"));
        extra.insert("title".into(), js::or_null(&story, "title"));
        Value::Object(extra)
    };
    let obj = |v: Value| v.as_object().cloned().unwrap_or_default();
    if js::t(&story, "completed_at") {
        return send(200, out(obj(json!({"done": true, "already": true}))));
    }
    let may = backlog::may_finish(db, id).map_err(e)?;
    // `"unless-ready"`: closed at once when nothing stands in the way, and only told otherwise.
    // One round of Claude instead of two; a k0 that does not know the word takes it as a plain dry.
    let handed = js::s(&story, "body").is_some_and(|b| b.contains("## Handover"));
    let parked = matches!(js::s(&story, "state"), Some("Postponed" | "Discarded"));
    // `"unless-refused"` is the same for who said "now": a counter-check that is missing does not hold it.
    let held = match body.get("dry").and_then(Value::as_str) {
        Some("unless-ready") => check != "fresh",
        Some("unless-refused") => false,
        _ => true,
    };
    let ready = !held && may["ok"] != false && !handed && !parked;
    if body.get("dry").map(js::truthy).unwrap_or(false) && !ready {
        let mut m = obj(json!({"dry": true, "ok": may["ok"], "id": id, "state": js::or_null(&story, "state"), "handover": handed, "uat": db.uat_summary(id).map_err(e)?}));
        if !may["why"].is_null() {
            m.insert("error".into(), may["why"].clone());
        }
        return send(200, out(m));
    }
    if may["ok"] == false {
        return send(409, out(obj(json!({"error": may["why"], "violations": may["violations"]}))));
    }
    let raw_by = js::str_or_empty(body.get("by"));
    let by: String = js::trim(&raw_by).chars().take(80).collect();
    let by = if by.is_empty() { None } else { Some(by) };
    let when = k0_core::finish::when_to_finish(&story, body.get("when"), asker);
    if when == "idle" {
        if !js::t(&story, "session_id") {
            return send(400, out(obj(json!({"error": "This story has no session to wait for"}))));
        }
        db.ask_close(id, by.as_deref()).map_err(e)?;
        let note = mirror_story(app, db, id);
        return wrote(out(obj(json!({"scheduled": true, "uat": db.uat_summary(id).map_err(e)?}))), note);
    }
    tick::finish_story(app, db, &story, true);
    if let Some(b) = &by {
        db.log(id, &format!("Closed by {b}.")).map_err(e)?;
    }
    let note = mirror_story(app, db, id);
    wrote(out(obj(json!({"done": true}))), note)
}

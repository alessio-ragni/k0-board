//! `server/sync.js`: keeping the cloud's copy of the board. The board lives on this machine and
//! works with no network at all; the cloud holds a copy of every row. This moves rows between the
//! two and never decides what the board means.
//!
//! Every round, in this order: stories made offline get their real K number, oldest first; what
//! changed here goes up (the `outbox` the triggers of db.js fill); what other machines changed
//! comes down; stories left from outside are put on the board (deposits.rs). A row travels as a
//! document whose references go by uid.
//!
//! Threads instead of promises: the database is locked only to read or write rows, never across a
//! request to the cloud or a `git` run. `start` runs a round every five seconds on a thread of its
//! own, latched so two rounds never overlap, until `stop` or the server stopping.
//!
//! The db.js functions this needs and `core/src/db.rs` does not have (`outboxBatch`, `outboxDone`,
//! `syncRow`, `uidOf`, `idOfUid`, `applyRemote`, `renumberAll`) are here, with db.js's SQL.

use crate::App;
use crate::services::cloud::{self, CloudError, CloudResult};
use crate::services::deposits;
use crate::services::run::Cmd;
use crate::services::tickets;
use k0_core::Db;
use k0_core::db::{SYNCED, TICKET_TABLES, bind};
use k0_core::journal;
use k0_core::js::{self, Row};
use k0_core::mirror;
use rusqlite::types::Value as SqlV;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// Which columns point at another row, and at which table. They travel as `<column>_uid`.
fn refs(kind: &str) -> Option<&'static [(&'static str, &'static str)]> {
    Some(match kind {
        "epic" => &[],
        "story" => &[("epic_id", "epic"), ("parent_story_id", "story")],
        "session" => &[("story_id", "story")],
        "decision" => &[("story_id", "story"), ("epic_id", "epic"), ("superseded_by", "decision"), ("later_story_id", "story")],
        "decision_check" => &[("story_id", "story"), ("decision_id", "decision")],
        "round" => &[("story_id", "story"), ("epic_id", "epic")],
        "check_item" => &[("story_id", "story")],
        "dependency" => &[("story_id", "story"), ("depends_on", "story")],
        "story_log" => &[("story_id", "story")],
        "ticket" => &[("story_id", "story")],
        "ticket_comment" | "ticket_link" | "ticket_attachment" | "ticket_event" => &[("ticket_id", "ticket")],
        _ => return None,
    })
}

/// What stays on this machine: which terminal window, which folder, which commit, which process.
fn local_only(kind: &str) -> &'static [&'static str] {
    match kind {
        "session" => &["terminal_window_id", "work_path", "head_at_start", "pid", "proc_start"],
        "ticket_attachment" => &["local_path", "tried_at", "trouble"],
        _ => &[],
    }
}

/// The order rows are written in on the way down, so what a row points at is usually there
/// already. Sessions never come down: a session is a terminal on the machine that opened it.
const APPLY_ORDER: [&str; 13] = [
    "epic", "story", "decision", "round", "check_item", "dependency", "story_log", "decision_check",
    "ticket", "ticket_comment", "ticket_link", "ticket_attachment", "ticket_event",
];

/// `MOVED`: the pref naming the account the board was moved to.
const MOVED: &str = "cloud.moved";

/// One repository, as the cloud names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub uid: String,
    pub remote: String,
    pub name: String,
}

/// What sync.js keeps at module level.
#[derive(Default)]
pub struct State {
    /// `projectIds`, in insertion order (`localPath` takes the first match).
    project_ids: Mutex<Vec<(String, Project)>>,
    /// `state.running`.
    running: AtomicBool,
    /// `state.last`, `state.error`.
    last: Mutex<(Option<i64>, Option<String>)>,
    pushed: AtomicI64,
    pulled: AtomicI64,
    asked_me: AtomicI64,
    /// `peeked`: the cloud's next number, who it was asked for, when.
    peeked: Mutex<Option<(i64, i64, Value)>>,
    /// `known`: the repositories were named once this run.
    known: AtomicBool,
    /// The repositories last sent up as `project` rows, and when the list was last read.
    sent_projects: Mutex<(i64, String)>,
    /// `timer`: the generation of the loop running now, 0 when none.
    timer: AtomicU64,
    generation: AtomicU64,
}

// ── Which project a row is in ────────────────────────────────────────────────

/// `normaliseRemote(url)`: a repository's `origin`, cleaned of credentials and of the difference
/// between ssh and https.
pub fn normalise_remote(url: &str) -> String {
    static SCP: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^[\w.-]+@([^:/]+):(.+)$").unwrap());
    let raw = js::trim(url);
    if raw.is_empty() {
        return String::new();
    }
    let (host, repo) = if let Some(c) = SCP.captures(raw) {
        (c[1].to_string(), c[2].to_string())
    } else {
        match parse_url(raw) {
            Some(hp) => hp,
            None => return raw.strip_suffix(".git").unwrap_or(raw).to_string(),
        }
    };
    let repo = repo.trim_start_matches('/');
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    format!("{}/{}", host.to_lowercase(), repo.trim_end_matches('/'))
}

/// `new URL(raw)` as far as `normaliseRemote` reads it: `(hostname, pathname)`, or `None` where
/// `new URL` throws (no scheme, or a special scheme with no host).
fn parse_url(raw: &str) -> Option<(String, String)> {
    let colon = raw.find(':')?;
    let scheme = &raw[..colon];
    let mut cs = scheme.chars();
    if !cs.next()?.is_ascii_alphabetic() || !cs.all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
        return None;
    }
    let scheme = scheme.to_ascii_lowercase();
    let special = ["http", "https", "ws", "wss", "ftp", "file"].contains(&scheme.as_str());
    let mut rest = &raw[colon + 1..];
    let cut = |s: &str| s.find(['?', '#']).map(|i| s[..i].to_string()).unwrap_or_else(|| s.to_string());
    let has_authority = if special {
        let trimmed = rest.trim_start_matches(['/', '\\']);
        let had = trimmed.len() != rest.len() || scheme != "file";
        rest = trimmed;
        had
    } else if let Some(r) = rest.strip_prefix("//") {
        rest = r;
        true
    } else {
        false
    };
    if !has_authority {
        return Some((String::new(), cut(rest)));
    }
    let end = rest.find(|c: char| c == '/' || c == '?' || c == '#' || (special && c == '\\')).unwrap_or(rest.len());
    let authority = &rest[..end];
    let path = cut(&rest[end..]).replace('\\', "/");
    let hostport = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    let host = if hostport.starts_with('[') {
        hostport.split_once(']').map(|(h, _)| format!("{h}]")).unwrap_or_default()
    } else {
        hostport.split(':').next().unwrap_or("").to_string()
    };
    if special && host.is_empty() && scheme != "file" {
        return None;
    }
    let path = if special && path.is_empty() { "/".to_string() } else { path };
    Some((host, path))
}

/// `remoteOf(dir)`: `git remote get-url origin`, or `""`.
fn remote_of(app: &App, dir: &str) -> String {
    let out = app.run.run(
        &Cmd::new("git").args(["-C", dir, "remote", "get-url", "origin"]).timeout(Duration::from_millis(3000)),
    );
    js::trim(&out.quiet()).to_string()
}

pub use k0_core::tickets::derived_uid;

/// `projectOf(projectPath)`: the cloud's name for a repository, by its `origin` (the same
/// repository checked out in two places is one project), or by this machine and its path when it
/// has none. Runs `git`: never call it with the database held.
pub fn project_of(app: &App, project_path: &str) -> Project {
    if let Some((_, p)) = app.svc.sync.project_ids.lock().unwrap().iter().find(|(k, _)| k == project_path) {
        return p.clone();
    }
    let remote = normalise_remote(&remote_of(app, project_path));
    let uid = derived_uid(&if remote.is_empty() {
        format!("path:{}:{project_path}", cloud::machine(app))
    } else {
        format!("remote:{remote}")
    });
    let base = std::path::Path::new(project_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let p = Project { uid, remote, name: if base.is_empty() { project_path.to_string() } else { base } };
    let mut ids = app.svc.sync.project_ids.lock().unwrap();
    if !ids.iter().any(|(k, _)| k == project_path) {
        ids.push((project_path.to_string(), p.clone()));
    }
    p
}

// ── db.js functions the sync needs ───────────────────────────────────────────

fn synced(t: &str) -> Option<&'static str> {
    SYNCED.iter().copied().find(|s| *s == t)
}

/// `outboxBatch(limit)`: the oldest changes not yet delivered.
pub fn outbox_batch(db: &Db, limit: i64) -> k0_core::Result<Vec<Row>> {
    db.all("SELECT tbl, row_id, uid, op, at FROM outbox ORDER BY at, tbl, row_id LIMIT ?", &[SqlV::Integer(limit)])
}

/// The same without the tickets' lines, for a cloud that would refuse them and the rest of the
/// batch along with them: they stay queued until it knows what they are.
fn outbox_without_tickets(db: &Db, limit: i64) -> k0_core::Result<Vec<Row>> {
    let held = TICKET_TABLES.map(|t| format!("'{t}'")).join(", ");
    db.all(
        &format!("SELECT tbl, row_id, uid, op, at FROM outbox WHERE tbl NOT IN ({held}) ORDER BY at, tbl, row_id LIMIT ?"),
        &[SqlV::Integer(limit)],
    )
}

/// `outboxDone(entries)`: delivered — only the line as it was read; a change since stays queued.
pub fn outbox_done(db: &Db, entries: &[Row]) -> k0_core::Result<()> {
    for e in entries {
        db.run(
            "DELETE FROM outbox WHERE tbl = ? AND row_id = ? AND at = ?",
            &[bind(&js::or_null(e, "tbl"), 1)?, bind(&js::or_null(e, "row_id"), 2)?, bind(&js::or_null(e, "at"), 3)?],
        )?;
    }
    Ok(())
}

/// `syncRow(tbl, rowId)`: one synced row exactly as stored.
pub fn sync_row(db: &Db, tbl: &str, row_id: &Value) -> k0_core::Result<Option<Row>> {
    let Some(t) = synced(tbl) else { return Ok(None) };
    db.get(&format!("SELECT rowid AS _rowid, * FROM {t} WHERE rowid = ?"), &[bind(row_id, 1)?])
}

/// `uidOf(tbl, id)`: how a reference leaves this machine.
pub fn uid_of(db: &Db, tbl: &str, id: &Value) -> k0_core::Result<Value> {
    let Some(t) = synced(tbl) else { return Ok(Value::Null) };
    if id.is_null() {
        return Ok(Value::Null);
    }
    Ok(db
        .get(&format!("SELECT uid FROM {t} WHERE rowid = ?"), &[bind(id, 1)?])?
        .map(|r| js::or_null(&r, "uid"))
        .unwrap_or(Value::Null))
}

/// `idOfUid(tbl, uid)`: how a reference arrives on this machine.
pub fn id_of_uid(db: &Db, tbl: &str, uid: &Value) -> k0_core::Result<Option<i64>> {
    let Some(t) = synced(tbl) else { return Ok(None) };
    if !js::truthy(uid) {
        return Ok(None);
    }
    Ok(db.get(&format!("SELECT rowid AS id FROM {t} WHERE uid = ?"), &[bind(uid, 1)?])?.and_then(|r| js::i(&r, "id")))
}

pub(crate) fn transaction(db: &Db, f: impl FnOnce() -> k0_core::Result<()>) -> k0_core::Result<()> {
    db.conn().execute_batch("BEGIN IMMEDIATE")?;
    match f() {
        Ok(()) => Ok(db.conn().execute_batch("COMMIT")?),
        Err(e) => {
            let _ = db.conn().execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

/// Writes what the cloud already knows, in one transaction: nothing of it is queued to go up.
pub(crate) fn quietly(db: &Db, f: impl FnOnce() -> k0_core::Result<()>) -> k0_core::Result<()> {
    db.conn().execute_batch("UPDATE sync_flag SET applying = 1")?;
    let out = transaction(db, f);
    db.conn().execute_batch("UPDATE sync_flag SET applying = 0")?;
    out
}

/// `applyRemote` with its `put` and `drop`: rows that came from the cloud, written in one
/// transaction with `sync_flag.applying` on so the triggers do not send them straight back.
/// Columns this machine does not have are left out.
struct Remote<'a> {
    db: &'a Db,
    columns: Vec<(&'static str, HashSet<String>)>,
}

impl Remote<'_> {
    fn put(&self, tbl: &str, row: &Row) -> k0_core::Result<Option<i64>> {
        let Some(t) = synced(tbl) else { return Ok(None) };
        if !js::opt_truthy(row.get("uid")) {
            return Ok(None);
        }
        let known = &self.columns.iter().find(|(n, _)| *n == t).unwrap().1;
        let fields: Vec<(&String, &Value)> =
            row.iter().filter(|(k, _)| known.contains(*k) && *k != "id" && *k != "rowid").collect();
        let uid = row.get("uid").unwrap();
        if let Some(existing) = id_of_uid(self.db, t, uid)? {
            let set: Vec<_> = fields.iter().filter(|(k, _)| *k != "uid").collect();
            if !set.is_empty() {
                let sql = format!(
                    "UPDATE {t} SET {} WHERE rowid = ?",
                    set.iter().map(|(k, _)| format!("\"{k}\" = ?")).collect::<Vec<_>>().join(", ")
                );
                let mut p = set.iter().enumerate().map(|(i, (_, v))| bind(v, i + 1)).collect::<k0_core::Result<Vec<_>>>()?;
                p.push(SqlV::Integer(existing));
                self.db.run(&sql, &p)?;
            }
            return Ok(Some(existing));
        }
        let sql = format!(
            "INSERT OR IGNORE INTO {t} ({}) VALUES ({})",
            fields.iter().map(|(k, _)| format!("\"{k}\"")).collect::<Vec<_>>().join(", "),
            fields.iter().map(|_| "?").collect::<Vec<_>>().join(", ")
        );
        let p = fields.iter().enumerate().map(|(i, (_, v))| bind(v, i + 1)).collect::<k0_core::Result<Vec<_>>>()?;
        let (n, last) = self.db.run(&sql, &p)?;
        Ok(if n > 0 && last != 0 { Some(last) } else { id_of_uid(self.db, t, uid)? })
    }

    fn drop_row(&self, tbl: &str, uid: &Value) -> k0_core::Result<()> {
        if let Some(t) = synced(tbl) {
            if js::truthy(uid) {
                self.db.run(&format!("DELETE FROM {t} WHERE uid = ?"), &[bind(uid, 1)?])?;
            }
        }
        Ok(())
    }
}

fn apply_remote(db: &Db, f: impl FnOnce(&Remote) -> k0_core::Result<()>) -> k0_core::Result<()> {
    let mut columns = vec![];
    for t in SYNCED {
        let names = db.all("SELECT name FROM pragma_table_info(?)", &[SqlV::Text(t.into())])?;
        columns.push((t, names.iter().filter_map(|r| js::s(r, "name").map(String::from)).collect()));
    }
    let remote = Remote { db, columns };
    quietly(db, || f(&remote))
}

/// One row of `renumberAll`'s plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Renumbered {
    pub kind: String,
    pub id: i64,
    pub project_path: Value,
    pub title: Value,
    pub old: String,
    pub key_num: i64,
    pub new: String,
}

impl Renumbered {
    pub fn to_json(&self) -> Value {
        json!({"kind": self.kind, "id": self.id, "project_path": self.project_path, "title": self.title,
               "old": self.old, "key_num": self.key_num, "new": self.new})
    }
}

/// The text with every whole `K<n>` / `K~<n>` the map knows replaced in one pass:
/// `text.replace(/(?<![\w~])K~?\d+(?![\w])/g, k => map.get(k) ?? k)`.
pub fn rewrite_keys(text: &str, map: &std::collections::HashMap<String, String>) -> String {
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut from = 0;
    while i < b.len() {
        if b[i] == b'K' && (i == 0 || !(word(b[i - 1]) || b[i - 1] == b'~')) {
            let mut j = i + 1;
            if j < b.len() && b[j] == b'~' {
                j += 1;
            }
            let d = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j > d && (j == b.len() || !word(b[j])) {
                let k = &text[i..j];
                out.push_str(&text[from..i]);
                out.push_str(map.get(k).map(String::as_str).unwrap_or(k));
                i = j;
                from = j;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[from..]);
    out
}

/// `renumberAll({start, apply})`: the one-time move to account-wide numbers — every story and epic
/// in the order it was made, numbered from `start`, with the keys written inside the texts moved
/// too (only within their own repository, in one pass). Returns the plan and how many texts
/// change; with `apply` false nothing is written.
pub fn renumber_all(db: &Db, start: i64, apply: bool) -> k0_core::Result<(Vec<Renumbered>, usize)> {
    let rows = db.all(
        "SELECT 'story' AS kind, id, key_num, project_path, title, created_at FROM story
       UNION ALL
       SELECT 'epic', id, key_num, project_path, title, created_at FROM epic
       ORDER BY created_at, kind, id",
        &[],
    )?;
    let plan: Vec<Renumbered> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let k = js::i(r, "key_num").unwrap_or(0);
            Renumbered {
                kind: js::s(r, "kind").unwrap_or("").to_string(),
                id: js::i(r, "id").unwrap_or(0),
                project_path: js::or_null(r, "project_path"),
                title: js::or_null(r, "title"),
                old: if k < 0 { format!("K~{}", -k) } else { format!("K{k}") },
                key_num: start + i as i64,
                new: format!("K{}", start + i as i64),
            }
        })
        .collect();
    let mut by_repo: Vec<(Value, std::collections::HashMap<String, String>)> = vec![];
    for p in &plan {
        match by_repo.iter_mut().find(|(r, _)| *r == p.project_path) {
            Some((_, m)) => {
                m.insert(p.old.clone(), p.new.clone());
            }
            None => by_repo.push((p.project_path.clone(), [(p.old.clone(), p.new.clone())].into())),
        }
    }
    let rewrite = |repo: &Value, text: &Value| -> Value {
        let Some(map) = by_repo.iter().find(|(r, _)| r == repo).map(|(_, m)| m) else { return text.clone() };
        match text {
            Value::String(s) if !s.is_empty() => Value::String(rewrite_keys(s, map)),
            other => other.clone(),
        }
    };
    let texts: [(&str, &[&str], &str); 6] = [
        ("story", &["title", "description", "body", "prompt", "plan", "state_reason"], "project_path"),
        ("epic", &["title", "body", "state_reason"], "project_path"),
        ("decision", &["text"], "COALESCE((SELECT project_path FROM story WHERE id = decision.story_id), (SELECT project_path FROM epic WHERE id = decision.epic_id))"),
        ("round", &["question", "answer"], "COALESCE((SELECT project_path FROM story WHERE id = round.story_id), (SELECT project_path FROM epic WHERE id = round.epic_id))"),
        ("story_log", &["text"], "(SELECT project_path FROM story WHERE id = story_log.story_id)"),
        ("check_item", &["text", "evidence"], "(SELECT project_path FROM story WHERE id = check_item.story_id)"),
    ];
    let mut changes: Vec<(&str, i64, Vec<(&str, Value)>)> = vec![];
    for (table, cols, repo_expr) in texts {
        let rows = db.all(&format!("SELECT id, {repo_expr} AS repo, {} FROM {table}", cols.join(", ")), &[])?;
        for r in rows {
            let repo = js::or_null(&r, "repo");
            let set: Vec<(&str, Value)> = cols
                .iter()
                .filter_map(|c| {
                    let was = js::or_null(&r, c);
                    let now = rewrite(&repo, &was);
                    (now != was).then_some((*c, now))
                })
                .collect();
            if !set.is_empty() {
                changes.push((table, js::i(&r, "id").unwrap_or(0), set));
            }
        }
    }
    let n_changes = changes.len();
    if apply {
        transaction(db, || {
            for p in &plan {
                let table = if p.kind == "epic" { "epic" } else { "story" };
                db.run(&format!("UPDATE {table} SET key_num = ? WHERE id = ?"), &[SqlV::Integer(p.key_num), SqlV::Integer(p.id)])?;
            }
            for (table, id, set) in &changes {
                let sql = format!(
                    "UPDATE {table} SET {} WHERE id = ?",
                    set.iter().map(|(k, _)| format!("{k} = ?")).collect::<Vec<_>>().join(", ")
                );
                let mut p = set.iter().enumerate().map(|(i, (_, v))| bind(v, i + 1)).collect::<k0_core::Result<Vec<_>>>()?;
                p.push(SqlV::Integer(*id));
                db.run(&sql, &p)?;
            }
            db.run("DELETE FROM key_seq", &[])?;
            db.run(
                "INSERT INTO key_seq (project_path, next) VALUES (?, ?)
     ON CONFLICT(project_path) DO UPDATE SET next = excluded.next",
                &[SqlV::Text(String::new()), SqlV::Integer(start + plan.len() as i64)],
            )?;
            Ok(())
        })?;
    }
    Ok((plan, n_changes))
}

// ── Up ───────────────────────────────────────────────────────────────────────

/// `documentFor(entry)` without the project: the document as the database has it, and the
/// `project_path` to name once the database has been let go.
fn document_rows(db: &Db, entry: &Row) -> k0_core::Result<(Value, Option<String>)> {
    let tbl = js::s(entry, "tbl").unwrap_or("");
    let row = if js::s(entry, "op") == Some("delete") { None } else { sync_row(db, tbl, &js::or_null(entry, "row_id"))? };
    let Some(row) = row else {
        return Ok((
            json!({"kind": tbl, "uid": js::or_null(entry, "uid"), "deleted": true, "data": {}, "changed_at": js::or_null(entry, "at")}),
            None,
        ));
    };
    let refs = refs(tbl).unwrap_or(&[]);
    let skip = local_only(tbl);
    let mut data = Row::new();
    for (k, v) in &row {
        if k == "_rowid" || k == "id" || k == "uid" || skip.contains(&k.as_str()) {
            continue;
        }
        match refs.iter().find(|(c, _)| c == k) {
            Some((_, to)) => {
                let there = match (tbl, v) {
                    ("ticket", Value::Null) => tickets::waiting_story(db, &js::or_null(&row, "uid"))?,
                    _ => uid_of(db, to, v)?,
                };
                data.insert(format!("{k}_uid"), there);
            }
            None => {
                data.insert(k.clone(), v.clone());
            }
        }
    }
    // A ticket may be about a project and no repository of it yet.
    let project =
        row.get("project_path").filter(|p| tbl != "ticket" || !p.is_null()).map(|p| js::str_or_empty(Some(p)));
    Ok((
        json!({"kind": tbl, "uid": js::or_null(&row, "uid"), "deleted": false, "data": data, "changed_at": js::or_null(entry, "at")}),
        project,
    ))
}

fn with_project(app: &App, mut doc: Value, project: Option<String>) -> Value {
    if let (Some(path), Some(Value::Object(data))) = (project, doc.get_mut("data")) {
        let p = project_of(app, &path);
        data.insert("project_uid".into(), p.uid.into());
        data.insert("project_name".into(), p.name.into());
        data.insert("project_remote".into(), p.remote.into());
    }
    doc
}

/// `documentFor(entry)`: one outbox line as the document the cloud keeps.
pub fn document_for(app: &App, entry: &Row) -> CloudResult<Value> {
    let (doc, project) = document_rows(&app.db.lock().unwrap(), entry)?;
    Ok(with_project(app, doc, project))
}

// ── Down ─────────────────────────────────────────────────────────────────────

/// `localPath(data)`: the folder a project lives in here, if this machine has it; otherwise the
/// path it came with.
fn local_path(app: &App, data: &Row) -> Value {
    if js::opt_truthy(data.get("project_uid")) {
        let want = js::str_or_empty(data.get("project_uid"));
        if let Some((p, _)) = app.svc.sync.project_ids.lock().unwrap().iter().find(|(_, info)| info.uid == want) {
            return Value::String(p.clone());
        }
    }
    data.get("project_path").cloned().unwrap_or(Value::Null)
}

/// `apply(records)`: writes what came down. A change made here and not delivered yet wins over
/// anything the cloud sends back about the same row; a row whose owner has not arrived is left for
/// a later round. Returns `(applied, skipped)`.
pub fn apply(app: &App, db: &Db, records: &[Value]) -> k0_core::Result<(usize, usize)> {
    let spaces = apply_spaces(db, records)?;
    let (applied, skipped) = apply_board(app, db, records)?;
    Ok((applied + spaces, skipped))
}

/// The projects among what came down. They are written on the portal, never here, so nothing on
/// this machine can be newer and none of them goes back up.
fn apply_spaces(db: &Db, records: &[Value]) -> k0_core::Result<usize> {
    let mut n = 0;
    for r in records.iter().filter(|r| r.get("kind").and_then(Value::as_str) == Some("space")) {
        let uid = js::str_or_empty(r.get("uid"));
        if uid.is_empty() {
            continue;
        }
        if r.get("deleted").map(js::truthy).unwrap_or(false) {
            db.drop_space(&uid)?;
        } else {
            let data = r.get("data").cloned().unwrap_or(Value::Null);
            let changed = r.get("changed_at").map(js::to_number).filter(|n| n.is_finite()).unwrap_or(0.0) as i64;
            db.put_space(&uid, &data, changed)?;
        }
        n += 1;
    }
    Ok(n)
}

/// The copy of a file that was taken away in the cloud goes from here too.
fn forget_file(db: &Db, uid: &Value) -> k0_core::Result<()> {
    let had = db.get("SELECT local_path FROM ticket_attachment WHERE uid = ?", &[SqlV::Text(js::str_or_empty(Some(uid)))])?;
    if let Some(path) = had.as_ref().and_then(|r| js::s(r, "local_path")) {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

fn apply_board(app: &App, db: &Db, records: &[Value]) -> k0_core::Result<(usize, usize)> {
    let waiting: HashSet<String> =
        outbox_batch(db, 100_000)?.iter().filter_map(|e| js::s(e, "uid").map(String::from)).collect();
    let order = |r: &Value| {
        let k = r.get("kind").and_then(Value::as_str).unwrap_or("");
        APPLY_ORDER.iter().position(|x| *x == k).unwrap_or(APPLY_ORDER.len())
    };
    let mut todo: Vec<&Value> = records
        .iter()
        .filter(|r| {
            let k = r.get("kind").and_then(Value::as_str).unwrap_or("");
            refs(k).is_some() && k != "session"
        })
        .collect();
    todo.sort_by_key(|r| order(r));
    let mut applied = 0;
    let mut skipped = 0;
    apply_remote(db, |remote| {
        for r in &todo {
            let kind = r.get("kind").and_then(Value::as_str).unwrap_or("");
            let uid = r.get("uid").cloned().unwrap_or(Value::Null);
            if waiting.contains(&js::str_or_empty(Some(&uid))) && !uid.is_null() {
                skipped += 1;
                continue;
            }
            if r.get("deleted").map(js::truthy).unwrap_or(false) {
                if kind == "ticket_attachment" {
                    forget_file(db, &uid)?;
                }
                remote.drop_row(kind, &uid)?;
                applied += 1;
                continue;
            }
            let refs = refs(kind).unwrap_or(&[]);
            let mut row = Row::new();
            row.insert("uid".into(), uid.clone());
            let mut missing = false;
            let data = match r.get("data") {
                Some(Value::Object(d)) => d.clone(),
                _ => Row::new(),
            };
            for (k, v) in &data {
                // Written by a page and not by a k0: what it leaves empty keeps the table's own default.
                if v.is_null() && TICKET_TABLES.contains(&kind) {
                    let emptied = match k.as_str() {
                        "story_id_uid" => "story_id",
                        "held_status" => "held_status",
                        _ => continue,
                    };
                    row.insert(emptied.into(), Value::Null);
                    continue;
                }
                let col = k.strip_suffix("_uid");
                if let Some((c, to)) = col.and_then(|c| refs.iter().find(|(x, _)| *x == c)) {
                    let id = id_of_uid(db, to, v)?;
                    if js::truthy(v) && id.is_none() {
                        missing = true;
                    }
                    row.insert(c.to_string(), id.map(Value::from).unwrap_or(Value::Null));
                } else if !k.starts_with("project_") || k == "project_path" {
                    row.insert(k.clone(), v.clone());
                }
            }
            if row.contains_key("project_path") {
                row.insert("project_path".into(), local_path(app, &data));
            }
            let required = match kind {
                "session" | "decision_check" | "check_item" | "story_log" | "dependency" => Some("story_id"),
                k if k != "ticket" && TICKET_TABLES.contains(&k) => Some("ticket_id"),
                _ => None,
            };
            if missing && required.map(|c| row.get(c).map(Value::is_null).unwrap_or(true)).unwrap_or(false) {
                skipped += 1;
                continue;
            }
            remote.put(kind, &row)?;
            applied += 1;
        }
        Ok(())
    })?;
    Ok((applied, skipped))
}

// ── The round ────────────────────────────────────────────────────────────────

/// `needsMove()`: signed in, let in, and the board on this machine still has to be moved to the
/// account. Reads the cloud's session file, never the network.
pub fn needs_move(app: &App, db: &Db) -> bool {
    cloud::linked(app)
        && cloud::approved(app)
        && db.get_pref(MOVED).ok().flatten().unwrap_or_default() != me_id(app)
        && !db.board_is_empty().unwrap_or(true)
}

/// `String(cloud.me()?.id || '')`.
fn me_id(app: &App) -> String {
    cloud::me(app).get("id").filter(|v| js::truthy(v)).map(js::to_string).unwrap_or_default()
}

/// `status()`: the cloud's, with the sync's own.
pub fn status(app: &App) -> Value {
    let mut s = match cloud::status(app) {
        Value::Object(o) => o,
        _ => Row::new(),
    };
    let db = app.db.lock().unwrap();
    s.insert("recording".into(), db.sync_recording().unwrap_or(false).into());
    s.insert("pending".into(), db.outbox_size().unwrap_or(0).into());
    s.insert("provisional".into(), db.provisional_keys().map(|v| v.len()).unwrap_or(0).into());
    s.insert("needs_move".into(), needs_move(app, &db).into());
    drop(db);
    let (last, error) = app.svc.sync.last.lock().unwrap().clone();
    s.insert("last_sync".into(), json!(last));
    s.insert("sync_error".into(), json!(error));
    s.insert("deposits_error".into(), json!(deposits::error(app)));
    Value::Object(s)
}

/// `peekNext()`: the cloud's next number. There is no call to look without taking one — a number
/// asked for is a number handed out — so one is asked for and the move starts from exactly it,
/// kept half an hour for the same account.
fn peek_next(app: &App) -> CloudResult<i64> {
    let who = cloud::me(app).get("id").cloned().unwrap_or(Value::Null);
    if let Some((n, at, w)) = app.svc.sync.peeked.lock().unwrap().as_ref() {
        if js::now() - at < 30 * 60_000 && *w == who {
            return Ok(*n);
        }
    }
    let Some(n) = cloud::next_key(app) else {
        return Err(CloudError::new("k0 Cloud cannot be reached, so the board cannot be moved yet."));
    };
    *app.svc.sync.peeked.lock().unwrap() = Some((n, js::now(), who));
    Ok(n)
}

/// `movePlan()`: what the move would do — every story and epic, its old key and its new one.
pub fn move_plan(app: &App) -> CloudResult<Value> {
    let start = peek_next(app)?;
    let (rows, texts) = renumber_all(&app.db.lock().unwrap(), start, false)?;
    Ok(json!({"start": start, "rows": rows.iter().map(Renumbered::to_json).collect::<Vec<_>>(), "texts": texts}))
}

/// `BACKUPS`: where the copy taken before the move goes.
pub fn backups(app: &App) -> std::path::PathBuf {
    app.cfg.k0_home.join("backups")
}

/// `move()`: a copy of the database first, then the numbers, then the `.k0/` files, then the
/// cloud's counter past the whole board, then the first sync.
pub fn do_move(app: &App) -> CloudResult<Value> {
    if !cloud::linked(app) || !cloud::approved(app) {
        return Err(CloudError::new("Sign in, and be let in, before moving the board."));
    }
    let start = peek_next(app)?;
    let dir = backups(app);
    std::fs::create_dir_all(&dir).map_err(|e| CloudError::new(e.to_string()))?;
    let stamp = js::iso(js::now()).replace([':', '.'], "-");
    let backup = dir.join(format!("k0-before-cloud-{stamp}.db")).to_string_lossy().into_owned();
    let map = dir.join(format!("k0-before-cloud-{stamp}.keys.json")).to_string_lossy().into_owned();
    let rows = {
        let db = app.db.lock().unwrap();
        db.backup_to(&backup)?;
        let (rows, _) = renumber_all(&db, start, true)?;
        let list: Vec<Value> = rows
            .iter()
            .map(|r| json!({"kind": r.kind, "project": r.project_path, "title": r.title, "old": r.old, "new": r.new}))
            .collect();
        std::fs::write(&map, js::stringify_pretty(&Value::Array(list), 2)).map_err(|e| CloudError::new(e.to_string()))?;
        let on = app.backlog_on();
        for r in &rows {
            if r.old != r.new {
                // `.k0/` reports its own errors where it is written; the numbers are moved regardless.
                let _ = mirror::rename_key(&db, on, &r.kind, r.id, &r.old);
            }
        }
        rows
    };
    if !rows.is_empty() {
        cloud::reserve_keys(app, start + rows.len() as i64 - 1)?;
    }
    *app.svc.sync.peeked.lock().unwrap() = None;
    app.db.lock().unwrap().set_pref(MOVED, &me_id(app))?;
    attach(app);
    round(app);
    Ok(json!({"moved": rows.len(), "start": start, "backup": backup, "map": map}))
}

/// `attach()`: links the board to the account that just signed in — keys from the cloud, changes
/// recorded — unless the board still has to be moved.
pub fn attach(app: &App) -> bool {
    if !cloud::linked(app) || !cloud::approved(app) {
        return false;
    }
    let who = me_id(app);
    let db = app.db.lock().unwrap();
    let moved = db.get_pref(MOVED).ok().flatten().unwrap_or_default();
    if db.board_is_empty().unwrap_or(false) && moved != who {
        let _ = db.set_pref(MOVED, &who);
    }
    if needs_move(app, &db) {
        return false;
    }
    db.use_cloud_keys(true);
    if !db.sync_recording().unwrap_or(false) {
        let _ = db.set_sync_recording(true, true);
    }
    true
}

/// `detach()`: signed out — keys are counted here again and nothing more is queued.
pub fn detach(app: &App) {
    tickets::forget(app);
    let db = app.db.lock().unwrap();
    db.use_cloud_keys(false);
    let _ = db.set_sync_recording(false, false);
}

/// `giveRealKeys()`: stories made offline get their number, oldest first, one request each.
fn give_real_keys(app: &App) -> CloudResult<()> {
    let rows = app.db.lock().unwrap().provisional_keys()?;
    for row in rows {
        let Some(n) = cloud::next_key(app) else { return Ok(()) };
        let kind = js::s(&row, "kind").unwrap_or("").to_string();
        let id = js::i(&row, "id").unwrap_or(0);
        let db = app.db.lock().unwrap();
        if let Some(was) = db.assign_key(&kind, id, n)? {
            // `.k0/` is a courtesy copy; its own errors are reported where it is written.
            let _ = mirror::rename_key(&db, app.backlog_on(), &kind, id, &was);
        }
    }
    Ok(())
}

/// `sendUp()`: the outbox, two hundred lines at a time, twenty batches a round at most.
fn send_up(app: &App, with_tickets: bool) -> CloudResult<()> {
    for _ in 0..20 {
        let (batch, docs) = {
            let db = app.db.lock().unwrap();
            let batch = if with_tickets { outbox_batch(&db, 200)? } else { outbox_without_tickets(&db, 200)? };
            let docs = batch.iter().map(|e| document_rows(&db, e)).collect::<k0_core::Result<Vec<_>>>()?;
            (batch, docs)
        };
        if batch.is_empty() {
            return Ok(());
        }
        let docs: Vec<Value> = docs.into_iter().map(|(d, p)| with_project(app, d, p)).collect();
        cloud::push(app, &docs)?;
        outbox_done(&app.db.lock().unwrap(), &batch)?;
        app.svc.sync.pushed.fetch_add(batch.len() as i64, Ordering::SeqCst);
    }
    Ok(())
}

/// `learnProjects()`: every repository on this machine, named the way the cloud names it, once per
/// run, so a row from another machine lands in the folder this machine has it in.
fn learn_projects(app: &App) {
    if app.svc.sync.known.swap(true, Ordering::SeqCst) {
        return;
    }
    let list = {
        let db = app.db.lock().unwrap();
        app.projects.list(&db)
    };
    if let Ok(list) = list {
        for p in list {
            project_of(app, &p.path);
        }
    }
}

/// How often the list of repositories is read again to see whether it changed.
const PROJECTS_EVERY: i64 = 60_000;

/// The repositories on this machine, as the cloud names them: the folders the board lists that are
/// git repositories. Runs `git`: never call it with the database held.
pub fn repositories(app: &App) -> Vec<Project> {
    let list = {
        let db = app.db.lock().unwrap();
        app.projects.list(&db)
    };
    let mut out: Vec<Project> = vec![];
    for p in list.unwrap_or_default() {
        if !std::path::Path::new(&p.path).join(".git").exists() {
            continue;
        }
        let info = project_of(app, &p.path);
        if !out.iter().any(|o| o.uid == info.uid) {
            out.push(info);
        }
    }
    out.sort_by(|a, b| a.uid.cmp(&b.uid));
    out
}

/// `project` rows: one per repository, its name and its `origin` and nothing else — no path, no
/// content — so the portal can offer them when somebody puts repositories in a project. Sent when
/// the list changes, read again once a minute at most.
fn send_projects(app: &App) -> CloudResult<()> {
    {
        let sent = app.svc.sync.sent_projects.lock().unwrap();
        if sent.0 != 0 && js::now() - sent.0 < PROJECTS_EVERY {
            return Ok(());
        }
    }
    let repos = repositories(app);
    let print = repos.iter().map(|p| format!("{}\t{}\t{}", p.uid, p.name, p.remote)).collect::<Vec<_>>().join("\n");
    let unchanged = app.svc.sync.sent_projects.lock().unwrap().1 == print;
    if !unchanged {
        let now = js::now();
        let docs: Vec<Value> = repos
            .iter()
            .map(|p| json!({"kind": "project", "uid": p.uid, "deleted": false, "changed_at": now,
                            "data": {"name": p.name, "remote": p.remote}}))
            .collect();
        cloud::push(app, &docs)?;
    }
    *app.svc.sync.sent_projects.lock().unwrap() = (js::now(), print);
    Ok(())
}

/// The repositories already named this run that are still on this machine: `(uid, folder)`, the
/// first folder when the same repository is checked out twice.
pub fn local_repositories(app: &App) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for (path, p) in app.svc.sync.project_ids.lock().unwrap().iter() {
        if !out.iter().any(|(uid, _)| *uid == p.uid) && std::path::Path::new(path).join(".git").exists() {
            out.push((p.uid.clone(), path.clone()));
        }
    }
    out
}

/// `GET /api/spaces`: the projects as they came down, each repository with the folder it is in
/// on this machine, or `path: null` when this machine does not have it. `paths` are all its
/// folders, for a repository cloned more than once; `path` is the first.
pub fn spaces(app: &App) -> k0_core::Result<Value> {
    let here = repositories(app);
    let paths: Vec<(String, String)> =
        app.svc.sync.project_ids.lock().unwrap().iter().map(|(path, p)| (p.uid.clone(), path.clone())).collect();
    let rows = app.db.lock().unwrap().spaces()?;
    let list: Vec<Value> = rows
        .into_iter()
        .map(|mut r| {
            let repos: Vec<Value> = r
                .get("repos")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|u| {
                    let uid = js::str_or_empty(Some(u));
                    let known = here.iter().find(|p| p.uid == uid);
                    let folders: Vec<&String> = paths.iter().filter(|(id, _)| *id == uid).map(|(_, p)| p).collect();
                    json!({"uid": uid, "name": known.map(|p| p.name.clone()), "path": folders.first(), "paths": folders})
                })
                .collect();
            r.insert("repos".into(), Value::Array(repos));
            Value::Object(r)
        })
        .collect();
    Ok(Value::Array(list))
}

/// What the project a repository is in has for its stories: the names of its modules, and the
/// types it adds to everybody's.
#[derive(Clone, Debug, Default)]
pub struct Labels {
    pub modules: Vec<String>,
    pub extra_types: Vec<String>,
}

impl Labels {
    /// Every type a story there may have.
    pub fn types(&self) -> Vec<String> {
        k0_core::db::types_with(&self.extra_types)
    }
}

/// The labels of every repository this machine knows to be in a project, by local path. Only what the sync has already learnt about the repositories is used: it never runs
/// `git`, so it is safe with the database held. A repository in no project is not in the map.
pub fn labels_by_repo(app: &App, db: &k0_core::db::Db) -> std::collections::HashMap<String, Labels> {
    let paths: Vec<(String, String)> =
        app.svc.sync.project_ids.lock().unwrap().iter().map(|(path, p)| (p.uid.clone(), path.clone())).collect();
    let mut out = std::collections::HashMap::new();
    for space in db.spaces().unwrap_or_default() {
        let names: Vec<String> = space
            .get("modules")
            .and_then(Value::as_array)
            .map(|ms| {
                ms.iter()
                    .filter_map(|m| m.get("name").and_then(Value::as_str).or(m.as_str()))
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let labels = Labels { modules: names, extra_types: k0_core::db::extra_types(&space) };
        for u in space.get("repos").and_then(Value::as_array).cloned().unwrap_or_default() {
            let uid = js::str_or_empty(Some(&u));
            // Every clone of it: two folders with the same origin are one repository to the cloud.
            for (_, path) in paths.iter().filter(|(id, _)| *id == uid) {
                out.insert(path.clone(), labels.clone());
            }
        }
    }
    out
}

/// On start, when there are projects: learns which folder is which repository, on a thread of its
/// own. A sync round does it too, but only with k0 Cloud answering, and the modules are already
/// here: offline, the board would show none and refuse a good one.
pub fn learn_for_modules(app: &App) {
    if app.db.lock().unwrap().spaces().is_ok_and(|s| s.is_empty()) {
        return;
    }
    let app = app.arc();
    std::thread::spawn(move || {
        repositories(&app);
    });
}

/// The cloud's uid for a repository the sync has already learnt about; never runs `git`.
pub fn known_uid(app: &App, project_path: &str) -> Option<String> {
    app.svc.sync.project_ids.lock().unwrap().iter().find(|(p, _)| p == project_path).map(|(_, p)| p.uid.clone())
}

/// What a story in this repository may have: its project's, or only everybody's types.
pub fn labels_of(app: &App, db: &k0_core::db::Db, project_path: &str) -> Labels {
    labels_by_repo(app, db).remove(project_path).unwrap_or_default()
}

/// The modules a story in this repository may have: its project's, or none.
pub fn modules_of(app: &App, db: &k0_core::db::Db, project_path: &str) -> Vec<String> {
    labels_of(app, db, project_path).modules
}

/// Why the `type` or `module` in a request cannot be taken for a story that is, or is about to
/// be, in `project_path`. A module is checked only when one is sent.
pub fn labels_refusal(app: &App, db: &k0_core::db::Db, project_path: &str, body: &js::Row) -> Option<String> {
    if body.get("type").is_none() && body.get("module").is_none() {
        return None;
    }
    let labels = labels_of(app, db, project_path);
    if let Some(why) = body.get("type").and_then(|v| k0_core::db::type_refusal(&labels.types(), v)) {
        return Some(why);
    }
    k0_core::db::module_refusal(&labels.modules, body.get("module")?)
}

/// `bringDown()`: what other machines changed, five hundred rows at a time. Whether that was all of
/// it: a round stops at ten thousand rows, and the next one goes on.
fn bring_down(app: &App) -> CloudResult<bool> {
    learn_projects(app);
    for _ in 0..20 {
        let rows = cloud::pull(app, cloud::pulled_to(app), 500)?;
        if rows.is_empty() {
            return Ok(true);
        }
        {
            let db = app.db.lock().unwrap();
            let ready = tickets::hold_early(&db, &rows)?;
            apply(app, &db, &ready)?;
        }
        cloud::set_pulled_to(app, rows.last().and_then(|r| r.get("seq")).unwrap_or(&Value::Null));
        app.svc.sync.pulled.fetch_add(rows.len() as i64, Ordering::SeqCst);
        if rows.len() < 500 {
            return Ok(true);
        }
    }
    Ok(false)
}

fn round_body(app: &App) -> CloudResult<bool> {
    let st = &app.svc.sync;
    // Who this is is asked again every ten minutes: an account can be let in, or shut out, from
    // the other side, and the board should notice without a restart.
    if cloud::me(app).is_null() || js::now() - st.asked_me.load(Ordering::SeqCst) > 10 * 60_000 {
        cloud::refresh_me(app)?;
        st.asked_me.store(js::now(), Ordering::SeqCst);
    }
    if !cloud::approved(app) {
        // Signed in, waiting to be let in: ask again now and then, and do nothing else.
        cloud::refresh_me(app)?;
        if !cloud::approved(app) {
            return Ok(false);
        }
    }
    if !attach(app) {
        return Ok(false);
    }
    let with_tickets = tickets::open(app);
    give_real_keys(app)?;
    if with_tickets {
        tickets::give_numbers(app)?;
    }
    send_up(app, with_tickets)?;
    send_projects(app)?;
    if bring_down(app)? {
        tickets::settle(app)?;
    }
    deposits::take(app);
    // Last: a file can take a minute, and nothing else should wait for it.
    tickets::fetch_files(app)?;
    Ok(true)
}

/// `round()`: one round. Never fails: a sync that failed says so in `status()` and tries again
/// next time. Latched: a round asked for while one runs answers with the status at once.
pub fn round(app: &App) -> Value {
    let st = &app.svc.sync;
    if st.running.load(Ordering::SeqCst) || !cloud::enabled(app) || !cloud::linked(app) {
        return status(app);
    }
    if st.running.swap(true, Ordering::SeqCst) {
        return status(app);
    }
    // First, and for whoever waits to be let in too: what the board does next does not touch them.
    super::report::send_waiting(app);
    match round_body(app) {
        Ok(true) => *st.last.lock().unwrap() = (Some(js::now()), None),
        Ok(false) => {}
        Err(err) => {
            if !err.offline {
                let code = err.status.map(|s| s.to_string()).unwrap_or_default();
                journal::note_in(&app.cfg.k0_home, "The board could not be synced", &code);
            }
            st.last.lock().unwrap().1 = Some(if err.offline {
                "Offline — the board carries on and catches up when k0 Cloud is back.".into()
            } else {
                err.message
            });
        }
    }
    st.running.store(false, Ordering::SeqCst);
    status(app)
}

/// `start()`: a round now and every five seconds while the server runs, on a thread of its own
/// that ends with `stop()` or the server stopping. Like Node it runs whenever the cloud is
/// enabled; a round with nobody signed in returns at once and asks nothing.
pub fn start(app: &App) {
    start_every(app, Duration::from_millis(5000));
}

pub fn start_every(app: &App, every: Duration) {
    let st = &app.svc.sync;
    if st.timer.load(Ordering::SeqCst) != 0 || !cloud::enabled(app) {
        return;
    }
    if cloud::linked(app) && cloud::approved(app) {
        attach(app);
    }
    let generation = st.generation.fetch_add(1, Ordering::SeqCst) + 1;
    st.timer.store(generation, Ordering::SeqCst);
    let weak = app.weak();
    std::thread::spawn(move || {
        loop {
            {
                let Some(app) = weak.upgrade() else { return };
                if app.stopping.load(Ordering::SeqCst) || app.svc.sync.timer.load(Ordering::SeqCst) != generation {
                    return;
                }
                round(&app);
            }
            let until = std::time::Instant::now() + every;
            while std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50).min(every));
                let Some(app) = weak.upgrade() else { return };
                if app.stopping.load(Ordering::SeqCst) || app.svc.sync.timer.load(Ordering::SeqCst) != generation {
                    return;
                }
            }
        }
    });
}

/// Whether a round is running now.
pub fn running(app: &App) -> bool {
    app.svc.sync.running.load(Ordering::SeqCst)
}

/// `stop()`: the loop ends at its next look.
pub fn stop(app: &App) {
    app.svc.sync.timer.store(0, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_a_repository_lives() {
        // cloud.test.mjs, "Where a repository lives".
        assert_eq!(
            normalise_remote("git@github.com:alessio-ragni/k0-board.git"),
            normalise_remote("https://github.com/alessio-ragni/k0-board")
        );
        assert_eq!(normalise_remote("git@github.com:alessio-ragni/k0-board.git"), "github.com/alessio-ragni/k0-board");
        assert_eq!(normalise_remote("https://user:secret@github.com/a/b.git"), "github.com/a/b");
        assert_eq!(normalise_remote(""), "");
        assert_eq!(normalise_remote("ssh://git@GitHub.com:22/a/b.git"), "github.com/a/b");
        // As in Node: `.git` goes before the trailing slash does.
        assert_eq!(normalise_remote("https://github.com/a/b.git/"), "github.com/a/b.git");
        assert_eq!(normalise_remote("/just/a/path.git"), "/just/a/path");
    }

    #[test]
    fn a_derived_uid_is_stable_and_shaped_like_a_uuid() {
        let a = derived_uid("remote:github.com/a/b");
        assert_eq!(a, derived_uid("remote:github.com/a/b"));
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "5");
        assert!("89ab".contains(&a[19..20]));
    }

    #[test]
    fn keys_in_text_are_rewritten_whole() {
        let map: std::collections::HashMap<String, String> =
            [("K1".to_string(), "K7".to_string()), ("K~2".to_string(), "K8".to_string())].into();
        assert_eq!(rewrite_keys("see K1, K~2 and K12; xK1 K1a ~K1 K1·D3", &map), "see K7, K8 and K12; xK1 K1a ~K1 K7·D3");
    }
}

//! Tickets (`core/src/tickets.rs` has the rules): the addresses that read and change them, and
//! their half of a sync round — numbers, what a client wrote, the files attached.
//!
//! k0 Cloud may be older than tickets. Until it answers for their counter, a ticket's rows wait in
//! the outbox by themselves: sent with the rest they would be refused, and the whole board with
//! them. Nothing is lost meanwhile; a ticket made then has a provisional number (`T~3`).

use crate::App;
use crate::api::{Res, body_obj, e, send};
use crate::http::Req;
use crate::services::cloud::{self, CloudError, CloudResult};
use crate::services::sync;
use k0_core::db::TICKET_TABLES;
use k0_core::js::{self, Row};
use k0_core::tickets::{self, NewTicket};
use k0_core::{Db, backlog, mirror};
use rusqlite::types::Value as SqlV;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

#[derive(Default)]
pub struct State {
    /// The cloud knows tickets, and when it was last asked.
    open: AtomicBool,
    asked: AtomicI64,
    /// When everything the cloud had was last down here and read.
    heard: AtomicI64,
}

/// The pref naming the account whose counter this machine's tickets are numbered by.
const ACCOUNT: &str = "cloud.tickets";
/// How long before a cloud that did not know tickets is asked again.
const ASK_AGAIN: i64 = 60_000;

// ── The addresses ────────────────────────────────────────────────────────────

/// Writes the `.k0/` copy of a ticket's story: its file says where its tickets stand.
fn mirror_of(app: &App, db: &Db, ticket: &Value) -> Option<String> {
    ticket["story"]["id"].as_i64().and_then(|id| crate::api::mirror_story(app, db, id))
}

fn answer(app: &App, db: &Db, id: i64) -> Res {
    let view = db.ticket_view(id).map_err(e)?;
    let note = mirror_of(app, db, &view);
    crate::api::wrote(view, note)
}

fn no(code: u16, why: impl Into<String>) -> Res {
    send(code, json!({"error": why.into()}))
}

/// The project a repository is in, if it is in one.
fn space_of(app: &App, db: &Db, repo: &str) -> Option<String> {
    let uid = sync::known_uid(app, repo)?;
    db.spaces().ok()?.iter().find(|s| s["repos"].as_array().is_some_and(|r| r.iter().any(|u| u == uid.as_str()))).and_then(|s| {
        js::s(s, "uid").map(String::from)
    })
}

/// Why a type or a module cannot be a ticket's, in the repository or the project it belongs to.
fn labels_refusal(app: &App, db: &Db, repo: &str, space: Option<&str>, body: &Row) -> Option<String> {
    let labels = if repo.is_empty() {
        let spaces = db.spaces().unwrap_or_default();
        let found = spaces.iter().find(|s| js::s(s, "uid") == space);
        let list = found.and_then(|s| s["modules"].as_array().cloned()).unwrap_or_default();
        sync::Labels {
            modules: list.iter().filter_map(|m| m["name"].as_str().map(String::from)).collect(),
            extra_types: found.map(k0_core::db::extra_types).unwrap_or_default(),
        }
    } else {
        sync::labels_of(app, db, repo)
    };
    let kind = body.get("type").and_then(|v| k0_core::db::type_refusal(&labels.types(), v));
    kind.or_else(|| body.get("module").and_then(|v| k0_core::db::module_refusal(&labels.modules, v)))
        .map(|why| why.replace("A story's", "A ticket's").replace("a story here", "a ticket here"))
}

/// The story a request names by its key, or why there is none.
fn story_named(db: &Db, key: &Value) -> Result<Option<Row>, String> {
    let key = js::trim(&js::to_string(key)).to_string();
    let digits = key.strip_prefix(['K', 'k']).unwrap_or(&key);
    match digits.parse::<u32>() {
        Ok(n) => db.get_story_by_key_anywhere(n as f64).map_err(e),
        Err(_) => Ok(None),
    }
}

pub fn api(app: &App, req: &Req, seg: &[&str]) -> Res {
    let m = req.method.as_str();
    match (m, seg.len()) {
        ("GET", 2) => {
            let db = app.db.lock().unwrap();
            send(200, json!(db.list_tickets(req.param("repo"), req.param("space")).map_err(e)?))
        }
        ("POST", 2) => create(app, &body_obj(&req.body()?, "title")?),
        ("GET" | "PATCH", 3) | ("POST", 4) => {
            let body = if m == "GET" { Row::new() } else { body_obj(&req.body()?, "status")? };
            let db = app.db.lock().unwrap();
            let Some(t) = db.ticket_by_key(seg[2]).map_err(e)? else {
                return no(404, "Ticket not found");
            };
            let id = js::i(&t, "id").unwrap_or(0);
            match (m, seg.get(3).copied()) {
                ("GET", _) => send(200, db.ticket_view(id).map_err(e)?),
                ("PATCH", _) => patch(app, &db, &t, id, &body),
                (_, Some("comment")) => {
                    if let Some(why) = tickets::comment_refusal(&body) {
                        return no(400, why);
                    }
                    let voice = js::s(&body, "voice").filter(|v| !v.is_empty()).unwrap_or("ai");
                    db.comment_ticket(id, voice, js::s(&body, "author").unwrap_or(""), js::s(&body, "text").unwrap_or("")).map_err(e)?;
                    answer(app, &db, id)
                }
                _ => no(404, "No such endpoint"),
            }
        }
        _ => no(404, "No such endpoint"),
    }
}

fn create(app: &App, body: &Row) -> Res {
    if let Some(why) = tickets::refusal(body) {
        return no(400, why);
    }
    let word = |k: &str| js::trim(js::s(body, k).unwrap_or("")).to_string();
    if word("title").is_empty() && word("original").is_empty() {
        return no(400, "A ticket needs `original`, what the client wrote, or a `title`.");
    }
    let mut new = NewTicket {
        source: Some(word("source")).filter(|s| !s.is_empty()).unwrap_or_else(|| "claude".into()),
        requester: word("requester"),
        requester_id: Some(word("requester_id")),
        title: word("title"),
        original: js::s(body, "original").unwrap_or("").to_string(),
        kind: word("type"),
        module: word("module"),
        blocking: js::opt_truthy(body.get("blocking")),
        blocking_scope: word("blocking_scope"),
        status: js::s(body, "status").map(String::from),
        requested_at: body.get("requested_at").and_then(Value::as_i64).filter(|n| *n > 0),
        ..Default::default()
    };
    {
        let db = app.db.lock().unwrap();
        if let Some(k) = body.get("story_key").filter(|v| js::truthy(v)) {
            let Some(s) = story_named(&db, k)? else {
                return no(400, format!("There is no {} here", js::to_string(k)));
            };
            new.story_id = js::i(&s, "id");
            new.project_path = js::s(&s, "project_path").map(String::from);
        } else if body.get("project_path").is_some_and(js::truthy) {
            new.project_path = crate::services::setup::repo_of(app, &db, body.get("project_path")).map_err(e)?;
            if new.project_path.is_none() {
                return no(400, "That is not a repository k0 can put a ticket in.");
            }
        }
        let asked = word("space_uid");
        if !asked.is_empty() && !db.spaces().map_err(e)?.iter().any(|s| js::s(s, "uid") == Some(asked.as_str())) {
            return no(400, "There is no such project: GET /api/spaces lists them.");
        }
        let repo = new.project_path.clone().unwrap_or_default();
        new.space_uid = if asked.is_empty() { space_of(app, &db, &repo) } else { Some(asked) };
        if new.project_path.is_none() && new.space_uid.is_none() {
            return no(400, "Say what the ticket is about: `story_key`, `project_path` or `space_uid`.");
        }
        if let Some(why) = labels_refusal(app, &db, &repo, new.space_uid.as_deref(), body) {
            return no(400, why);
        }
        new.cloud_keys = counted_by_cloud(app, &db);
    }
    // Asked for with the database let go. No answer is no trouble: the sync numbers it later.
    if new.cloud_keys && app.svc.tickets.open.load(Ordering::SeqCst) {
        new.cloud_key = cloud::next_ticket(app);
    }
    let db = app.db.lock().unwrap();
    let id = db.create_ticket(new).map_err(e)?;
    answer(app, &db, id)
}

fn patch(app: &App, db: &Db, t: &Row, id: i64, body: &Row) -> Res {
    if let Some(why) = tickets::refusal(body) {
        return no(400, why);
    }
    if body.contains_key("original") || body.contains_key("requester") {
        return no(400, "What the client wrote, and who wrote it, is never changed: add a comment instead.");
    }
    let mut repo = js::s(t, "repo").unwrap_or("").to_string();
    let story_id = match body.get("story_key") {
        None => None,
        Some(k) if !js::truthy(k) => Some(None),
        Some(k) => {
            let Some(s) = story_named(db, k)? else {
                return no(400, format!("There is no {} here", js::to_string(k)));
            };
            repo = js::s(&s, "project_path").unwrap_or("").to_string();
            Some(js::i(&s, "id"))
        }
    };
    if let Some(why) = labels_refusal(app, db, &repo, js::s(t, "space_uid"), body) {
        return no(400, why);
    }
    db.patch_ticket(id, body, story_id).map_err(e)?;
    if story_id.is_some() {
        // The story it was on no longer has it.
        if let Some(was) = js::i(t, "story_id") {
            crate::api::mirror_story(app, db, was);
        }
    }
    answer(app, db, id)
}

// ── On the clock ─────────────────────────────────────────────────────────────

/// How recent the last word from the cloud has to be before its silence means anything.
const RECENT: i64 = 2 * 60_000;

/// Whether a client's silence can be believed. What they wrote is in the cloud first: a Mac that
/// was off or asleep for a week would otherwise validate a ticket they answered yesterday. Where
/// there is no cloud, no client can have written.
pub fn may_validate(app: &App, db: &Db) -> bool {
    !counted_by_cloud(app, db) || js::now() - app.svc.tickets.heard.load(Ordering::SeqCst) < RECENT
}

/// Once an hour: the tickets no client has answered for long enough are validated.
pub fn validate(app: &App, db: &Db) {
    if let Ok(stories) = db.validate_quiet_tickets(js::now()) {
        for id in stories {
            mirror::write_story(db, app.backlog_on(), id);
        }
    }
}

// ── Their half of a sync round ───────────────────────────────────────────────

/// Whether numbers are the cloud's to give: signed in now, or ever, since a number counted here
/// could be one the cloud gives to another machine.
fn counted_by_cloud(app: &App, db: &Db) -> bool {
    (cloud::linked(app) && cloud::approved(app)) || db.get_pref(ACCOUNT).ok().flatten().is_some_and(|w| !w.is_empty())
}

/// Whether the cloud takes tickets. Asked by name of their counter, without taking a number; a
/// cloud that does not know it yet is asked again in a minute. The first time this account's does,
/// its numbers and this machine's are brought together and everything is read once more from the
/// start: a k0 older than tickets has gone past theirs without keeping them.
pub fn open(app: &App) -> bool {
    let st = &app.svc.tickets;
    if st.open.load(Ordering::SeqCst) {
        return true;
    }
    if js::now() - st.asked.load(Ordering::SeqCst) < ASK_AGAIN {
        return false;
    }
    st.asked.store(js::now(), Ordering::SeqCst);
    let yes = meet(app).is_ok();
    st.open.store(yes, Ordering::SeqCst);
    yes
}

fn meet(app: &App) -> CloudResult<()> {
    let who = cloud::me(app).get("id").map(js::to_string).unwrap_or_default();
    let next = cloud::reserve_tickets(app, 0)?;
    let (known, highest) = {
        let db = app.db.lock().unwrap();
        (db.get_pref(ACCOUNT)?.unwrap_or_default() == who, db.highest_ticket()?)
    };
    if known {
        return Ok(());
    }
    if next <= 1 {
        cloud::reserve_tickets(app, highest)?;
    } else {
        // Not those the cloud has: they can be here before their counter ever answered, and their
        // number is the one the client reads.
        let there = cloud::ticket_numbers(app)?;
        app.db.lock().unwrap().unnumber_tickets(&there)?;
    }
    cloud::set_pulled_to(app, &json!(0));
    app.db.lock().unwrap().set_pref(ACCOUNT, &who)?;
    Ok(())
}

/// Forgets what the last account's cloud could do.
pub fn forget(app: &App) {
    app.svc.tickets.open.store(false, Ordering::SeqCst);
    app.svc.tickets.asked.store(0, Ordering::SeqCst);
    app.svc.tickets.heard.store(0, Ordering::SeqCst);
    // These come down again at the next sign-in. The tickets' links stay: signing in sends the
    // whole board up first.
    let _ = app.db.lock().unwrap().run("DELETE FROM ticket_early WHERE kind <> 'ticket'", &[]);
}

/// As if this k0 had just started: what it keeps only in memory is gone.
#[doc(hidden)]
pub fn woke(app: &App) {
    app.svc.tickets.open.store(false, Ordering::SeqCst);
    app.svc.tickets.asked.store(0, Ordering::SeqCst);
    app.svc.tickets.heard.store(0, Ordering::SeqCst);
}

/// Tickets made without the cloud get their number, oldest first.
pub fn give_numbers(app: &App) -> CloudResult<()> {
    let waiting = app.db.lock().unwrap().provisional_tickets()?;
    for id in waiting {
        let Some(n) = cloud::next_ticket(app) else { return Ok(()) };
        let db = app.db.lock().unwrap();
        if db.assign_ticket_number(id, n)? {
            mirror_of(app, &db, &db.ticket_view(id)?);
        }
    }
    Ok(())
}

/// Keeps in `ticket_early` what came down before what it points at, and answers the rows to write
/// now. A comment, a link, a file or an event needs its ticket: the whole row waits. A ticket does
/// not need its story to be seen: it is written without it, and what waits is the link, which still
/// goes up with the ticket meanwhile ([`waiting_story`]). A newer copy of a row takes the place of
/// one that waits. What never comes is waited for and nothing else.
pub fn hold_early(db: &Db, records: &[Value]) -> k0_core::Result<Vec<Value>> {
    let gone = |r: &Value| js::opt_truthy(r.get("deleted"));
    let coming: HashSet<String> =
        records.iter().filter(|r| r["kind"] == "ticket" && !gone(r)).map(|r| js::str_or_empty(r.get("uid"))).collect();
    let mut now = vec![];
    for r in records {
        let kind = r["kind"].as_str().unwrap_or("");
        if !TICKET_TABLES.contains(&kind) {
            now.push(r.clone());
            continue;
        }
        let uid = js::str_or_empty(r.get("uid"));
        let own = kind == "ticket";
        db.run("DELETE FROM ticket_early WHERE kind = ? AND uid = ?", &[SqlV::Text(kind.into()), SqlV::Text(uid.clone())])?;
        if gone(r) {
            if own {
                db.run(
                    "DELETE FROM ticket_early WHERE kind <> 'ticket' AND json_extract(record, '$.data.ticket_id_uid') = ?",
                    &[SqlV::Text(uid)],
                )?;
            }
            now.push(r.clone());
            continue;
        }
        let to = &r["data"][if own { "story_id_uid" } else { "ticket_id_uid" }];
        let here = !js::truthy(to)
            || (!own && coming.contains(&js::to_string(to)))
            || sync::id_of_uid(db, if own { "story" } else { "ticket" }, to)?.is_some();
        if !here {
            db.run(
                "INSERT INTO ticket_early (kind, uid, seq, record) VALUES (?, ?, ?, ?)",
                &[
                    SqlV::Text(kind.into()),
                    SqlV::Text(uid),
                    SqlV::Integer(r["seq"].as_i64().unwrap_or(0)),
                    SqlV::Text(r.to_string()),
                ],
            )?;
        }
        if here || own {
            now.push(r.clone());
        }
    }
    Ok(now)
}

/// The story the cloud says a ticket is on, when that story is not here yet. The ticket goes up
/// with it: saying "no story" would take the link away from everybody.
pub fn waiting_story(db: &Db, ticket: &Value) -> k0_core::Result<Value> {
    let row = db.get(
        "SELECT json_extract(record, '$.data.story_id_uid') AS story FROM ticket_early WHERE kind = 'ticket' AND uid = ?",
        &[SqlV::Text(js::str_or_empty(Some(ticket)))],
    )?;
    Ok(row.map(|r| js::or_null(&r, "story")).unwrap_or(Value::Null))
}

/// After everything has come down, and only then: what waited for a row that is here now is
/// written, the rest goes on waiting, and the rules are applied to what the client did.
pub fn settle(app: &App) -> CloudResult<()> {
    let db = app.db.lock().unwrap();
    // The cloud knows these links already: they are not sent back. A ticket put on another story
    // meanwhile stays there.
    sync::quietly(&db, || {
        db.run(
            "UPDATE ticket SET story_id = w.story_id
             FROM (SELECT e.uid, s.id AS story_id FROM ticket_early e
                   JOIN story s ON s.uid = json_extract(e.record, '$.data.story_id_uid') WHERE e.kind = 'ticket') AS w
             WHERE ticket.uid = w.uid AND ticket.story_id IS NULL",
            &[],
        )?;
        db.run(
            "DELETE FROM ticket_early WHERE kind = 'ticket' AND uid IN (SELECT uid FROM ticket WHERE story_id IS NOT NULL)",
            &[],
        )?;
        Ok(())
    })?;
    let ready: Vec<Value> = db
        .all(
            "SELECT record FROM ticket_early WHERE kind <> 'ticket'
             AND json_extract(record, '$.data.ticket_id_uid') IN (SELECT uid FROM ticket) ORDER BY seq",
            &[],
        )?
        .iter()
        .filter_map(|r| serde_json::from_str(js::s(r, "record")?).ok())
        .collect();
    if !ready.is_empty() {
        sync::apply(app, &db, &ready)?;
        db.run(
            "DELETE FROM ticket_early WHERE kind <> 'ticket'
             AND json_extract(record, '$.data.ticket_id_uid') IN (SELECT uid FROM ticket)",
            &[],
        )?;
    }
    let mut stories = vec![];
    sync::transaction(&db, || {
        stories = db.settle_tickets()?;
        Ok(())
    })?;
    for id in stories {
        mirror::write_story(&db, app.backlog_on(), id);
    }
    app.svc.tickets.heard.store(js::now(), Ordering::SeqCst);
    Ok(())
}

// ── Files ────────────────────────────────────────────────────────────────────

/// The biggest file brought down to this machine.
const FILE_LIMIT: i64 = 25 * 1024 * 1024;
const FILES_A_ROUND: i64 = 5;
const TRY_AGAIN: i64 = 10 * 60_000;

/// The name a file has here: its own uid, and the ending it came with when that is a plain one.
/// The client's name for it is only ever shown, never used as a path.
fn file_name(uid: &str, name: &str) -> String {
    let ending = name.rsplit_once('.').map(|(_, x)| x.to_ascii_lowercase());
    match ending.filter(|x| (1..=8).contains(&x.len()) && x.bytes().all(|b| b.is_ascii_alphanumeric())) {
        Some(x) => format!("{uid}.{x}"),
        None => uid.to_string(),
    }
}

fn is_uid(s: &str) -> bool {
    s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// Brings down the attachments that are not here yet, a few a round, into
/// `<K0_HOME>/cache/attachments/<ticket>/`. One that fails says why and is tried again later, after
/// the others: one that never answers must not keep them, or the rest of the sync, waiting.
pub fn fetch_files(app: &App) -> CloudResult<()> {
    let now = js::now();
    let rows = app.db.lock().unwrap().all(
        "SELECT a.id, a.uid, a.name, a.size, a.storage_path, t.uid AS ticket
         FROM ticket_attachment a JOIN ticket t ON t.id = a.ticket_id
         WHERE a.local_path IS NULL AND a.storage_path <> '' AND (a.tried_at IS NULL OR a.tried_at < ?)
         ORDER BY a.at, a.id LIMIT ?",
        &[SqlV::Integer(now - TRY_AGAIN), SqlV::Integer(FILES_A_ROUND)],
    )?;
    for r in rows {
        let got = fetch_file(app, &r);
        let silent = got.as_ref().is_err_and(|e| e.offline);
        let (path, trouble) = match got {
            Ok(p) => (SqlV::Text(p), SqlV::Null),
            Err(_) if silent => (SqlV::Null, SqlV::Text("k0 Cloud did not answer. k0 tries again by itself.".into())),
            Err(e) => (SqlV::Null, SqlV::Text(e.message)),
        };
        // This machine's own columns: the row has nothing new to say to the cloud.
        let db = app.db.lock().unwrap();
        db.conn().execute_batch("UPDATE sync_flag SET applying = 1").map_err(k0_core::Error::from)?;
        let wrote = db.run(
            "UPDATE ticket_attachment SET local_path = ?, trouble = ?, tried_at = ? WHERE id = ?",
            &[path, trouble, SqlV::Integer(js::now()), SqlV::Integer(js::i(&r, "id").unwrap_or(0))],
        );
        db.conn().execute_batch("UPDATE sync_flag SET applying = 0").map_err(k0_core::Error::from)?;
        wrote?;
        if silent {
            break;
        }
    }
    Ok(())
}

fn fetch_file(app: &App, r: &Row) -> CloudResult<String> {
    let word = |k: &str| js::s(r, k).unwrap_or("");
    let (ticket, uid) = (word("ticket"), word("uid"));
    if !is_uid(ticket) || !is_uid(uid) {
        return Err(CloudError::new("This file came with an id k0 does not recognise."));
    }
    let too_big = || CloudError::new("This file is over 25 MB: it stays in k0 Cloud.");
    if js::i(r, "size").unwrap_or(0) > FILE_LIMIT {
        return Err(too_big());
    }
    let bytes = cloud::attachment(app, word("storage_path"))?;
    if bytes.len() as i64 > FILE_LIMIT {
        return Err(too_big());
    }
    let dir = app.cfg.k0_home.join("cache").join("attachments").join(ticket);
    let path = dir.join(file_name(uid, word("name")));
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, bytes)).map_err(|e| CloudError::new(e.to_string()))?;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::{file_name, is_uid};

    #[test]
    fn a_clients_file_name_never_becomes_a_path() {
        assert_eq!(file_name("u", "Schermata.PNG"), "u.png");
        assert_eq!(file_name("u", "../../.zshrc"), "u.zshrc");
        assert_eq!(file_name("u", "a.b/../../c"), "u");
        assert_eq!(file_name("u", "no-ending"), "u");
        assert!(!is_uid("../../../../../../../../../etc/passwd") && is_uid("5f0c2c0e-0000-4000-8000-000000000001"));
    }
}

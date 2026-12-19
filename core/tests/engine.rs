//! The server-logic tests of `~/k0/test/` (db, migration, states, decisions, arrows, backlog,
//! recency, mirror), ported: each section names the Node file it comes from. They run on
//! databases and repositories of their own under the temporary directory, never on ~/.k0.

use k0_core::db::{NewEpic, NewStory};
use k0_core::js::{self, Row};
use k0_core::tickets::NewTicket;
use k0_core::{Db, backlog, mirror};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("k0-engine-{}-{}-{}", std::process::id(), name, N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fresh(name: &str) -> (Db, PathBuf) {
    let dir = scratch(name);
    let db = Db::open(dir.join("k0.db").to_str().unwrap()).unwrap();
    (db, dir)
}

fn row(v: Value) -> Row {
    v.as_object().unwrap().clone()
}

fn story(db: &Db, repo: &str, title: &str) -> Row {
    db.create_story(NewStory { title: title.into(), project_path: repo.into(), ..Default::default() }).unwrap()
}

fn id(r: &Row) -> i64 {
    js::i(r, "id").unwrap()
}

fn events(db: &Db, story_id: i64) -> String {
    db.all("SELECT status FROM session_event WHERE story_id = ? ORDER BY at, id", &[rusqlite::types::Value::Integer(story_id)])
        .unwrap()
        .iter()
        .map(|r| js::s(r, "status").unwrap().to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

fn pause() {
    std::thread::sleep(std::time::Duration::from_millis(3));
}

// ── db.test.mjs ──────────────────────────────────────────────────────────────

#[test]
fn a_story_is_born_lives_and_goes() {
    let (db, _d) = fresh("db");
    let s = db
        .create_story(NewStory { title: "Write the release notes".into(), project_path: "/tmp/r".into(), prompt: Some("start here".into()), ..Default::default() })
        .unwrap();
    assert_eq!(s["title"], "Write the release notes");
    assert_eq!(s["status"], "BACKLOG");
    assert_eq!(s["state"], "Backlog");
    assert_eq!(s["key"], "K1");
    assert_eq!(s["session_id"], Value::Null);
    assert_eq!(s["session_alive"], 0);
    assert_eq!(s["color"], "yellow");
    assert_eq!(s["description"], "");
    assert_eq!(s["created_at"], s["updated_at"]);
    assert_eq!(events(&db, id(&s)), "Backlog");
    assert!(js::s(&s, "uid").unwrap().len() == 36, "the insert trigger gives it a uid");

    // Keys are a counter, not a MAX(): a deleted K2 is never handed out again.
    let k2 = story(&db, "/tmp/r", "two");
    db.delete_story(id(&k2)).unwrap();
    assert_eq!(story(&db, "/tmp/other", "three")["key"], "K3");

    // Any state may follow any other; Done is completed_at, and only Done.
    pause();
    let done = db.set_state_str(id(&s), "Done").unwrap().unwrap();
    assert_eq!(done["status"], "COMPLETED");
    assert!(js::t(&done, "completed_at"));
    let back = db.set_state_str(id(&s), "Review").unwrap().unwrap();
    assert_eq!(back["completed_at"], Value::Null);
    assert_eq!(db.set_state_str(id(&s), "Nowhere").unwrap().unwrap()["state"], "Review");
    assert_eq!(events(&db, id(&s)), "Backlog Done Review");

    // Only the patchable columns move; booleans become numbers.
    let p = db.patch_story(id(&s), &row(json!({"title": "Renamed", "starred": true, "key_num": 99, "completed_at": 1}))).unwrap().unwrap();
    assert_eq!(p["title"], "Renamed");
    assert_eq!(p["starred"], 1);
    assert_eq!(p["key"], "K1");
    // A number in a text column is stored the way node:sqlite binds it: as a double.
    assert_eq!(db.patch_story(id(&s), &row(json!({"title": 5}))).unwrap().unwrap()["title"], "5.0");
    // A boolean is turned into a number first, as patchStory does; elsewhere it cannot be bound.
    assert_eq!(db.patch_story(id(&s), &row(json!({"title": true}))).unwrap().unwrap()["title"], "1.0");
    assert_eq!(k0_core::db::bind(&json!(true), 3).unwrap_err().0, "Provided value cannot be bound to SQLite parameter 3.");

    // A story cannot become its own ancestor.
    let task = db.create_story(NewStory { title: "t".into(), project_path: "/tmp/r".into(), parent_story_id: Some(id(&s)), ..Default::default() }).unwrap();
    let refused = db.patch_story(id(&s), &row(json!({"parent_story_id": id(&task)}))).unwrap().unwrap();
    assert_eq!(refused["parent_story_id"], Value::Null);
    db.delete_story(id(&s)).unwrap();
    assert!(db.get_story(id(&task)).unwrap().is_none(), "a task goes with its story");
    assert_eq!(db.all("SELECT * FROM session_event WHERE story_id = 1", &[]).unwrap().len(), 0);
}

// ── states.test.mjs ──────────────────────────────────────────────────────────

#[test]
fn sessions_and_the_two_axes() {
    let (db, _d) = fresh("states");
    let s = story(&db, "/tmp/r", "work");
    let sid = id(&s);
    db.set_auto_send(sid, false).unwrap();
    assert!(db.current_session(sid).unwrap().is_none(), "switching auto_send off makes no row");
    db.set_auto_send(sid, true).unwrap();
    let slot = db.get_story(sid).unwrap().unwrap();
    assert_eq!(slot["status"], "BACKLOG", "a row with no session id is no session");
    assert_eq!(slot["auto_send"], 1);

    // Talking about a story does not start the work.
    let a = db.attach_session(sid, "s-1", Some("k0-discuss")).unwrap().unwrap();
    assert_eq!(a["status"], "IDLE");
    assert_eq!(a["auto_send"], 1, "kept on the row that was waiting");
    db.apply_derived_status(sid, "WORKING", true, None).unwrap();
    assert_eq!(db.get_story(sid).unwrap().unwrap()["state"], "Backlog");
    // A dead session leaves IDLE behind and an ended_at.
    db.apply_derived_status(sid, "IDLE", false, None).unwrap();
    let dead = db.current_session(sid).unwrap().unwrap();
    assert_eq!(dead["alive"], 0);
    assert!(js::t(&dead, "ended_at"));

    // A second session closes the first off and keeps its history.
    pause();
    db.attach_session(sid, "s-2", Some("k0-work")).unwrap();
    assert_eq!(db.list_sessions(sid).unwrap().len(), 2);
    db.apply_derived_status(sid, "IDLE", true, None).unwrap();
    assert_eq!(db.get_story(sid).unwrap().unwrap()["state"], "Working", "the work has begun");
    assert_eq!(events(&db, sid), "Backlog WORKING IDLE Working");

    // Reopening a finished story starts its clock again.
    db.set_completed(sid, true).unwrap();
    let re = db.set_completed(sid, false).unwrap().unwrap();
    assert_eq!(re["state"], "Working");
    assert_eq!(re["status"], "IDLE");

    // A failed start leaves no trace.
    pause();
    db.attach_session(sid, "s-3", None).unwrap();
    db.detach_session(sid, Some("s-2")).unwrap();
    assert_eq!(db.get_story(sid).unwrap().unwrap()["session_id"], "s-2");
    assert_eq!(db.list_sessions(sid).unwrap().len(), 2);

    // /clear: the story follows its terminal to a new conversation.
    let row_id = js::i(&db.current_session(sid).unwrap().unwrap(), "id").unwrap();
    db.set_session_process(row_id, Some(42), Some("Mon")).unwrap();
    assert_eq!(db.set_session_process(row_id, Some(42), Some("Mon")).unwrap(), 0, "written only when it changed");
    db.rebind_session(row_id, "s-4").unwrap();
    let now = db.get_story(sid).unwrap().unwrap();
    assert_eq!(now["session_id"], "s-4");
    assert_eq!(now["session_pid"], 42);
    assert_eq!(db.story_of_session("s-2").unwrap(), Some(sid));

    // The close a session asks for, and its withdrawal.
    db.ask_close(sid, Some("/k0-done")).unwrap();
    assert_eq!(db.get_story(sid).unwrap().unwrap()["close_asked_by"], "/k0-done");
    db.cancel_close(sid).unwrap();
    assert_eq!(db.get_story(sid).unwrap().unwrap()["close_asked_at"], Value::Null);
}

// ── decisions.test.mjs ───────────────────────────────────────────────────────

#[test]
fn decisions_are_numbered_inherited_superseded_and_checked() {
    let (db, _d) = fresh("decisions");
    let epic = db.create_epic(NewEpic { title: "E".into(), project_path: "/tmp/r".into(), ..Default::default() }).unwrap();
    let eid = id(&epic);
    let e1 = db.add_epic_decision(eid, &row(json!({"text": "Keep it small"}))).unwrap();
    let e2 = db.add_epic_decision(eid, &row(json!({"text": "No deps"}))).unwrap();
    let s = db.create_story(NewStory { title: "S".into(), project_path: "/tmp/r".into(), epic_id: Some(eid), ..Default::default() }).unwrap();
    let sid = id(&s);
    let d1 = db.add_decision(sid, &row(json!({"text": "Use SQLite"}))).unwrap();
    let d2 = db.add_decision(sid, &row(json!({"text": "WAL", "source": "plan"}))).unwrap();
    let d7 = db.add_decision(sid, &row(json!({"text": "Numbered by hand", "n": 7}))).unwrap();
    assert_eq!((d1["n"].clone(), d2["n"].clone(), d7["n"].clone()), (json!(1), json!(2), json!(7)));
    assert_eq!(e1["n"], 1);

    let eff = db.effective_decisions(sid).unwrap();
    let labels: Vec<&str> = eff.iter().map(|d| js::s(d, "label").unwrap()).collect();
    assert_eq!(labels, ["K1·D1", "K1·D2", "D1", "D2", "D7"]);

    // Superseding: same owner only, never itself, null takes it back.
    assert_eq!(db.supersede_decision(id(&d1), Some(&json!(id(&e1)))).unwrap().unwrap()["superseded_by"], Value::Null);
    assert!(!db.may_supersede(id(&d1), &json!(id(&d1))).unwrap());
    assert!(db.may_supersede(id(&d1), &json!(id(&d2))).unwrap());
    assert_eq!(db.supersede_decision(id(&d1), Some(&json!(id(&d2)))).unwrap().unwrap()["superseded_by"], id(&d2));
    assert_eq!(db.supersede_decision(id(&d1), Some(&json!(""))).unwrap().unwrap()["superseded_by"], Value::Null);
    db.supersede_decision(id(&e1), Some(&json!(id(&e2)))).unwrap();
    assert!(db.decided_stories().unwrap().contains(&sid));

    // A run must answer every standing decision; the superseded one is not asked.
    let partial = json!([{"label": "D1", "verdict": "kept"}]);
    let missing: Vec<String> = db.unanswered(sid, Some(&partial)).unwrap().iter().map(|d| js::s(d, "label").unwrap().into()).collect();
    assert_eq!(missing, ["K1·D2", "D2", "D7"]);
    let run1 = json!([
        {"label": "K1·D2", "verdict": "kept"},
        {"decision_n": 1, "verdict": "KEPT "},
        {"decision_id": id(&d2), "verdict": "violated", "evidence": "a.rs:1"},
        {"label": "D7", "verdict": "n/a"},
        {"label": "D9", "verdict": "kept"},
        {"label": "D1", "verdict": "perhaps"}
    ]);
    assert!(db.unanswered(sid, Some(&run1)).unwrap().is_empty());
    assert_eq!(db.record_run_checks(sid, 1.0, Some(&run1)).unwrap(), 4);
    assert_eq!(db.latest_run(sid).unwrap(), 1);
    let open = db.open_violations(sid).unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0]["label"], "D2");
    // `na` does not clear a violation; a later `kept` does; silence says nothing.
    db.record_run_checks(sid, 2.0, Some(&json!([{"label": "D2", "verdict": "na"}]))).unwrap();
    assert_eq!(db.open_violations(sid).unwrap().len(), 1);
    db.record_run_checks(sid, 3.0, Some(&json!([{"label": "D1", "verdict": "kept"}]))).unwrap();
    assert_eq!(db.open_violations(sid).unwrap().len(), 1);
    let may = backlog::may_finish(&db, sid).unwrap();
    assert_eq!(may["ok"], false);
    assert!(may["why"].as_str().unwrap().contains("run 1 found a decision broken"));
    db.record_run_checks(sid, 4.0, Some(&json!([{"label": "D2", "verdict": "kept"}]))).unwrap();
    assert!(db.open_violations(sid).unwrap().is_empty());
    assert_eq!(backlog::may_finish(&db, sid).unwrap()["ok"], true);
    // Superseding a broken decision answers it too.
    db.record_run_checks(sid, 5.0, Some(&json!([{"label": "D7", "verdict": "violated"}]))).unwrap();
    let d8 = db.add_decision(sid, &row(json!({"text": "Replaces D7"}))).unwrap();
    db.supersede_decision(id(&d7), Some(&json!(id(&d8)))).unwrap();
    assert!(db.open_violations(sid).unwrap().is_empty());
    assert!(db.record_run_checks(sid, 6.0, Some(&json!({"no": 1}))).is_err(), "an object is not a list of verdicts");

    // Deleting the epic takes its discussion, not its stories.
    db.delete_epic(eid).unwrap();
    assert_eq!(db.get_story(sid).unwrap().unwrap()["epic_id"], Value::Null);
    assert_eq!(db.list_epic_decisions(eid).unwrap().len(), 0);
}

// ── arrows.test.mjs ──────────────────────────────────────────────────────────

#[test]
fn arrows_never_close_a_ring() {
    let (db, _d) = fresh("arrows");
    let a = id(&story(&db, "/tmp/a", "a"));
    let b = id(&story(&db, "/tmp/b", "b"));
    let c = id(&story(&db, "/tmp/a", "c"));
    assert_eq!(db.dependency_loop(a, a).unwrap(), Some(vec![a]));
    assert!(db.add_dependency(a, b).unwrap());
    assert!(db.add_dependency(b, c).unwrap());
    assert_eq!(db.dependency_loop(c, a).unwrap(), Some(vec![a, b, c]));
    assert!(!db.add_dependency(c, a).unwrap());
    let ra = db.get_story(a).unwrap().unwrap();
    let rc = db.get_story(c).unwrap().unwrap();
    match backlog::link(&db, Some(&rc), Some(&ra), false, false).unwrap() {
        backlog::Link::No(code, msg) => {
            assert_eq!(code, 409);
            assert_eq!(msg, "K1 waits on K2 waits on K3 already: this arrow would leave them waiting on each other for ever");
        }
        backlog::Link::Ok => panic!("a ring was drawn"),
    }
    // Flipping a→b would make b wait on a while a waits on nothing: fine.
    let rb = db.get_story(b).unwrap().unwrap();
    assert!(matches!(backlog::link(&db, Some(&ra), Some(&rb), false, true).unwrap(), backlog::Link::Ok));
    // The table reads in the order of its primary key, as it does for old k0.
    assert_eq!(db.all_dependencies().unwrap(), vec![(b, a), (b, c)]);
    assert_eq!(backlog::downstream_of(&db, b).unwrap(), vec![a, c]);
    assert_eq!(backlog::chain_of(&db, a).unwrap(), vec![b, c]);
    let linked = backlog::linked_view(&db, a).unwrap();
    assert_eq!(linked["edges"], json!([{"from": "K2", "to": "K1"}, {"from": "K2", "to": "K3"}]));
    assert_eq!(linked["stories"][0]["repo_name"], "b");
    assert_eq!(linked["stories"][0]["downstream"], false);
    // Deleting a story takes its arrows.
    db.delete_story(c).unwrap();
    assert_eq!(db.all_dependencies().unwrap(), vec![(b, a)]);
}

// ── backlog.test.mjs ─────────────────────────────────────────────────────────

#[test]
fn what_to_do_next() {
    let (db, _d) = fresh("backlog");
    let repo = "/tmp/k0-next";
    let s = story(&db, repo, "first");
    let step = |r: &Row| backlog::next_step(&db, r, None).unwrap();
    assert_eq!(step(&s)["command"], "k0-discuss");
    db.add_decision(id(&s), &row(json!({"text": "x"}))).unwrap();
    assert_eq!(step(&db.get_story(id(&s)).unwrap().unwrap())["command"], "k0-plan");
    for (state, want) in [("Discussed", json!("k0-plan")), ("Planned", json!("k0-work")), ("Working", Value::Null), ("Review", Value::Null)] {
        let r = db.set_state_str(id(&s), state).unwrap().unwrap();
        assert_eq!(step(&r).get("command").cloned().unwrap_or(Value::Null), want, "{state}");
    }
    db.set_state_str(id(&s), "Planned").unwrap();
    db.attach_session(id(&s), "sess", Some("k0-plan")).unwrap();
    db.apply_derived_status(id(&s), "IDLE", false, None).unwrap();
    assert_eq!(step(&db.get_story(id(&s)).unwrap().unwrap())["label"], "Resume");

    // next(): Review beats readiness; a star beats order; blocked goes down.
    let t = story(&db, repo, "second");
    let u = story(&db, repo, "third");
    db.patch_story(id(&u), &row(json!({"starred": 1}))).unwrap();
    let n = backlog::next(&db, repo).unwrap();
    assert_eq!(n["story"]["key"], "K3", "{n}");
    assert_eq!(n["why"], "K3 is starred, and nothing it depends on is outstanding.");
    db.add_dependency(id(&u), id(&t)).unwrap();
    let n = backlog::next(&db, repo).unwrap();
    assert_eq!(n["story"]["key"], "K1");
    assert_eq!(n["blocked"], json!([{"key": "K3", "title": "third"}]));
    db.set_state_str(id(&t), "Review").unwrap();
    assert_eq!(backlog::next(&db, repo).unwrap()["why"], "K2 is in Review — one counter-check from done.");
    assert_eq!(backlog::next(&db, "/tmp/k0-empty").unwrap()["why"], "There is nothing open in k0-empty.");

    // The commands k0 starts, and nothing else.
    assert_eq!(backlog::command_prompt(Some(&json!("/k0-plan")), Some("K4")).unwrap(), ("/k0-plan K4".into(), "k0-plan".into()));
    assert!(backlog::command_prompt(Some(&json!("rm")), None).unwrap_err().starts_with("k0 does not start \"rm\""));
    assert_eq!(backlog::permission_mode(None).unwrap(), "plan");
    assert!(backlog::permission_mode(Some(&json!("yolo"))).is_err());

    // A session already on another story is not taken from it.
    let body = row(json!({"session_id": "0b4a3c1e-1111-4222-8333-444455556666", "command": "k0-work"}));
    assert!(matches!(backlog::attach_request(&db, id(&t), &body).unwrap(), backlog::Attach::Yes { already: false, .. }));
    db.attach_session(id(&t), "0b4a3c1e-1111-4222-8333-444455556666", Some("k0-work")).unwrap();
    assert!(matches!(backlog::attach_request(&db, id(&t), &body).unwrap(), backlog::Attach::Yes { already: true, .. }));
    match backlog::attach_request(&db, id(&u), &body).unwrap() {
        backlog::Attach::No(code, msg) => assert_eq!((code, msg.as_str()), (409, "That session is already on K2.")),
        _ => panic!("taken"),
    }
    assert_eq!(backlog::key_number(Some(&json!(" K12 "))), Some(12.0));
    assert_eq!(backlog::key_number(Some(&json!("K~3"))), None);
}

// ── recency.test.mjs ─────────────────────────────────────────────────────────

#[test]
fn recency_follows_the_newest_story() {
    let (db, _d) = fresh("recency");
    let a = story(&db, "/tmp/a", "a");
    pause();
    let b = story(&db, "/tmp/b", "b");
    let rec = db.project_recency().unwrap();
    let at = |p: &str| rec.iter().find(|r| r["project_path"] == p).map(|r| js::f(r, "at")).unwrap();
    assert!(at("/tmp/b") > at("/tmp/a"));
    // Facts learnt about a running session do not move it.
    db.attach_session(id(&a), "x", None).unwrap();
    let before = db.get_story(id(&a)).unwrap().unwrap()["updated_at"].clone();
    pause();
    db.set_work_path(id(&a), Some("/tmp/wt")).unwrap();
    db.set_terminal_window(id(&a), Some("w1")).unwrap();
    assert_eq!(db.get_story(id(&a)).unwrap().unwrap()["updated_at"], before);
    let _ = b;
}

// ── migration.test.mjs ───────────────────────────────────────────────────────

#[test]
fn a_board_of_cards_becomes_a_board_of_stories_once() {
    let dir = scratch("migration");
    let file = dir.join("old.db");
    {
        let old = rusqlite::Connection::open(&file).unwrap();
        old.execute_batch(
            "CREATE TABLE card (
               id INTEGER PRIMARY KEY, title TEXT NOT NULL, project_path TEXT NOT NULL, prompt TEXT,
               session_id TEXT, status TEXT NOT NULL DEFAULT 'BACKLOG', session_alive INTEGER NOT NULL DEFAULT 0,
               auto_send INTEGER NOT NULL DEFAULT 0, completed_at INTEGER, color TEXT NOT NULL DEFAULT 'yellow',
               sort_hint INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
               terminal_window_id TEXT, description TEXT, imported_at INTEGER, work_path TEXT, head_at_start TEXT,
               auto_closed INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE session_event (id INTEGER PRIMARY KEY, card_id INTEGER NOT NULL REFERENCES card(id) ON DELETE CASCADE,
               status TEXT NOT NULL, at INTEGER NOT NULL);
             CREATE INDEX idx_event_card ON session_event(card_id, at DESC);
             CREATE TABLE pref (chiave TEXT PRIMARY KEY, valore TEXT NOT NULL);
             INSERT INTO pref VALUES ('modo', 'sonno');
             INSERT INTO card (id, title, project_path, status, created_at, updated_at, color) VALUES (1, 'idea', '/a', 'BACKLOG', 1000, 1000, 'giallo');
             INSERT INTO card (id, title, project_path, session_id, status, session_alive, created_at, updated_at, terminal_window_id)
               VALUES (2, 'running', '/a', 'sess-2', 'WORKING', 1, 2000, 2500, 'w2');
             INSERT INTO card (id, title, project_path, session_id, status, completed_at, created_at, updated_at)
               VALUES (3, 'done', '/b', 'sess-3', 'COMPLETED', 3500, 3000, 3600);
             INSERT INTO card (id, title, project_path, status, auto_send, created_at, updated_at) VALUES (4, 'waiting', '/b', 'BACKLOG', 1, 4000, 4000);
             INSERT INTO session_event (card_id, status, at) VALUES (1, 'BACKLOG', 1000), (2, 'WORKING', 2500), (3, 'COMPLETED', 3500);",
        )
        .unwrap();
    }
    let db = Db::open(file.to_str().unwrap()).unwrap();
    let all = db.list_stories().unwrap();
    let by = |i: i64| all.iter().find(|s| js::i(s, "id") == Some(i)).unwrap();
    assert_eq!(all.len(), 4);
    assert_eq!(by(1)["state"], "Backlog");
    assert_eq!(by(1)["color"], "yellow");
    assert_eq!(by(2)["state"], "Working");
    assert_eq!(by(2)["status"], "WORKING");
    assert_eq!(by(2)["terminal_window_id"], "w2");
    assert_eq!(by(3)["state"], "Done");
    assert_eq!(by(3)["status"], "COMPLETED");
    assert_eq!(by(4)["auto_send"], 1);
    assert_eq!(by(4)["status"], "BACKLOG");
    let keys: Vec<&str> = all.iter().map(|s| js::s(s, "key").unwrap()).collect();
    assert_eq!(keys, ["K1", "K2", "K3", "K4"], "keys in the order the work was thought of");
    assert_eq!(db.get_pref("modo").unwrap().as_deref(), Some("sonno"), "pref columns renamed, rows kept");
    assert_eq!(db.get_pref("schema.sessions-split").unwrap().as_deref(), Some("1"));
    let kinds = db.all("SELECT kind, status FROM session_event ORDER BY id", &[]).unwrap();
    assert_eq!(kinds[0]["kind"], "state");
    assert_eq!(kinds[0]["status"], "Backlog");
    assert_eq!(kinds[1]["kind"], "session");
    assert_eq!(kinds[2]["status"], "Done");
    assert_eq!(db.all("SELECT 1 FROM pragma_table_info('story') WHERE name = 'status'", &[]).unwrap().len(), 0);
    drop(db);
    // Opening again changes nothing: the move happens exactly once.
    let db = Db::open(file.to_str().unwrap()).unwrap();
    assert_eq!(db.all("SELECT * FROM session", &[]).unwrap().len(), 3);
    assert_eq!(db.list_stories().unwrap().len(), 4);
    // The cloud's triggers are there and quiet until recording is on.
    db.set_pref("x", "1").unwrap();
    story(&db, "/a", "new");
    assert_eq!(db.outbox_size().unwrap(), 0);
    db.set_sync_recording(true, false).unwrap();
    story(&db, "/a", "newer");
    assert_eq!(db.outbox_size().unwrap(), 1, "the story row; its diary line is not a synced table");
}

// ── mirror.test.mjs ──────────────────────────────────────────────────────────

fn repo(dir: &PathBuf, name: &str) -> String {
    let r = dir.join(name);
    std::fs::create_dir_all(r.join(".git")).unwrap();
    r.to_string_lossy().to_string()
}

#[test]
fn the_k0_folder_is_written_kept_and_read_back() {
    let (db, dir) = fresh("mirror");
    let r = repo(&dir, "repo");
    let epic = db.create_epic(NewEpic { title: "The epic".into(), project_path: r.clone(), body: Some("Why.\n## Deeper".into()), ..Default::default() }).unwrap();
    db.add_epic_decision(id(&epic), &row(json!({"text": "One rule"}))).unwrap();
    let s = db
        .create_story(NewStory {
            title: "Fix the API!".into(),
            project_path: r.clone(),
            epic_id: js::i(&epic, "id"),
            body: Some("Because.\n\n## TLDR\n\n```\n## code\n```".into()),
            ..Default::default()
        })
        .unwrap();
    let sid = id(&s);
    db.add_round(sid, &row(json!({"n": 1, "estimated_total": 2, "question": "Q?", "answer": "A."}))).unwrap();
    let d1 = db.add_decision(sid, &row(json!({"text": "Small"}))).unwrap();
    let d2 = db.add_decision(sid, &row(json!({"text": "Smaller"}))).unwrap();
    db.supersede_decision(id(&d1), Some(&json!(id(&d2)))).unwrap();
    db.set_check_items(sid, &[json!({"text": "Works", "state": "pass", "evidence": "ran it\ntwice"})]).unwrap();
    db.record_run_checks(sid, 1.0, Some(&json!([{"label": "D2", "verdict": "kept", "evidence": "a\nb"}, {"label": "K1·D1", "verdict": "na"}]))).unwrap();
    db.log(sid, "Did it.\n\nAnd more.").unwrap();
    assert_eq!(mirror::write_story(&db, true, sid), None);
    let k0 = PathBuf::from(&r).join(".k0");
    let file = k0.join("stories/K2-fix-the-api.md");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("---\nkey: K2\norder: 0\nepic: K1\nstate: Backlog\ncolor: yellow\nstarred: false\ndepends_on: []\nsessions: []\nlang: \ncreated: "));
    assert!(text.contains("# K2 · Fix the API!\n\n## Why\n\nBecause.\n\n### TLDR\n\n```\n## code\n```\n\n## Discussion\n\n### Round 1 of 2\n**Q** Q?\n**A** A."));
    assert!(text.contains("## Decisions\n\n- **K1·D1** One rule *(from K1)*\n- **D1** Small *(superseded by D2)*\n- **D2** Smaller\n"));
    assert!(text.contains("## Verification\n\n### Run 1\n- **K1·D1** na\n- **D2** kept — a b\n\n- [x] 1. Works\n  ran it\n  twice\n"));
    assert!(text.contains("## Log\n\n- "));
    assert!(text.ends_with(" — Did it.\n\n  And more.\n"));
    assert!(k0.join("README.md").exists());
    assert!(k0.join("epics/K1-the-epic.md").exists(), "the epic's file follows its story");

    // Hand edits are kept: a header key, a note under the title, a section of one's own.
    let edited = text.replace("created:", "ticket: X-9\ncreated:").replace("# K2 · Fix the API!\n", "# K2 · Fix the API!\n\nMy note.\n") + "\n## Notes\n\nmine\n";
    std::fs::write(&file, edited).unwrap();
    db.patch_story(sid, &row(json!({"title": "Fix the whole API"}))).unwrap();
    mirror::write_story(&db, true, sid);
    assert!(!file.exists(), "renamed, not duplicated");
    let again = std::fs::read_to_string(k0.join("stories/K2-fix-the-whole-api.md")).unwrap();
    assert!(again.contains("ticket: X-9\n"));
    assert!(again.contains("# K2 · Fix the whole API\n\nMy note.\n\n## Why"));
    assert!(again.ends_with("## Notes\n\nmine\n"));

    // Nothing is written where there is no repository, or with the backlog off.
    let bare = dir.join("bare");
    std::fs::create_dir_all(&bare).unwrap();
    let elsewhere = story(&db, bare.to_str().unwrap(), "x");
    assert_eq!(mirror::write_story(&db, true, id(&elsewhere)), None);
    assert!(!bare.join(".k0").exists());

    // Read back into an empty database, the same story comes out.
    let (empty, _d2) = fresh("mirror-restore");
    let report = mirror::import_repo(&empty, &r);
    assert_eq!(report["stories"], 1, "{report}");
    assert_eq!(report["epics"], 1);
    let back = empty.get_story_by_key(&r, 2.0).unwrap().unwrap();
    assert_eq!(back["title"], "Fix the whole API");
    assert_eq!(back["body"], "Because.\n\n## TLDR\n\n```\n## code\n```");
    assert_eq!(back["epic_id"], 1);
    let decisions = empty.effective_decisions(id(&back)).unwrap();
    assert_eq!(decisions.len(), 3);
    assert_eq!(decisions[1]["superseded_by"], decisions[2]["id"]);
    assert_eq!(empty.list_decision_checks(id(&back)).unwrap().len(), 2);
    assert_eq!(empty.list_log(id(&back)).unwrap()[0]["text"], "Did it.\n\nAnd more.");
    assert_eq!(mirror::import_repo(&empty, &r)["already"], true, "never twice");
    // The first paragraph under the title comes back as the description. Written out again, it is
    // printed once: old k0 also kept it as a hand-written paragraph (`keptLead(prev)` without its
    // `printed` argument), so its copy grew by one paragraph per write. Rust passes `printed`.
    assert_eq!(back["description"], "My note.");
    mirror::write_story(&empty, true, id(&back));
    mirror::write_story(&empty, true, id(&back));
    let rewritten = std::fs::read_to_string(k0.join("stories/K2-fix-the-whole-api.md")).unwrap();
    assert!(rewritten.contains("# K2 · Fix the whole API\n\nMy note.\n\n## Why"), "{rewritten}");

    // A note somebody wrote under the description survives every rewrite, once.
    let f = k0.join("stories/K2-fix-the-whole-api.md");
    std::fs::write(&f, rewritten.replace("My note.\n\n## Why", "My note.\n\nA hand-written line.\n\n## Why")).unwrap();
    mirror::write_story(&empty, true, id(&back));
    mirror::write_story(&empty, true, id(&back));
    let again = std::fs::read_to_string(&f).unwrap();
    assert!(again.contains("# K2 · Fix the whole API\n\nMy note.\n\nA hand-written line.\n\n## Why"), "{again}");

    // A deleted story takes its file.
    assert_eq!(mirror::remove_story("K2", &r), None);
    assert!(!k0.join("stories/K2-fix-the-whole-api.md").exists());
}

// ── K1677: put aside with a reason, kinds of decision, the roadmap ───────────

#[test]
fn putting_aside_needs_a_reason_and_leaving_clears_it() {
    let (db, _d) = fresh("parked");
    let s = story(&db, "/tmp/r", "later");
    let sid = id(&s);
    let refused = db.patch_story(sid, &row(json!({"state": "Postponed", "title": "renamed"}))).unwrap_err();
    assert_eq!(refused.0, "A postponed or discarded story needs a reason: send `reason` with the state.");
    let still = db.get_story(sid).unwrap().unwrap();
    assert_eq!((still["state"].clone(), still["title"].clone()), (json!("Backlog"), json!("later")), "refused before anything is written");
    assert!(db.patch_story(sid, &row(json!({"state": "Discarded", "reason": "  "}))).is_err(), "a blank reason is none");
    assert!(db.set_state_str(sid, "Postponed").is_err());
    let p = db.patch_story(sid, &row(json!({"state": "Postponed", "reason": " After the MVP "}))).unwrap().unwrap();
    assert_eq!(p["state"], "Postponed");
    assert_eq!(p["state_reason"], "After the MVP");
    assert_eq!(events(&db, sid), "Backlog Postponed");
    // Staying put keeps the reason; a new one replaces it; the other put-aside state needs its own.
    let same = db.patch_story(sid, &row(json!({"state": "Postponed", "title": "Later"}))).unwrap().unwrap();
    assert_eq!(same["state_reason"], "After the MVP");
    let again = db.patch_story(sid, &row(json!({"state_reason": "After the beta"}))).unwrap().unwrap();
    assert_eq!(again["state_reason"], "After the beta");
    assert!(db.patch_story(sid, &row(json!({"state": "Discarded"}))).is_err());
    assert!(db.patch_story(sid, &row(json!({"reason": ""}))).is_err(), "nor can the reason be wiped while it stays");
    assert_eq!(backlog::public_story(&db, &again).unwrap()["state_reason"], "After the beta");
    let back = db.patch_story(sid, &row(json!({"state": "Backlog"}))).unwrap().unwrap();
    assert_eq!(back["state_reason"], Value::Null);
    let stray = db.patch_story(sid, &row(json!({"reason": "nothing"}))).unwrap().unwrap();
    assert_eq!(stray["state_reason"], Value::Null, "a reason means nothing outside those states");

    // An epic, the same way.
    let epic = db.create_epic(NewEpic { title: "E".into(), project_path: "/tmp/r".into(), ..Default::default() }).unwrap();
    let eid = id(&epic);
    assert_eq!(
        db.patch_epic(eid, &row(json!({"state": "Discarded"}))).unwrap_err().0,
        "A postponed or discarded epic needs a reason: send `reason` with the state."
    );
    let e = db.patch_epic(eid, &row(json!({"state": "Discarded", "state_reason": "Nobody asked"}))).unwrap().unwrap();
    assert_eq!((e["state"].clone(), e["state_reason"].clone()), (json!("Discarded"), json!("Nobody asked")));
    assert_eq!(backlog::public_epic(&db, &e).unwrap()["state_reason"], "Nobody asked");
    let e = db.patch_epic(eid, &row(json!({"title": "E2"}))).unwrap().unwrap();
    assert_eq!(e["state_reason"], "Nobody asked");
    let e = db.patch_epic(eid, &row(json!({"state": "Open"}))).unwrap().unwrap();
    assert_eq!(e["state_reason"], Value::Null);
    assert_eq!(db.patch_epic(eid, &row(json!({"state": "Nowhere"}))).unwrap().unwrap()["state"], "Open");
}

#[test]
fn decisions_have_a_kind() {
    let (db, _d) = fresh("kinds");
    let epic = db.create_epic(NewEpic { title: "E".into(), project_path: "/tmp/r".into(), ..Default::default() }).unwrap();
    let eid = id(&epic);
    let later = story(&db, "/tmp/r", "The admin view");
    let r = db.add_epic_decision(eid, &row(json!({"text": "Keep it small"}))).unwrap();
    assert_eq!((r["kind"].clone(), r["theme"].clone(), r["later_key"].clone()), (json!("rule"), Value::Null, Value::Null));
    let o = db.add_epic_decision(eid, &row(json!({"text": "No admin view now", "kind": "out", "later_story_id": id(&later)}))).unwrap();
    assert_eq!(o["kind"], "out");
    assert_eq!(o["n"], 2, "one numbering for every kind");
    assert_eq!(o["later_key"], "K2");
    assert_eq!(o["later_state"], "Backlog");
    let t = db.add_epic_decision(eid, &row(json!({"text": "Free tier only", "kind": "theme", "theme": "costs"}))).unwrap();
    assert_eq!(t["theme"], "costs");
    for (body, why) in [
        (json!({"text": "x", "kind": "maybe"}), "A decision is a rule, out or theme, not \"maybe\"."),
        (json!({"text": "x", "kind": "theme"}), "A theme decision says which theme: costs, alarms or privacy."),
        (json!({"text": "x", "kind": "theme", "theme": "speed"}), "A theme decision says which theme: costs, alarms or privacy, not \"speed\"."),
        (json!({"text": "x", "theme": "costs"}), "Only a decision of kind theme has a theme."),
        (json!({"text": "x", "later_key": "K2"}), "Only a decision of kind out says which story it went to later."),
        (json!({"text": "x", "kind": "rule", "later_story_id": id(&later)}), "Only a decision of kind out says which story it went to later."),
    ] {
        assert_eq!(k0_core::db::decision_refusal(&row(body.clone())).as_deref(), Some(why));
        assert_eq!(db.add_epic_decision(eid, &row(body)).unwrap_err().0, why);
    }
    assert_eq!(db.list_epic_decisions(eid).unwrap().len(), 3, "nothing written by a refusal");

    // The later story's state is read through; the views carry the kind.
    db.patch_story(id(&later), &row(json!({"state": "Postponed", "reason": "After the release"}))).unwrap();
    assert_eq!(db.get_decision(js::f(&o, "id")).unwrap().unwrap()["later_state"], "Postponed");
    let view = backlog::epic_view(&db, eid).unwrap();
    assert_eq!(view["decisions"][1]["kind"], "out");
    assert_eq!(view["decisions"][1]["later_key"], "K2");
    assert_eq!(view["decisions"][2]["theme"], "costs");
    // A later story deleted leaves the decision standing, pointing nowhere.
    db.delete_story(id(&later)).unwrap();
    let d = db.get_decision(js::f(&o, "id")).unwrap().unwrap();
    assert_eq!((d["later_story_id"].clone(), d["later_key"].clone()), (Value::Null, Value::Null));
}

#[test]
fn nothing_put_aside_is_next() {
    let (db, _d) = fresh("parked-next");
    let repo = "/tmp/k0-parked-next";
    let a = story(&db, repo, "starred but postponed");
    db.patch_story(id(&a), &row(json!({"starred": 1, "state": "Postponed", "reason": "Not now"}))).unwrap();
    assert_eq!(backlog::next(&db, repo).unwrap()["why"], "There is nothing open in k0-parked-next.");
    assert_eq!(backlog::next_step(&db, &db.get_story(id(&a)).unwrap().unwrap(), None).unwrap(), Value::Null);
    story(&db, repo, "plain");
    let n = backlog::next(&db, repo).unwrap();
    assert_eq!(n["story"]["key"], "K2", "{n}");
    assert_eq!(n["why"], "K2 is next in the order you put the board in, and nothing is blocking it.");
}

#[test]
fn the_roadmap_of_a_repository() {
    let (db, _d) = fresh("roadmap");
    let repo = "/tmp/k0-roadmap";
    let epic = db
        .create_epic(NewEpic { title: "Accounts".into(), project_path: repo.into(), body: Some("People sign in.".into()), ..Default::default() })
        .unwrap(); // K1
    let eid = id(&epic);
    let mk = |title: &str, body: &str, sort: i64| {
        db.create_story(NewStory {
            title: title.into(),
            project_path: repo.into(),
            epic_id: Some(eid),
            body: Some(body.into()),
            sort_hint: Some(sort),
            ..Default::default()
        })
        .unwrap()
    };
    let a = mk("Sign in", "TLDR: People sign in with Google.\n\nMore.", 0); // K2
    let b = mk("Tables", "## TLDR\n\nThe tables come first.", 1); // K3
    let c = mk("Profile", "\n\nA page of one's own.\nSecond line.", 2); // K4
    let gone = mk("Fax", "Nobody", 3); // K5
    // Sign in waits on Tables, so Tables comes first though the board has it second.
    assert!(db.add_dependency(id(&a), id(&b)).unwrap());
    db.set_state_str(id(&b), "Done").unwrap();
    db.patch_story(id(&gone), &row(json!({"state": "Discarded", "reason": "Nobody has a fax"}))).unwrap();
    // A task is part of its story, not a stage of its own.
    db.create_story(NewStory { title: "piece".into(), project_path: repo.into(), epic_id: Some(eid), parent_story_id: Some(id(&c)), ..Default::default() })
        .unwrap(); // K6
    let later = story(&db, repo, "Admin view"); // K7, no epic
    db.patch_story(id(&later), &row(json!({"state": "Postponed", "reason": "After the release"}))).unwrap();
    db.add_epic_decision(eid, &row(json!({"text": "One sign-in only"}))).unwrap(); // D1
    let out = db.add_epic_decision(eid, &row(json!({"text": "No admin view now", "kind": "out", "later_story_id": id(&later)}))).unwrap(); // D2
    let old = db.add_epic_decision(eid, &row(json!({"text": "Free", "kind": "theme", "theme": "costs"}))).unwrap(); // D3
    let new = db.add_epic_decision(eid, &row(json!({"text": "The free tier", "kind": "theme", "theme": "costs"}))).unwrap(); // D4
    db.supersede_decision(id(&old), Some(&json!(id(&new)))).unwrap();
    db.add_epic_decision(eid, &row(json!({"text": "Nothing is kept about anybody", "kind": "theme", "theme": "privacy"}))).unwrap(); // D5
    let shelved = db.create_epic(NewEpic { title: "Billing".into(), project_path: repo.into(), sort_hint: Some(5), ..Default::default() }).unwrap(); // K8
    db.patch_epic(id(&shelved), &row(json!({"state": "Postponed", "reason": "No customers yet"}))).unwrap();
    let done = db.create_epic(NewEpic { title: "Old".into(), project_path: repo.into(), ..Default::default() }).unwrap(); // K9
    db.patch_epic(id(&done), &row(json!({"state": "Done"}))).unwrap();

    let r = backlog::roadmap(&db, repo).unwrap();
    assert_eq!(r["repo"], repo);
    assert_eq!(r["repo_name"], "k0-roadmap");
    assert_eq!(r["epics"].as_array().unwrap().len(), 1, "only open epics are stages: {r}");
    let e = &r["epics"][0];
    assert_eq!(e["key"], "K1");
    assert_eq!(e["why"], "People sign in.");
    assert_eq!(e["state"], "Open");
    assert_eq!(e["progress"], json!({"done": 1, "total": 3}), "the discarded story counts neither way, the task not at all");
    let keys: Vec<&str> = e["stories"].as_array().unwrap().iter().map(|s| s["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["K3", "K2", "K4"]);
    assert_eq!(e["stories"][1]["deps"], json!(["K3"]));
    assert_eq!(e["stories"][1]["blocked"], false);
    assert_eq!(e["stories"][0]["tldr"], "The tables come first.");
    assert_eq!(e["stories"][1]["tldr"], "People sign in with Google.");
    assert_eq!(e["stories"][2]["tldr"], "A page of one's own.");
    assert_eq!(e["stories"][2]["session_status"], Value::Null);
    assert_eq!(e["out"].as_array().unwrap().len(), 1);
    assert_eq!(e["out"][0]["id"], id(&out));
    assert_eq!(e["out"][0]["label"], "K1·D2");
    assert_eq!(e["out"][0]["text"], "No admin view now");
    assert_eq!(e["out"][0]["later_key"], "K7");
    assert_eq!(e["out"][0]["later_state"], "Postponed");
    assert_eq!(
        e["themes"],
        json!([
            {"theme": "costs", "decisions": [{"label": "K1·D4", "text": "The free tier"}]},
            {"theme": "alarms", "decisions": []},
            {"theme": "privacy", "decisions": [{"label": "K1·D5", "text": "Nothing is kept about anybody"}]}
        ]),
        "every theme, in order, the empty one too; the superseded decision gone"
    );
    assert_eq!(
        r["out"]["epics"],
        json!([{"id": id(&shelved), "key": "K8", "title": "Billing", "state": "Postponed", "reason": "No customers yet"}])
    );
    assert_eq!(
        r["out"]["stories"],
        json!([
            {"id": id(&later), "key": "K7", "title": "Admin view", "state": "Postponed", "reason": "After the release", "epic_key": null},
            {"id": id(&gone), "key": "K5", "title": "Fax", "state": "Discarded", "reason": "Nobody has a fax", "epic_key": "K1"}
        ])
    );
    // The epic as the rest of the board sees it counts the same way.
    assert_eq!(backlog::public_epic(&db, &epic).unwrap()["progress"], json!({"done": 1, "total": 3}));

    // One line for a story.
    assert_eq!(backlog::tldr("**TLDR:** bold works too\nrest"), "bold works too");
    assert_eq!(backlog::tldr("TL;DR:\n\nOn the next line"), "On the next line");
    assert_eq!(backlog::tldr(""), "");
    let long = "x".repeat(300);
    assert_eq!(backlog::tldr(&long).chars().count(), 200);
}

#[test]
fn where_a_story_sits() {
    let (db, _d) = fresh("whereabouts");
    let epic = db.create_epic(NewEpic { title: "E".into(), project_path: "/tmp/a".into(), body: Some("Why".into()), ..Default::default() }).unwrap(); // K1
    let eid = id(&epic);
    let s = db.create_story(NewStory { title: "middle".into(), project_path: "/tmp/a".into(), epic_id: Some(eid), ..Default::default() }).unwrap(); // K2
    let before = story(&db, "/tmp/b", "first, elsewhere"); // K3
    let after = story(&db, "/tmp/a", "last"); // K4
    assert!(db.add_dependency(id(&s), id(&before)).unwrap());
    assert!(db.add_dependency(id(&after), id(&s)).unwrap());
    db.add_epic_decision(eid, &row(json!({"text": "Not the fax", "kind": "out"}))).unwrap();
    let w = backlog::whereabouts(&db, id(&s)).unwrap();
    assert_eq!(w["story"]["key"], "K2");
    assert_eq!(w["story"]["project_path"], "/tmp/a");
    assert_eq!(w["repo_name"], "a");
    assert_eq!(w["epic"]["key"], "K1");
    assert_eq!(w["epic"]["why"], "Why");
    assert_eq!(w["epic"]["progress"], json!({"done": 0, "total": 1}));
    assert_eq!(
        w["before"],
        json!([{"id": id(&before), "key": "K3", "title": "first, elsewhere", "state": "Backlog", "project_path": "/tmp/b", "repo_name": "b"}])
    );
    assert_eq!(w["after"][0]["key"], "K4");
    assert_eq!(w["after"].as_array().unwrap().len(), 1);
    assert_eq!(w["out"][0]["label"], "K1·D1");
    assert_eq!(w["out"][0]["later_key"], Value::Null);
    let lone = backlog::whereabouts(&db, id(&after)).unwrap();
    assert_eq!(lone["epic"], Value::Null);
    assert_eq!(lone["out"], json!([]));
    assert_eq!(lone["before"][0]["key"], "K2");
    assert_eq!(backlog::whereabouts(&db, 999).unwrap(), Value::Null);
}

#[test]
fn a_handover_is_seen_from_both_sides() {
    let (db, _d) = fresh("handovers");
    let told = |title: &str, from: &str| {
        let body = format!("TLDR: {title}, please.\n\n## Handover\n- From: {from}\n- Why: it waits · K1 · on it\n\n## What is needed\n1. It");
        db.create_story(NewStory { title: title.into(), project_path: "/tmp/b".into(), body: Some(body.into()), ..Default::default() }).unwrap()
    };
    let sender = story(&db, "/tmp/a", "sender"); // K1
    let done = told("first", "a · K1 · session K1-Sender"); // K2
    let open = told("second", "a · K1 · session K1-Sender (closed)"); // K3
    let nobody = told("third", "a · no story · session Sender"); // K4
    let lost = told("fourth", "a · K99 · session Gone"); // K5
    // Named like a key, the repository is not the sender; nor is a longer key that begins the same.
    let other = told("fifth", "K1 · K10 · session K10-Other"); // K6
    let waits = story(&db, "/tmp/b", "only waits, speaks of a ## Handover"); // K7
    assert!(db.add_dependency(id(&sender), id(&open)).unwrap());
    assert!(db.add_dependency(id(&waits), id(&open)).unwrap());
    db.patch_story(id(&done), &row(json!({"state": "Done"}))).unwrap();

    let keys = |v: &Value| v.as_array().unwrap().iter().map(|s| s["key"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let w = backlog::whereabouts(&db, id(&sender)).unwrap();
    assert_eq!(w["handovers"]["from"], Value::Null);
    assert_eq!(keys(&w["handovers"]["to"]), ["K3", "K2"], "the open one first, with an arrow or without");
    assert_eq!(
        w["handovers"]["to"][0],
        json!({"id": id(&open), "key": "K3", "title": "second", "state": "Backlog", "project_path": "/tmp/b", "repo_name": "b"})
    );
    assert_eq!(keys(&w["before"]), ["K3"], "the arrows are said as they were");
    let w = backlog::whereabouts(&db, id(&done)).unwrap();
    assert_eq!(w["handovers"]["from"]["key"], "K1");
    assert_eq!(w["handovers"]["from"]["repo_name"], "a");
    assert_eq!(w["handovers"]["to"], json!([]));
    for s in [&nobody, &lost, &other, &waits] {
        assert_eq!(backlog::whereabouts(&db, id(s)).unwrap()["handovers"], json!({"from": null, "to": []}), "{s:?}");
    }
}

#[test]
fn the_k0_folder_keeps_what_was_left_out() {
    let (db, dir) = fresh("mirror-out");
    let r = repo(&dir, "repo");
    let epic = db.create_epic(NewEpic { title: "Epic".into(), project_path: r.clone(), ..Default::default() }).unwrap(); // K1
    let eid = id(&epic);
    let s = db.create_story(NewStory { title: "Later".into(), project_path: r.clone(), epic_id: Some(eid), ..Default::default() }).unwrap(); // K2
    let kept = db.create_story(NewStory { title: "Now".into(), project_path: r.clone(), epic_id: Some(eid), ..Default::default() }).unwrap(); // K3
    db.patch_story(id(&s), &row(json!({"state": "Postponed", "reason": "After the\nrelease"}))).unwrap();
    db.add_epic_decision(eid, &row(json!({"text": "Small"}))).unwrap();
    db.add_epic_decision(eid, &row(json!({"text": "No admin view", "kind": "out", "later_story_id": id(&s)}))).unwrap();
    db.add_epic_decision(eid, &row(json!({"text": "Free tier", "kind": "theme", "theme": "costs"}))).unwrap();
    assert_eq!(mirror::write_story(&db, true, id(&s)), None);
    assert_eq!(mirror::write_story(&db, true, id(&kept)), None);
    let k0 = PathBuf::from(&r).join(".k0");
    let epic_text = std::fs::read_to_string(k0.join("epics/K1-epic.md")).unwrap();
    assert!(
        epic_text.contains(
            "## Decisions\n\n- **D1** Small\n\n## Out\n\n- **D2** No admin view *(later K2)*\n\n## Themes\n\n- **D3** costs — Free tier\n\n## Stories\n\n0/1 done\n\n- **K2** · Later — Postponed: After the release\n- **K3** · Now — Backlog\n"
        ),
        "{epic_text}"
    );
    let story_text = std::fs::read_to_string(k0.join("stories/K2-later.md")).unwrap();
    assert!(story_text.contains("\nstate: Postponed\nreason: After the release\ncolor: yellow\n"), "{story_text}");
    assert!(story_text.contains("## Out\n\n- **K1·D2** No admin view *(later K2)* *(from K1)*\n"), "{story_text}");
    let now_text = std::fs::read_to_string(k0.join("stories/K3-now.md")).unwrap();
    assert!(!now_text.contains("\nreason:"), "only a story put aside has a reason: {now_text}");

    // Read back, the reason, the kinds and the later story come back too.
    let (empty, _d2) = fresh("mirror-out-restore");
    let report = mirror::import_repo(&empty, &r);
    assert_eq!(report["stories"], 2, "{report}");
    let back = empty.get_story_by_key(&r, 2.0).unwrap().unwrap();
    assert_eq!(back["state"], "Postponed");
    assert_eq!(back["state_reason"], "After the release");
    let decisions = empty.list_epic_decisions(js::i(&back, "epic_id").unwrap()).unwrap();
    let kinds: Vec<(&str, Value, Value)> =
        decisions.iter().map(|d| (js::s(d, "kind").unwrap(), js::or_null(d, "theme"), js::or_null(d, "later_key"))).collect();
    assert_eq!(kinds, vec![("rule", Value::Null, Value::Null), ("out", Value::Null, json!("K2")), ("theme", json!("costs"), Value::Null)]);
    assert_eq!(decisions[1]["text"], "No admin view");
    assert_eq!(decisions[2]["text"], "Free tier");
}

// ── K1273: a type and a module on every story ────────────────────────────────

#[test]
fn a_story_has_a_type_and_a_module() {
    let (db, dir) = fresh("labels");
    let r = repo(&dir, "repo");
    let s = story(&db, &r, "Plain");
    assert_eq!(s["type"], "", "nobody said, so none");
    assert_eq!(s["module"], "");
    let made = db
        .create_story(NewStory {
            title: "Broken export".into(),
            project_path: r.clone(),
            kind: Some("Bug".into()),
            module: Some("Billing".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!((made["type"].as_str(), made["module"].as_str()), (Some("Bug"), Some("Billing")));

    let changed = db.patch_story(id(&s), &row(json!({"type": "Chore", "module": "Ops"}))).unwrap().unwrap();
    assert_eq!((changed["type"].as_str(), changed["module"].as_str()), (Some("Chore"), Some("Ops")));
    let cleared = db.patch_story(id(&s), &row(json!({"type": null, "module": null}))).unwrap().unwrap();
    assert_eq!((cleared["type"].as_str(), cleared["module"].as_str()), (Some(""), Some("")), "none is the empty word");

    let refused = db.patch_story(id(&s), &row(json!({"type": "Epic"})));
    assert!(refused.is_err(), "a type that is not in the list");
    assert_eq!(db.get_story(id(&s)).unwrap().unwrap()["type"], "", "and nothing was written");

    let types = k0_core::db::types_with(&[]);
    assert_eq!(k0_core::db::type_refusal(&types, &json!("Feature")), None);
    assert_eq!(k0_core::db::type_refusal(&types, &json!("")), None);
    assert!(k0_core::db::type_refusal(&types, &json!("feature")).unwrap().contains("Bug, Feature, Change, Question, Chore"));
    let more = k0_core::db::types_with(&[" Content ".into(), "bug".into(), "".into(), "content".into()]);
    assert_eq!(more.last().map(String::as_str), Some("Content"), "its own come last, once, and never twice the same word");
    assert_eq!(more.len(), 6);
    let modules = vec!["Billing".to_string(), "Maps".to_string()];
    assert_eq!(k0_core::db::module_refusal(&modules, &json!("Maps")), None);
    assert_eq!(k0_core::db::module_refusal(&modules, &json!("")), None);
    assert!(k0_core::db::module_refusal(&modules, &json!("Ops")).unwrap().contains("Billing, Maps"));
    assert!(k0_core::db::module_refusal(&[], &json!("Ops")).unwrap().contains("in no project"));

    let sid = id(&made);
    assert_eq!(mirror::write_story(&db, true, sid), None);
    let file = PathBuf::from(&r).join(".k0/stories/K2-broken-export.md");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("color: yellow\ntype: Bug\nmodule: Billing\nstarred: false\n"), "{text}");
    mirror::write_story(&db, true, id(&s));
    let plain = std::fs::read_to_string(PathBuf::from(&r).join(".k0/stories/K1-plain.md")).unwrap();
    assert!(!plain.contains("type:") && !plain.contains("module:"), "an unlabelled story keeps the file it had");

    let (empty, _d2) = fresh("labels-restore");
    mirror::import_repo(&empty, &r);
    let back = empty.get_story_by_key(&r, 2.0).unwrap().unwrap();
    assert_eq!((back["type"].as_str(), back["module"].as_str()), (Some("Bug"), Some("Billing")));
}

// ── tickets (Rust only) ──────────────────────────────────────────────────────

fn ticket(db: &Db, story_id: Option<i64>) -> i64 {
    db.create_ticket(NewTicket {
        story_id,
        requester: "Giulia".into(),
        original: "La mappa non si apre, vedi https://jam.dev/c/abc.".into(),
        ..Default::default()
    })
    .unwrap()
}

fn stands(db: &Db, id: i64) -> String {
    db.ticket_view(id).unwrap()["status"].as_str().unwrap().to_string()
}

fn change(db: &Db, id: i64, sql: &str) {
    db.run(sql, &[rusqlite::types::Value::Integer(id)]).unwrap();
}

#[test]
fn a_ticket_is_a_card_of_its_own() {
    let (db, _d) = fresh("ticket");
    let s = story(&db, "/tmp/r", "one");
    let a = ticket(&db, None);
    let b = ticket(&db, Some(id(&s)));
    let v = db.ticket_view(a).unwrap();
    assert_eq!((v["key"].as_str(), v["status"].as_str(), &v["story"]), (Some("T1"), Some("New"), &Value::Null));
    assert_eq!(v["links"], json!([{"url": "https://jam.dev/c/abc", "label": "Jam"}]));
    assert_eq!(db.ticket_view(b).unwrap()["key"], "T2", "a counter of its own");
    assert_eq!(story(&db, "/tmp/r", "two")["key"], "K2");
    assert_eq!(db.ticket_view(b).unwrap()["story"]["key"], "K1");
    assert_eq!(stands(&db, b), "New", "a story in Backlog moves nothing");

    // Two tickets may wait for one story; a story that goes leaves them where they are.
    db.patch_ticket(a, &Row::new(), Some(Some(id(&s)))).unwrap();
    assert_eq!(db.tickets_of_story(id(&s)).unwrap().len(), 2);
    assert_eq!(db.list_tickets(Some("/tmp/r"), None).unwrap().len(), 2);
    assert!(db.list_tickets(Some("/tmp/other"), None).unwrap().is_empty());
    db.delete_story(id(&s)).unwrap();
    assert_eq!(db.ticket_view(a).unwrap()["story"], Value::Null);

    db.comment_ticket(a, "ai", "", "Ci guardo subito").unwrap();
    let v = db.ticket_view(a).unwrap();
    assert_eq!(v["last_comment"]["voice"], "ai");
    assert!(v["times"]["first_reply"]["after"].as_i64().unwrap() >= 0);
    assert_eq!(v["times"]["taken_on"], Value::Null);
    assert!(db.patch_ticket(a, &row(json!({"status": "Working"})), None).is_err(), "never a state of the board");
}

#[test]
fn a_ticket_follows_its_story_and_never_goes_back() {
    let (db, _d) = fresh("ticket-follows");
    let s = story(&db, "/tmp/r", "one");
    let t = ticket(&db, Some(id(&s)));
    let go = |state: &str| {
        db.set_state_why(id(&s), &state.into(), Some("because")).unwrap();
        stands(&db, t)
    };
    assert_eq!(go("Discussed"), "Accepted");
    assert_eq!(go("Planned"), "Accepted");
    assert_eq!(go("Working"), "In progress");
    assert_eq!(go("Planned"), "In progress", "back on the board, not for the client");
    assert_eq!(go("Postponed"), "Blocked");
    assert_eq!(go("Backlog"), "Blocked");
    assert_eq!(go("Planned"), "In progress", "out of Blocked, to where it was");
    assert_eq!(go("Review"), "In progress");
    assert_eq!(go("Done"), "Online");
    assert_eq!(go("Working"), "Online");
    assert_eq!(go("Postponed"), "Online");
    assert_eq!(go("Discarded"), "Online");

    let times = db.ticket_view(t).unwrap()["times"].clone();
    assert!(times["taken_on"]["at"].is_number() && times["closed"].is_null());

    // Tied to a story that is already under way, it catches up at once; discarded, it closes.
    let other = story(&db, "/tmp/r", "two");
    db.set_state_str(id(&other), "Working").unwrap();
    let late = ticket(&db, Some(id(&other)));
    assert_eq!(stands(&db, late), "In progress");
    db.set_state_why(id(&other), &"Discarded".into(), Some("no")).unwrap();
    assert_eq!(stands(&db, late), "Closed");
    db.set_state_str(id(&other), "Working").unwrap();
    assert_eq!(stands(&db, late), "Closed");
}

#[test]
fn a_session_that_starts_the_work_moves_the_ticket() {
    let (db, _d) = fresh("ticket-session");
    let s = story(&db, "/tmp/r", "one");
    let t = ticket(&db, Some(id(&s)));
    db.attach_session(id(&s), "5f0c2c0e-0000-4000-8000-000000000001", None).unwrap();
    db.apply_derived_status(id(&s), "WORKING", true, None).unwrap();
    assert_eq!(stands(&db, t), "In progress");
}

#[test]
fn a_ticket_nobody_answers_validates_itself_after_seven_days() {
    let (db, _d) = fresh("ticket-quiet");
    const DAY: i64 = 86_400_000;
    let s = story(&db, "/tmp/r", "one");
    let t = ticket(&db, Some(id(&s)));
    db.set_state_str(id(&s), "Done").unwrap();
    let now = js::now();
    assert!(db.validate_quiet_tickets(now + 6 * DAY).unwrap().is_empty());
    assert_eq!(stands(&db, t), "Online");
    // The client wrote two days in: the week starts again from there.
    db.run(
        "INSERT INTO ticket_comment (ticket_id, voice, text, at) VALUES (?, 'client', 'Provo domani', ?)",
        &[rusqlite::types::Value::Integer(t), rusqlite::types::Value::Integer(now + 2 * DAY)],
    )
    .unwrap();
    assert!(db.validate_quiet_tickets(now + 8 * DAY).unwrap().is_empty());
    assert_eq!(db.validate_quiet_tickets(now + 9 * DAY + 1000).unwrap(), [id(&s)]);
    assert_eq!(stands(&db, t), "Validated");
    // A project says its own number of days.
    db.put_space("a-project", &json!({"name": "Client", "validate_days": 2}), 1).unwrap();
    db.put_space("another", &json!({"name": "Other", "validate_days": 0}), 1).unwrap();
    let of = |uid: &str| {
        let t = ticket(&db, None);
        db.run("UPDATE ticket SET space_uid = ? WHERE id = ?", &[rusqlite::types::Value::Text(uid.into()), rusqlite::types::Value::Integer(t)]).unwrap();
        db.patch_ticket(t, &row(json!({"status": "Answered"})), None).unwrap();
        t
    };
    let (short, usual) = (of("a-project"), of("another"));
    let now = js::now();
    db.validate_quiet_tickets(now + DAY).unwrap();
    assert_eq!(stands(&db, short), "Answered");
    db.validate_quiet_tickets(now + 2 * DAY + 1000).unwrap();
    assert_eq!((stands(&db, short).as_str(), stands(&db, usual).as_str()), ("Validated", "Answered"), "no days at all is not a number of days");
    let quiet = ticket(&db, None);
    assert!(db.validate_quiet_tickets(now + 99 * DAY).unwrap().is_empty() && stands(&db, quiet) == "New", "only what was answered");
}

#[test]
fn what_a_client_writes_is_settled_once() {
    let (db, _d) = fresh("ticket-settle");
    db.run("INSERT INTO ticket (original, requested_at) VALUES ('Non va\nhttps://example.com/x', 1000)", &[]).unwrap();
    let t = 1;
    db.settle_tickets().unwrap();
    let v = db.ticket_view(t).unwrap();
    assert_eq!((v["key"].as_str(), v["title"].as_str(), v["links"].as_array().unwrap().len()), (Some("T~1"), Some("Non va"), 1));
    assert_eq!(v["events"].as_array().unwrap().len(), 1);

    // "It works" counts only for something that was delivered.
    let says = "INSERT INTO ticket_event (ticket_id, kind, by, at) VALUES (?, 'validated', 'client', 2000)";
    change(&db, t, says);
    db.settle_tickets().unwrap();
    assert_eq!(stands(&db, t), "New");
    db.patch_ticket(t, &row(json!({"status": "Online"})), None).unwrap();
    db.settle_tickets().unwrap();
    assert_eq!(stands(&db, t), "Online", "said before, and already read");
    change(&db, t, says);
    db.settle_tickets().unwrap();
    assert_eq!(stands(&db, t), "Validated");
    assert!(db.ticket_view(t).unwrap()["times"]["closed"].is_object());
    change(&db, t, "INSERT INTO ticket_event (ticket_id, kind, by, at) VALUES (?, 'reopened', 'client', 3000)");
    db.settle_tickets().unwrap();
    assert_eq!(stands(&db, t), "New");
    assert!(db.ticket_view(t).unwrap()["times"]["closed"].is_null(), "open again, not over");
}

#[test]
fn a_close_from_the_cloud_counts_until_the_work_starts_and_a_programs_always() {
    let (db, _d) = fresh("ticket-close");
    let says = |t: i64, by: &str| {
        let sql = format!("INSERT INTO ticket_event (ticket_id, kind, by, who, at) VALUES (?, 'closed', '{by}', 'Anna', 2000)");
        change(&db, t, &sql);
        db.settle_tickets().unwrap();
    };
    for (from, by, to) in [
        ("New", "client", "Closed"), ("Accepted", "owner", "Closed"), ("Blocked", "client", "Closed"),
        ("In progress", "client", "In progress"), ("Online", "owner", "Online"), ("Online", "api", "Closed"),
        ("In progress", "api", "Closed"), ("Validated", "api", "Validated"), ("Validated", "client", "Validated"),
    ] {
        let t = ticket(&db, None);
        db.patch_ticket(t, &row(json!({"status": from})), None).unwrap();
        says(t, by);
        assert_eq!(stands(&db, t), to, "{from} closed by {by}");
        let v = db.ticket_view(t).unwrap();
        let last = v["events"].as_array().unwrap().iter().find(|e| e["status"] == "Closed");
        assert_eq!(last.map(|e| (e["by"].as_str(), e["who"].as_str())), (to == "Closed").then_some((Some(by), Some("Anna"))));
        if (from, to) == ("New", "Closed") {
            assert!(v["times"]["first_reply"].is_null() && v["times"]["closed"].is_object(), "closing it oneself is no answer");
        }
        let refused = v["events"].as_array().unwrap().iter().filter(|e| e["kind"] == "close_refused" && e["who"] == "Anna").count();
        assert_eq!(refused, (to != "Closed" && from != "Validated") as usize, "the history says it came too late: {from}, {by}");
    }
}

#[test]
fn a_ticket_blocked_halfway_through_the_work_is_not_the_clients_to_close() {
    let (db, _d) = fresh("ticket-close-blocked");
    for (before, by, to) in [("Accepted", "client", "Closed"), ("In progress", "client", "Blocked"), ("In progress", "owner", "Blocked"), ("In progress", "api", "Closed")] {
        let t = ticket(&db, None);
        db.patch_ticket(t, &row(json!({"status": before})), None).unwrap();
        db.patch_ticket(t, &row(json!({"status": "Blocked"})), None).unwrap();
        change(&db, t, &format!("INSERT INTO ticket_event (ticket_id, kind, by, who, at) VALUES (?, 'closed', '{by}', 'Anna', 2000)"));
        db.settle_tickets().unwrap();
        assert_eq!(stands(&db, t), to, "blocked after {before}, closed by {by}");
    }
}

#[test]
fn a_correction_from_the_cloud_is_written_once_and_only_where_it_may() {
    let (db, _d) = fresh("ticket-edited");
    db.run("INSERT INTO ticket (original, requested_at) VALUES ('Non va\nhttps://example.com/a https://example.com/b', 1000)", &[]).unwrap();
    let t = 1;
    let says = |data: &str, at: i64| {
        db.run(
            "INSERT INTO ticket_event (ticket_id, kind, by, who, data, at) VALUES (?, 'edited', 'api', 'Robot', ?, ?)",
            &[rusqlite::types::Value::Integer(t), rusqlite::types::Value::Text(data.into()), rusqlite::types::Value::Integer(at)],
        )
        .unwrap();
    };
    // Both come down together, and the request still gets its first line of history.
    says(r#"{"title":"Map is empty","type":"Their own","module":"Map","blocking":true,"blocking_scope":"everyone",
        "links":["https://example.com/b","https://jam.dev/c/x.","javascript:alert(1)"],"status":"Closed","original":"no","story_id":9}"#, 2000);
    db.run("INSERT INTO ticket_comment (ticket_id, voice, text, at) VALUES (1, 'client', 'https://example.com/later', 3000)", &[]).unwrap();
    db.settle_tickets().unwrap();
    let v = db.ticket_view(t).unwrap();
    assert_eq!(
        (v["title"].as_str(), v["type"].as_str(), v["module"].as_str(), v["blocking"].as_bool(), v["blocking_scope"].as_str()),
        (Some("Map is empty"), Some("Their own"), Some("Map"), Some(true), Some("everyone"))
    );
    assert!(v["status"] == "New" && v["original"].as_str().unwrap().starts_with("Non va") && v["story"].is_null(), "{v}");
    let urls = |v: &Value| v["links"].as_array().unwrap().iter().map(|l| l["url"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(urls(&v), ["https://example.com/b", "https://jam.dev/c/x.", "https://example.com/later"], "as they were sent");
    assert_eq!(v["events"].as_array().unwrap().iter().filter(|e| e["kind"] == "status" && e["status"] == "New").count(), 1);

    db.patch_ticket(t, &row(json!({"title": "Changed here"})), None).unwrap();
    db.settle_tickets().unwrap();
    assert_eq!(db.ticket_view(t).unwrap()["title"], "Changed here", "already read");
    for junk in ["", "[1]", "not json", r#"{"blocking":"yes","title":"x"}"#] {
        says(junk, 4000);
    }
    says(r#"{"blocking":false}"#, 5000);
    db.settle_tickets().unwrap();
    let v = db.ticket_view(t).unwrap();
    assert_eq!((v["title"].as_str(), v["blocking"].as_bool(), v["blocking_scope"].as_str()), (Some("Changed here"), Some(false), Some("")));
}

#[test]
fn numbers_without_the_cloud_are_provisional() {
    let (db, _d) = fresh("ticket-keys");
    let a = db.create_ticket(NewTicket { original: "x".into(), cloud_keys: true, ..Default::default() }).unwrap();
    assert_eq!(db.ticket_view(a).unwrap()["key"], "T~1");
    assert!(db.ticket_by_key("T~1").unwrap().is_some());
    assert!(db.assign_ticket_number(a, 40).unwrap());
    assert!(!db.assign_ticket_number(a, 41).unwrap(), "a number is for good");
    assert_eq!(db.ticket_view(a).unwrap()["key"], "T40");
    let b = ticket(&db, None);
    assert_eq!(db.ticket_view(b).unwrap()["key"], "T41");
}

#[test]
fn the_file_of_a_story_says_only_where_its_tickets_stand() {
    let (db, dir) = fresh("ticket-mirror");
    let repo = dir.join("repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    let s = story(&db, repo.to_str().unwrap(), "One-Story");
    let file = || {
        mirror::write_story(&db, true, id(&s));
        let dir = repo.join(".k0/stories");
        let f = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        std::fs::read_to_string(f).unwrap()
    };
    assert!(!file().contains("tickets:"), "nothing to say, nothing written");
    let t = ticket(&db, Some(id(&s)));
    db.comment_ticket(t, "owner", "Alessio", "un segreto").unwrap();
    db.set_state_str(id(&s), "Planned").unwrap();
    let said = file();
    assert!(said.contains("tickets: [T1 Accepted]\n"), "{said}");
    for private in ["Giulia", "mappa", "jam.dev", "segreto"] {
        assert!(!said.contains(private), "{private}");
    }
    assert_eq!(file(), said);
}

#[test]
fn a_status_given_at_birth_is_dated_today() {
    let (db, _d) = fresh("ticket-born-online");
    const DAY: i64 = 86_400_000;
    let now = js::now();
    let t = db
        .create_ticket(NewTicket { original: "x".into(), status: Some("Online".into()), requested_at: Some(now - 90 * DAY), ..Default::default() })
        .unwrap();
    let v = db.ticket_view(t).unwrap();
    assert_eq!((v["status"].as_str(), v["requested_at"].as_i64()), (Some("Online"), Some(now - 90 * DAY)));
    assert_eq!(v["events"][0]["status"], "New");
    assert!(v["times"]["first_reply"]["after"].as_i64().unwrap() >= 90 * DAY, "{v}");
    db.validate_quiet_tickets(now + DAY).unwrap();
    assert_eq!(stands(&db, t), "Online", "the client has a week from now");
    db.validate_quiet_tickets(now + 8 * DAY).unwrap();
    assert_eq!(stands(&db, t), "Validated");
}

// ── The UAT of a story (uat.rs) ──────────────────────────────────────────────

fn a_uat() -> Value {
    json!({"title": "The shop", "intro": "Two windows.", "risks": "It writes on the test shop.\nNobody else sees it.", "restore": "Empty the cart.", "parts": [
        {"title": "Looking", "steps": [
            {"action": "Open /shop", "expect": "Three things for sale", "actor": "A"},
            {"action": "Open the first", "expect": "Its price", "actor": "A"}]},
        {"title": "Buying", "about": "With the test card.", "steps": [
            {"action": "Press Buy", "expect": "A receipt", "actor": "B", "touches": "test"}]}]})
}

fn step_at<'a>(u: &'a Value, label: &str) -> &'a Value {
    u["parts"].as_array().unwrap().iter().flat_map(|p| p["steps"].as_array().unwrap()).find(|s| s["label"] == label).unwrap_or_else(|| panic!("no {label} in {u}"))
}

fn went(db: &Db, u: &Value, label: &str, f: Value) -> std::result::Result<Value, String> {
    db.patch_uat_step(step_at(u, label)["id"].as_i64().unwrap(), &row(f)).unwrap()
}

#[test]
fn a_uat_keeps_its_numbers_and_how_each_step_went() {
    let (db, _d) = fresh("uat-numbers");
    let sid = id(&story(&db, "/r", "Shop"));
    assert!(db.uat(sid).unwrap().is_null() && db.uat_summary(sid).unwrap().is_null());
    let u = db.set_uat(sid, &row(a_uat())).unwrap().unwrap();
    assert_eq!((u["state"].as_str(), u["counts"]["total"].as_i64(), u["counts"]["next"].as_str()), (Some("draft"), Some(3), Some("1.1")));
    assert_eq!(db.set_uat_state(sid, "ready").unwrap().unwrap()["state"], "ready");
    went(&db, &u, "1.1", json!({"state": "pass", "by": "user"})).unwrap();

    // Read, then written again with a step put before the others; meanwhile the second was ticked.
    let mut again = db.uat(sid).unwrap();
    went(&db, &u, "1.2", json!({"state": "fail", "note": "No price"})).unwrap();
    again["parts"][0]["steps"].as_array_mut().unwrap().insert(0, json!({"action": "Sign in", "expect": "Your name"}));
    let v = db.set_uat(sid, &row(again)).unwrap().unwrap();
    assert_eq!(step_at(&v, "1.1")["action"], "Open /shop");
    assert_eq!((step_at(&v, "1.1")["state"].as_str(), step_at(&v, "1.1")["by"].as_str()), (Some("pass"), Some("user")));
    assert_eq!((step_at(&v, "1.2")["state"].as_str(), step_at(&v, "1.2")["note"].as_str()), (Some("fail"), Some("No price")), "what was sent is older");
    assert_eq!((step_at(&v, "1.3")["action"].as_str(), step_at(&v, "1.3")["state"].as_str()), (Some("Sign in"), Some("todo")), "the new one goes last");
    assert_eq!(v["state"], "running");

    // Without ids, the same words are the same step; other words are to be tried again.
    let mut plain = a_uat();
    plain["parts"][0]["steps"][1]["expect"] = "Its price in euros".into();
    let w = db.set_uat(sid, &row(plain)).unwrap().unwrap();
    assert_eq!(step_at(&w, "1.1")["state"], "pass");
    assert_eq!(w["parts"][0]["steps"][1]["state"], "todo");
    assert_eq!(w["counts"]["total"], 3, "a step left out is gone");

    let mut other = db.uat(sid).unwrap();
    other["parts"][0]["steps"][0]["expect"] = "Four things".into();
    let x = db.set_uat(sid, &row(other)).unwrap().unwrap();
    assert_eq!((step_at(&x, "1.1")["state"].as_str(), step_at(&x, "1.1")["by"].as_str()), (Some("todo"), Some("")));
}

#[test]
fn a_uat_is_over_when_nothing_is_left_to_try() {
    let (db, _d) = fresh("uat-over");
    let sid = id(&story(&db, "/r", "Shop"));
    let u = db.set_uat(sid, &row(a_uat())).unwrap().unwrap();
    went(&db, &u, "1.1", json!({"state": "doing"})).unwrap();
    went(&db, &u, "1.2", json!({"state": "doing"})).unwrap();
    let v = db.uat(sid).unwrap();
    assert_eq!((v["counts"]["doing"].as_i64(), step_at(&v, "1.1")["state"].as_str()), (Some(1), Some("todo")), "one at a time");
    went(&db, &u, "1.1", json!({"state": "pass"})).unwrap();
    assert_eq!(db.uat(sid).unwrap()["parts"][0]["done"], false);
    went(&db, &u, "1.2", json!({"state": "skip"})).unwrap();
    assert_eq!(db.uat(sid).unwrap()["parts"][0]["done"], true);
    went(&db, &u, "2.1", json!({"state": "blocked", "note": "Needs your phone"})).unwrap();
    let waits = db.uat_summary(sid).unwrap();
    assert_eq!((waits["state"].as_str(), waits["next"].as_str()), (Some("waiting"), Some("2.1")), "a step for a person is not over");
    went(&db, &u, "2.1", json!({"state": "pass", "by": "user"})).unwrap();
    assert_eq!(db.uat_summary(sid).unwrap()["state"], "finished");
    let again = went(&db, &u, "2.1", json!({"state": "todo"})).unwrap();
    assert_eq!((again["note"].as_str(), again["at"].is_null()), (Some(""), true));
    assert_eq!(db.uat_summary(sid).unwrap()["next"], "2.1");
    assert!(went(&db, &u, "2.1", json!({"state": "maybe"})).unwrap_err().contains("\"maybe\""));
    db.remove_uat(sid).unwrap();
    assert!(db.uat(sid).unwrap().is_null());
}

#[test]
fn nothing_is_written_before_the_risks_are_accepted() {
    let (db, _d) = fresh("uat-risks");
    let sid = id(&story(&db, "/r", "Shop"));
    let mut silent = a_uat();
    silent["risks"] = "".into();
    assert!(db.set_uat(sid, &row(silent)).unwrap().unwrap_err().contains("say the `risks`"));
    let u = db.set_uat(sid, &row(a_uat())).unwrap().unwrap();
    assert!(went(&db, &u, "1.1", json!({"state": "doing"})).is_ok(), "looking needs no yes");
    assert!(went(&db, &u, "2.1", json!({"state": "doing"})).unwrap_err().contains("accepted the risks"));
    assert!(went(&db, &u, "2.1", json!({"state": "pass", "by": "user"})).is_ok(), "a person has read them");
    went(&db, &u, "2.1", json!({"state": "todo"})).unwrap();
    db.accept_uat(sid, Some(5)).unwrap();
    assert!(went(&db, &u, "2.1", json!({"state": "doing"})).is_ok());

    let same = db.uat(sid).unwrap();
    assert_eq!(db.set_uat(sid, &row(same.clone())).unwrap().unwrap()["risks_accepted_at"], 5);
    let mut real = same.clone();
    real["parts"][1]["steps"][0]["touches"] = "real".into();
    assert!(db.set_uat(sid, &row(real)).unwrap().unwrap()["risks_accepted_at"].is_null(), "one more step on the real thing");
    db.accept_uat(sid, Some(6)).unwrap();
    let mut other = db.uat(sid).unwrap();
    other["risks"] = "It writes to everybody.".into();
    assert!(db.set_uat(sid, &row(other)).unwrap().unwrap()["risks_accepted_at"].is_null(), "other risks");
}

#[test]
fn a_uat_goes_into_the_file_of_its_story_and_comes_back() {
    let (db, dir) = fresh("uat-mirror");
    let repo = dir.join("repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    let r = repo.to_str().unwrap();
    let sid = id(&story(&db, r, "Shop"));
    let file = || {
        assert_eq!(mirror::write_story(&db, true, sid), None);
        let f = std::fs::read_dir(repo.join(".k0/stories")).unwrap().next().unwrap().unwrap().path();
        std::fs::read_to_string(f).unwrap()
    };
    assert!(!file().contains("## UAT"), "no UAT, the file it had");
    let u = db.set_uat(sid, &row(a_uat())).unwrap().unwrap();
    db.accept_uat(sid, Some(1_797_000_000_000)).unwrap();
    went(&db, &u, "1.1", json!({"state": "pass", "note": "Three:\nall there", "shot": "/private/home/1.png"})).unwrap();
    went(&db, &u, "2.1", json!({"state": "blocked", "by": "user"})).unwrap();
    let said = file();
    assert!(said.contains("### 1. Looking\n\n- [x] 1.1 Open /shop\n  - expect: Three things for sale\n  - as: A\n  - by: claude\n  - note: Three:<br>all there\n"), "{said}");
    assert!(!said.contains("1.png"), "a picture stays on the computer");
    assert_eq!(file(), said, "written twice, the same file");

    let there = Db::open(dir.join("other.db").to_str().unwrap()).unwrap();
    let report = mirror::import_repo(&there, r);
    assert_eq!(report["skipped"], json!([]), "{report}");
    let back = id(&there.all("SELECT id FROM story", &[]).unwrap()[0]);
    let (mut a, b) = (db.uat(sid).unwrap(), there.uat(back).unwrap());
    // The other computer has the steps and not the pictures, and says so.
    assert_eq!((a["counts"]["pictures"].as_u64(), b["counts"]["pictures"].as_u64()), (Some(1), Some(0)));
    a["counts"]["pictures"] = json!(0);
    for k in ["title", "intro", "risks", "restore", "state", "risks_accepted_at", "counts"] {
        assert_eq!(a[k], b[k], "{k}");
    }
    for label in ["1.1", "1.2", "2.1"] {
        for k in ["action", "expect", "actor", "touches", "state", "by", "note"] {
            assert_eq!(step_at(&a, label)[k], step_at(&b, label)[k], "{label} {k}");
        }
    }
}

#[test]
fn a_story_moves_to_the_repository_of_the_session_that_takes_it() {
    let (db, _d) = fresh("move-repo");
    let epic = db.create_epic(NewEpic { title: "e".into(), project_path: "/tmp/wrong".into(), ..Default::default() }).unwrap();
    let s = db
        .create_story(NewStory { title: "s".into(), project_path: "/tmp/wrong".into(), epic_id: Some(id(&epic)), ..Default::default() })
        .unwrap();
    let task = db.create_story(NewStory { title: "t".into(), project_path: "/tmp/wrong".into(), parent_story_id: Some(id(&s)), ..Default::default() }).unwrap();
    let key = s["key"].clone();

    let moved = db.move_story_repo(id(&s), "/tmp/right").unwrap();
    assert_eq!(moved, vec![(id(&s), "/tmp/wrong".to_string()), (id(&task), "/tmp/wrong".to_string())]);
    let now = db.get_story(id(&s)).unwrap().unwrap();
    assert_eq!(now["project_path"], "/tmp/right");
    assert_eq!(now["key"], key, "the key stays: one story, one number");
    assert_eq!(now["epic_id"], Value::Null, "an epic of the repository left behind lets it go");
    assert_eq!(db.get_story(id(&task)).unwrap().unwrap()["project_path"], "/tmp/right", "its tasks go with it");
    assert_eq!(db.stories_of_project("/tmp/wrong").unwrap().len(), 0);

    assert!(db.move_story_repo(id(&s), "/tmp/right").unwrap().is_empty(), "already there: nothing moves");
}

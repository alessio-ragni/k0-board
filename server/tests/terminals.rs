//! The terminals slice against the fake runner: names and the input box (states.test.mjs), the
//! start flags (backlog.test.mjs), the knife (knife.test.mjs), K0 Desk as the terminal
//! (desk.test.mjs), and the routes that open, focus, close and lay out windows and change the
//! mode — every osascript, caffeinate, pmset and sudo only ever reaching the `Fake`.

use k0_core::finish::Live;
use k0_core::js::Row;
use k0_server::services::launcher::{self, prompt_is_empty, prompt_text};
use k0_server::services::run::{Call, Output};
use k0_server::testing::{Scratch, scratch};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn row(v: Value) -> Row {
    v.as_object().unwrap().clone()
}

// ── states.test.mjs — renaming a session that is still running ───────────────

fn bx(line: &str) -> String {
    ["❯ /rename Old-Name", "  ⎿  Session renamed to: Old-Name", "───── Old-Name ─", line, "─────", "  Opus 5 │ repo"].join("\n")
}

#[test]
fn the_input_box() {
    assert_eq!(prompt_text(Some(&bx("❯"))).as_deref(), Some(""), "an empty box");
    assert_eq!(prompt_text(Some(&bx("❯      "))).as_deref(), Some(""), "an empty box, with the spaces Terminal pads the line with");
    assert_eq!(
        prompt_text(Some(&bx("❯ Try \"how do I log an error?\""))).as_deref(),
        Some("Try \"how do I log an error?\""),
        "the hint on a box never typed in reads as text"
    );
    assert_eq!(prompt_text(Some(&bx("❯ fix the bug"))).as_deref(), Some("fix the bug"), "a draft");
    assert_eq!(prompt_text(Some(&bx("❯ /rename New-Name"))).as_deref(), Some("/rename New-Name"), "the command, once typed");
    assert_eq!(prompt_text(Some("Do you trust the files in this folder?\n  Yes\n  No")), None, "no box at all: a dialog is open");
    assert_eq!(prompt_text(None), None, "no screen at all");

    assert!(prompt_is_empty(Some(&bx("❯"))), "free: nothing under the cursor");
    assert!(prompt_is_empty(Some(&bx("❯ Try \"how do I log an error?\""))), "free: only the hint");
    assert!(!prompt_is_empty(Some(&bx("❯ fix the bug"))), "not free: a draft");
    assert!(!prompt_is_empty(Some("Security guide\n ❯ No, exit\n   Yes, I trust this folder")), "not free: a menu");
    assert!(!prompt_is_empty(None), "not free: no box");
}

fn live(status: &str, name: Option<&str>) -> Live {
    Live { session_id: "live-1".into(), status: status.into(), name: name.map(String::from), ..Default::default() }
}

#[test]
fn whether_the_loop_should_type() {
    let s = scratch("rename-due");
    let app = &s.app;
    let now = k0_core::js::now();
    let r = row(json!({"session_id": "live-1", "title": "New Name", "terminal_window_id": "42"}));
    let can = cfg!(target_os = "macos");
    assert!(!launcher::rename_due(app, &r, None, now), "not with the session gone");
    assert!(!launcher::rename_due(app, &r, Some(&live("busy", Some("Old-Name"))), now), "not while a turn is running");
    assert!(!launcher::rename_due(app, &r, Some(&live("waiting", Some("Old-Name"))), now), "not with a dialog open");
    assert!(!launcher::rename_due(app, &r, Some(&live("idle", Some("New-Name"))), now), "not when the name is already right");
    assert!(!launcher::rename_due(app, &r, Some(&live("idle", None)), now), "not for a Claude Code that does not say its name");
    let mut no_win = r.clone();
    no_win.insert("terminal_window_id".into(), Value::Null);
    assert!(!launcher::rename_due(app, &no_win, Some(&live("idle", Some("Old-Name"))), now), "not without a window");
    assert_eq!(launcher::rename_due(app, &r, Some(&live("idle", Some("Old-Name"))), now), can, "yes, idle under the old name — where the platform can");
    assert_eq!(launcher::RENAME_RETRY_MS, 60000, "the timeout after a try is a minute");
    let mut keyed = r.clone();
    keyed.insert("key_num".into(), 7.into());
    assert!(!launcher::rename_due(app, &keyed, Some(&live("idle", Some("K7-New-Name"))), now), "not when the keyed name is already right");
    assert_eq!(
        launcher::rename_due(app, &keyed, Some(&live("idle", Some("New-Name"))), now),
        can,
        "yes, when only the key is missing from the live name — where the platform can"
    );
    // desk.test.mjs: a K0 Desk window can always be asked.
    let d = row(json!({"title": "Six", "key_num": 6, "session_id": "s6", "terminal_window_id": "desk:s6"}));
    assert!(launcher::rename_due(app, &d, Some(&live("idle", Some("Old"))), now), "a k0 app session under its old name is renamed");
    assert!(!launcher::rename_due(app, &d, Some(&live("busy", Some("Old"))), now), "not while it is working");
}

#[test]
fn names() {
    let n = |v: Value| launcher::session_name(&row(v));
    assert_eq!(n(json!({"key_num": 1136, "title": "id nel titolo"})), "K1136-Id-Nel-Titolo", "key, then title");
    assert_eq!(n(json!({"title": "New epic in k0"})), "New-Epic-In-K0", "no key: the title alone");
    assert_eq!(n(json!({"key_num": -3, "title": "offline"})), "Offline", "a provisional key is not put in front");
    assert_eq!(launcher::title_name("fix now 2h "), "Fix-Now-2h", "the board’s title rule is unchanged");
}

// ── backlog.test.mjs — how a new session is told to begin ────────────────────

#[test]
fn how_a_new_session_is_told_to_begin() {
    let sid = "11111111-2222-4333-8444-555555555555";
    assert_eq!(
        launcher::start_args(sid, "plan").join(" "),
        format!("--allow-dangerously-skip-permissions --permission-mode plan --chrome --session-id {sid}"),
        "plan mode keeps the bypass within reach without imposing it"
    );
    assert_eq!(
        launcher::start_args(sid, "bypassPermissions").join(" "),
        format!("--dangerously-skip-permissions --chrome --session-id {sid}"),
        "an unattended session skips the questions from the first line"
    );
    assert_eq!(
        launcher::resume_args(sid).join(" "),
        format!("--dangerously-skip-permissions --chrome --resume {sid}"),
        "a resumed one forces no mode"
    );
    let u = launcher::random_uuid();
    assert_eq!(u.len(), 36);
    assert_eq!(&u[14..15], "4");
}

// ── knife.test.mjs ───────────────────────────────────────────────────────────

#[test]
fn the_knife() {
    const REPO: &str = "/repo/site";
    let mut n = 0;
    let mut story = |status: &str, over: Value| {
        n += 1;
        let mut r = row(json!({"id": n, "key": format!("K{n}"), "project_path": REPO, "status": status, "session_id": format!("s{n}"), "session_alive": true}));
        for (k, v) in over.as_object().unwrap() {
            r.insert(k.clone(), v.clone());
        }
        r
    };
    let stories = vec![
        story("IDLE", json!({})),
        story("ASK", json!({})),
        story("PLANNED", json!({})),
        story("WORKING", json!({})),
        story("PLANNING", json!({})),
        story("IDLE", json!({"keep_alive": 1})),
        story("IDLE", json!({"session_alive": false})),
        story("IDLE", json!({"completed_at": 1})),
        story("IDLE", json!({"session_id": null})),
        story("BACKLOG", json!({"session_id": null, "session_alive": false})),
        story("IDLE", json!({"project_path": "/repo/other"})),
    ];
    let keys = |l: &[Row]| l.iter().map(|s| s["status"].as_str().unwrap().to_string()).collect::<Vec<_>>().join(" ");
    let got = launcher::closable(&stories, &json!(REPO), false);
    assert_eq!(keys(&got), "IDLE", "takes only the terminals at your turn");
    assert_eq!(got[0]["id"], 1, "and only the one that is really open, unmarked and unfinished");
    let got = launcher::closable(&stories, &json!(REPO), true);
    assert_eq!(keys(&got), "IDLE ASK PLANNED", "takes the questions and the plans waiting as well");
    assert_eq!(launcher::closable(&stories, &json!("/repo/other"), false).len(), 1, "another column is not touched");
    assert_eq!(launcher::closable(&stories, &json!("/repo/none"), true).len(), 0, "a repository with nothing open has nothing to close");
    assert_eq!(launcher::closable(&[], &json!(REPO), false).len(), 0, "an empty board neither");
}

// ── Helpers for the routes ───────────────────────────────────────────────────

fn story(s: &Scratch, repo: &str, extra: Value) -> i64 {
    let mut b = row(json!({"title": "Fix the bug", "project_path": repo}));
    for (k, v) in extra.as_object().unwrap() {
        b.insert(k.clone(), v.clone());
    }
    let (code, v) = s.call("POST", "/api/story", Some(Value::Object(b)));
    assert_eq!(code, 200, "{v}");
    v["id"].as_i64().unwrap()
}

fn osascripts(s: &Scratch) -> Vec<String> {
    s.fake
        .calls()
        .iter()
        .filter_map(|c| match c {
            Call::Run(c) if c.program.ends_with("osascript") => Some(c.args.join(" ")),
            _ => None,
        })
        .collect()
}

/// A K0 Desk in miniature on a thread: answers every order with `ok`, and reports holding the
/// session of every `open` so the launch sees it come up.
fn fake_desk(s: &Scratch) -> (Arc<AtomicBool>, std::thread::JoinHandle<Vec<Value>>) {
    let stop = Arc::new(AtomicBool::new(false));
    let (app, st) = (s.app.clone(), stop.clone());
    let t = std::thread::spawn(move || {
        let mut seen = vec![];
        while !st.load(Ordering::SeqCst) {
            for o in app.desk.next(Some("100")) {
                app.desk.answer(&json!({"id": o["id"], "ok": true}));
                seen.push(o);
            }
        }
        seen
    });
    // Connected from the first order on.
    while !s.app.desk.connected() {
        std::thread::sleep(Duration::from_millis(5));
    }
    (stop, t)
}

// ── desk.test.mjs — launching in K0 Desk ─────────────────────────────────────

#[test]
fn a_story_starts_in_k0_desk() {
    let s = scratch("desk-launch");
    std::fs::write(&s.app.cfg.config, r#"{"terminal": "k0-desk"}"#).unwrap();
    assert!(launcher::desk_enabled(&s.app), "with the line in the file, the experiment is on");
    let (stop, t) = fake_desk(&s);
    let st = row(json!({"title": "Four", "key_num": 4, "project_path": "/r", "prompt": "do it", "auto_send": 1}));
    let out = launcher::launch(&s.app, &st, "sid4", "start", "plan", None).unwrap();
    assert_eq!(out["winId"], "desk:sid4", "a story starts in the k0 app");
    let r5 = row(json!({"title": "Five", "key_num": 5, "project_path": "/r", "prompt": "old prompt"}));
    launcher::launch(&s.app, &r5, "sid5", "resume", "plan", None).unwrap();
    let shown = launcher::focus_window(&s.app, Some("desk:sid4"), "K4-Four");
    assert_eq!(shown, json!({"ok": true}), "and it is up");
    let closed = launcher::close_terminal(&s.app, Some("desk:sid4"), None);
    assert_eq!(closed, json!({"closed": true}), "and it is closed");
    stop.store(true, Ordering::SeqCst);
    let orders = t.join().unwrap();
    let o = &orders[0];
    assert_eq!(o["kind"], "open");
    assert_eq!(o["name"], "K4-Four", "named as its session always is");
    assert_eq!(o["mode"], "plan", "new sessions start in plan mode");
    assert_eq!(o["send"], "do it", "a prompt marked \"send it\" is sent");
    assert_eq!(o["draft"], "", "and not left in the box");
    assert_eq!(o["cwd"], "/r");
    assert_eq!(orders[1]["resume"], true, "a resume reopens the conversation");
    assert_eq!(orders[1]["mode"], "bypassPermissions", "with every question skipped, as the terminal does");
    assert_eq!(orders[1]["draft"], "", "and the old prompt stays out of the way");
    assert_eq!(orders[2]["kind"], "focus", "bringing a k0 app window up asks the k0 app");
    assert_eq!(orders[3]["kind"], "close", "closing one asks the k0 app too");
    assert!(s.fake.lines().is_empty(), "no process was asked for: {:?}", s.fake.lines());
}

// ── Terminal.app through the fake ────────────────────────────────────────────

#[cfg(target_os = "macos")]
#[test]
fn a_story_starts_in_terminal_app() {
    let s = scratch("terminal-start");
    let repo = s.repo("site");
    // The `claude` k0 finds is the one in the (scratch) home, never whatever is on this machine.
    let claude = s.home().join(".local/bin/claude");
    std::fs::create_dir_all(claude.parent().unwrap()).unwrap();
    std::fs::write(&claude, "").unwrap();
    let claude = claude.to_string_lossy().into_owned();
    let id = story(&s, &repo, json!({}));
    s.fake.on_run(|c| {
        let script = c.args.join(" ");
        if script.contains("font size of default settings") {
            Some(Output::success("13\n"))
        } else if script.contains("set winId to id of win") {
            Some(Output::success("4242\n"))
        } else {
            None
        }
    });
    // Claude's session file appears: K0 Desk reporting the new session stands in for it.
    let (app, done) = (s.app.clone(), Arc::new(AtomicBool::new(false)));
    let d2 = done.clone();
    let t = std::thread::spawn(move || {
        while !d2.load(Ordering::SeqCst) {
            let sid = app.db.lock().unwrap().get_story(id).unwrap().and_then(|r| r.get("session_id").and_then(|v| v.as_str()).map(String::from));
            if let Some(sid) = sid {
                app.desk.report(&json!({"windows": [{"session": sid}]}));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    let (code, v) = s.call("POST", &format!("/api/story/{id}/start"), Some(json!({})));
    done.store(true, Ordering::SeqCst);
    t.join().unwrap();
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["winId"], "4242");
    assert_eq!(v["up"], true);
    assert_eq!(v["pasted"], false);
    assert_eq!(v["reopened"], false);
    assert_eq!(v["story"]["terminal_window_id"], "4242", "the window is written down");
    let sid = v["story"]["session_id"].as_str().unwrap().to_string();
    let open = osascripts(&s).into_iter().find(|x| x.contains("set winId to id of win")).expect("the window was opened");
    assert!(open.contains("set font size of tab 1 of win to 13"), "{open}");
    assert!(
        open.contains(&format!(
            "do script \"cd '{repo}' && env CLAUDE_CODE_ENABLE_TODO_TOOLS='1' '{claude}' '--allow-dangerously-skip-permissions' '--permission-mode' 'plan' '--chrome' '--session-id' '{sid}' '-n' 'K1-Fix-The-Bug'\" in tab 1 of win"
        )),
        "{open}"
    );
    assert!(open.contains("set custom title of tab 1 of win to \"K1-Fix-The-Bug\""));

    // A bad command on the backlog door is refused before anything opens.
    let (code, v) = s.call("POST", &format!("/api/backlog/story/{id}/start"), Some(json!({"command": "rm"})));
    assert_eq!(code, 400, "{v}");
    let (code, _) = s.call("POST", "/api/backlog/story/999/start", Some(json!({})));
    assert_eq!(code, 404);
    let (code, v) = s.call("POST", "/api/backlog/epic/999/start", Some(json!({"command": "k0-ultrawork"})));
    assert_eq!((code, v), (404, json!({"error": "Epic not found"})));
    let (code, v) = s.call("POST", "/api/backlog/epic/start", Some(json!({"project_path": "/nowhere"})));
    assert_eq!((code, v), (400, json!({"error": "That is not a repository k0 can put a backlog in."})));
}

#[cfg(target_os = "macos")]
#[test]
fn a_failed_open_leaves_no_session_behind() {
    let s = scratch("terminal-fail");
    let repo = s.repo("site");
    let id = story(&s, &repo, json!({}));
    s.fake.answer("/usr/bin/osascript", Output::failure(1, "Terminal got an error"));
    let (code, v) = s.call("POST", &format!("/api/story/{id}/start"), None);
    assert_eq!((code, v), (500, json!({"error": "Terminal got an error"})));
    let st = s.app.db.lock().unwrap().get_story(id).unwrap().unwrap();
    assert_eq!(st["session_id"], Value::Null, "the story is not attached to a session that was never born");
}

#[cfg(target_os = "macos")]
#[test]
fn focus_and_close() {
    let s = scratch("terminal-focus");
    let repo = s.repo("site");
    let id = story(&s, &repo, json!({}));
    {
        let db = s.app.db.lock().unwrap();
        db.attach_session(id, "11111111-2222-4333-8444-555555555555", None).unwrap();
        db.set_terminal_window(id, Some("77")).unwrap();
    }
    s.fake.answer("/usr/bin/osascript", Output::success(""));
    let (code, v) = s.call("POST", &format!("/api/story/{id}/focus"), None);
    assert_eq!((code, v), (200, json!({"ok": true})));
    assert!(osascripts(&s)[0].contains("set w to window id 77"));

    let s2 = scratch("terminal-focus-gone");
    let id2 = story(&s2, &s2.repo("site"), json!({}));
    {
        let db = s2.app.db.lock().unwrap();
        db.attach_session(id2, "11111111-2222-4333-8444-555555555555", None).unwrap();
        db.set_terminal_window(id2, Some("77")).unwrap();
    }
    let (code, v) = s2.call("POST", &format!("/api/story/{id2}/focus"), None);
    assert_eq!((code, v), (200, json!({"ok": false, "error": "That window is gone", "resumable": true})));

    let (code, v) = s.call("POST", &format!("/api/story/{id}/close"), None);
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["closed"], true);
    assert_eq!(v["story"]["terminal_window_id"], Value::Null, "the window is forgotten");
    assert!(osascripts(&s).iter().any(|x| x.contains("close (every window whose id is 77) saving no")));

    let id3 = story(&s, &repo, json!({}));
    let (code, v) = s.call("POST", &format!("/api/story/{id3}/close"), None);
    assert_eq!((code, v), (400, json!({"error": "This story has no session"})));
    let (code, v) = s.call("POST", "/api/story/999/focus", None);
    assert_eq!((code, v), (404, json!({"error": "Story not found"})));
}

#[cfg(target_os = "macos")]
#[test]
fn the_mode_moves_the_levers_on_the_fake_only() {
    let s = scratch("mode-route");
    s.fake.on_run(|c| {
        let l = c.line();
        if l.ends_with("pmset -g batt") {
            Some(Output::success("Now drawing from 'AC Power'"))
        } else if l.ends_with("pmset -g") {
            Some(Output::success(" SleepDisabled\t\t1"))
        } else if l.contains("disablesleep") {
            Some(Output::success(""))
        } else {
            None
        }
    });
    let (code, v) = s.call("POST", "/api/mode", Some(json!({"mode": "nerd"})));
    assert_eq!((code, v), (200, json!({"mode": "nerd", "lid": true, "reason": "full"})));
    let lines = s.fake.lines();
    let pid = std::process::id().to_string();
    assert!(lines.iter().any(|l| l.ends_with(&format!("caffeinate -dim -w {pid}"))), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("sudo -n /usr/bin/pmset -a disablesleep 1")), "{lines:?}");
    assert_eq!(s.app.db.lock().unwrap().get_pref("mode").unwrap().as_deref(), Some("nerd"), "remembered");

    s.fake.clear();
    let (code, v) = s.call("POST", "/api/mode", Some(json!({"mode": "sleep"})));
    assert_eq!(code, 200);
    assert_eq!(v["mode"], "sleep");
    assert_eq!(v["reason"], "sleep");
    let lines = s.fake.lines();
    assert!(lines.iter().any(|l| l.contains("disablesleep 0")), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("caffeinate")), "nothing keeps it awake: {lines:?}");

    let (_, v) = s.call("POST", "/api/mode", Some(json!({"mode": "turbo"})));
    assert_eq!(v["mode"], "away", "an invented word falls back to away");

    k0_server::services::mode::stop_now(&s.app);
    assert!(s.fake.lines().last().unwrap().contains("disablesleep 0"), "released on the way out");
}

#[cfg(target_os = "macos")]
#[test]
fn relayout_and_the_knife_routes() {
    let s = scratch("relayout");
    let (code, v) = s.call("POST", "/api/windows/relayout", None);
    assert_eq!((code, v), (200, json!({"touched": 0})), "nothing to lay out");
    let repo = s.repo("site");
    let id = story(&s, &repo, json!({}));
    {
        let db = s.app.db.lock().unwrap();
        db.attach_session(id, "11111111-2222-4333-8444-555555555555", None).unwrap();
        db.set_terminal_window(id, Some("77")).unwrap();
    }
    s.fake.answer("/usr/bin/osascript", Output::success("1\n"));
    let (code, v) = s.call("POST", "/api/windows/relayout", None);
    assert_eq!((code, v), (200, json!({"touched": 1})));
    let pass = osascripts(&s).pop().unwrap();
    assert!(pass.contains("set wanted to {77}") && pass.contains("set bounds of win"), "{pass}");

    let (code, v) = s.call("POST", "/api/projects/close-terminals", Some(json!({})));
    assert_eq!((code, v), (400, json!({"error": "Which repository?"})));
    let (code, v) = s.call("POST", "/api/projects/close-terminals", Some(json!({"project_path": repo})));
    assert_eq!((code, v), (200, json!({"closed": [{"key": "K1", "title": "Fix-The-Bug"}], "skipped": []})), "the yellow one goes");
    assert!(osascripts(&s).iter().any(|x| x.contains("close (every window whose id is 77) saving no")));
    let (code, v) = s.call("POST", "/api/projects/close-terminals", Some(json!({"project_path": "/repo/none"})));
    assert_eq!((code, v), (200, json!({"closed": [], "skipped": []})));
}

// ── the relay: another app sends, k0 carries it out on the session's tab ─────

#[test]
fn another_app_sends_through_k0() {
    let s = scratch("relay-send");
    let say = json!({"op": {"op": "say", "text": "hello", "pictures": []}, "cwd": "/r", "name": "K9-Nine", "story": 9});
    let (code, out) = s.call("POST", "/api/session/sid9/send", Some(say.clone()));
    assert_eq!(code, 503, "with k0 not open, nothing can be sent: {out}");
    assert_eq!(out["error"], "k0 is not open on this computer");
    let (code, _) = s.call("POST", "/api/session/sid9/send", Some(json!({"op": {"op": "format_disk"}})));
    assert_eq!(code, 400, "only what k0 knows how to do");

    let (stop, t) = fake_desk(&s);
    let (code, out) = s.call("POST", "/api/session/sid9/send", Some(say));
    assert_eq!(code, 200, "{out}");
    stop.store(true, Ordering::SeqCst);
    let orders = t.join().unwrap();
    let o = orders.iter().find(|o| o["kind"] == "relay").expect("a relay order");
    assert_eq!(o["session"], "sid9");
    assert_eq!(o["op"]["text"], "hello", "the op goes as it came");
    assert_eq!(o["cwd"], "/r", "with where the session works, for k0 to open its tab when it has none");
    assert_eq!(o["name"], "K9-Nine");
    assert_eq!(o["story"], 9);
    assert!(s.fake.lines().is_empty(), "no process was asked for: {:?}", s.fake.lines());
}

#[test]
fn a_tab_opened_by_another_app_is_known_to_the_board() {
    let s = scratch("relay-window");
    let id = story(&s, "/r", json!({}));
    {
        let db = s.app.db.lock().unwrap();
        db.attach_session(id, "sid-w", None).unwrap();
        db.set_terminal_window(id, None).unwrap();
    }
    let (stop, t) = fake_desk(&s);
    let say = json!({"op": {"op": "say", "text": "hi", "pictures": []}, "cwd": "/r", "name": "N", "story": id});
    let (code, out) = s.call("POST", "/api/session/sid-w/send", Some(say));
    assert_eq!(code, 200, "{out}");
    stop.store(true, Ordering::SeqCst);
    t.join().unwrap();
    let db = s.app.db.lock().unwrap();
    let row = db.get_session_by_claude_id("sid-w").unwrap().unwrap();
    assert_eq!(row["terminal_window_id"], "desk:sid-w", "closing from the board finds the tab");
}

// ── sessions that write to each other ────────────────────────────────────────

/// A Claude Code session running as process `pid`, as its own file says.
fn running(s: &Scratch, session: &str, pid: i64) {
    let dir = s.home().join(".claude/sessions");
    std::fs::create_dir_all(&dir).unwrap();
    let file = json!({"pid": pid, "sessionId": session, "cwd": "/r", "status": "idle", "updatedAt": 1});
    std::fs::write(dir.join(format!("{pid}.json")), file.to_string()).unwrap();
}

/// Sessions `a` (process 4100) and `b` (4200), the shells 4101 and 4201 in them, and a k0 app that
/// has both in tabs.
fn two_sessions(s: &Scratch) {
    running(s, "a", 4100);
    running(s, "b", 4200);
    s.fake.on_signal(|_, _| Some(Ok(())));
    s.fake.on_run(|c| {
        c.line().contains("-axo").then(|| {
            Output::success("4100 1 10 0:00.10 claude\n4101 4100 10 0:00.01 zsh\n4200 1 10 0:00.10 claude\n4201 4200 10 0:00.01 zsh\n9000 1 10 0:00.01 zsh\n")
        })
    });
    s.app.desk.report(&json!({"windows": [{"session": "a", "name": "K1-Ask", "cwd": "/r"}, {"session": "b", "name": "K2-Two", "cwd": "/r"}]}));
}

fn put_in_touch(s: &Scratch) {
    let body = json!({"from": {"id": "a", "name": "K1-Ask", "cwd": "/r"}, "to": {"id": "b", "name": "K2-Two", "cwd": "/r"}, "words": "ask @K2-Two the port"});
    assert_eq!(s.call("POST", "/api/session/a/link", Some(body)), (200, json!({"ok": true, "left": 10})));
}

fn tell(s: &Scratch, pid: i64, to: &str, text: &str) -> (u16, Value) {
    s.call("POST", &format!("/api/session/tell?pid={pid}&to={to}"), Some(json!({"text": text})))
}

#[test]
fn two_sessions_write_to_each_other_once_put_in_touch() {
    use k0_engine::between::{self, Read};
    let s = scratch("talks");
    two_sessions(&s);
    let (stop, t) = fake_desk(&s);
    let (code, out) = tell(&s, 4101, "b", "which port?");
    assert_eq!(code, 409, "nobody put them in touch: {out}");
    put_in_touch(&s);
    assert_eq!(tell(&s, 9000, "b", "which port?").0, 404, "not from a session");
    assert_eq!(tell(&s, 4101, "b", "  ").0, 400);
    assert_eq!(tell(&s, 4101, "c", "hi").0, 409, "only the one that was named");
    assert_eq!(tell(&s, 4201, "a", "hello!").0, 409, "the one named only answers: nothing was asked yet");
    assert_eq!(tell(&s, 4101, "b", "which port?"), (200, json!({"ok": true, "left": 9})));
    assert_eq!(tell(&s, 4201, "a", "4319"), (200, json!({"ok": true, "left": 8})));
    for left in (0..8).rev() {
        assert_eq!(tell(&s, 4101, "b", "and?").1["left"], left);
    }
    let (code, out) = tell(&s, 4201, "a", "one more");
    assert_eq!(code, 409, "ten, both ways together");
    assert!(out["error"].as_str().unwrap().contains("tell the user"), "{out}");
    // Read back from disk, as after k0 starts again.
    let kept: Value = serde_json::from_slice(&std::fs::read(s.app.cfg.k0_home.join("talks.json")).unwrap()).unwrap();
    assert_eq!((kept[0]["left"].clone(), kept[0]["words"].clone()), (json!(0), json!("ask @K2-Two the port")));
    put_in_touch(&s);
    assert_eq!(tell(&s, 4201, "a", "again").1["left"], 9, "the person's next @ starts again");
    stop.store(true, Ordering::SeqCst);
    let orders: Vec<Value> = t.join().unwrap().into_iter().filter(|o| o["kind"] == "relay").collect();
    assert_eq!(orders.len(), 11);
    assert_eq!((orders[0]["session"].clone(), orders[0]["op"]["op"].clone()), (json!("b"), json!("hear")));
    let first = orders[0]["op"]["text"].as_str().unwrap();
    assert_eq!(between::read(first), Read::From { name: "K1-Ask", text: "which port?" });
    assert!(first.contains("> ask @K2-Two the port"), "with the person's own words: {first}");
    assert_eq!(orders[1]["session"], "a");
}

#[test]
fn a_link_is_still_there_after_k0_starts_again() {
    let s = scratch("talks-again");
    two_sessions(&s);
    std::fs::create_dir_all(&s.app.cfg.k0_home).unwrap();
    let kept = json!([{"from": {"id": "a", "name": "K1-Ask", "cwd": "/r"}, "to": {"id": "b", "name": "K2-Two", "cwd": "/r"}, "words": "w", "left": 4}]);
    std::fs::write(s.app.cfg.k0_home.join("talks.json"), kept.to_string()).unwrap();
    let (stop, t) = fake_desk(&s);
    assert_eq!(tell(&s, 4101, "b", "hi").1["left"], 3);
    stop.store(true, Ordering::SeqCst);
    t.join().unwrap();
}

#[test]
fn a_message_that_does_not_arrive_is_not_counted() {
    let s = scratch("talks-lost");
    two_sessions(&s);
    put_in_touch(&s);
    let app = s.app.clone();
    let refusing = std::thread::spawn(move || {
        let orders = app.desk.next(Some("5000"));
        app.desk.answer(&json!({"id": orders[0]["id"], "ok": false, "error": "That window is gone"}));
    });
    let (code, out) = tell(&s, 4101, "b", "hi");
    refusing.join().unwrap();
    assert_eq!((code, out["error"].as_str()), (502, Some("That window is gone")));
    let (stop, t) = fake_desk(&s);
    assert_eq!(tell(&s, 4101, "b", "hi").1["left"], 9);
    stop.store(true, Ordering::SeqCst);
    t.join().unwrap();
}

#[test]
fn the_other_session_is_asked_to_check_and_close_its_story() {
    let s = scratch("talks-finish");
    two_sessions(&s);
    put_in_touch(&s);
    let (stop, t) = fake_desk(&s);
    let finish = |pid: i64, to: &str, now: &str| s.call("POST", &format!("/api/session/finish?pid={pid}&to={to}{now}"), None);
    assert_eq!(finish(4101, "b", "").0, 409, "on no story there is nothing to close");
    let id = story(&s, "/r", json!({}));
    s.app.db.lock().unwrap().attach_session(id, "b", None).unwrap();
    assert_eq!(finish(4201, "a", "").0, 409, "the one named closes nobody");
    assert_eq!(finish(4101, "b", "").1["asked"], "/k0-done");
    assert_eq!(finish(4101, "b", "&now").1["asked"], "/k0-done now");
    stop.store(true, Ordering::SeqCst);
    let said: Vec<Value> = t.join().unwrap().into_iter().filter(|o| o["kind"] == "relay").map(|o| o["op"]["text"].clone()).collect();
    assert_eq!(said, [json!("/k0-done"), json!("/k0-done now")], "its own Done, which checks first");
}

// ── one story, one session ───────────────────────────────────────────────────

const OLD: &str = "11111111-2222-4333-8444-555555555555";
const NEW: &str = "66666666-2222-4333-8444-555555555555";

/// A story held by `OLD`, running as process 4100 in a k0 app tab.
fn held_by_old(s: &Scratch, repo: &str) -> i64 {
    let id = story(s, repo, json!({}));
    {
        let db = s.app.db.lock().unwrap();
        db.attach_session(id, OLD, None).unwrap();
        db.set_terminal_window(id, Some(format!("desk:{OLD}").as_str())).unwrap();
    }
    running(s, OLD, 4100);
    s.fake.on_signal(|_, _| Some(Ok(())));
    id
}

/// What the fake k0 app was told, once it has had `wait` to hear it.
fn orders_after(stop: Arc<AtomicBool>, t: std::thread::JoinHandle<Vec<Value>>, wait: Duration) -> Vec<Value> {
    std::thread::sleep(wait);
    stop.store(true, Ordering::SeqCst);
    t.join().unwrap()
}

#[test]
fn a_story_taken_by_another_session_closes_the_old_tab_and_follows_its_repository() {
    let s = scratch("take-over");
    let (wrong, right) = (s.repo("wrong"), s.repo("right"));
    let id = held_by_old(&s, &wrong);
    let key = s.app.db.lock().unwrap().get_story(id).unwrap().unwrap()["key"].clone();
    let (stop, t) = fake_desk(&s);

    let body = json!({"session_id": NEW, "command": "/k0-work", "repo": format!("{right}/")});
    let (code, v) = s.call("POST", &format!("/api/backlog/story/{id}/attach"), Some(body));
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["story"]["project_path"], right.as_str(), "the story goes where the new session works");
    assert_eq!(v["story"]["key"], key, "with the number it had");
    assert_eq!(v["session"]["session_id"], NEW);

    let orders = orders_after(stop, t, Duration::from_millis(500));
    let closes: Vec<_> = orders.iter().filter(|o| o["kind"] == "close").collect();
    assert_eq!(closes.len(), 1, "{orders:?}");
    assert_eq!(closes[0]["session"], OLD, "the tab of the session that had it is closed");

    let db = s.app.db.lock().unwrap();
    let old = db.get_session_by_claude_id(OLD).unwrap().unwrap();
    assert_eq!(old["alive"], 0, "the old session is let go");
    assert_eq!(db.current_session(id).unwrap().unwrap()["session_id"], NEW, "one story, one session: the new one");
    assert!(db.stories_of_project(&wrong).unwrap().is_empty(), "and nothing left on the other board");
}

#[test]
fn the_same_session_again_or_the_same_terminal_after_clear_closes_nothing() {
    let s = scratch("take-over-same");
    let repo = s.repo("site");
    let id = held_by_old(&s, &repo);
    let (stop, t) = fake_desk(&s);
    let (code, v) = s.call("POST", &format!("/api/backlog/story/{id}/attach"), Some(json!({"session_id": OLD, "command": "/k0-work", "repo": repo})));
    assert_eq!(code, 200, "{v}");
    // `/clear`: the old conversation is gone from the process, the new one runs in it.
    std::fs::remove_file(s.home().join(".claude/sessions/4100.json")).unwrap();
    running(&s, NEW, 4100);
    let (code, v) = s.call("POST", &format!("/api/backlog/story/{id}/attach"), Some(json!({"session_id": NEW, "command": "/k0-work"})));
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["story"]["project_path"], repo.as_str(), "no repository sent, none changed");
    let orders = orders_after(stop, t, Duration::from_millis(500));
    assert!(orders.iter().all(|o| o["kind"] != "close"), "{orders:?}");
}

#[test]
fn a_tab_with_no_window_written_down_is_closed_too() {
    let s = scratch("take-over-unwritten");
    let repo = s.repo("site");
    let id = story(&s, &repo, json!({}));
    s.app.db.lock().unwrap().attach_session(id, OLD, None).unwrap();
    s.app.desk.report(&json!({"windows": [{"session": OLD, "name": "K1-Fix-the-bug", "cwd": repo}]}));
    let (stop, t) = fake_desk(&s);
    let (code, v) = s.call("POST", &format!("/api/backlog/story/{id}/attach"), Some(json!({"session_id": NEW, "command": "/k0-work"})));
    assert_eq!(code, 200, "{v}");
    let orders = orders_after(stop, t, Duration::from_millis(500));
    let closes: Vec<_> = orders.iter().filter(|o| o["kind"] == "close").collect();
    assert_eq!(closes.len(), 1, "{orders:?}");
    assert_eq!(closes[0]["session"], OLD);
}

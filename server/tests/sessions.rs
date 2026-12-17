//! The sessions slice against old k0's own tests: `test/clear.test.mjs`, `test/usage.test.mjs`
//! and the parts of `test/states.test.mjs` that exercise watcher.js, names.js and sessions.js.
//! Everything on a scratch home with the Fake runner: no real `~/.claude` is read or written.

use k0_core::db::NewStory;
use k0_core::finish::Live;
use k0_core::js::{self, Row};
use k0_server::services::{names, sessions, usage, watcher};
use k0_server::testing::{Scratch, scratch};
use k0_server::tick::{derive_status, follow_terminal_with};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};

fn row(v: Value) -> Row {
    v.as_object().unwrap().clone()
}

fn live_of(list: &[Live]) -> HashMap<String, Live> {
    list.iter().map(|s| (s.session_id.clone(), s.clone())).collect()
}

fn proc_(pid: i64, start: Option<&str>, sid: &str) -> Live {
    Live { session_id: sid.into(), pid: Some(pid), proc_start: start.map(String::from), ..Default::default() }
}

fn jsonl(rows: &[Value]) -> String {
    rows.iter().map(js::stringify).collect::<Vec<_>>().join("\n") + "\n"
}

fn append(file: &Path, text: &str) {
    std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap().write_all(text.as_bytes()).unwrap();
}

// ── clear.test.mjs ───────────────────────────────────────────────────────────

const START: &str = "Wed Nov 11 09:25:27 2026";

#[test]
fn following_the_terminal() {
    let story = row(json!({"id": 1, "session_id": "before-clear", "session_pid": 4242, "session_proc_start": START}));
    let nobody = |_: &str| None;
    let f = |s: &Row, l: &[Live]| follow_terminal_with(s, &live_of(l), nobody);
    assert_eq!(
        f(&story, &[proc_(4242, Some(START), "after-clear")]).as_deref(),
        Some("after-clear"),
        "same process, new conversation: the story follows it"
    );
    assert_eq!(f(&story, &[proc_(4242, Some(START), "before-clear")]), None, "the conversation it knows is still running");
    assert_eq!(
        f(&story, &[proc_(4242, Some("Thu Nov 12 10:00:00 2026"), "x")]),
        None,
        "the same pid handed to a process started later is a stranger"
    );
    let mut no_start = story.clone();
    no_start.insert("session_proc_start".into(), Value::Null);
    assert_eq!(f(&no_start, &[proc_(4242, Some(START), "x")]), None, "without a start time there is no telling them apart");
    assert_eq!(f(&story, &[proc_(4242, None, "x")]), None, "a session file that does not say when its process started");
    assert_eq!(f(&story, &[]), None, "a terminal that has really gone stays gone");
    let mut no_pid = story.clone();
    no_pid.insert("session_pid".into(), Value::Null);
    assert_eq!(f(&no_pid, &[proc_(4242, Some(START), "x")]), None, "a story that never saw its process");
    let mut done = story.clone();
    done.insert("completed_at".into(), json!(1));
    assert_eq!(f(&done, &[proc_(4242, Some(START), "x")]), None, "a finished story does not pick up its old window");
    let l = live_of(&[proc_(4242, Some(START), "theirs")]);
    assert_eq!(follow_terminal_with(&story, &l, |_| Some(7)), None, "a conversation another story holds is left to it");
    let l = live_of(&[proc_(4242, Some(START), "mine")]);
    assert_eq!(
        follow_terminal_with(&story, &l, |_| Some(1)).as_deref(),
        Some("mine"),
        "/resume back to one of its own earlier conversations is followed"
    );
    assert_eq!(
        f(&story, &[proc_(1, Some(START), "a"), proc_(4242, Some(START), "b")]).as_deref(),
        Some("b"),
        "other processes in the list are not mistaken for it"
    );
}

#[test]
fn rebinding() {
    let sc = scratch("clear-rebind");
    let repo = sc.home().join("repo").to_string_lossy().into_owned();
    let db = sc.app.db.lock().unwrap();
    let made = db.create_story(NewStory { title: "Clear the terminal".into(), project_path: repo.clone(), ..Default::default() }).unwrap();
    let id = js::i(&made, "id").unwrap();
    db.attach_session(id, "before-clear", Some("k0-work")).unwrap();
    db.set_terminal_window(id, Some("29737")).unwrap();
    let wt = format!("{repo}/.claude/worktrees/k1");
    db.set_work_path(id, Some(&wt)).unwrap();
    db.set_head_at_start(id, Some("abc123")).unwrap();
    let first = db.get_story(id).unwrap().unwrap();
    let row_id = js::i(&first, "session_row_id").unwrap();
    db.set_session_process(row_id, Some(4242), Some(START)).unwrap();
    let known = db.get_story(id).unwrap().unwrap();
    assert_eq!(js::i(&known, "session_pid"), Some(4242), "the process is kept on the session");
    assert_eq!(js::s(&known, "session_proc_start"), Some(START), "and when it started");
    assert_eq!(db.set_session_process(row_id, Some(4242), Some(START)).unwrap(), 0, "the same process again writes nothing");
    assert_eq!(db.set_session_process(row_id, Some(4243), Some(START)).unwrap(), 1, "a new process is written");
    db.set_session_process(row_id, Some(4242), Some(START)).unwrap();

    // The loop's door: the live list says the terminal now holds another conversation.
    let live = live_of(&[proc_(4242, Some(START), "after-clear")]);
    let moved_to = k0_server::tick::follow_terminal(&db, &known, &live);
    assert_eq!(moved_to.as_deref(), Some("after-clear"));
    db.rebind_session(row_id, "after-clear").unwrap();
    let moved = db.get_story(id).unwrap().unwrap();
    assert_eq!(js::s(&moved, "session_id"), Some("after-clear"), "the story now holds the new conversation");
    assert_eq!(js::i(&moved, "session_alive"), Some(1), "and it is alive");
    assert_eq!(js::s(&moved, "terminal_window_id"), Some("29737"), "the window is still its window");
    assert_eq!(js::s(&moved, "work_path"), Some(wt.as_str()), "the worktree is still its worktree");
    assert_eq!(js::s(&moved, "head_at_start"), Some("abc123"));
    assert_eq!(js::s(&moved, "opened_with"), Some("k0-work"));
    assert_eq!(js::i(&moved, "session_pid"), Some(4242), "a second /clear is followed too");
    assert_ne!(js::i(&moved, "session_row_id"), Some(row_id), "a new row, not the old one written over");
    assert_eq!(db.story_of_session("before-clear").unwrap(), Some(id));
    assert_eq!(db.story_of_session("after-clear").unwrap(), Some(id));
    assert_eq!(db.story_of_session("nobody").unwrap(), None);
}

#[test]
fn resuming_a_story_that_is_done() {
    let finished = row(json!({"id": 7, "session_id": "kept", "completed_at": js::now()}));
    let running = live_of(&[proc_(1, Some(START), "kept")]);
    assert!(watcher::resume_finds_it_running(&finished, &running, true), "its terminal still running: brought up");
    assert!(!watcher::resume_finds_it_running(&finished, &HashMap::new(), true), "nothing running: a terminal is opened");
    assert!(!watcher::resume_finds_it_running(&finished, &running, false), "a fresh start is never this");
    let mut open = finished.clone();
    open.insert("completed_at".into(), Value::Null);
    assert!(!watcher::resume_finds_it_running(&open, &running, true), "a story that is not done");
    let mut none = finished.clone();
    none.insert("session_id".into(), Value::Null);
    assert!(!watcher::resume_finds_it_running(&none, &running, true), "no session, nothing to find");
}

#[test]
fn resuming_a_conversation_that_was_never_saved() {
    let sc = scratch("clear-saved");
    let repo = sc.home().join("repo").to_string_lossy().into_owned();
    let never = row(json!({"session_id": "never-spoke", "project_path": repo, "work_path": null}));
    assert!(!watcher::conversation_saved(&sc.app, &never), "no transcript anywhere");
    let mut none = never.clone();
    none.insert("session_id".into(), Value::Null);
    assert!(!watcher::conversation_saved(&sc.app, &none), "no session at all");
    let projects = watcher::projects_dir(&sc.app);
    let d = projects.join(watcher::project_slug(&repo));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("spoke.jsonl"), "{}\n").unwrap();
    let mut spoke = never.clone();
    spoke.insert("session_id".into(), "spoke".into());
    assert!(watcher::conversation_saved(&sc.app, &spoke), "a transcript under the repository: resumed");
    let elsewhere = projects.join(watcher::project_slug(&format!("{repo}/.claude/worktrees/w")));
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("moved.jsonl"), "{}\n").unwrap();
    let mut moved = never.clone();
    moved.insert("session_id".into(), "moved".into());
    assert!(watcher::conversation_saved(&sc.app, &moved), "under a worktree it moved into: still found");
}

// ── states.test.mjs: deriveStatus ────────────────────────────────────────────

const CWD: &str = "/tmp/k0-test-cwd";

struct States {
    sc: Scratch,
    n: std::cell::Cell<u32>,
}

impl States {
    fn new(name: &str) -> States {
        States { sc: scratch(name), n: std::cell::Cell::new(0) }
    }
    fn path(&self, sid: &str) -> PathBuf {
        watcher::transcript_path(&self.sc.app, CWD, sid)
    }
    fn write(&self, lines: &[Value]) -> String {
        self.n.set(self.n.get() + 1);
        let id = format!("00000000-0000-4000-8000-{:012}", self.n.get());
        let p = self.path(&id);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, if lines.is_empty() { "\n".into() } else { jsonl(lines) }).unwrap();
        id
    }
    fn derive(&self, story: &Row, live: &HashMap<String, Live>) -> (String, bool) {
        derive_status(&self.sc.app, story, live)
    }
}

fn mode(m: &str) -> Value {
    json!({"type": "permission-mode", "permissionMode": m})
}
fn use_(name: &str, id: &str) -> Value {
    json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": name, "id": id}]}})
}
fn result(id: &str, content: &str) -> Value {
    json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": content}]}})
}
fn story(sid: Option<&str>, extra: Value) -> Row {
    let mut s = row(json!({"id": 1, "session_id": sid, "project_path": CWD, "session_status": "IDLE", "completed_at": null}));
    for (k, v) in extra.as_object().unwrap() {
        s.insert(k.clone(), v.clone());
    }
    s
}
fn live(sid: &str, status: &str, waiting: Option<&str>) -> HashMap<String, Live> {
    live_of(&[Live {
        session_id: sid.into(),
        cwd: Some(CWD.into()),
        status: status.into(),
        waiting_for: waiting.map(String::from),
        ..Default::default()
    }])
}
const PLAN_DIALOG: Option<&str> = Some("permission prompt");
const QUESTION_DIALOG: Option<&str> = Some("input needed");

#[test]
fn derive_status_like_states_test() {
    let t = States::new("states");
    let st = |s: &str| t.derive(&story(Some(s), json!({})), &live(s, "busy", None)).0;

    let d = t.derive(&story(None, json!({})), &HashMap::new());
    assert_eq!(d, ("IDLE".into(), false), "no session: nothing is alive and no status is invented");

    let s = t.write(&[]);
    assert_eq!(t.derive(&story(Some(&s), json!({"completed_at": 1})), &live(&s, "busy", None)), ("IDLE".into(), false), "done");

    let s = t.write(&[mode("bypassPermissions")]);
    assert_eq!(st(&s), "WORKING", "busy -> WORKING");
    let s = t.write(&[mode("plan")]);
    assert_eq!(st(&s), "PLANNING", "busy in plan -> PLANNING");
    let s = t.write(&[mode("plan")]);
    assert_eq!(st(&s), "PLANNING", "PLANNING first");
    append(&t.path(&s), &jsonl(&[mode("bypassPermissions")]));
    assert_eq!(st(&s), "WORKING", "then WORKING (the append was read)");

    let s = t.write(&[mode("plan")]);
    assert_eq!(t.derive(&story(Some(&s), json!({})), &live(&s, "waiting", PLAN_DIALOG)).0, "PLANNED", "plan on screen");
    let s = t.write(&[mode("plan"), use_("ExitPlanMode", "tu1")]);
    assert_eq!(t.derive(&story(Some(&s), json!({})), &live(&s, "waiting", PLAN_DIALOG)).0, "PLANNED", "a plan to approve");
    append(&t.path(&s), &jsonl(&[result("tu1", "User has approved your plan.")]));
    assert_eq!(st(&s), "WORKING", "plan approved -> WORKING right away");
    let s = t.write(&[mode("plan"), use_("ExitPlanMode", "tu4")]);
    append(&t.path(&s), &jsonl(&[result("tu4", "User doesn't want to proceed.")]));
    assert_eq!(st(&s), "PLANNING", "plan rejected -> PLANNING");

    let s = t.write(&[use_("AskUserQuestion", "tu2")]);
    assert_eq!(t.derive(&story(Some(&s), json!({})), &live(&s, "waiting", QUESTION_DIALOG)).0, "ASK", "question open");
    append(&t.path(&s), &jsonl(&[result("tu2", "")]));
    assert_eq!(t.derive(&story(Some(&s), json!({})), &live(&s, "idle", None)).0, "IDLE", "answer given -> IDLE");
    let s = t.write(&[mode("plan")]);
    assert_eq!(t.derive(&story(Some(&s), json!({})), &live(&s, "waiting", QUESTION_DIALOG)).0, "ASK", "a question inside a plan");
    let s = t.write(&[mode("bypassPermissions")]);
    assert_eq!(t.derive(&story(Some(&s), json!({})), &live(&s, "waiting", PLAN_DIALOG)).0, "PLANNED", "a permission to grant is a yes to give, like a plan");

    let s = t.write(&[]);
    assert_eq!(t.derive(&story(Some(&s), json!({})), &live(&s, "idle", None)).0, "IDLE", "idle -> IDLE");
    assert_eq!(t.derive(&story(Some(&s), json!({})), &live(&s, "something-new", None)).0, "IDLE", "unknown -> IDLE");
    assert_eq!(t.derive(&story(Some(&s), json!({})), &live(&s, "shell", None)), ("WORKING".into(), true), "shell -> WORKING");
    let p = t.write(&[mode("plan")]);
    assert_eq!(t.derive(&story(Some(&p), json!({})), &live(&p, "shell", None)).0, "WORKING", "in plan mode too");

    let dead = |was: &str| t.derive(&story(Some(&s), json!({"session_status": was})), &HashMap::new());
    assert_eq!(dead("PLANNED"), ("PLANNED".into(), false), "closed with a plan sitting there: stays PLANNED");
    assert_eq!(dead("WORKING").0, "IDLE", "closed while working -> IDLE");
    assert_eq!(dead("PLANNING").0, "IDLE", "closed while planning -> IDLE");
    assert_eq!(dead("ASK").0, "ASK", "closed with a question open: stays ASK");
    assert_eq!(dead("IDLE").0, "IDLE");

    let s = t.write(&[mode("plan"), use_("ExitPlanMode", "tu3")]);
    assert_eq!(t.derive(&story(Some(&s), json!({})), &live(&s, "waiting", None)).0, "PLANNED", "before the truncation");
    std::fs::write(t.path(&s), jsonl(&[mode("auto")])).unwrap();
    assert_eq!(st(&s), "WORKING", "WORKING after it");
}

// ── states.test.mjs: every session of a story carries its name ───────────────

#[test]
fn names_follow_the_story() {
    let t = States::new("names-follow");
    let app = &t.sc.app;
    let name_of = |id: &str| watcher::transcript_name(&t.path(id));
    let db = app.db.lock().unwrap();
    let first = t.write(&[mode("normal"), json!({"type": "custom-title", "customTitle": "Old-Name"})]);
    let second = t.write(&[mode("normal"), json!({"type": "custom-title", "customTitle": "Old-Name"})]);
    let made = db.create_story(NewStory { title: "names follow".into(), project_path: CWD.into(), ..Default::default() }).unwrap();
    let id = js::i(&made, "id").unwrap();
    db.attach_session(id, &first, None).unwrap();
    db.attach_session(id, &second, None).unwrap();
    db.apply_derived_status(id, "IDLE", false, None).unwrap();
    let key = js::s(&made, "key").unwrap().to_string();
    let want = format!("{key}-Names-Follow");
    let get = || db.get_story(id).unwrap().unwrap();

    assert_eq!(name_of(&first).as_deref(), Some("Old-Name"), "the name read back from a transcript");
    assert_eq!(names::follow(app, &db, &get(), &HashMap::new()), 2, "both sessions renamed, the older one too");
    assert_eq!(name_of(&first), Some(want.clone()), "the older one carries key and title");
    assert_eq!(name_of(&second), Some(want.clone()), "and so does the last");
    assert_eq!(names::follow(app, &db, &get(), &HashMap::new()), 0, "a second pass writes nothing");

    let patch = |title: &str| db.patch_story(id, &row(json!({"title": title}))).unwrap();
    patch("names follow again");
    let running = live_of(&[Live { session_id: second.clone(), ..Default::default() }]);
    assert_eq!(names::follow(app, &db, &get(), &running), 1, "a running session is left alone");
    assert_eq!(name_of(&first), Some(format!("{key}-Names-Follow-Again")));
    assert_eq!(name_of(&second), Some(want.clone()), "the running one still has the old");

    names::forget(app, id);
    names::keep(app, &db, &get(), &HashMap::new());
    names::round_done(app);
    assert_eq!(name_of(&second), Some(format!("{key}-Names-Follow-Again")), "after a restart the loop catches up");
    patch("names follow once more");
    names::keep(app, &db, &get(), &HashMap::new());
    assert_eq!(name_of(&first), Some(format!("{key}-Names-Follow-Once-More")), "a title changed behind its back");

    // Made offline: the title alone, then the key the moment the cloud hands one out.
    db.use_cloud_keys(true);
    let offline = db.create_story(NewStory { title: "made offline".into(), project_path: CWD.into(), ..Default::default() }).unwrap();
    db.use_cloud_keys(false);
    let oid = js::i(&offline, "id").unwrap();
    let gone = t.write(&[mode("normal")]);
    db.attach_session(oid, &gone, None).unwrap();
    db.apply_derived_status(oid, "IDLE", false, None).unwrap();
    let oget = || db.get_story(oid).unwrap().unwrap();
    assert_eq!(k0_core::names::session_name(&oget()), "Made-Offline", "a provisional key stays out of the name");
    names::keep(app, &db, &oget(), &HashMap::new());
    names::round_done(app);
    assert_eq!(name_of(&gone).as_deref(), Some("Made-Offline"));
    db.assign_key("story", oid, 9001).unwrap();
    names::keep(app, &db, &oget(), &HashMap::new());
    assert_eq!(name_of(&gone).as_deref(), Some("K9001-Made-Offline"), "and takes the key once it is real");

    // A story with a window: its title is queued for the window, not set with the database held.
    db.set_terminal_window(id, Some("42")).unwrap();
    patch("with a window");
    names::follow(app, &db, &get(), &HashMap::new());
    assert!(names::titles_waiting(app).contains(&("42".into(), format!("{key}-With-A-Window"))));
    assert!(t.sc.fake.lines().is_empty(), "nothing was run for it");
}

// ── states.test.mjs: importing sessions that already happened ────────────────

#[test]
fn importing_sessions_that_already_happened() {
    let sc = scratch("import");
    let home = sc.home();
    let repo = home.join("k0-test-repo");
    let wt = repo.join(".claude/worktrees/wt");
    let root = sc.dir.join("transcripts");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::create_dir_all(&wt).unwrap();
    std::fs::write(wt.join(".git"), format!("gitdir: {}/.git/worktrees/wt\n", repo.display())).unwrap();
    let (box_a, box_b) = (root.join("a"), root.join("b"));
    std::fs::create_dir_all(&box_a).unwrap();
    std::fs::create_dir_all(&box_b).unwrap();
    let repo_s = repo.to_string_lossy().into_owned();
    let wt_s = wt.to_string_lossy().into_owned();

    let m = std::cell::Cell::new(0);
    let transcript = |b: &Path, lines: Vec<Value>, minutes: u64| {
        m.set(m.get() + 1);
        let id = format!("00000000-0000-4000-9000-{:012}", m.get());
        let file = b.join(format!("{id}.jsonl"));
        std::fs::write(&file, jsonl(&lines)).unwrap();
        let t = std::time::SystemTime::now() - std::time::Duration::from_secs(minutes * 60);
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(t).unwrap();
        id
    };
    let t0 = js::parse_date("2026-08-01T10:00:00.000Z").unwrap();
    let t1 = js::parse_date("2026-08-01T11:30:00.000Z").unwrap();
    let started = json!({"type": "mode", "mode": "normal"});
    let said = |text: &str, cwd: &str| json!({"type": "user", "cwd": cwd, "timestamp": js::iso(t0), "message": {"role": "user", "content": text}});
    let replied = |text: &str, cwd: &str| json!({"type": "assistant", "cwd": cwd, "timestamp": js::iso(t1), "message": {"role": "assistant", "content": [{"type": "text", "text": text}]}});

    let real = transcript(
        &box_a,
        vec![
            started.clone(),
            said("fix the signup redirect, it drops the query string", &repo_s),
            replied("Done: the redirect keeps the query string now.", &repo_s),
            json!({"type": "ai-title", "aiTitle": "signup-redirect-query-string"}),
        ],
        10,
    );
    let older = transcript(&box_a, vec![started.clone(), said("let us revisit the detail page", &repo_s), replied("ok", &repo_s)], 60 * 50);
    let automated = transcript(
        &box_a,
        vec![
            json!({"type": "queue-operation", "operation": "enqueue", "content": "You are an expert copywriter..."}),
            said("You are an expert copywriter...", &repo_s),
            replied("# Furnished one-bedroom", &repo_s),
        ],
        5,
    );
    let pasted = transcript(
        &box_a,
        vec![
            json!({"type": "queue-operation", "operation": "enqueue", "content": "look at this PDF"}),
            said("look at this PDF and tell me whether the numbers add up", &repo_s),
            replied("They do not: two entries are missing.", &repo_s),
            started.clone(),
        ],
        15,
    );
    let from_worktree = transcript(&box_b, vec![started.clone(), said("trying the change here", &wt_s), replied("tried", &wt_s)], 20);
    let scaffolding =
        transcript(&box_a, vec![started.clone(), said("<command-name>/clear</command-name>", &repo_s), replied("ok", &repo_s)], 30);

    let scan = |days: f64, per_repo: usize, exclude: &[&str]| {
        sessions::scan_sessions(&sessions::ScanOpts {
            days,
            per_repo,
            exclude: exclude.iter().map(|s| s.to_string()).collect(),
            live: HashSet::new(),
            root: root.clone(),
            home: home.clone(),
        })
    };
    let found = scan(14.0, 10, &[]);
    let ids: Vec<&str> = found.iter().map(|s| s["session_id"].as_str().unwrap()).collect();
    assert!(ids.contains(&real.as_str()), "the real session is picked up");
    assert!(!ids.contains(&automated.as_str()), "the automated run stays out");
    assert!(!ids.contains(&scaffolding.as_str()), "with no words of yours it is not imported");
    assert!(ids.contains(&pasted.as_str()), "a `mode` at the end counts as much as one at the top");
    assert_eq!(found.len(), 4, "and nothing else gets in");
    assert!(found.iter().all(|s| s["project_path"] == repo_s.as_str()), "all attributed to the real repository");
    let s = found.iter().find(|s| s["session_id"] == from_worktree.as_str()).unwrap();
    assert_eq!(s["project_path"], repo_s.as_str(), "the worktree session goes back to the base repository");
    assert_eq!(s["cwd"], wt_s.as_str());
    let s = found.iter().find(|s| s["session_id"] == real.as_str()).unwrap();
    let keys: Vec<&str> = s.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        ["session_id", "project_path", "project_name", "cwd", "alive", "started_at", "ended_at", "turns", "title_hint", "first_prompt", "recent_prompts", "last_reply"],
        "the shape sessions.js answers with"
    );
    assert_eq!(s["project_name"], "k0-test-repo");
    assert_eq!(s["title_hint"], "signup-redirect-query-string", "the title Claude Code already had");
    assert!(s["first_prompt"].as_str().unwrap().starts_with("fix the signup redirect"));
    assert!(s["last_reply"].as_str().unwrap().starts_with("Done:"));
    assert_eq!(s["turns"], 1);
    assert_eq!(s["started_at"], t0, "the real start of the session");
    assert_eq!(s["ended_at"], t1, "the real end of the session");
    assert_eq!(s["alive"], false);

    // A folder that is not a repository counts just the same, as the directory under the home.
    let no_git = home.join("k0-test-nogit");
    let inside = no_git.join("dossier");
    std::fs::create_dir_all(&inside).unwrap();
    let box_c = root.join("c");
    std::fs::create_dir_all(&box_c).unwrap();
    let ins = inside.to_string_lossy().into_owned();
    let s_c = transcript(&box_c, vec![started.clone(), said("let us read the contract", &ins), replied("read", &ins)], 15);
    let f = scan(14.0, 10, &[]).into_iter().find(|x| x["session_id"] == s_c.as_str());
    assert_eq!(f.map(|x| x["project_path"].clone()), Some(Value::String(no_git.to_string_lossy().into_owned())));
    std::fs::remove_dir_all(&box_c).unwrap();

    let two = scan(14.0, 2, &[]);
    assert_eq!(two.len(), 2, "the per-repository cap is respected");
    assert!(!two.iter().any(|s| s["session_id"] == older.as_str()), "and it keeps the most recent");
    assert!(!scan(14.0, 10, &[&real]).iter().any(|s| s["session_id"] == real.as_str()), "already imported: skipped");
    assert!(!scan(1.0, 10, &[]).iter().any(|s| s["session_id"] == older.as_str()), "outside the window");
}

#[test]
fn the_candidates_route() {
    let sc = scratch("candidates");
    let (code, v) = sc.call("GET", "/api/sessions/candidates?days=3&per_repo=x", None);
    assert_eq!(code, 200);
    assert_eq!(v, json!([]), "no transcripts on this machine: nothing to import");
}

// ── usage.test.mjs ───────────────────────────────────────────────────────────

const HOUR: f64 = 3_600_000.0;
const S1: &str = "11111111-1111-4111-8111-111111111111";
const S2: &str = "22222222-2222-4222-8222-222222222222";

fn reply(request_id: &str, at: f64, model: &str, usage: Value, repo: &str) -> Value {
    json!({
        "type": "assistant", "sessionId": S1, "cwd": repo, "requestId": request_id,
        "timestamp": js::iso(at as i64), "effort": "high", "message": {"model": model, "usage": usage}
    })
}

#[test]
fn usage_like_usage_test() {
    let sc = scratch("usage");
    let app = &sc.app;
    let home = sc.home();
    let root = home.join(".claude/projects");
    let claude_json = home.join(".claude.json");
    let limits = usage::limits_file(app);
    let repo = home.join("shop");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    let repo_s = repo.to_string_lossy().into_owned();
    let t0 = js::parse_date("2026-09-01T10:00:00Z").unwrap() as f64;
    let from = t0 - 86_400_000.0;
    let to = from + 7.0 * 86_400_000.0;
    let dir = root.join("-shop");
    std::fs::create_dir_all(dir.join(S1).join("subagents")).unwrap();
    let main = dir.join(format!("{S1}.jsonl"));
    let opts = usage::ScanOpts { root: root.clone(), limits: limits.clone(), claude_json: claude_json.clone(), budget: 8 << 20 };
    let scan = || usage::scan(app, &opts);
    let week = |account: Option<&str>| usage::report(app, from, to, account);

    std::fs::write(
        &claude_json,
        js::stringify(&json!({"oauthAccount": {"accountUuid": "acc-1", "emailAddress": "one@example.com", "organizationType": "claude_max"}})),
    )
    .unwrap();
    let a = json!({"input_tokens": 10, "output_tokens": 100, "cache_read_input_tokens": 1000, "cache_creation_input_tokens": 200,
        "cache_creation": {"ephemeral_5m_input_tokens": 0, "ephemeral_1h_input_tokens": 200}, "output_tokens_details": {"thinking_tokens": 40}});
    std::fs::write(
        &main,
        jsonl(&[
            json!({"type": "custom-title", "customTitle": "fix-the-checkout", "sessionId": S1}),
            json!({"type": "ai-title", "aiTitle": "checkout-redirect", "sessionId": S1}),
            json!({"type": "user", "sessionId": S1, "cwd": repo_s, "timestamp": js::iso(t0 as i64), "message": {"role": "user", "content": "fix the checkout"}}),
            reply("req-A", t0, "claude-opus-5", a.clone(), &repo_s),
            reply("req-A", t0, "claude-opus-5", a.clone(), &repo_s),
            reply("req-B", t0 + HOUR, "claude-opus-5", json!({"input_tokens": 1000, "output_tokens": 0, "speed": "fast"}), &repo_s),
            json!({"type": "system", "subtype": "turn_duration", "durationMs": 60_000, "sessionId": S1, "timestamp": js::iso((t0 + 120_000.0) as i64)}),
            json!({"type": "assistant", "sessionId": S1, "timestamp": js::iso((t0 + 180_000.0) as i64), "isApiErrorMessage": true, "error": "rate_limit",
                "message": {"model": "<synthetic>", "usage": {"input_tokens": 0, "output_tokens": 0}}}),
        ]),
    )
    .unwrap();
    let sub = dir.join(S1).join("subagents/workflows/wf_0123abcd-456/agent-wf.jsonl");
    std::fs::create_dir_all(sub.parent().unwrap()).unwrap();
    std::fs::write(&sub, jsonl(&[reply("req-C", t0, "claude-sonnet-5", json!({"input_tokens": 1_000_000, "output_tokens": 0}), &repo_s)])).unwrap();
    let explore = dir.join(S1).join("subagents/agent-ex.jsonl");
    std::fs::write(&explore, jsonl(&[reply("req-D", t0, "claude-haiku-4-5-20251001", json!({"input_tokens": 1_000_000, "output_tokens": 0}), &repo_s)])).unwrap();
    std::fs::write(dir.join(S1).join("subagents/agent-ex.meta.json"), r#"{"agentType":"Explore"}"#).unwrap();

    scan();
    let r = week(None);
    let n = |v: &Value| v.as_f64().unwrap();
    assert_eq!(r["totals"]["requests"], 4, "a reply written over two lines is counted once");
    assert_eq!(n(&r["totals"]["tokens"]), (10 + 100 + 1000 + 200 + 1000 + 1_000_000 + 1_000_000) as f64, "every token kind adds up");
    assert_eq!(r["totals"]["thinking"], 40, "the thinking tokens are kept apart");
    assert_eq!(r["totals"]["work_ms"], 60_000, "the time Claude spent on the turn");
    assert_eq!(r["totals"]["limits"], 1, "the moment a limit stopped the session");
    assert_eq!(r["totals"]["sessions"], 1, "a subagent and a workflow fold into the session that started them");
    assert_eq!(r["sessions"][0]["title"], "fix-the-checkout", "the title it was given by hand");
    assert_eq!(r["repos"][0]["project"], "shop", "the session belongs to its repository");
    let agents: HashMap<String, f64> =
        r["agents"].as_array().unwrap().iter().map(|a| (a["agent"].as_str().unwrap().to_string(), n(&a["cost"]))).collect();
    assert_eq!(agents["workflow"], 2.0, "the workflow agent is told apart");
    assert_eq!(agents["sub"], 1.0, "the plain subagent is told apart");
    use k0_server::services::prices::{Tokens, cost};
    let opus = cost("claude-opus-5", &Tokens { input: 10.0, output: 100.0, cache_read: 1000.0, write_1h: 200.0, ..Default::default() }, "standard").unwrap()
        + cost("claude-opus-5", &Tokens { input: 1000.0, ..Default::default() }, "fast").unwrap();
    assert!((agents["main"] - opus).abs() < 1e-12, "the conversation costs what its replies cost");
    assert!(r["models"].as_array().unwrap().iter().any(|m| m["speed"] == "fast"), "fast mode is its own row");
    assert_eq!(r["models"].as_array().unwrap().iter().find(|m| m["model"] == "claude-opus-5").unwrap()["effort"], "high");
    assert!(!r["models"].as_array().unwrap().iter().any(|m| m["model"] == "<synthetic>"), "the synthetic reply is not a model");
    assert!(r["accounts"].as_array().unwrap().iter().all(|a| a["uuid"] == ""), "before k0 was watching: no account");
    let keys: Vec<&str> = r.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        ["from", "to", "account", "totals", "days", "models", "agents", "repos", "accounts", "known", "limits", "sessions", "k0", "tracking"],
        "the shape usage.js answers with"
    );
    assert_eq!(r["days"].as_array().unwrap().len(), 7);

    // As the files grow.
    let before = n(&r["totals"]["requests"]);
    append(&main, &(js::stringify(&reply("req-E", t0 + 3.0 * HOUR, "claude-opus-5", json!({"input_tokens": 5, "output_tokens": 5}), &repo_s)) + "\n"));
    let half = js::stringify(&reply("req-F", t0 + 3.0 * HOUR, "claude-opus-5", json!({"input_tokens": 7, "output_tokens": 7}), &repo_s));
    append(&main, &half[..40]);
    scan();
    assert_eq!(n(&week(None)["totals"]["requests"]), before + 1.0, "the new reply is read");
    append(&main, &(half[40..].to_string() + "\n"));
    scan();
    assert_eq!(n(&week(None)["totals"]["requests"]), before + 2.0, "the half-written one is read once it is whole");
    scan();
    assert_eq!(n(&week(None)["totals"]["requests"]), before + 2.0, "reading again adds nothing");
    let short = jsonl(&[reply("req-D", t0, "claude-haiku-4-5", json!({"input_tokens": 1, "output_tokens": 1}), &repo_s)]);
    std::fs::write(&explore, format!("{}\n", &short[..30])).unwrap();
    scan();
    assert_eq!(n(&week(None)["totals"]["requests"]), before + 2.0, "a shorter transcript is not counted again");

    // Accounts and limits.
    let l1 = t0 + 5.0 * HOUR;
    std::fs::create_dir_all(limits.parent().unwrap()).unwrap();
    std::fs::write(
        &limits,
        jsonl(&[
            json!({"at": l1, "session_id": S1, "account": {"uuid": "acc-2", "email": "two@example.com"}, "five_hour": {"pct": 3, "resets_at": 1}, "seven_day": {"pct": 10, "resets_at": 9}}),
            json!({"at": l1 + 600_000.0, "session_id": S1, "account": {"uuid": "acc-2", "email": "two@example.com"}, "five_hour": {"pct": 5, "resets_at": 1}, "seven_day": {"pct": 14, "resets_at": 9}}),
        ]),
    )
    .unwrap();
    append(&main, &(js::stringify(&reply("req-G", l1 + 300_000.0, "claude-opus-5", json!({"input_tokens": 1000, "output_tokens": 1000}), &repo_s)) + "\n"));
    scan();
    let r = week(None);
    let two = r["accounts"].as_array().unwrap().iter().find(|a| a["uuid"] == "acc-2").cloned().unwrap_or(Value::Null);
    assert_eq!(two["email"], "two@example.com", "the session's own statusline says whose reply it was");
    assert_eq!(two["requests"], 1, "only that reply is put down to it");
    assert_eq!(r["sessions"][0]["week_pct"], 4, "the rise in the week is put down to the session that ran");
    let samples = r["limits"].as_array().unwrap().iter().find(|l| l["account"] == "acc-2").unwrap()["samples"].clone();
    assert_eq!(samples.as_array().unwrap().len(), 2, "the samples are there to draw");
    assert_eq!(week(Some("acc-2"))["totals"]["requests"], 1, "narrowed to one account");
    assert_eq!(n(&week(Some(""))["totals"]["requests"]), before + 2.0, "narrowed to the unknown ones");

    let later = js::now() as f64 + 60_000.0;
    let mut h = reply("req-H", later, "claude-opus-5", json!({"input_tokens": 1, "output_tokens": 1}), &repo_s);
    h["sessionId"] = S2.into();
    std::fs::write(dir.join(format!("{S2}.jsonl")), jsonl(&[h])).unwrap();
    scan();
    assert_eq!(usage::account_at(app, S2, later), "acc-1", "otherwise, whoever was signed in");
    assert_eq!(usage::account_at(app, S2, t0), "", "and nobody, before k0 first looked");
    std::fs::write(&claude_json, js::stringify(&json!({"oauthAccount": {"accountUuid": "acc-3", "emailAddress": "three@example.com"}}))).unwrap();
    // A different mtime is what tells a change: make sure it differs from the first write.
    std::fs::File::options()
        .write(true)
        .open(&claude_json)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))
        .unwrap();
    assert_eq!(usage::observe_account(app, &claude_json, later + HOUR).as_deref(), Some("acc-3"), "a change of account is seen");
    assert_eq!(usage::account_at(app, S2, later + 2.0 * HOUR), "acc-3", "and dated from when it was seen");
    assert_eq!(usage::account_at(app, S2, later), "acc-1", "without rewriting what came before");

    // The story a session belongs to.
    let story = {
        let db = app.db.lock().unwrap();
        db.import_story("Fix the checkout", "", &Value::String(repo_s.clone()), S1, t0, t0 + HOUR, None).unwrap()
    };
    let r = week(None);
    assert_eq!(r["sessions"][0]["story"]["id"], story["id"], "the session points at its story");
    assert_eq!(r["sessions"][0]["story"]["key"], story["key"], "by the key the board shows");
    assert_eq!(r["sessions"][0]["title"], "Fix the checkout", "and is called what the story is called");
}

#[test]
fn the_usage_route() {
    let sc = scratch("usage-route");
    let (code, v) = sc.call("GET", "/api/usage?from=10&to=5", None);
    assert_eq!((code, v), (400, json!({"error": "A span of up to a year, please."})));
    let (code, _) = sc.call("GET", &format!("/api/usage?from=1&to={}", 1.0 + 367.0 * 86_400_000.0), None);
    assert_eq!(code, 400, "more than a year");
    let (code, v) = sc.call("GET", "/api/usage?from=86400000&to=259200000&account=", None);
    assert_eq!(code, 200);
    assert_eq!(v["from"], 86_400_000, "the span from the query");
    assert_eq!(v["account"], "", "an account asked for, even an empty one");
    assert_eq!(v["days"].as_array().unwrap().len(), 2);
    assert_eq!(v["totals"]["requests"], 0);
    assert_eq!(v["tracking"], json!({"statusline": null, "reading": {"files": 0, "bytes": 0}}));
    let (_, v) = sc.call("GET", "/api/usage?from=0&to=864000000", None);
    assert_eq!(v["from"], 864_000_000 - 7 * 86_400_000, "a `from` of 0 is no `from`, as in Node");
    let (_, v) = sc.call("GET", "/api/usage", None);
    assert_eq!(v["account"], Value::Null, "no account: everybody's");
    assert_eq!(v["days"].as_array().unwrap().len(), 7, "a week by default");
}

#[test]
fn an_imported_session_keeps_to_the_title_rule() {
    let s = k0_server::testing::scratch("import-titles");
    let repo = s.repo("shop");
    let item = |id: &str, title: &str| serde_json::json!({"session_id": id, "project_path": repo, "title": title});
    let body = serde_json::json!({"items": [item("s-short", "reply to the vendor"), item("s-long", "reply to the vendor about the invoice today")]});
    let (code, v) = s.call("POST", "/api/sessions/import", Some(body));
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["created"], 1, "{v}");
    assert_eq!(v["stories"][0]["title"], "Reply-To-The-Vendor");
    assert_eq!(v["skipped"][0]["session_id"], "s-long");
    assert!(v["skipped"][0]["why"].as_str().unwrap().contains("at most 6 words"), "refused with the reason, never cut: {v}");
}

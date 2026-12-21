//! The watching loop (`tick`, `round`, `schedule` and `wake` in index.js): every two seconds while
//! something is live or the board was looked at in the last fifteen, once a minute otherwise, and
//! straight after every request that was not a read.
//!
//! Phase A does the database half: following a session through `/clear`, deriving each story's
//! live status, moving work that has started into `Working`, adopting the working directory, and
//! closing the stories whose session asked for it. What a live session is comes from
//! `services::watcher` (phase B) and from the windows K0 Desk reports holding. Renaming sessions,
//! git marks, the power guard, the idle sweep and the update check are phase B.

use crate::App;
use crate::services::{git, idle, launcher, logbook, mode, names, tickets, update, watcher};
use k0_core::finish::{self, Live};
use k0_core::js::{self, Row};
use k0_core::{Db, backlog, mirror};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

pub const BUSY: i64 = 2000;
pub const RESTING: i64 = 60_000;
pub const ATTENTION: i64 = 15_000;

/// Every live session there is.
pub fn live_sessions(app: &App) -> HashMap<String, Live> {
    let mut live = watcher::read_live_sessions(app);
    app.desk.add_held(&mut live);
    live
}

/// `followTerminal(story, live, claimedBy)` with the database answering `claimedBy`.
pub fn follow_terminal(db: &Db, story: &Row, live: &HashMap<String, Live>) -> Option<String> {
    follow_terminal_with(story, live, |sid| db.story_of_session(sid).ok().flatten())
}

/// `followTerminal(story, live, claimedBy)`: the conversation now running in this story's
/// terminal, when it is not the one the story knows.
///
/// `/clear` (and `/resume` onto another conversation) starts a new session id in the same
/// process, so the process is what is followed: the pid the story last saw alive and the time that
/// process started — a pid is handed out again once its process has gone, and the start time is
/// what tells a stranger from the same terminal. With no start time on either side there is no
/// telling them apart, and the story is left where it is. Whatever runs there becomes the story's,
/// unless another story already claims it (`claimed_by` says which story holds a session id).
pub fn follow_terminal_with(
    story: &Row,
    live: &HashMap<String, Live>,
    claimed_by: impl Fn(&str) -> Option<i64>,
) -> Option<String> {
    if js::t(story, "completed_at")
        || !js::t(story, "session_id")
        || !js::t(story, "session_pid")
        || !js::t(story, "session_proc_start")
    {
        return None;
    }
    let sid = js::to_string(story.get("session_id")?);
    if live.contains_key(&sid) {
        return None;
    }
    // `Number(s.pid) !== Number(story.session_pid)`.
    let pid = js::opt_number(story.get("session_pid"));
    let start = story.get("session_proc_start");
    // A JavaScript `Map` is walked in insertion order; a HashMap is not, so the candidates are
    // taken in a fixed order. Two live sessions on one pid and start time cannot both be real.
    let mut candidates: Vec<&Live> = live.values().collect();
    candidates.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    for s in candidates {
        if s.pid.map(|p| p as f64) != Some(pid) || s.proc_start.as_ref().map(|p| Value::String(p.clone())).as_ref() != start
        {
            continue;
        }
        let owner = claimed_by(&s.session_id);
        if owner.is_some() && owner != js::i(story, "id") {
            return None;
        }
        return Some(s.session_id.clone());
    }
    None
}

/// `deriveStatus(story, live)`: `(status, alive)`.
pub fn derive_status(app: &App, story: &Row, live: &HashMap<String, Live>) -> (String, bool) {
    let last = js::s(story, "session_status").filter(|s| !s.is_empty()).unwrap_or("IDLE").to_string();
    if js::t(story, "completed_at") || !js::t(story, "session_id") {
        return (last, false);
    }
    let Some(session) = js::s(story, "session_id").and_then(|s| live.get(s)) else {
        return (if watcher::busy(Some(&last)) { "IDLE".into() } else { last }, false);
    };
    let cwd = session
        .cwd
        .clone()
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| js::s(story, "project_path").unwrap_or("").to_string());
    let (plan_mode, pending_plan, _) = watcher::scan_transcript(app, &cwd, js::s(story, "session_id").unwrap_or(""));
    let status = match session.status.as_str() {
        "busy" => {
            if plan_mode {
                "PLANNING"
            } else {
                "WORKING"
            }
        }
        "waiting" => {
            if session.waiting_for.as_deref() == Some("input needed") {
                "ASK"
            } else if plan_mode || pending_plan || session.waiting_for.as_deref().is_some_and(|w| w.contains("permission")) {
                // A plan or a permission: something to say yes to.
                "PLANNED"
            } else {
                "ASK"
            }
        }
        "shell" => "WORKING",
        _ => "IDLE",
    };
    (status.into(), true)
}

/// One round, with the database already held.
pub fn tick_locked(app: &App, db: &Db) -> HashMap<String, Live> {
    let live = live_sessions(app);
    let on = app.backlog_on();
    let mut dirs: Vec<String> = vec![];
    let mut working: Vec<String> = vec![];
    let Ok(stories) = db.list_stories() else { return live };
    for mut story in stories {
        let id = js::i(&story, "id").unwrap_or(0);
        if let Some(moved) = follow_terminal(db, &story, &live) {
            if let Some(old) = js::s(&story, "session_id") {
                watcher::forget_session(app, old);
            }
            let _ = db.rebind_session(js::i(&story, "session_row_id").unwrap_or(0), &moved);
            match db.get_story(id) {
                Ok(Some(s)) => story = s,
                _ => continue,
            }
            mirror::write_story(db, on, id);
        }
        let (status, alive) = derive_status(app, &story, &live);
        let session_id = js::s(&story, "session_id").unwrap_or("").to_string();
        if alive {
            logbook::follow(app, &story);
            if let Some(proc_) = live.get(&session_id) {
                if let Some(pid) = proc_.pid {
                    if Some(pid) != js::i(&story, "session_pid")
                        || proc_.proc_start.as_deref() != js::s(&story, "session_proc_start")
                    {
                        let _ = db.set_session_process(
                            js::i(&story, "session_row_id").unwrap_or(0),
                            Some(pid),
                            proc_.proc_start.as_deref(),
                        );
                    }
                }
            }
        }
        if !session_id.is_empty() && js::t(&story, "session_alive") && !alive {
            watcher::rename_session(app, &story, &k0_core::names::session_name(&story));
        }
        names::keep(app, db, &story, &live);
        if alive {
            launcher::rename_if_due(app, &story, live.get(&session_id));
        }
        let _ = db.apply_derived_status(id, &status, alive, Some(&story));
        let cwd = if session_id.is_empty() {
            None
        } else {
            live.get(&session_id).and_then(|l| l.cwd.clone()).filter(|c| !c.is_empty())
        };
        let work_path = js::s(&story, "work_path");
        let stale = work_path.map(|w| !std::path::Path::new(w).exists()).unwrap_or(false);
        if let Some(cwd) = &cwd {
            if Some(cwd.as_str()) != work_path
                && Some(cwd.as_str()) != js::s(&story, "project_path")
                && (work_path.is_none() || stale)
            {
                let _ = db.set_work_path(id, Some(cwd));
            }
        }
        let project = js::s(&story, "project_path").unwrap_or("").to_string();
        let here = cwd.clone().or(work_path.map(String::from));
        if !dirs.contains(&project) {
            dirs.push(project.clone());
        }
        if let Some(h) = &here {
            if !dirs.contains(h) {
                dirs.push(h.clone());
            }
        }
        if alive {
            let w = here.unwrap_or(project);
            if !working.contains(&w) {
                working.push(w);
            }
        }
    }
    crate::services::setup::look(app);
    let watched = js::now() - *app.pace.last_board.lock().unwrap() < ATTENTION;
    let projects: Vec<String> = if watched {
        app.projects.list(db).map(|l| l.into_iter().map(|p| p.path).collect()).unwrap_or_default()
    } else {
        vec![]
    };
    git::watch(app, &dirs, &projects, if watched { &dirs } else { &working });
    if due(app, "power", MINUTE) {
        mode::guard(app);
    }
    if due(app, "sweep", MINUTE) {
        idle::sweep(app, &live);
    }
    finish_waiting(app, db, &live);
    if due(app, "pictures", 24 * HOUR) {
        crate::api::forget_old_pictures(app, db);
    }
    if due(app, "journal", HOUR) {
        k0_core::journal::trim(&app.cfg.k0_home);
    }
    if due(app, "update", HOUR) {
        update::check(app);
    }
    if tickets::may_validate(app, db) && due(app, "tickets", HOUR) {
        tickets::validate(app, db);
    }
    watcher::forget_dead_sessions(app, &live);
    launcher::forget_rename_attempts(app, &live);
    names::round_done(app);
    live
}

pub const MINUTE: i64 = 60_000;
pub const HOUR: i64 = 3_600_000;

/// `due(job, every)`: the jobs that ride inside the loop on clocks of their own, seeded so the
/// power levers run on the first round, the sweep half a minute behind, the update check three
/// quarters of a minute in.
fn due(app: &App, job: &str, every: i64) -> bool {
    let now = js::now();
    let mut runs = app.pace.last_run.lock().unwrap();
    if runs.is_empty() {
        runs.insert("sweep".into(), now - MINUTE / 2);
        runs.insert("update".into(), now - HOUR + 45_000);
    }
    let last = runs.get(job).copied().unwrap_or(0);
    if now - last < every {
        return false;
    }
    runs.insert(job.into(), now);
    true
}

/// `finishWaiting(live)`: the stories whose own session asked to be closed and has finished.
fn finish_waiting(app: &App, db: &Db, live: &HashMap<String, Live>) {
    let Ok(stories) = db.list_stories() else { return };
    let on = app.backlog_on();
    for story in finish::finish_due(&stories, live, js::now()) {
        let id = js::i(&story, "id").unwrap_or(0);
        let by = js::s(&story, "close_asked_by").filter(|b| !b.is_empty()).unwrap_or("a session").to_string();
        let may = if on { backlog::may_finish(db, id).ok() } else { None };
        if let Some(m) = may.filter(|m| m["ok"] == false) {
            let _ = db.cancel_close(id);
            let _ = db.set_state_str(id, "Review");
            let _ = db.log(id, &format!("Not closed: {by} asked for it, but {}", js::to_string(&m["why"])));
            mirror::write_story(db, on, id);
            continue;
        }
        finish_story(app, db, &story, false);
        let _ = db.log(id, &format!("Closed by {by} when its session had finished."));
        mirror::write_story(db, on, id);
    }
}

/// `closeStorySession(story)`: stops the session, shuts its window and forgets it.
pub fn close_story_session(app: &App, db: &Db, story: &Row, live: &HashMap<String, Live>) -> serde_json::Value {
    let pid = js::s(story, "session_id").and_then(|s| live.get(s)).and_then(|l| l.pid);
    let out = launcher::close_terminal(app, js::s(story, "terminal_window_id"), pid);
    let id = js::i(story, "id").unwrap_or(0);
    let _ = db.set_terminal_window(id, None);
    let _ = db.set_auto_closed(id, false);
    out
}

/// `finishStory(s)`: the terminal shut first, then the story marked Done.
pub fn finish_story(app: &App, db: &Db, story: &Row, then_tick: bool) {
    let id = js::i(story, "id").unwrap_or(0);
    if js::t(story, "session_id") {
        let live = live_sessions(app);
        close_story_session(app, db, story, &live);
    }
    let _ = db.cancel_close(id);
    let _ = db.set_completed(id, true);
    mirror::write_story(db, app.backlog_on(), id);
    if then_tick {
        tick_locked(app, db);
    }
}

/// Brings the next round forward to within `within` milliseconds; never pushes it back.
pub fn wake(app: &App, within: i64) {
    let mut next = app.pace.next_at.lock().unwrap();
    if *next - js::now() <= within {
        return;
    }
    *next = js::now() + within;
    app.pace.cv.notify_all();
}

/// The loop itself, on a thread of its own.
pub fn start(app: Arc<App>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        use std::sync::atomic::Ordering;
        loop {
            if app.stopping.load(Ordering::SeqCst) {
                return;
            }
            let live = {
                let db = app.db.lock().unwrap();
                tick_locked(&app, &db)
            };
            // The window titles a name change asked for, set with the database let go.
            names::set_titles(&app);
            let last_board = *app.pace.last_board.lock().unwrap();
            let pace = if !live.is_empty() || js::now() - last_board < ATTENTION { BUSY } else { RESTING };
            *app.pace.pace.lock().unwrap() = pace;
            let mut next = app.pace.next_at.lock().unwrap();
            *next = js::now() + pace;
            loop {
                let left = *next - js::now();
                if left <= 0 || app.stopping.load(Ordering::SeqCst) {
                    break;
                }
                next = app.pace.cv.wait_timeout(next, Duration::from_millis(left as u64)).unwrap().0;
            }
        }
    })
}

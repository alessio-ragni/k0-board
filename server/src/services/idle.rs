//! `server/idle.js` and `sweepIdle` of index.js: the terminals left sitting at your turn for longer
//! than `closeIdleTerminalsAfterHours` are closed the way `Close` on a post-it closes them — the
//! session stopped, the window shut and forgotten, the story left where it is for Resume.
//!
//! The deciding (`due_for_close`, `last_sign_of_life`) touches nothing; the sweep runs on a thread
//! of its own, latched, so the watching loop never waits for a window to go.

use crate::App;
use crate::services::launcher;
use k0_core::finish::Live;
use k0_core::js::{self, Row};
use std::collections::HashMap;
use std::sync::atomic::Ordering;

const HOUR: f64 = 3_600_000.0;

/// `dueForClose({stories, live, hours, now})`: yellow, alive, idle in its session file, not marked
/// always active, and nothing has happened there for `hours`.
pub fn due_for_close(stories: &[Row], live: &HashMap<String, Live>, hours: f64, now: i64) -> Vec<Row> {
    if !(hours > 0.0) {
        return vec![];
    }
    let deadline = now as f64 - hours * HOUR;
    stories
        .iter()
        .filter(|story| {
            if js::t(story, "keep_alive") {
                return false;
            }
            if js::t(story, "completed_at") || !js::t(story, "session_id") || !js::t(story, "session_alive") {
                return false;
            }
            if js::s(story, "status") != Some("IDLE") {
                return false;
            }
            let Some(session) = js::s(story, "session_id").and_then(|s| live.get(s)) else { return false };
            if session.status != "idle" {
                return false;
            }
            last_sign_of_life(story, session) <= deadline
        })
        .cloned()
        .collect()
}

/// `x || 0` of a row's clock.
fn clock(row: &Row, key: &str) -> f64 {
    let n = js::opt_number(row.get(key));
    if n.is_nan() { 0.0 } else { n }
}

/// `lastSignOfLife(story, session)`: the newest of the four clocks; a missing one never wins.
pub fn last_sign_of_life(story: &Row, session: &Live) -> f64 {
    [
        clock(story, "updated_at"),
        clock(story, "status_since"),
        session.updated_at.unwrap_or(0) as f64,
        session.status_updated_at.unwrap_or(0) as f64,
    ]
    .into_iter()
    .fold(0.0, f64::max)
}

/// `sweepIdle(live)`, once a minute from the watching loop (which holds the database: the work
/// is done on a thread that takes it when the round lets go). Latched like Node's `sweeping`.
pub fn sweep(app: &App, live: &HashMap<String, Live>) {
    let st = &app.svc.launcher;
    if st.sweeping.swap(true, Ordering::SeqCst) {
        return;
    }
    let live = live.clone();
    let app = app.arc();
    std::thread::spawn(move || {
        sweep_now(&app, &live);
        app.svc.launcher.sweeping.store(false, Ordering::SeqCst);
    });
}

/// The body of `sweepIdle`: what is due, each closed in turn, none stopping the others.
pub fn sweep_now(app: &App, live: &HashMap<String, Live>) {
    let hours = app.settings.read().close_idle_terminals_after_hours;
    let due = {
        let db = app.db.lock().unwrap();
        match db.list_stories() {
            Ok(stories) => due_for_close(&stories, live, hours, js::now()),
            Err(_) => return,
        }
    };
    for story in due {
        if app.stopping.load(Ordering::SeqCst) {
            return;
        }
        let pid = js::s(&story, "session_id").and_then(|s| live.get(s)).and_then(|l| l.pid);
        launcher::close_terminal(app, js::s(&story, "terminal_window_id"), pid);
        let id = js::i(&story, "id").unwrap_or(0);
        let db = app.db.lock().unwrap();
        let wrote = db.set_terminal_window(id, None).and_then(|_| db.set_auto_closed(id, true));
        let title = js::s(&story, "title").unwrap_or("");
        match wrote {
            Ok(_) => eprintln!(
                "k0 — \"{title}\" sat still for {}h: its terminal is closed, Resume picks it up",
                js::number_text(hours)
            ),
            Err(e) => eprintln!("k0 — could not close the terminal of \"{title}\": {}", e.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const NOW: i64 = 1_700_000_000_000;
    const H: f64 = 3_600_000.0;
    fn ago(h: f64) -> Value {
        js::num(NOW as f64 - h * H)
    }
    fn agoi(h: f64) -> i64 {
        (NOW as f64 - h * H) as i64
    }

    fn story(over: Value) -> Row {
        let mut r = json!({
            "id": 1, "title": "A story", "status": "IDLE", "session_id": "s1", "session_alive": 1,
            "completed_at": null, "terminal_window_id": "w1", "updated_at": ago(24.0), "status_since": ago(24.0),
        })
        .as_object()
        .unwrap()
        .clone();
        for (k, v) in over.as_object().unwrap() {
            r.insert(k.clone(), v.clone());
        }
        r
    }

    fn session(status: &str, updated: f64, status_updated: f64) -> Live {
        Live {
            pid: Some(100),
            status: status.into(),
            updated_at: Some(agoi(updated)),
            status_updated_at: Some(agoi(status_updated)),
            ..Default::default()
        }
    }

    fn swept(stories: &[Row], live: Option<HashMap<String, Live>>, hours: f64) -> String {
        let live = live.unwrap_or_else(|| {
            stories
                .iter()
                .filter_map(|s| js::s(s, "session_id"))
                .map(|id| (id.to_string(), session("idle", 24.0, 24.0)))
                .collect()
        });
        due_for_close(stories, &live, hours, NOW).iter().map(|s| js::i(s, "id").unwrap().to_string()).collect::<Vec<_>>().join(",")
    }

    fn one(over: Value, live: Option<HashMap<String, Live>>) -> String {
        swept(&[story(over)], live, 12.0)
    }

    fn live1(l: Live) -> Option<HashMap<String, Live>> {
        Some([("s1".to_string(), l)].into_iter().collect())
    }

    #[test]
    fn the_window_that_gets_closed() {
        assert_eq!(one(json!({}), None), "1", "a yellow one nobody has touched all day");
        assert_eq!(one(json!({"updated_at": ago(12.0), "status_since": ago(12.0)}), None), "1", "and it is still closed at exactly the hour");
        let short = js::num(NOW as f64 - 12.0 * H + 1.0);
        assert_eq!(one(json!({"updated_at": short, "status_since": short}), None), "", "a millisecond short of it is not");
        assert_eq!(one(json!({"updated_at": ago(1.0), "status_since": ago(1.0)}), None), "", "and something touched an hour ago certainly is not");
    }

    #[test]
    fn what_is_left_alone() {
        assert_eq!(one(json!({"status": "WORKING"}), None), "", "one that is working");
        assert_eq!(one(json!({"status": "PLANNING"}), None), "", "one that is working inside a plan");
        assert_eq!(one(json!({"status": "ASK"}), None), "", "one with a question on screen");
        assert_eq!(one(json!({"status": "PLANNED"}), None), "", "one with a plan waiting for a yes");
        assert_eq!(one(json!({"status": "BACKLOG", "session_id": null}), None), "", "one that never started");
        assert_eq!(one(json!({"completed_at": ago(20.0)}), None), "", "one already ticked off");
        assert_eq!(one(json!({"session_alive": 0}), None), "", "one whose session is already gone");
        assert_eq!(one(json!({}), live1(session("shell", 24.0, 24.0))), "", "one sitting in a shell");
        assert_eq!(one(json!({}), Some(HashMap::new())), "", "one whose process is not really there");
        assert_eq!(
            one(json!({"keep_alive": 1, "updated_at": ago(500.0), "status_since": ago(500.0)}), None),
            "",
            "one marked always active, however old"
        );
        assert_eq!(one(json!({"keep_alive": 0}), None), "1", "and the same one without the mark is closed");
    }

    #[test]
    fn the_most_recent_sign_of_life_wins() {
        assert_eq!(
            one(json!({"updated_at": ago(0.01)}), live1(session("idle", 0.01, 0.01))),
            "",
            "a story resumed a minute ago is not old, whatever its history says"
        );
        assert_eq!(one(json!({}), live1(session("idle", 0.5, 24.0))), "", "and a story whose session file alone is fresh is spared too");
        let s = json!({"updated_at": 10, "status_since": 40}).as_object().unwrap().clone();
        let l = Live { updated_at: Some(20), status_updated_at: Some(30), ..Default::default() };
        assert_eq!(last_sign_of_life(&s, &l), 40.0, "the newest of the four clocks is the answer");
        let s = json!({"updated_at": 10}).as_object().unwrap().clone();
        assert_eq!(last_sign_of_life(&s, &Live::default()), 10.0, "and a clock that is simply missing does not win");
    }

    #[test]
    fn switched_off() {
        assert_eq!(swept(&[story(json!({}))], None, 0.0), "", "at zero hours nothing is closed");
        assert_eq!(swept(&[story(json!({}))], None, -5.0), "", "and a negative number is not an invitation either");
    }

    #[test]
    fn more_than_one_at_a_time() {
        let stories = vec![
            story(json!({"id": 1})),
            story(json!({"id": 2, "session_id": "s2", "status": "ASK"})),
            story(json!({"id": 3, "session_id": "s3"})),
            story(json!({"id": 4, "session_id": "s4", "updated_at": ago(2.0), "status_since": ago(2.0)})),
        ];
        let mut live: HashMap<String, Live> =
            ["s1", "s2", "s3"].iter().map(|s| (s.to_string(), session("idle", 24.0, 24.0))).collect();
        live.insert("s4".into(), session("idle", 2.0, 2.0));
        assert_eq!(swept(&stories, Some(live), 12.0), "1,3", "only the forgotten ones, and all of them");
    }
}

//! Closing a story from somewhere other than its post-it: `server/finish.js`.

use crate::js::{self, Row};
use serde_json::Value;
use std::collections::HashMap;

pub const GRACE: i64 = 5000;

/// A live session as Claude Code's session file (or K0 Desk) reports it.
#[derive(Debug, Clone, Default)]
pub struct Live {
    pub session_id: String,
    pub pid: Option<i64>,
    pub status: String,
    pub cwd: Option<String>,
    pub proc_start: Option<String>,
    pub updated_at: Option<i64>,
    pub status_updated_at: Option<i64>,
    pub waiting_for: Option<String>,
    pub name: Option<String>,
}

/// `whenToFinish(story, {when, asker})`.
pub fn when_to_finish(story: &Row, when: Option<&Value>, asker: Option<&str>) -> &'static str {
    match when.and_then(|v| v.as_str()) {
        Some("now") => return "now",
        Some("idle") => return "idle",
        _ => {}
    }
    match asker {
        Some(a) if !a.is_empty() && js::s(story, "session_id") == Some(a) && js::t(story, "session_alive") => "idle",
        _ => "now",
    }
}

/// `finishDue({stories, live, now})`.
pub fn finish_due(stories: &[Row], live: &HashMap<String, Live>, now: i64) -> Vec<Row> {
    stories
        .iter()
        .filter(|story| {
            if !js::t(story, "close_asked_at") || js::t(story, "completed_at") {
                return false;
            }
            if (now as f64) - js::f(story, "close_asked_at") < GRACE as f64 {
                return false;
            }
            let session = js::s(story, "session_id").filter(|s| !s.is_empty()).and_then(|s| live.get(s));
            match session {
                None => true,
                Some(s) => js::s(story, "status") == Some("IDLE") && s.status == "idle",
            }
        })
        .cloned()
        .collect()
}

/// `checkState({decisions, checks, checkedAt, changedAt})`.
pub fn check_state(decisions: usize, checks: usize, checked_at: f64, changed_at: f64) -> &'static str {
    if decisions == 0 {
        "fresh"
    } else if checks == 0 {
        "missing"
    } else if changed_at > checked_at {
        "stale"
    } else {
        "fresh"
    }
}

/// `sessionOfPid({pid, procs, live})`: walks up the parents of a process to a session's own.
pub fn session_of_pid(pid: i64, procs: &HashMap<i64, i64>, live: &HashMap<String, Live>) -> Option<String> {
    let by_pid: HashMap<i64, &String> = live.iter().filter_map(|(id, s)| s.pid.map(|p| (p, id))).collect();
    let mut p = pid;
    for _ in 0..40 {
        if p <= 1 {
            break;
        }
        if let Some(id) = by_pid.get(&p) {
            return Some((*id).clone());
        }
        match procs.get(&p) {
            Some(pp) => p = *pp,
            None => break,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(v: Value) -> Row {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn when() {
        let s = row(json!({"session_id": "a", "session_alive": 1}));
        assert_eq!(when_to_finish(&s, None, Some("a")), "idle");
        assert_eq!(when_to_finish(&s, None, Some("b")), "now");
        assert_eq!(when_to_finish(&s, Some(&json!("now")), Some("a")), "now");
        assert_eq!(when_to_finish(&row(json!({"session_id": "a", "session_alive": 0})), None, Some("a")), "now");
        assert_eq!(when_to_finish(&s, Some(&json!("idle")), None), "idle");
    }

    #[test]
    fn due() {
        let now = 100_000;
        let asked = |status: &str, at: i64| row(json!({"close_asked_at": at, "completed_at": null, "session_id": "a", "status": status}));
        let mut live = HashMap::new();
        live.insert("a".to_string(), Live { session_id: "a".into(), status: "idle".into(), ..Default::default() });
        assert_eq!(finish_due(&[asked("IDLE", now - 6000)], &live, now).len(), 1);
        assert_eq!(finish_due(&[asked("IDLE", now - 1000)], &live, now).len(), 0);
        assert_eq!(finish_due(&[asked("ASK", now - 6000)], &live, now).len(), 0);
        assert_eq!(finish_due(&[asked("ASK", now - 6000)], &HashMap::new(), now).len(), 1);
    }

    #[test]
    fn checks_and_pids() {
        assert_eq!(check_state(0, 0, 0.0, 0.0), "fresh");
        assert_eq!(check_state(2, 0, 0.0, 0.0), "missing");
        assert_eq!(check_state(2, 2, 10.0, 20.0), "stale");
        assert_eq!(check_state(2, 2, 20.0, 10.0), "fresh");
        let procs = HashMap::from([(30, 20), (20, 10), (10, 1)]);
        let live = HashMap::from([("s".to_string(), Live { pid: Some(10), ..Default::default() })]);
        assert_eq!(session_of_pid(30, &procs, &live), Some("s".into()));
        assert_eq!(session_of_pid(30, &procs, &HashMap::new()), None);
    }
}

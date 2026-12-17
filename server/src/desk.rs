//! The channel K0 Desk talks to k0 through: `server/desk.js`. K0 Desk asks for orders with a long
//! poll, answers them, and reports the windows it holds; k0 never opens a socket towards it.

use k0_core::finish::Live;
use k0_core::js;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub const PREFIX: &str = "desk:";
pub const STALE_MS: i64 = 10_000;
pub const WAIT_MS: f64 = 25_000.0;
pub const ANSWER_MS: u64 = 8_000;

pub fn is_desk(handle: Option<&str>) -> bool {
    handle.map(|h| h.starts_with(PREFIX)).unwrap_or(false)
}

pub fn handle_for(session_id: &str) -> String {
    format!("{PREFIX}{session_id}")
}

#[derive(Clone)]
struct Window {
    state: String,
    name: String,
    cwd: String,
    updated_at: i64,
}

#[derive(Default)]
struct State {
    last_seen: i64,
    windows: Vec<(String, Window)>,
    queue: Vec<Value>,
    waiters: usize,
    pending: HashMap<i64, Option<Value>>,
    seq: i64,
}

#[derive(Default)]
pub struct Desk {
    state: Mutex<State>,
    cv: Condvar,
}

impl Desk {
    pub fn reset(&self) {
        *self.state.lock().unwrap() = State::default();
        self.cv.notify_all();
    }

    pub fn connected(&self) -> bool {
        let s = self.state.lock().unwrap();
        s.waiters > 0 || js::now() - s.last_seen < STALE_MS
    }

    pub fn report(&self, body: &Value) -> Value {
        let mut s = self.state.lock().unwrap();
        let now = js::now();
        s.last_seen = now;
        s.windows.clear();
        if let Some(list) = body.get("windows").and_then(|w| w.as_array()) {
            for w in list {
                let Some(session) = w.get("session").and_then(|v| v.as_str()).filter(|v| !v.is_empty()) else {
                    continue;
                };
                let state = match w.get("state") {
                    Some(v) if js::truthy(v) => js::to_string(v),
                    _ => "asleep".into(),
                };
                let str_of = |k: &str| w.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
                let upd = js::opt_number(w.get("updatedAt"));
                let win = Window {
                    state,
                    name: str_of("name"),
                    cwd: str_of("cwd"),
                    updated_at: if upd.is_nan() || upd == 0.0 { now } else { upd as i64 },
                };
                match s.windows.iter_mut().find(|(k, _)| k == session) {
                    Some(slot) => slot.1 = win,
                    None => s.windows.push((session.to_string(), win)),
                }
            }
        }
        json!({"ok": true, "windows": s.windows.len()})
    }

    /// The orders there are, or the first to arrive within `wait`, or none.
    pub fn next(&self, wait: Option<&str>) -> Vec<Value> {
        let w = match wait {
            None => WAIT_MS,
            Some(w) => {
                let n = js::str_to_number(w);
                if n.is_nan() { 0.0 } else { n }
            }
        };
        let w = w.min(WAIT_MS).max(0.0);
        let mut s = self.state.lock().unwrap();
        s.last_seen = js::now();
        if !s.queue.is_empty() {
            return std::mem::take(&mut s.queue);
        }
        s.waiters += 1;
        let deadline = Instant::now() + Duration::from_millis(w as u64);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if !s.queue.is_empty() {
                s.waiters -= 1;
                s.last_seen = js::now();
                return std::mem::take(&mut s.queue);
            }
            if left.is_zero() {
                s.waiters -= 1;
                s.last_seen = js::now();
                return vec![];
            }
            s = self.cv.wait_timeout(s, left).unwrap().0;
        }
    }

    /// Leaves an order and waits for its answer; never fails, an unanswered order is `{ok: false}`.
    pub fn order(&self, kind: &str, payload: Map<String, Value>, timeout: Duration) -> Value {
        let mut s = self.state.lock().unwrap();
        s.seq += 1;
        let id = s.seq;
        let mut o = Map::new();
        o.insert("id".into(), id.into());
        o.insert("kind".into(), kind.into());
        o.extend(payload);
        s.queue.push(Value::Object(o));
        s.pending.insert(id, None);
        self.cv.notify_all();
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(Some(v)) = s.pending.get(&id) {
                let v = v.clone();
                s.pending.remove(&id);
                return v;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                s.pending.remove(&id);
                s.queue.retain(|o| o.get("id").and_then(|v| v.as_i64()) != Some(id));
                return json!({"ok": false, "error": "The k0 app did not answer"});
            }
            s = self.cv.wait_timeout(s, left).unwrap().0;
        }
    }

    pub fn answer(&self, body: &Value) -> Value {
        let id = js::opt_number(body.get("id"));
        let mut s = self.state.lock().unwrap();
        let key = id as i64;
        if id.is_nan() || key as f64 != id || !matches!(s.pending.get(&key), Some(None)) {
            return json!({"ok": false, "error": "No such order"});
        }
        let mut out = Map::new();
        out.insert("ok".into(), js::opt_truthy(body.get("ok")).into());
        if let Some(e) = body.get("error").filter(|e| js::truthy(e)) {
            out.insert("error".into(), js::to_string(e).into());
        }
        s.pending.insert(key, Some(Value::Object(out)));
        self.cv.notify_all();
        json!({"ok": true})
    }

    /// Whether a session in one of its tabs stopped halfway: the board does not know, a phone is told.
    pub fn stopped(&self, session: &str) -> bool {
        self.connected() && self.state.lock().unwrap().windows.iter().any(|(id, w)| id == session && w.state == "stopped")
    }

    /// Whether the app has a tab for this session.
    pub fn holds(&self, session: &str) -> bool {
        self.connected() && self.state.lock().unwrap().windows.iter().any(|(id, _)| id == session)
    }

    /// The sessions K0 Desk holds asleep, added to the live ones while it is connected.
    pub fn add_held(&self, live: &mut HashMap<String, Live>) {
        if !self.connected() {
            return;
        }
        let s = self.state.lock().unwrap();
        for (id, w) in &s.windows {
            if live.contains_key(id) {
                continue;
            }
            let _ = &w.state;
            live.insert(
                id.clone(),
                Live {
                    session_id: id.clone(),
                    pid: None,
                    status: "idle".into(),
                    cwd: Some(w.cwd.clone()),
                    name: Some(w.name.clone()),
                    updated_at: Some(w.updated_at),
                    status_updated_at: Some(w.updated_at),
                    ..Default::default()
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn orders_go_out_and_answers_come_back() {
        let desk = Arc::new(Desk::default());
        assert!(!desk.connected());
        assert_eq!(desk.next(Some("0")), Vec::<Value>::new());
        assert!(desk.connected(), "it spoke a moment ago");
        let d = desk.clone();
        let asker = std::thread::spawn(move || d.order("focus", Map::new(), Duration::from_secs(5)));
        let orders = desk.next(Some("2000"));
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0]["kind"], "focus");
        assert_eq!(desk.answer(&json!({"id": orders[0]["id"], "ok": true})), json!({"ok": true}));
        assert_eq!(asker.join().unwrap(), json!({"ok": true}));
        assert_eq!(desk.answer(&json!({"id": 99})), json!({"ok": false, "error": "No such order"}));
        let late = desk.order("close", Map::new(), Duration::from_millis(50));
        assert_eq!(late, json!({"ok": false, "error": "The k0 app did not answer"}));
        assert_eq!(desk.next(Some("0")), Vec::<Value>::new(), "an order given up on is taken back");
    }

    #[test]
    fn windows_count_as_live() {
        let desk = Desk::default();
        assert_eq!(
            desk.report(&json!({"windows": [{"session": "s1", "name": "K1"}, {"session": ""}, {}]})),
            json!({"ok": true, "windows": 1})
        );
        let mut live = HashMap::new();
        desk.add_held(&mut live);
        assert_eq!(live["s1"].status, "idle");
        assert_eq!(live["s1"].pid, None);
    }
}

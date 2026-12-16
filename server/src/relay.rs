//! The relay: one Claude per session, every other app connected to it through k0.
//!
//! The session's Claude runs in k0, in the tab that holds it. Another app — k0 Dev today, a phone
//! or another computer one day — does not start a Claude of its own: it listens here to what that
//! tab's Claude says, and sends what the person does through `/api/session/:id/send`, which k0
//! carries out on the tab as if it had been done there.
//!
//! Nothing here keeps a conversation. It passes events along and forgets them. With nobody
//! listening, `publish` reads one number and goes back: k0 used alone pays nothing for this.

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde_json::Value;

/// How often a quiet stream says it is still there, so a listener that went away is noticed.
pub const BEAT: Duration = Duration::from_secs(15);

/// How many listeners there are, over all sessions: the only thing `publish` reads when it is 0.
static LISTENING: AtomicUsize = AtomicUsize::new(0);
static LISTENERS: LazyLock<Mutex<HashMap<String, Vec<(u64, Sender<String>)>>>> = LazyLock::new(Default::default);
static NEXT: AtomicU64 = AtomicU64::new(1);

/// Told the id of a session as soon as somebody starts listening to it: k0 uses it to tell the
/// newcomer what is not on disk (the cards still waiting, where Claude stands).
static ON_JOIN: std::sync::OnceLock<Box<dyn Fn(&str) + Send + Sync>> = std::sync::OnceLock::new();

pub fn on_join(f: impl Fn(&str) + Send + Sync + 'static) {
    let _ = ON_JOIN.set(Box::new(f));
}

/// Whether anybody at all is listening. Cheap enough to ask for every line Claude prints.
pub fn anyone() -> bool {
    LISTENING.load(Ordering::Relaxed) > 0
}

/// Whether anybody is listening to this session.
pub fn listened(session: &str) -> bool {
    anyone() && LISTENERS.lock().unwrap().get(session).is_some_and(|l| !l.is_empty())
}

/// Hands an event to everybody listening to `session`. Listeners that went away are dropped here.
pub fn publish(session: &str, event: &Value) {
    if !anyone() {
        return;
    }
    let mut all = LISTENERS.lock().unwrap();
    let Some(list) = all.get_mut(session) else { return };
    // One line of text, written once whoever reads it.
    let text = event.to_string();
    let before = list.len();
    list.retain(|(_, l)| l.send(text.clone()).is_ok());
    let gone = before - list.len();
    if list.is_empty() {
        all.remove(session);
    }
    LISTENING.fetch_sub(gone, Ordering::Relaxed);
}

/// Wakes every listener with a word that says nothing, so a stream that is over ends now.
pub fn nudge() {
    for list in LISTENERS.lock().unwrap().values() {
        for (_, listener) in list {
            let _ = listener.send(r#"{"k0":"beat"}"#.to_string());
        }
    }
}

/// A new listener on `session`.
pub fn subscribe(session: &str) -> Listener {
    let (tx, rx) = mpsc::channel();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    LISTENERS.lock().unwrap().entry(session.to_string()).or_default().push((id, tx));
    LISTENING.fetch_add(1, Ordering::Relaxed);
    Listener { id, session: session.to_string(), rx }
}

pub struct Listener {
    id: u64,
    session: String,
    rx: Receiver<String>,
}

impl Listener {
    /// The next event, or `None` after `wait` with nothing to say. `Err` once nobody can publish.
    pub fn next(&self, wait: Duration) -> Result<Option<String>, ()> {
        match self.rx.recv_timeout(wait) {
            Ok(text) => Ok(Some(text)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(()),
        }
    }
}

impl Drop for Listener {
    /// Taken off the list at once, not at the next publish: the count stays true.
    fn drop(&mut self) {
        let mut all = LISTENERS.lock().unwrap();
        if let Some(list) = all.get_mut(&self.session) {
            let before = list.len();
            list.retain(|(id, _)| *id != self.id);
            LISTENING.fetch_sub(before - list.len(), Ordering::Relaxed);
            if list.is_empty() {
                all.remove(&self.session);
            }
        }
    }
}

/// The stream of one session, written straight to the connection as Server-Sent Events: a
/// `hello` first, then every event as it comes, a beat when there is none. Ends when the
/// listener goes away (the write fails) or k0 stops.
pub fn stream(mut out: Box<dyn Write + Send>, session: &str, stopping: impl Fn() -> bool) {
    let listener = subscribe(session);
    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream; charset=utf-8\r\ncache-control: no-store\r\nx-k0-engine: rust\r\nconnection: close\r\n\r\n";
    let hello = format!("data: {}\n\n", serde_json::json!({"k0": "hello", "session": session}));
    if out.write_all(head.as_bytes()).and_then(|_| out.write_all(hello.as_bytes())).and_then(|_| out.flush()).is_err() {
        return;
    }
    if let Some(join) = ON_JOIN.get() {
        join(session);
    }
    loop {
        if stopping() {
            return;
        }
        let said = match listener.next(BEAT) {
            Ok(Some(text)) => format!("data: {text}\n\n"),
            Ok(None) => ": beat\n\n".to_string(),
            Err(()) => return,
        };
        if out.write_all(said.as_bytes()).and_then(|_| out.flush()).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nobody_listening_costs_nothing_and_listeners_hear_in_order() {
        let session = "relay-test-order";
        assert!(!listened(session));
        publish(session, &json!({"n": 0})); // nobody there: nothing kept
        let one = subscribe(session);
        assert!(listened(session));
        publish(session, &json!({"n": 1}));
        publish(session, &json!({"n": 2}));
        assert_eq!(one.next(Duration::from_millis(50)), Ok(Some(r#"{"n":1}"#.to_string())));
        assert_eq!(one.next(Duration::from_millis(50)), Ok(Some(r#"{"n":2}"#.to_string())));
        assert_eq!(one.next(Duration::from_millis(10)), Ok(None), "the one before anybody listened is gone");
        drop(one);
        assert!(!listened(session), "a listener that leaves is off the list at once");
    }

    #[test]
    fn other_sessions_are_not_heard() {
        let a = subscribe("relay-test-a");
        publish("relay-test-b", &json!({"x": 1}));
        assert_eq!(a.next(Duration::from_millis(20)), Ok(None));
    }

    #[test]
    fn the_stream_says_hello_then_the_events() {
        struct Shared(std::sync::Arc<Mutex<Vec<u8>>>);
        impl Write for Shared {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let buf = std::sync::Arc::new(Mutex::new(Vec::new()));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (b, s) = (buf.clone(), stop.clone());
        let t = std::thread::spawn(move || {
            stream(Box::new(Shared(b)), "relay-test-stream", move || s.load(Ordering::Relaxed))
        });
        while !listened("relay-test-stream") {
            std::thread::sleep(Duration::from_millis(5));
        }
        publish("relay-test-stream", &json!({"k0": "line", "line": {"type": "result"}}));
        std::thread::sleep(Duration::from_millis(50));
        stop.store(true, Ordering::Relaxed);
        publish("relay-test-stream", &json!({"k0": "bye"})); // wakes it to see the stop
        t.join().unwrap();
        let text = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "{text}");
        assert!(text.contains("text/event-stream"), "{text}");
        let hello = text.find(r#""k0":"hello""#).expect("hello");
        let line = text.find(r#""type":"result""#).expect("the event");
        assert!(hello < line, "{text}");
    }
}

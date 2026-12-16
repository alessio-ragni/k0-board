//! Sessions that write to each other, once the person has put them in touch with an `@`.
//!
//! A session writes only to one the person named in it, and the one named only answers: there is a
//! link between the two, made by the app when the person's message goes, and nothing passes without
//! it. A link is worth [`between::MOST`] messages, both ways together; the next `@` starts the
//! count again. Who is writing is told from the process that asks, never from what it says.
//!
//! The links are kept in `$K0_HOME/talks.json`: k0 restarts to update itself, and an answer may
//! come hours after its question.

use crate::App;
use crate::api::{Res, e, on_the_tab, send};
use crate::http::Req;
use crate::services::{machine, watcher};
use crate::{mobile, tick};
use k0_core::js;
use k0_engine::between::{self, Peer};
use k0_engine::relay::Op;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Mutex;

/// How many links are remembered: the oldest go.
const KEPT: usize = 200;
/// How much of the person's message goes with each one between the sessions.
const WORDS: usize = 4000;
/// How long a message between sessions may be.
const LONGEST: usize = 50_000;

#[derive(Clone, Debug, PartialEq)]
struct Link {
    /// The session the person was writing in, and the one they named.
    from: Peer,
    to: Peer,
    words: String,
    left: u64,
    /// `from` has written: until then `to` has nothing to answer, and cannot write.
    asked: bool,
}

#[derive(Default)]
pub struct State {
    /// The newest last. `None` until the file has been read.
    links: Mutex<Option<Vec<Link>>>,
}

fn peer(v: &Value) -> Option<Peer> {
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let id = text("id");
    // It goes into an address and a command line: a Claude Code id, and nothing else.
    let fit = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    fit.then(|| Peer { id, name: text("name"), cwd: text("cwd"), story: v["story"].as_i64() })
}

fn written(p: &Peer) -> Value {
    json!({"id": p.id, "name": p.name, "cwd": p.cwd, "story": p.story})
}

fn file(app: &App) -> PathBuf {
    app.cfg.k0_home.join("talks.json")
}

/// Changes the links, and writes them down when `f` says it did.
fn with<T>(app: &App, f: impl FnOnce(&mut Vec<Link>) -> (T, bool)) -> T {
    let mut held = app.svc.talks.links.lock().unwrap();
    let links = held.get_or_insert_with(|| {
        let read = std::fs::read(file(app)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let rows = read.as_ref().and_then(Value::as_array).cloned().unwrap_or_default();
        rows.iter()
            .filter_map(|r| {
                Some(Link {
                    from: peer(&r["from"])?,
                    to: peer(&r["to"])?,
                    words: r["words"].as_str().unwrap_or_default().into(),
                    left: r["left"].as_u64().unwrap_or(0),
                    asked: r["asked"] == true || r["left"].as_u64().is_some_and(|l| l < between::MOST),
                })
            })
            .collect()
    });
    let (out, changed) = f(links);
    if changed {
        let rows: Vec<Value> = links
            .iter()
            .map(|l| json!({"from": written(&l.from), "to": written(&l.to), "words": l.words, "left": l.left, "asked": l.asked}))
            .collect();
        // Written beside and moved over, so a crash half way costs nothing. Not written at all, the
        // links still hold until k0 is closed.
        let fresh = file(app).with_extension("new");
        if std::fs::write(&fresh, Value::Array(rows).to_string()).is_ok() {
            let _ = std::fs::rename(fresh, file(app));
        }
    }
    out
}

fn joins(l: &Link, one: &str, other: &str) -> bool {
    (l.from.id == one && l.to.id == other) || (l.from.id == other && l.to.id == one)
}

fn no(code: u16, why: &str) -> Res {
    send(code, json!({"ok": false, "error": why}))
}

pub fn api(app: &App, req: &Req, what: &str) -> Res {
    match what {
        "tell" => tell(app, req),
        "finish" => finish(app, req),
        _ => link(app, &req.body()?),
    }
}

/// `POST /api/session/:id/link`: the person named another session in this one.
fn link(app: &App, body: &Value) -> Res {
    let (Some(from), Some(to)) = (peer(&body["from"]), peer(&body["to"])) else {
        return no(400, "A link is between two sessions.");
    };
    if from.id == to.id {
        return no(400, "A session does not write to itself.");
    }
    let words = body["words"].as_str().unwrap_or_default().chars().take(WORDS).collect();
    with(app, |links| {
        // A question asked before this `@` may still be waiting for its answer.
        let asked = links.iter().any(|l| l.asked && joins(l, &from.id, &to.id));
        links.retain(|l| !joins(l, &from.id, &to.id));
        links.push(Link { from, to, words, left: between::MOST, asked });
        let over = links.len().saturating_sub(KEPT);
        links.drain(..over);
        ((), true)
    });
    send(200, json!({"ok": true, "left": between::MOST}))
}

/// Which session is asking: the one the process `pid` runs in.
fn asking(app: &App, req: &Req) -> Option<String> {
    let pid = req.param("pid")?.parse().ok()?;
    k0_core::finish::session_of_pid(pid, &machine::parents(app), &tick::live_sessions(app))
}

/// Why nothing can be written in that session now, if it cannot.
fn closed_to_us(app: &App, to: &Peer) -> Result<Option<&'static str>, String> {
    const ELSEWHERE: &str = "That session is open in a Terminal, where k0 cannot write. The user can bring it into k0 first.";
    let story = {
        let db = app.db.lock().unwrap();
        match db.story_of_session(&to.id).map_err(e)? {
            Some(id) => db.get_story(id).map_err(e)?.filter(|s| js::s(s, "session_id") == Some(to.id.as_str())),
            None => None,
        }
    };
    let here = match story {
        Some(story) => app.desk.holds(&to.id) || mobile::reachable(app, &story),
        None => app.desk.holds(&to.id) || watcher::read_live_sessions(app).get(&to.id).is_none_or(|l| l.pid.is_none()),
    };
    Ok((!here).then_some(ELSEWHERE))
}

/// Puts `text` in the session `to`, opened and woken if it has to be.
fn hand(app: &App, to: &Peer, text: String) -> Res {
    if let Some(why) = closed_to_us(app, to)? {
        return no(409, why);
    }
    let op = Op::Hear { text }.to_json();
    on_the_tab(app, &to.id, &json!({"op": op, "cwd": to.cwd, "name": to.name, "story": to.story}))
}

const NOT_IN_A_SESSION: &str = "This is not running inside a Claude Code session k0 can see.";
const NOT_IN_TOUCH: &str =
    "The user has not put these two sessions in touch: it takes an @ with that session's name, written by the user in this one.";

const NOTHING_ASKED: &str = "That session has asked nothing yet: the one the user named only answers.";

/// `POST /api/session/tell?to=&pid=`: the message is the body, as it is or as `{"text"}`.
fn tell(app: &App, req: &Req) -> Res {
    let raw = req.raw_body.clone()?;
    let text = match serde_json::from_str::<Value>(&raw) {
        Ok(Value::Object(o)) if o.get("text").is_some_and(Value::is_string) => o["text"].as_str().unwrap_or_default().to_string(),
        _ => raw,
    };
    if text.trim().is_empty() {
        return no(400, "There is nothing in that message.");
    }
    if text.chars().count() > LONGEST {
        return no(400, "That message is too long: say where the rest is, instead of writing it all.");
    }
    let Some(me) = asking(app, req) else { return no(404, NOT_IN_A_SESSION) };
    let other = req.param("to").unwrap_or_default();
    // Counted before it goes, so two sent together are two; given back if it does not get there.
    let taken = with(app, |links| match links.iter_mut().find(|l| joins(l, &me, other)) {
        None => (Err(NOT_IN_TOUCH.to_string()), false),
        Some(l) if l.to.id == me && !l.asked => (Err(NOTHING_ASKED.to_string()), false),
        Some(l) if l.left == 0 => {
            let why = format!("The {} messages are over: stop here, and tell the user where things stand. An @ from the user starts again.", between::MOST);
            (Err(why), false)
        }
        Some(l) => {
            l.left -= 1;
            l.asked = true;
            (Ok(l.clone()), true)
        }
    });
    let link = match taken {
        Ok(link) => link,
        Err(why) => return no(409, &why),
    };
    let asked = link.from.id == me;
    let (mine, theirs) = if asked { (&link.from, &link.to) } else { (&link.to, &link.from) };
    let out = hand(app, theirs, between::message(mine, &text, &link.words, asked, link.left));
    match out {
        Ok(r) if r.code == 200 => send(200, json!({"ok": true, "left": link.left})),
        failed => {
            with(app, |links| {
                let back = links.iter_mut().find(|l| joins(l, &me, other)).map(|l| l.left = (l.left + 1).min(between::MOST));
                ((), back.is_some())
            });
            failed
        }
    }
}

/// `POST /api/session/finish?to=&pid=[&now]`: the other session checks its story and closes it, as
/// with the Done of its own tab. Only for the one the person named, from where they named it.
fn finish(app: &App, req: &Req) -> Res {
    let Some(me) = asking(app, req) else { return no(404, NOT_IN_A_SESSION) };
    let other = req.param("to").unwrap_or_default();
    let found = with(app, |links| (links.iter().find(|l| joins(l, &me, other)).cloned(), false));
    let Some(link) = found else { return no(409, NOT_IN_TOUCH) };
    if link.from.id != me {
        return no(409, "Only the session the user wrote in can have the other one closed.");
    }
    let story = {
        let db = app.db.lock().unwrap();
        match db.story_of_session(other).map_err(e)? {
            Some(id) => db.get_story(id).map_err(e)?.filter(|s| js::s(s, "session_id") == Some(other)),
            None => None,
        }
    };
    let Some(story) = story else {
        return no(409, "That session is on no story, so there is nothing to check and close. The user can close its tab.");
    };
    if js::s(&story, "state") == Some("Done") {
        return send(200, json!({"ok": true, "already": true}));
    }
    let command = if req.has_param("now") { "/k0-done now" } else { "/k0-done" };
    let out = hand(app, &link.to, command.to_string())?;
    if out.code != 200 {
        return Ok(out);
    }
    send(200, json!({"ok": true, "asked": command, "said": "It has been asked: it checks its story and closes by itself. If something is wrong, the story goes to Review."}))
}

//! A session away from the Mac: the same conversation the window keeps, for an app that is not
//! written in Rust.
//!
//! The app does the talking over the network and the drawing; here an event of the relay goes in
//! (`docs/contract.md` §4.6) and what changed on screen comes out, both as JSON. So the iPhone,
//! Android, the browser and the car read what Claude says with the code the Mac reads it with, and
//! a change to a session is made once.
//!
//! One function does everything ([`Talk::call`]), and five C functions carry it: the same five on a
//! phone and in a browser's WebAssembly.

use std::collections::HashSet;

pub mod car;
pub mod ear;

use k0_engine::commands::{self, Typing};
use k0_engine::conversation::{Ask, AskKind, Change, Conversation, Item, Phase, RESUME, ToolState};
use k0_engine::wire::{EFFORTS, Mode};
use k0_engine::{history, links, relay};
use serde_json::{Value, json};

/// One session, as this device knows it.
pub struct Talk {
    talk: Conversation,
    /// The lines that came with the history: heard live as well, they are not shown twice.
    seen: HashSet<String>,
    /// The commands used in this repository in the last seven days, the most used first.
    recent: Vec<String>,
    /// The car, when this is the one the car talks to (`do: car`).
    car: Option<Box<car::Car>>,
    /// When somebody begins to speak to it and when they have finished (`do: ear`).
    ear: ear::Ear,
}

impl Default for Talk {
    fn default() -> Self {
        Talk { talk: Conversation::new(Mode::Ask), seen: HashSet::new(), recent: Vec::new(), car: None, ear: ear::Ear::default() }
    }
}

impl Talk {
    /// What an app asks, by the name in `do`:
    ///
    /// - `history {lines, model, effort, cwd, recent}`: the past, in place of whatever was here → everything;
    /// - `event {event}`: something the relay said → what changed;
    /// - `view` → everything;
    /// - `typing {text, cursor}`: the list under a slash, `cursor` counted as the app counts;
    /// - `quote {text, number}`: a line of a list as it goes in the box.
    pub fn call(&mut self, ask: &Value) -> Value {
        match ask["do"].as_str().unwrap_or_default() {
            "history" => {
                let mut talk = Conversation::new(Mode::Ask);
                // What the last process said it can do is not in the past: it stays.
                talk.commands = std::mem::take(&mut self.talk.commands);
                talk.models = std::mem::take(&mut self.talk.models);
                let none = Vec::new();
                self.seen = history::replay(ask["lines"].as_array().unwrap_or(&none), &mut talk);
                let given = |key: &str| ask[key].as_str().filter(|t| !t.is_empty()).map(str::to_string);
                talk.model = given("model").unwrap_or_default();
                talk.effort = given("effort").unwrap_or(talk.effort);
                talk.cwd = given("cwd").unwrap_or_default();
                self.talk = talk;
                self.recent = ask["recent"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(str::to_string)).collect();
                self.everything()
            }
            "event" => {
                let event = &ask["event"];
                if event["line"]["uuid"].as_str().is_some_and(|id| self.seen.contains(id)) {
                    return json!({"changes": [], "count": self.talk.items.len()});
                }
                let before = self.talk.items.len();
                let changes = relay::mirror(&mut self.talk, event);
                self.changed(before, &changes)
            }
            "view" => self.everything(),
            // The car: everything about it is in car.rs.
            "ear" => self.ear.call(&ask["ear"]),
            "car" => self.car.get_or_insert_default().call(&ask["car"]),
            "typing" => self.typing(ask),
            "quote" => json!({"text": links::quote(ask["text"].as_str().unwrap_or_default(), ask["number"].as_str())}),
            other => json!({"error": format!("“{other}” is not something this does")}),
        }
    }

    fn everything(&self) -> Value {
        json!({"items": self.talk.items.iter().map(item).collect::<Vec<_>>(), "around": self.around()})
    }

    /// Only what changed: a long conversation is not sent across again for every word Claude writes.
    fn changed(&self, before: usize, changes: &[Change]) -> Value {
        let (mut whole, mut grew) = (Vec::new(), Vec::new());
        let mut around = false;
        for change in changes {
            match change {
                Change::Added => {}
                Change::Changed(ix) => whole.push(*ix),
                Change::Grew(ix, more) => grew.push((*ix, more)),
                Change::Around => around = true,
            }
        }
        whole.extend(before..self.talk.items.len());
        whole.sort_unstable();
        whole.dedup();
        let mut out: Vec<Value> =
            whole.iter().filter_map(|ix| Some(json!({"at": ix, "item": item(self.talk.items.get(*ix)?)}))).collect();
        // Text that grew inside an item sent whole is already in it.
        out.extend(grew.iter().filter(|(ix, _)| !whole.contains(ix)).map(|(ix, more)| json!({"at": ix, "more": more})));
        let mut said = json!({"changes": out, "count": self.talk.items.len()});
        if around {
            said["around"] = self.around();
        }
        said
    }

    fn around(&self) -> Value {
        let t = &self.talk;
        json!({
            "phase": match t.phase {
                Phase::Off => "off",
                Phase::Starting => "starting",
                Phase::Idle => "idle",
                Phase::Working => "working",
                Phase::Waiting => "waiting",
            },
            "state": self.state(),
            "doing": t.activity.said(),
            "thinking": t.thinking,
            "stopped": t.stopped,
            "needs_login": t.needs_login,
            "background": t.background,
            "mode": {"flag": t.mode.flag(), "label": t.mode.label()},
            "modes": Mode::ALL.map(|m| json!({"flag": m.flag(), "label": m.label(), "about": m.about()})),
            "model": t.model,
            "models": t.models.iter().map(|(id, name)| json!({"id": id, "name": name})).collect::<Vec<_>>(),
            "effort": t.effort,
            "efforts": EFFORTS,
            "cwd": t.cwd,
            "open": t.open_ask(),
            "resume": RESUME,
        })
    }

    /// The colour of the session, by the names the mockup gives them.
    fn state(&self) -> &'static str {
        if let Some(Item::Ask(ask)) = self.talk.open_ask().map(|ix| &self.talk.items[ix]) {
            return if matches!(ask.kind, AskKind::Questions(_)) { "ask" } else { "approve" };
        }
        // Awake again only because somebody began to write: it is still where it stopped.
        if self.talk.stopped && matches!(self.talk.phase, Phase::Off | Phase::Starting | Phase::Idle) {
            return "stopped";
        }
        match self.talk.phase {
            Phase::Off => "off",
            Phase::Idle => "turn",
            Phase::Waiting => "ask",
            Phase::Starting | Phase::Working => "work",
        }
    }

    fn typing(&self, ask: &Value) -> Value {
        let text = ask["text"].as_str().unwrap_or_default();
        let cursor = ask["cursor"].as_u64().map_or(text.len(), |at| from_utf16(text, at as usize));
        let Some(typed) = commands::typing(text, cursor) else { return json!({"list": []}) };
        let line = |name: &str, about: &str, hint: &str, on: bool| json!({"name": name, "about": about, "hint": hint, "on": on});
        let typed_range = typed.range.clone();
        // In an answer to a card, only what Claude reads there: no setting.
        let answer = ask["answer"] == true;
        if answer && matches!(typed.what, Typing::Value { .. }) {
            return json!({"list": []});
        }
        // How many of the list are the most used: a thin line goes under them.
        let mut first = 0;
        let list: Vec<Value> = match &typed.what {
            Typing::Command(name) => {
                let known: Vec<_> =
                    self.talk.commands.iter().filter(|c| !answer || !commands::VALUED.contains(&c.name.as_str())).cloned().collect();
                let (list, count) = commands::offered(&known, name, &self.recent);
                first = count;
                list.iter().map(|c| line(&c.name, &c.description, &c.hint, false)).collect()
            }
            // Which sessions there are is for the app to say: here there is only this one.
            Typing::Session(typed) => {
                return json!({"list": [], "session": typed, "from": to_utf16(text, typed_range.start), "to": to_utf16(text, typed_range.end)});
            }
            Typing::Value { command: "model", typed } => self
                .talk
                .models
                .iter()
                .filter(|(id, name)| starts(id, typed) || starts(name, typed))
                .map(|(id, name)| line(id, name, "", *id == self.talk.model))
                .collect(),
            Typing::Value { command: "effort", typed } => EFFORTS
                .iter()
                .filter(|e| starts(e, typed))
                .map(|e| line(e, "", "", *e == self.talk.effort))
                .collect(),
            Typing::Value { typed, .. } => commands::COMPACT_SIZES
                .iter()
                .filter(|(size, _)| starts(size, typed))
                .map(|(size, about)| line(size, about, "", false))
                .collect(),
        };
        json!({"list": list, "first": first, "from": to_utf16(text, typed.range.start), "to": to_utf16(text, typed.range.end),
            "value": matches!(typed.what, Typing::Value { .. })})
    }
}

fn starts(whole: &str, typed: &str) -> bool {
    whole.to_lowercase().starts_with(&typed.to_lowercase())
}

/// Dart and Swift count a text in UTF-16, Rust in bytes.
fn from_utf16(text: &str, at: usize) -> usize {
    let mut units = 0;
    for (ix, c) in text.char_indices() {
        if units >= at {
            return ix;
        }
        units += c.len_utf16();
    }
    text.len()
}

fn to_utf16(text: &str, at: usize) -> usize {
    text.get(..at).unwrap_or(text).encode_utf16().count()
}

fn item(item: &Item) -> Value {
    match item {
        Item::You { text, pictures } => json!({"kind": "you", "text": text, "pictures": pictures}),
        // Shown by every version of the app: one that knew a kind of its own would be needed first.
        Item::Session { name, text } => json!({"kind": "notice", "text": format!("From {name}: {text}"), "bad": false}),
        Item::Claude { text, live } => json!({"kind": "claude", "text": text, "live": live}),
        Item::Tool { id, name, about, output, state, steps } => json!({
            "kind": "tool", "id": id, "name": name, "about": about, "output": output, "steps": steps,
            "state": match state { ToolState::Running => "running", ToolState::Done => "done", ToolState::Failed => "failed" },
        }),
        Item::Ask(ask) => card(ask),
        Item::Notice { text, bad } => json!({"kind": "notice", "text": text, "bad": bad}),
    }
}

fn card(ask: &Ask) -> Value {
    let mut out = json!({"kind": "ask", "id": ask.request_id, "answered": ask.answered, "remember": ask.remember.is_some()});
    match &ask.kind {
        AskKind::Questions(questions) => {
            out["ask"] = "questions".into();
            out["questions"] = questions
                .iter()
                .map(|q| {
                    json!({
                        "text": q.text, "header": q.header, "many": q.many,
                        "choices": q.choices.iter().map(|c| json!({"label": c.label, "about": c.description})).collect::<Vec<_>>(),
                        "answer": ask.input["answers"][&q.text],
                    })
                })
                .collect();
        }
        AskKind::Plan(plan) => {
            out["ask"] = "plan".into();
            out["plan"] = plan.as_str().into();
        }
        AskKind::Permission { tool, about, detail } => {
            out["ask"] = "permission".into();
            out["tool"] = tool.as_str().into();
            out["about"] = about.as_str().into();
            out["detail"] = detail.as_str().into();
        }
    }
    out
}

// ── The way in from another language ─────────────────────────────────────────

/// A new session. Goes back with [`k0_close`].
#[unsafe(no_mangle)]
pub extern "C" fn k0_open() -> *mut Talk {
    Box::into_raw(Box::default())
}

/// # Safety
/// `talk` came from [`k0_open`] and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn k0_close(talk: *mut Talk) {
    if !talk.is_null() {
        drop(unsafe { Box::from_raw(talk) });
    }
}

/// Room for `len` bytes, for the question. [`k0_call`] takes it back.
#[unsafe(no_mangle)]
pub extern "C" fn k0_room(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// Asks `talk` what is written in `ask`, `len` bytes of JSON from [`k0_room`]. The answer is four
/// bytes of length, the lowest first, and that many of JSON: it goes back with [`k0_free`].
///
/// # Safety
/// `talk` came from [`k0_open`]; `ask` from [`k0_room`] with the same `len`, and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn k0_call(talk: *mut Talk, ask: *mut u8, len: usize) -> *mut u8 {
    let ask = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ask, len)) };
    let said = match (unsafe { talk.as_mut() }, serde_json::from_slice::<Value>(&ask)) {
        (Some(talk), Ok(ask)) => talk.call(&ask),
        (None, _) => json!({"error": "no session"}),
        (_, Err(e)) => json!({"error": e.to_string()}),
    }
    .to_string();
    let mut out = Vec::with_capacity(said.len() + 4);
    out.extend_from_slice(&(said.len() as u32).to_le_bytes());
    out.extend_from_slice(said.as_bytes());
    Box::into_raw(out.into_boxed_slice()).cast()
}

/// # Safety
/// `said` came from [`k0_call`] and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn k0_free(said: *mut u8) {
    if said.is_null() {
        return;
    }
    let len = u32::from_le_bytes(unsafe { *said.cast::<[u8; 4]>() }) as usize + 4;
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(said, len)) });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(talk: &mut Talk, line: Value) -> Value {
        talk.call(&json!({"do": "event", "event": {"k0": "line", "line": line}}))
    }

    #[test]
    fn a_question_turns_the_session_red_and_its_answer_blue() {
        let mut talk = Talk::default();
        let said = event(
            &mut talk,
            json!({"type": "control_request", "request_id": "r1", "request": {"subtype": "can_use_tool",
                "tool_name": "AskUserQuestion", "input": {"questions": [{"question": "Which?", "header": "Pick",
                "options": [{"label": "A", "description": "the first"}]}]}}}),
        );
        assert_eq!(said["around"]["state"], "ask");
        assert_eq!(said["changes"][0]["item"]["questions"][0]["choices"][0]["label"], "A");
        let op = json!({"k0": "op", "op": {"op": "answer", "id": "r1", "answers": [["Which?", "A"]]}});
        let said = talk.call(&json!({"do": "event", "event": op}));
        assert_eq!(said["around"]["state"], "work");
        assert_eq!(said["changes"][0]["item"]["answered"], "A");
        assert_eq!(said["changes"][0]["item"]["questions"][0]["answer"], "A");
    }

    #[test]
    fn a_plan_is_orange() {
        let mut talk = Talk::default();
        let said = event(
            &mut talk,
            json!({"type": "control_request", "request_id": "r", "request": {"subtype": "can_use_tool",
                "tool_name": "ExitPlanMode", "input": {"plan": "Do it"}}}),
        );
        assert_eq!((&said["around"]["state"], &said["changes"][0]["item"]["plan"]), (&json!("approve"), &json!("Do it")));
    }

    #[test]
    fn a_line_in_the_past_is_not_heard_twice() {
        let mut talk = Talk::default();
        let line = json!({"type": "assistant", "uuid": "a1", "message": {"content": [{"type": "text", "text": "Hello"}]}});
        let all = talk.call(&json!({"do": "history", "lines": [line], "model": "opus"}));
        assert_eq!((all["items"].as_array().unwrap().len(), &all["around"]["model"]), (1, &json!("opus")));
        assert_eq!(event(&mut talk, line)["changes"], json!([]));
    }

    #[test]
    fn what_claude_writes_comes_a_piece_at_a_time() {
        let mut talk = Talk::default();
        let stream = |event: Value| json!({"type": "stream_event", "event": event});
        event(&mut talk, stream(json!({"type": "content_block_start", "content_block": {"type": "text"}})));
        let said = event(&mut talk, stream(json!({"type": "content_block_delta", "delta": {"text": "Hi"}})));
        assert_eq!(said["changes"], json!([{"at": 0, "more": "Hi"}]));
    }

    #[test]
    fn the_list_under_a_slash_counts_as_the_app_does() {
        let mut talk = Talk::default();
        // The emoji is two units for the app and four bytes here.
        let said = talk.call(&json!({"do": "typing", "text": "😀 /pl", "cursor": 6}));
        assert_eq!((&said["from"], &said["to"]), (&json!(3), &json!(6)));
        let said = talk.call(&json!({"do": "typing", "text": "ask @K1", "cursor": 7}));
        assert_eq!((&said["session"], &said["from"], &said["to"]), (&json!("K1"), &json!(4), &json!(7)));
        let said = talk.call(&json!({"do": "typing", "text": "/effort h", "cursor": 9}));
        assert_eq!(said["list"][0]["name"], "high");
        assert_eq!(talk.call(&json!({"do": "typing", "text": "/effort h", "cursor": 9, "answer": true}))["list"], json!([]));
        let said = talk.call(&json!({"do": "typing", "text": "ask @K1", "cursor": 7, "answer": true}));
        assert_eq!(said["session"], "K1", "another session is named in an answer too");
        let named = |name: &str| commands::Command { name: name.into(), description: String::new(), hint: String::new(), own: false };
        talk.talk.commands = vec![named("run"), named("k0-done")];
        talk.call(&json!({"do": "history", "lines": [], "recent": ["k0-done"]}));
        let said = talk.call(&json!({"do": "typing", "text": "/", "cursor": 1}));
        assert_eq!((&said["list"][0]["name"], &said["list"][1]["name"], &said["first"]), (&json!("k0-done"), &json!("run"), &json!(1)));
    }

    #[test]
    fn the_five_c_functions() {
        let ask = br#"{"do":"quote","text":"Say go","number":"2."}"#;
        unsafe {
            let talk = k0_open();
            let room = k0_room(ask.len());
            std::ptr::copy_nonoverlapping(ask.as_ptr(), room, ask.len());
            let said = k0_call(talk, room, ask.len());
            let len = u32::from_le_bytes(*said.cast::<[u8; 4]>()) as usize;
            let text = std::str::from_utf8(std::slice::from_raw_parts(said.add(4), len)).unwrap().to_string();
            k0_free(said);
            k0_close(talk);
            assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["text"].as_str().unwrap().trim(), "> 2. Say go");
        }
    }
}

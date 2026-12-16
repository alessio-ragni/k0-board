//! What an app connected to k0 does to a session whose Claude runs in k0, and what it hears back.
//!
//! The same few words go both ways. An app sends an [`Op`] to k0 (`/api/session/:id/send`); k0
//! carries it out on the tab that holds the session, and every listener hears it back as an
//! event, with every line Claude prints. A listener never runs anything: [`mirror`] puts what it
//! hears into its own copy of the conversation, so every app shows the same one.

use base64::Engine as _;
use serde_json::{Value, json};

use crate::commands::Command;
use crate::conversation::{Change, Conversation};
use crate::wire::{Mode, Picture};

/// How long a listener waits for a word from k0, which beats every 15 seconds, before it takes k0
/// for gone.
pub const QUIET: std::time::Duration = std::time::Duration::from_secs(40);

/// One thing done to a session.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Say { text: String, pictures: Vec<Picture> },
    /// From another session, already written as Claude reads it (`between`). Not the person's: it
    /// waits while a card is open, and is never the answer to one. Heard back as a `Say`.
    Hear { text: String },
    Answer { id: String, answers: Vec<(String, String)> },
    Approve { id: String, remember: bool },
    Reject { id: String, why: String },
    ApprovePlan { id: String, then: Mode },
    Stop,
    Mode(Mode),
    Model(String),
    Effort(String),
}

impl Op {
    pub fn to_json(&self) -> Value {
        match self {
            Op::Say { text, pictures } => json!({
                "op": "say",
                "text": text,
                "pictures": pictures.iter().map(|p| json!({
                    "media_type": p.media_type,
                    "data": base64::engine::general_purpose::STANDARD.encode(&p.bytes),
                })).collect::<Vec<_>>(),
            }),
            Op::Hear { text } => json!({"op": "hear", "text": text}),
            Op::Answer { id, answers } => json!({
                "op": "answer", "id": id,
                "answers": answers.iter().map(|(q, a)| json!([q, a])).collect::<Vec<_>>(),
            }),
            Op::Approve { id, remember } => json!({"op": "approve", "id": id, "remember": remember}),
            Op::Reject { id, why } => json!({"op": "reject", "id": id, "why": why}),
            Op::ApprovePlan { id, then } => json!({"op": "approve_plan", "id": id, "then": then.flag()}),
            Op::Stop => json!({"op": "stop"}),
            Op::Mode(mode) => json!({"op": "mode", "mode": mode.flag()}),
            Op::Model(model) => json!({"op": "model", "model": model}),
            Op::Effort(effort) => json!({"op": "effort", "effort": effort}),
        }
    }

    pub fn from_json(v: &Value) -> Option<Op> {
        let s = |k: &str| v[k].as_str().map(str::to_string);
        Some(match v["op"].as_str()? {
            "say" => Op::Say {
                text: s("text").unwrap_or_default(),
                pictures: v["pictures"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| {
                        Some(Picture {
                            media_type: p["media_type"].as_str()?.to_string(),
                            bytes: base64::engine::general_purpose::STANDARD.decode(p["data"].as_str()?).ok()?,
                        })
                    })
                    .collect(),
            },
            "hear" => Op::Hear { text: s("text")? },
            "answer" => Op::Answer {
                id: s("id")?,
                answers: v["answers"]
                    .as_array()?
                    .iter()
                    .filter_map(|p| Some((p[0].as_str()?.to_string(), p[1].as_str()?.to_string())))
                    .collect(),
            },
            "approve" => Op::Approve { id: s("id")?, remember: v["remember"] == true },
            "reject" => Op::Reject { id: s("id")?, why: s("why").unwrap_or_default() },
            "approve_plan" => Op::ApprovePlan { id: s("id")?, then: Mode::parse(v["then"].as_str()?)? },
            "stop" => Op::Stop,
            "mode" => Op::Mode(Mode::parse(v["mode"].as_str()?)?),
            "model" => Op::Model(s("model")?),
            "effort" => Op::Effort(s("effort")?),
            _ => return None,
        })
    }
}

/// Where a session that is run here tells what happens to it. k0 hands one to each tab; k0 Dev,
/// which runs nothing, hands none.
pub trait Tap: Send + Sync {
    /// Whether anybody listens to this session: when not, the event is never even built.
    fn listened(&self, session: &str) -> bool;
    fn publish(&self, session: &str, event: Value);
}

/// A line Claude printed, as an event.
pub fn line(line: &Value) -> Value {
    json!({"k0": "line", "line": line})
}

/// Something done to the session, as an event.
pub fn done(op: &Op) -> Value {
    let mut op = op.to_json();
    // Pictures are heard as how many there were: the listener only shows that there were some.
    if let Some(pictures) = op.get_mut("pictures").and_then(Value::as_array_mut) {
        let n = pictures.len();
        *pictures = (0..n).map(|_| json!({})).collect();
    }
    json!({"k0": "op", "op": op})
}

/// Where Claude stands, for an app that has just connected.
pub fn phase(talk: &Conversation) -> Value {
    json!({"k0": "phase", "phase": format!("{:?}", talk.phase), "mode": talk.mode.flag(), "stopped": talk.stopped})
}

/// What can be typed after a `/` and the models there are, as the process here said when it
/// started, with the model and the effort in force: an app that connects later never heard them.
pub fn can(talk: &Conversation) -> Value {
    json!({
        "k0": "can",
        "commands": talk.commands.iter().map(|c| json!([c.name, c.description, c.hint, c.own])).collect::<Vec<_>>(),
        "models": talk.models.iter().map(|(id, name)| json!([id, name])).collect::<Vec<_>>(),
        "model": talk.model, "effort": talk.effort,
    })
}

/// Claude Code ended. `expected` when k0 itself let it go.
pub fn closed(code: Option<i32>, complaint: &str, expected: bool) -> Value {
    json!({"k0": "closed", "code": code, "complaint": complaint, "expected": expected})
}

/// What a listener does with an event: puts it into its own copy of the conversation.
pub fn mirror(talk: &mut Conversation, event: &Value) -> Vec<Change> {
    match event["k0"].as_str().unwrap_or_default() {
        "line" => talk.apply(&event["line"]),
        "phase" => {
            use crate::conversation::Phase;
            talk.phase = match event["phase"].as_str().unwrap_or_default() {
                "Starting" => Phase::Starting,
                "Working" => Phase::Working,
                "Waiting" => Phase::Waiting,
                "Idle" => Phase::Idle,
                _ => Phase::Off,
            };
            if let Some(mode) = event["mode"].as_str().and_then(Mode::parse) {
                talk.mode = mode;
            }
            talk.stopped = event["stopped"] == true;
            vec![Change::Around]
        }
        "can" => {
            let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
            let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
            talk.commands = list(&event["commands"])
                .iter()
                .map(|c| Command { name: text(&c[0]), description: text(&c[1]), hint: text(&c[2]), own: c[3] == true })
                .collect();
            talk.models = list(&event["models"]).iter().map(|m| (text(&m[0]), text(&m[1]))).collect();
            for (said, kept) in [(&event["model"], &mut talk.model), (&event["effort"], &mut talk.effort)] {
                if let Some(said) = said.as_str().filter(|t| !t.is_empty()) {
                    *kept = said.to_string();
                }
            }
            vec![Change::Around]
        }
        "closed" => {
            let code = event["code"].as_i64().map(|c| c as i32);
            talk.closed(code, event["complaint"].as_str().unwrap_or_default(), event["expected"] == true)
        }
        "op" => {
            let n = event["op"]["pictures"].as_array().map_or(0, Vec::len);
            match Op::from_json(&event["op"]) {
                Some(Op::Say { text, .. }) => vec![talk.say(&text, n), Change::Around],
                Some(Op::Answer { id, answers }) => talk.answer(&id, &answers).map(|(_, c)| c).unwrap_or_default(),
                Some(Op::Approve { id, remember }) => talk.approve(&id, remember).map(|(_, c)| c).unwrap_or_default(),
                Some(Op::Reject { id, why }) => talk.reject(&id, &why).map(|(_, c)| c).unwrap_or_default(),
                Some(Op::ApprovePlan { id, then }) => {
                    let mut out = talk.approve(&id, false).map(|(_, c)| c).unwrap_or_default();
                    talk.mode = then;
                    out.push(Change::Around);
                    out
                }
                Some(Op::Mode(mode)) => {
                    talk.mode = mode;
                    vec![Change::Around]
                }
                Some(Op::Model(model)) => {
                    talk.model = model;
                    talk.forget_window();
                    vec![Change::Around]
                }
                Some(Op::Effort(effort)) => {
                    talk.effort = effort;
                    vec![Change::Around]
                }
                Some(Op::Hear { .. } | Op::Stop) | None => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_op_goes_and_comes_back_the_same() {
        let all = [
            Op::Say {
                text: "hi".into(),
                pictures: vec![Picture { media_type: "image/png".into(), bytes: vec![1, 2, 3] }],
            },
            Op::Hear { text: "from another".into() },
            Op::Answer { id: "r1".into(), answers: vec![("Q?".into(), "A".into())] },
            Op::Approve { id: "r2".into(), remember: true },
            Op::Reject { id: "r3".into(), why: "no".into() },
            Op::ApprovePlan { id: "r4".into(), then: Mode::Edits },
            Op::Stop,
            Op::Mode(Mode::Free),
            Op::Model("claude-opus-5-5".into()),
            Op::Effort("high".into()),
        ];
        for op in all {
            assert_eq!(Op::from_json(&op.to_json()), Some(op.clone()), "{op:?}");
        }
        assert_eq!(Op::from_json(&json!({"op": "format_disk"})), None);
    }

    #[test]
    fn a_listener_sees_what_was_said_and_what_claude_printed() {
        let mut talk = Conversation::new(Mode::Plan);
        let said = done(&Op::Say { text: "hello".into(), pictures: vec![] });
        assert!(!mirror(&mut talk, &said).is_empty());
        assert!(matches!(talk.items.last(), Some(crate::conversation::Item::You { text, .. }) if text == "hello"));
        mirror(&mut talk, &done(&Op::Mode(Mode::Ask)));
        assert_eq!(talk.mode, Mode::Ask);
        mirror(&mut talk, &closed(Some(0), "", true));
        assert_eq!(talk.phase, crate::conversation::Phase::Off);
        assert!(!talk.stopped, "put to sleep by k0");
        mirror(&mut talk, &said);
        mirror(&mut talk, &closed(Some(143), "", false));
        assert!(talk.stopped, "killed at work");
        let mut late = Conversation::new(Mode::Plan);
        mirror(&mut late, &phase(&talk));
        assert!(late.stopped, "and one that connects later is told");
    }

    #[test]
    fn a_listener_learns_what_can_be_typed() {
        let mut here = Conversation::new(Mode::Plan);
        here.commands = crate::commands::own();
        here.models = vec![("opus".into(), "Opus".into())];
        here.effort = "high".into();
        let mut there = Conversation::new(Mode::Ask);
        mirror(&mut there, &can(&here));
        assert_eq!((there.commands, there.models, there.effort), (here.commands, here.models, here.effort));
    }

    #[test]
    fn pictures_are_heard_as_a_count() {
        let op = Op::Say {
            text: "look".into(),
            pictures: vec![Picture { media_type: "image/png".into(), bytes: vec![9; 100] }],
        };
        let event = done(&op);
        assert_eq!(event["op"]["pictures"], json!([{}]));
    }
}

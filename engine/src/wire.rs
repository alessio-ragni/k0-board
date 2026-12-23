//! The lines `claude -p --input-format stream-json` reads.
//!
//! One JSON object per line, both ways. The user messages are documented; the `control_*` ones —
//! answering a permission, interrupting, changing mode — are what Anthropic's own SDK sends and are
//! not, so they are all built in this file and nowhere else.

use base64::Engine as _;
use serde_json::{Map, Value, json};

/// A picture pasted into the message box.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub media_type: String,
    pub bytes: Vec<u8>,
}

/// How a picture is named in the text it was pasted into: `[Image 1]` for the first.
pub fn picture_mark(n: usize) -> String {
    format!("[Image {n}]")
}

/// The same in an answer to a card, which is words only: the picture is a file, and the words say
/// where.
pub fn picture_file(n: usize, path: &str) -> String {
    format!("[Image {n}: {path}]")
}

/// A text as a person reads it, its pictures by their number and not by where they are.
pub fn without_picture_files(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("[Image ") {
        let (before, mark) = rest.split_at(at);
        out.push_str(before);
        let digits = mark["[Image ".len()..].bytes().take_while(u8::is_ascii_digit).count();
        let after = &mark["[Image ".len() + digits..];
        match after.strip_prefix(": ").and_then(|path| path.split_once(']')).filter(|_| digits > 0) {
            Some((_, more)) => {
                out.push_str(&mark[.."[Image ".len() + digits]);
                out.push(']');
                rest = more;
            }
            None => {
                out.push_str("[Image ");
                rest = &mark["[Image ".len()..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text and its pictures in the order they were written: each `[Image n]` is followed by the
/// picture it names, so Claude reads the words after it as being about that picture. A picture
/// the text does not name goes before the text, as it always did.
pub fn user_message(text: &str, pictures: &[Picture]) -> Value {
    let content = if pictures.is_empty() {
        json!(text)
    } else {
        let image = |p: &Picture| {
            let data = base64::engine::general_purpose::STANDARD.encode(&p.bytes);
            json!({ "type": "image", "source": { "type": "base64", "media_type": p.media_type, "data": data } })
        };
        let mut marks: Vec<(usize, usize, usize)> = (0..pictures.len())
            .filter_map(|ix| {
                let mark = picture_mark(ix + 1);
                text.find(&mark).map(|at| (at, at + mark.len(), ix))
            })
            .collect();
        marks.sort();
        let named: Vec<usize> = marks.iter().map(|m| m.2).collect();
        let mut blocks: Vec<Value> =
            pictures.iter().enumerate().filter(|(ix, _)| !named.contains(ix)).map(|(_, p)| image(p)).collect();
        let mut from = 0;
        for (at, end, ix) in marks {
            if at < from {
                continue;
            }
            let before = &text[from..end];
            if !before.trim().is_empty() {
                blocks.push(json!({ "type": "text", "text": before }));
            }
            blocks.push(image(&pictures[ix]));
            from = end;
        }
        let rest = &text[from..];
        if !rest.trim().is_empty() {
            blocks.push(json!({ "type": "text", "text": rest }));
        }
        json!(blocks)
    };
    json!({ "type": "user", "message": { "role": "user", "content": content }, "parent_tool_use_id": null })
}

fn request(id: &str, request: Value) -> Value {
    json!({ "type": "control_request", "request_id": id, "request": request })
}

pub fn initialize(id: &str) -> Value {
    request(id, json!({ "subtype": "initialize", "hooks": {} }))
}

pub fn interrupt(id: &str) -> Value {
    request(id, json!({ "subtype": "interrupt" }))
}

pub fn set_mode(id: &str, mode: Mode) -> Value {
    request(id, json!({ "subtype": "set_permission_mode", "mode": mode.flag() }))
}

/// Another model for the turns that follow, as `/model` does. Claude Code answers with the id it
/// resolved the name to.
pub fn set_model(id: &str, model: &str) -> Value {
    request(id, json!({ "subtype": "set_model", "model": model }))
}

/// How hard Claude thinks, for this session only: the flag-settings layer, which nothing on disk
/// keeps. Measured with Claude Code 2.1.346.
pub fn set_effort(id: &str, effort: &str) -> Value {
    request(id, json!({ "subtype": "apply_flag_settings", "settings": { "effortLevel": effort } }))
}

/// The settings in force. Its `applied` part says the model and the effort really in use.
pub fn get_settings(id: &str) -> Value {
    request(id, json!({ "subtype": "get_settings" }))
}

/// How big the conversation may grow before it is summarised, as of now: `maxTokens`, and where
/// that comes from (`autocompactSource`). Measured with Claude Code 2.1.346; see
/// `probe/6-context.mjs`.
pub fn get_context(id: &str) -> Value {
    request(id, json!({ "subtype": "get_context_usage", "detail": "summary" }))
}

/// The effort levels Claude Code takes, lowest first.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

fn answer(request_id: &str, body: Value) -> Value {
    json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": request_id, "response": body }
    })
}

/// Yes, with the input as it was asked — or as the person changed it.
pub fn allow(request_id: &str, input: &Value, remember: Option<&Value>) -> Value {
    let mut body = Map::new();
    body.insert("behavior".into(), json!("allow"));
    body.insert("updatedInput".into(), input.clone());
    if let Some(rules) = remember {
        body.insert("updatedPermissions".into(), rules.clone());
    }
    answer(request_id, Value::Object(body))
}

pub fn deny(request_id: &str, why: &str) -> Value {
    let why =
        if why.trim().is_empty() { "The user said no. Stop and wait to be told what to do instead." } else { why };
    answer(request_id, json!({ "behavior": "deny", "message": why }))
}

/// A request this version does not know how to show. Saying so is what keeps Claude from waiting
/// for ever on an answer nobody was asked for.
pub fn refuse(request_id: &str, subtype: &str) -> Value {
    json!({
        "type": "control_response",
        "response": { "subtype": "error", "request_id": request_id, "error": format!("k0 does not handle {subtype}") }
    })
}

/// How much Claude may do without asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Plan,
    Ask,
    Edits,
    Free,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Plan, Mode::Ask, Mode::Edits, Mode::Free];

    pub fn flag(self) -> &'static str {
        match self {
            Mode::Plan => "plan",
            Mode::Ask => "default",
            Mode::Edits => "acceptEdits",
            Mode::Free => "bypassPermissions",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::Plan => "Plan",
            Mode::Ask => "Ask me",
            Mode::Edits => "Edits allowed",
            Mode::Free => "Don't ask",
        }
    }

    /// What the mode does, in one line, for the tooltip of its button.
    pub fn about(self) -> &'static str {
        match self {
            Mode::Plan => "Claude reads and plans, and changes nothing until you approve the plan",
            Mode::Ask => "Claude asks before every edit and every command",
            Mode::Edits => "Claude edits files without asking, and asks before running commands",
            Mode::Free => "Claude edits and runs commands without asking",
        }
    }

    pub fn parse(flag: &str) -> Option<Mode> {
        Some(match flag {
            "plan" => Mode::Plan,
            "default" | "manual" => Mode::Ask,
            "acceptEdits" => Mode::Edits,
            "bypassPermissions" => Mode::Free,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(message: &Value) -> Vec<String> {
        message["message"]["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| match b["type"].as_str().unwrap() {
                "text" => format!("t:{}", b["text"].as_str().unwrap()),
                _ => format!("i:{}", b["source"]["data"].as_str().unwrap()),
            })
            .collect()
    }

    #[test]
    fn a_picture_of_an_answer_is_read_by_its_number() {
        let said = format!("{} and {}, not [Image x]", picture_file(1, "/a/b.png"), picture_file(12, "C:\\k0\\c.png"));
        assert_eq!(said, "[Image 1: /a/b.png] and [Image 12: C:\\k0\\c.png], not [Image x]");
        assert_eq!(without_picture_files(&said), "[Image 1] and [Image 12], not [Image x]");
        assert_eq!(without_picture_files("as it is [Image 1] è [Image"), "as it is [Image 1] è [Image");
    }

    #[test]
    fn a_picture_comes_where_it_was_pasted() {
        let p = |b: u8| Picture { media_type: "image/png".into(), bytes: vec![b] };
        let b64 = |b: u8| base64::engine::general_purpose::STANDARD.encode([b]);
        let (one, two) = (b64(1), b64(2));
        let m = user_message("see [Image 2] this, then [Image 1] that", &[p(1), p(2)]);
        let want = ["t:see [Image 2]".to_string(), format!("i:{two}"), "t: this, then [Image 1]".into(), format!("i:{one}"), "t: that".into()];
        assert_eq!(kinds(&m), want);
        // Not named in the text: before it, as before.
        assert_eq!(kinds(&user_message("hello", &[p(1)])), vec![format!("i:{one}"), "t:hello".into()]);
        assert_eq!(user_message("plain", &[])["message"]["content"], json!("plain"));
    }
}

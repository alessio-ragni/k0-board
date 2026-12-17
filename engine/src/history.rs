//! What was said before this window was opened.
//!
//! Claude Code writes every conversation down, whoever is driving it, and this reads that file back.
//! It only ever reads. The format belongs to Claude Code and can change without notice, so a line
//! that makes no sense is skipped: at worst the past is missing, and the conversation still goes on.

use std::collections::HashSet;
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::conversation::{Conversation, Item, Phase, ToolState};

/// The end of a long conversation is the part anybody reads. Some of these files pass 200 MB.
const TAIL: u64 = 6 * 1024 * 1024;

pub fn transcript(claude_home: &Path, session_id: &str) -> Option<PathBuf> {
    let name = format!("{session_id}.jsonl");
    std::fs::read_dir(claude_home.join("projects"))
        .ok()?
        .flatten()
        .map(|dir| dir.path().join(&name))
        .find(|path| path.is_file())
}

/// Puts the past into the conversation. Says whether some of it was left out for length.
pub fn load(path: &Path, talk: &mut Conversation) -> std::io::Result<bool> {
    load_seen(path, talk).map(|(cut, _)| cut)
}

/// The same, and the ids of the lines read: what an app listening to k0 already has, so a line
/// that arrives live as well is not shown twice.
pub fn load_seen(path: &Path, talk: &mut Conversation) -> std::io::Result<(bool, HashSet<String>)> {
    let (lines, cut) = tail(path, TAIL)?;
    Ok((cut, replay(&lines, talk)))
}

/// The last `most` bytes of a conversation, a line each, and whether something was left out.
pub fn tail(path: &Path, most: u64) -> std::io::Result<(Vec<Value>, bool)> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let cut = size > most;
    if cut {
        file.seek(SeekFrom::Start(size - most))?;
    }
    let mut bytes = Vec::with_capacity(size.min(most) as usize);
    file.read_to_end(&mut bytes)?;
    // Cut anywhere, the first line is half a line.
    let lines = bytes.split(|b| *b == b'\n').skip(usize::from(cut));
    Ok((lines.filter_map(|line| serde_json::from_slice(line).ok()).collect(), cut))
}

/// Puts lines already read into the conversation: the part an app with no disk of k0's to read
/// shares with the window. Says the ids of the lines.
pub fn replay(lines: &[Value], talk: &mut Conversation) -> HashSet<String> {
    let mut seen = HashSet::new();
    for line in lines {
        if let Some(id) = line["uuid"].as_str() {
            seen.insert(id.to_string());
        }
        remember(line, talk);
    }
    // Whatever was running when the file ends is not running now.
    for item in &mut talk.items {
        if let Item::Tool { state: state @ ToolState::Running, .. } = item {
            *state = ToolState::Failed;
        }
    }
    talk.phase = Phase::Off;
    talk.has_timers = false;
    seen
}

/// How much of what a tool said travels to an app over the network.
const SAID: usize = 1500;

/// A line as it travels to an app that cannot read the disk: only what `replay` looks at, with
/// long outputs cut and pictures left out. `None` for a line `replay` would skip.
pub fn slim(line: &Value) -> Option<Value> {
    let kind = line["type"].as_str()?;
    if !matches!(kind, "assistant" | "user") || line["isSidechain"] == true || line["isMeta"] == true {
        return None;
    }
    let content = match &line["message"]["content"] {
        Value::Array(blocks) => Value::Array(blocks.iter().filter_map(slim_block).collect()),
        other => other.clone(),
    };
    let mut out = json!({"type": kind, "message": {"content": content}});
    for key in ["uuid", "permissionMode", "effort"] {
        if !line[key].is_null() {
            out[key] = line[key].clone();
        }
    }
    if !line["message"]["usage"].is_null() {
        out["message"]["usage"] = line["message"]["usage"].clone();
    }
    Some(out)
}

fn slim_block(block: &Value) -> Option<Value> {
    match block["type"].as_str()? {
        "text" => Some(json!({"type": "text", "text": block["text"]})),
        // Counted, never sent.
        "image" => Some(json!({"type": "image"})),
        "tool_use" => {
            let name = block["name"].as_str().unwrap_or_default();
            // A plan, a question and the list of tasks are shown whole; of the rest, only what it was pointed at.
            let whole = matches!(name, "AskUserQuestion" | "ExitPlanMode" | "TaskCreate" | "TaskUpdate" | "TodoWrite");
            let input = match &block["input"] {
                Value::Object(fields) if !whole => {
                    Value::Object(fields.iter().map(|(k, v)| (k.clone(), short(v))).collect())
                }
                other => other.clone(),
            };
            Some(json!({"type": "tool_use", "id": block["id"], "name": name, "input": input}))
        }
        "tool_result" => {
            let said = crate::conversation::plain(&block["content"]);
            let mut out = json!({"type": "tool_result", "tool_use_id": block["tool_use_id"], "content": cut_to(&said, SAID)});
            if block["is_error"] == true {
                out["is_error"] = true.into();
            }
            Some(out)
        }
        // Thinking is never shown.
        _ => None,
    }
}

fn short(value: &Value) -> Value {
    match value {
        Value::String(text) => cut_to(text, 300).into(),
        Value::Number(_) | Value::Bool(_) => value.clone(),
        _ => Value::Null,
    }
}

fn cut_to(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_string(),
    }
}

fn remember(line: &Value, talk: &mut Conversation) {
    if line["isSidechain"] == true || line["isMeta"] == true {
        return;
    }
    if let Some(mode) = line["permissionMode"].as_str().and_then(crate::wire::Mode::parse) {
        talk.mode = mode;
    }
    let content = &line["message"]["content"];
    match line["type"].as_str().unwrap_or_default() {
        "assistant" => {
            // The last answer says how full the conversation was when it was left.
            talk.read_usage(&line["message"]["usage"]);
            if let Some(effort) = line["effort"].as_str() {
                talk.effort = effort.to_string();
            }
            for block in content.as_array().into_iter().flatten() {
                if let Some(answered) = asked_before(block) {
                    talk.items.push(answered);
                }
            }
            talk.apply(line);
        }
        "user" => {
            talk.apply(line);
            let (text, pictures) = match content {
                Value::String(text) => (text.clone(), 0),
                Value::Array(blocks) => {
                    let texts: Vec<&str> =
                        blocks.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect();
                    (texts.join("\n"), blocks.iter().filter(|b| b["type"] == "image").count())
                }
                _ => return,
            };
            let text = spoken(&text);
            if !text.is_empty() || pictures > 0 {
                talk.say(&text, pictures);
            }
        }
        _ => {}
    }
}

/// A plan or a question from the past, as text: there is nobody left to answer it to.
fn asked_before(block: &Value) -> Option<Item> {
    let text = match block["name"].as_str()? {
        "ExitPlanMode" => block["input"]["plan"].as_str()?.to_string(),
        "AskUserQuestion" => block["input"]["questions"]
            .as_array()?
            .iter()
            .filter_map(|q| q["question"].as_str())
            .map(|q| format!("> {q}"))
            .collect::<Vec<_>>()
            .join("\n>\n"),
        _ => return None,
    };
    Some(Item::Claude { text, live: false })
}

/// What the person wrote, without what Claude Code wraps around it.
fn spoken(text: &str) -> String {
    if let Some(command) = between(text, "<command-name>", "</command-name>") {
        let args = between(text, "<command-args>", "</command-args>").unwrap_or_default();
        return format!("{} {}", command.trim(), args.trim()).trim().to_string();
    }
    let text = text.trim();
    if text.starts_with('<') && !text.starts_with("<pasted_content") && !crate::between::is_from(text) { String::new() } else { text.to_string() }
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    Some(&text[start..start + text[start..].find(close)?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::Mode;

    fn lines() -> Vec<Value> {
        let long = "x".repeat(SAID * 3);
        vec![
            json!({"type": "user", "uuid": "u1", "permissionMode": "plan", "message": {"role": "user", "content": "look at this"}}),
            json!({"type": "assistant", "uuid": "a1", "effort": "high", "requestId": "r", "message": {"id": "m", "usage": {"input_tokens": 10},
                "content": [{"type": "thinking", "thinking": "hm"}, {"type": "text", "text": "Looking."},
                            {"type": "tool_use", "id": "t1", "name": "Read", "input": {"file_path": "/a/b.rs"}}]}}),
            json!({"type": "user", "uuid": "u2", "toolUseResult": {"big": long}, "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "text", "text": long}]}]}}),
            json!({"type": "assistant", "uuid": "a2", "message": {"content": [
                {"type": "tool_use", "id": "t2", "name": "ExitPlanMode", "input": {"plan": "# The plan"}}]}}),
            json!({"type": "user", "isSidechain": true, "message": {"content": "an agent's"}}),
            json!({"type": "file-history-snapshot"}),
        ]
    }

    /// A message from another session and one with k0's note are the same read back as when they came.
    #[test]
    fn what_sessions_said_to_each_other_is_kept() {
        let a = crate::between::Peer { id: "a".into(), name: "K1-Ask".into(), cwd: "/r".into(), story: None };
        let from = crate::between::message(&a, "Which port?", "ask @K2", true, 9);
        let mine = format!("ask @K1-Ask{}", crate::between::note(&[a]));
        let lines = [json!({"type": "user", "message": {"content": from}}), json!({"type": "user", "message": {"content": mine}})];
        let mut talk = Conversation::new(Mode::Ask);
        replay(&lines, &mut talk);
        assert_eq!(talk.items, [
            Item::Session { name: "K1-Ask".into(), text: "Which port?".into() },
            Item::You { text: "ask @K1-Ask".into(), pictures: 0 },
        ]);
    }

    /// What an app draws from the slim lines is what the window draws from the file.
    #[test]
    fn slim_lines_tell_the_same_conversation() {
        let (mut whole, mut slimmed) = (Conversation::new(Mode::Ask), Conversation::new(Mode::Ask));
        let seen = replay(&lines(), &mut whole);
        let thin: Vec<Value> = lines().iter().filter_map(slim).collect();
        assert_eq!(thin.len(), 4, "what is never shown does not travel");
        replay(&thin, &mut slimmed);
        assert!(seen.contains("a2"));
        assert_eq!((whole.mode, &whole.effort, whole.context_used), (slimmed.mode, &slimmed.effort, slimmed.context_used));
        assert_eq!(whole.items.len(), slimmed.items.len());
        for (a, b) in whole.items.iter().zip(&slimmed.items) {
            match (a, b) {
                (Item::Tool { name, about, state, .. }, Item::Tool { name: n, about: a, state: s, output, .. }) => {
                    assert_eq!((name, about, state), (n, a, s));
                    assert!(output.chars().count() <= SAID + 1, "a long output is cut");
                }
                _ => assert_eq!(a, b),
            }
        }
    }
}

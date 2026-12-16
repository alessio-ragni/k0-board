//! What was said before this window was opened.
//!
//! Claude Code writes every conversation down, whoever is driving it, and this reads that file back.
//! It only ever reads. The format belongs to Claude Code and can change without notice, so a line
//! that makes no sense is skipped: at worst the past is missing, and the conversation still goes on.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::Value;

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
pub fn load_seen(path: &Path, talk: &mut Conversation) -> std::io::Result<(bool, std::collections::HashSet<String>)> {
    let mut seen = std::collections::HashSet::new();
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let cut = size > TAIL;
    if cut {
        file.seek(SeekFrom::Start(size - TAIL))?;
    }
    let mut bytes = Vec::with_capacity(size.min(TAIL) as usize);
    file.read_to_end(&mut bytes)?;
    // Cut anywhere, the first line is half a line.
    for line in bytes.split(|b| *b == b'\n').skip(usize::from(cut)) {
        if let Ok(line) = serde_json::from_slice::<Value>(line) {
            if let Some(id) = line["uuid"].as_str() {
                seen.insert(id.to_string());
            }
            remember(&line, talk);
        }
    }
    // Whatever was running when the file ends is not running now.
    for item in &mut talk.items {
        if let Item::Tool { state: state @ ToolState::Running, .. } = item {
            *state = ToolState::Failed;
        }
    }
    talk.phase = Phase::Off;
    talk.has_timers = false;
    Ok((cut, seen))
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
    if text.starts_with('<') && !text.starts_with("<pasted_content") { String::new() } else { text.to_string() }
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    Some(&text[start..start + text[start..].find(close)?])
}

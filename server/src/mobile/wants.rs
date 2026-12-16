//! What a session wants from the person, in one line: the question it asked, the plan it wrote, the
//! command it would run, or the end of what it last said. Read off the conversation on disk; no
//! Claude is asked for it.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use k0_engine::conversation::{self, Conversation};
use k0_engine::{history, wire::Mode};
use serde_json::Value;

/// Only the end is looked at: what it wants now is in the last turn.
const TAIL: u64 = 384 * 1024;
const LONG: usize = 180;

#[derive(Default)]
pub struct Wants {
    /// By transcript: how long the file was, the status it was read for, and what came of it.
    known: Mutex<HashMap<String, (u64, String, String)>>,
}

impl Wants {
    /// `status` is the board's word: `ASK`, `PLANNED`, `IDLE`, `WORKING`, `PLANNING`.
    pub fn of(&self, transcript: &Path, status: &str) -> String {
        let key = transcript.to_string_lossy().into_owned();
        let size = std::fs::metadata(transcript).map_or(0, |m| m.len());
        if let Some((was, for_, said)) = self.known.lock().unwrap().get(&key)
            && (*was, for_.as_str()) == (size, status)
        {
            return said.clone();
        }
        let said = history::tail(transcript, TAIL).map(|(lines, _)| wants(&lines, status)).unwrap_or_default();
        self.known.lock().unwrap().insert(key, (size, status.to_string(), said.clone()));
        said
    }
}

pub fn wants(lines: &[Value], status: &str) -> String {
    if matches!(status, "WORKING" | "PLANNING") {
        let mut talk = Conversation::new(Mode::Ask);
        history::replay(lines, &mut talk);
        // What it set itself to do says more than the file it is reading.
        let task = talk.tasks.iter().find(|t| t.state == conversation::TaskState::Doing);
        return match task {
            Some(t) => cut(if t.doing.is_empty() { &t.subject } else { &t.doing }),
            None => cut(&talk.activity.said()),
        };
    }
    // What was asked and not yet answered, in the order it was asked, and the last words.
    let mut open: Vec<(&str, &str, &Value)> = Vec::new();
    let mut last = "";
    for line in lines.iter().filter(|l| l["isSidechain"] != true) {
        for block in line["message"]["content"].as_array().into_iter().flatten() {
            match block["type"].as_str().unwrap_or_default() {
                "tool_use" => open.push((
                    block["id"].as_str().unwrap_or_default(),
                    block["name"].as_str().unwrap_or_default(),
                    &block["input"],
                )),
                "tool_result" => open.retain(|(id, ..)| Some(*id) != block["tool_use_id"].as_str()),
                "text" if line["type"] == "assistant" => last = block["text"].as_str().unwrap_or(last),
                _ => {}
            }
        }
    }
    let asked = |name: &str| open.iter().rev().find(|(_, n, _)| *n == name).map(|(.., input)| *input);
    if let Some(input) = asked("AskUserQuestion") {
        let questions = input["questions"].as_array().map_or(&[][..], Vec::as_slice);
        let first = cut(questions.first().and_then(|q| q["question"].as_str()).unwrap_or("It has a question."));
        return match questions.len() {
            0 | 1 => first,
            n => format!("{first} ({n} questions)"),
        };
    }
    if let Some(input) = asked("ExitPlanMode") {
        let title = input["plan"].as_str().unwrap_or_default().lines().map(bare).find(|l| !l.is_empty()).unwrap_or_default();
        return if title.is_empty() { "Its plan is ready.".into() } else { cut(&format!("Its plan is ready: {title}")) };
    }
    if matches!(status, "ASK" | "PLANNED")
        && let Some((_, name, input)) = open.last()
    {
        let about = conversation::about(name, input);
        return cut(&if about.is_empty() { format!("Wants to use {name}.") } else { format!("Wants to use {name}: {about}") });
    }
    ending(last)
}

/// The end of an answer: its last question if it closes on one, or its last line.
fn ending(text: &str) -> String {
    let lines: Vec<String> = text.lines().map(bare).filter(|l| !l.is_empty()).collect();
    let near = &lines[lines.len().saturating_sub(4)..];
    cut(near.iter().rev().find(|l| l.ends_with('?')).or(lines.last()).map_or("", String::as_str))
}

/// A line without the marks of Markdown, its number or its bullet.
fn bare(line: &str) -> String {
    let line = line.trim().trim_start_matches(['#', '>', '-', '*', '+', ' ', '|']);
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let line = match line[digits..].strip_prefix(['.', ')']) {
        Some(rest) if digits > 0 => rest,
        _ => line,
    };
    if line.chars().all(|c| matches!(c, '-' | '|' | ':' | ' ' | '`' | '=')) {
        return String::new();
    }
    // [words](address) → words
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        let (before, after) = (&rest[..at], &rest[at + 2..]);
        let Some(end) = after.find(')') else { break };
        match before.rfind('[') {
            Some(open) => out.push_str(&format!("{}{}", &before[..open], &before[open + 1..])),
            None => out.push_str(before),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out.replace("**", "").replace("__", "").replace('`', "").trim().to_string()
}

fn cut(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(LONG) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn said(blocks: Value) -> Value {
        json!({"type": "assistant", "message": {"content": blocks}})
    }
    fn used(id: &str, name: &str, input: Value) -> Value {
        said(json!([{"type": "tool_use", "id": id, "name": name, "input": input}]))
    }

    #[test]
    fn a_question_a_plan_and_a_permission() {
        let ask = used("1", "AskUserQuestion", json!({"questions": [{"question": "Which one?"}, {"question": "And?"}]}));
        assert_eq!(wants(&[ask.clone()], "ASK"), "Which one? (2 questions)");
        let answered = json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "1"}]}});
        let plan = used("2", "ExitPlanMode", json!({"plan": "\n# Piano — **Refunds**\n\nText"}));
        assert_eq!(wants(&[ask, answered, plan], "PLANNED"), "Its plan is ready: Piano — Refunds");
        let run = used("3", "Bash", json!({"command": "cargo test"}));
        assert_eq!(wants(&[run], "ASK"), "Wants to use Bash: cargo test");
    }

    #[test]
    fn your_turn_is_the_end_of_the_answer() {
        let text = |t: &str| vec![said(json!([{"type": "text", "text": t}]))];
        assert_eq!(wants(&text("Done.\n\n**What's left**\n\n3. Open [the page](http://x) and say `go`.\n"), "IDLE"), "Open the page and say go.");
        assert_eq!(wants(&text("Shall I publish it?\n\nIt takes a minute."), "IDLE"), "Shall I publish it?");
        assert_eq!(wants(&[], "IDLE"), "");
        assert!(wants(&text(&"word ".repeat(200)), "IDLE").chars().count() <= LONG + 1);
    }

    #[test]
    fn at_work_it_is_what_it_is_doing() {
        assert_eq!(wants(&[used("1", "Read", json!({"file_path": "/a/b/main.rs"}))], "WORKING"), "Reading main.rs");
    }
}

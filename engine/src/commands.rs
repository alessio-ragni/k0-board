//! What can be typed after a `/`, wherever in the message it is.
//!
//! Claude Code answers the first message of every process with the commands it accepts there,
//! each with a line saying what it does: the skills, and the built-in commands that work without
//! a terminal. Everything else — `/help`, `/login`, `/resume` and the rest of the interactive
//! ones — it answers with "isn't available in this environment". Three of those K0 Desk does
//! itself, and they are added to the list here.

use std::ops::Range;

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub name: String,
    pub description: String,
    /// What goes after the name, as Claude Code words it: `[brief]`, `<name>`.
    pub hint: String,
    /// Done by K0 Desk, not sent to Claude.
    pub own: bool,
}

/// The ones K0 Desk does itself, because Claude Code without a terminal cannot.
pub fn own() -> Vec<Command> {
    let one = |name: &str, description: &str| Command {
        name: name.into(),
        description: description.into(),
        hint: String::new(),
        own: true,
    };
    vec![
        one("login", "Sign in to Claude again, in a terminal window. The sessions here follow."),
        one("resume", "Another conversation: the list of stories and conversations."),
        one("exit", "Close this window. The conversation is kept."),
        one("terminal", "Go on in a terminal: closes this tab, the conversation goes with it."),
        one("plan", "Plan first: Plan mode, and what follows is what to plan."),
    ]
}

/// The list in the answer to `initialize`.
pub fn from_initialize(response: &Value) -> Vec<Command> {
    response["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let name = c["name"].as_str()?.to_string();
            // Claude Code's own bookkeeping, never meant to be typed.
            if name.starts_with("__") {
                return None;
            }
            let ending = c["descriptionEnding"].as_str().unwrap_or_default();
            let description = c["description"].as_str().unwrap_or_default();
            let description = description.strip_suffix(ending).unwrap_or(description).trim().to_string();
            Some(Command { name, description, hint: c["argumentHint"].as_str().unwrap_or_default().into(), own: false })
        })
        .collect()
}

/// The models `/model` takes, as `(value, what it is)`.
pub fn models(response: &Value) -> Vec<(String, String)> {
    response["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let value = m["value"].as_str()?.to_string();
            let name = m["displayName"].as_str().map(str::to_string).unwrap_or_else(|| value.clone());
            let about = m["description"].as_str().unwrap_or_default();
            Some((value, if about.is_empty() { name.to_string() } else { format!("{name} · {about}") }))
        })
        .collect()
}

/// The commands that fit what was typed after the `/`: those starting with it first, then those
/// containing it anywhere, a skill's plugin prefix included. Empty query, everything.
pub fn matching<'a>(all: &'a [Command], typed: &str) -> Vec<&'a Command> {
    let typed = typed.to_lowercase();
    let mut starts: Vec<&Command> = Vec::new();
    let mut inside: Vec<&Command> = Vec::new();
    for c in all {
        let name = c.name.to_lowercase();
        let short = name.rsplit(':').next().unwrap_or(&name);
        if name.starts_with(&typed) || short.starts_with(&typed) {
            starts.push(c);
        } else if name.contains(&typed) {
            inside.push(c);
        }
    }
    starts.sort_by_key(|c| (c.name.contains(':'), c.name.len()));
    starts.extend(inside);
    starts
}

/// What a list is offered for: the command being typed, or the model after `/model `.
#[derive(Clone, Debug, PartialEq)]
pub enum Typing {
    Command(String),
    Model(String),
}

/// What is being typed, and where in the text it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Typed {
    pub what: Typing,
    /// The bytes a line picked from the list takes the place of.
    pub range: Range<usize>,
    /// Nothing is written before it: here alone Claude Code — and k0 — run a command as such.
    pub leads: bool,
    /// It is the whole message.
    pub alone: bool,
}

/// What is being typed where the cursor is, at the start of the message or in the middle of it.
/// A command is a `/` that begins a word, up to the cursor: `15/12`, `and/or` and a path are not.
/// None once the word is over.
pub fn typing(text: &str, cursor: usize) -> Option<Typed> {
    let (before, after) = (text.get(..cursor)?, text.get(cursor..)?);
    if after.is_empty()
        && let Some(model) = before.strip_prefix("/model ")
        && !model.contains(char::is_whitespace)
    {
        return Some(Typed { what: Typing::Model(model.into()), range: 0..cursor, leads: true, alone: true });
    }
    // Inside a word, or with the rest of a path after it, nothing is being finished.
    if after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '/')) {
        return None;
    }
    let opens = |c: char| c.is_whitespace() || matches!(c, '(' | '[' | '{' | '"' | '\'' | '`' | '«' | '“' | '‘');
    let start = before.char_indices().rev().find(|(_, c)| opens(*c)).map_or(0, |(i, c)| i + c.len_utf8());
    let name = before[start..].strip_prefix('/').filter(|n| !n.contains('/'))?;
    // `@` names nothing here: no list of files opens under it.
    let leads = before[..start].trim().is_empty();
    Some(Typed {
        what: Typing::Command(name.to_string()),
        range: start..cursor,
        leads,
        alone: leads && after.trim().is_empty(),
    })
}

/// The files of a folder worth naming: what git tracks, or — outside a repository — a shallow
/// look, so a home folder is never walked whole.
pub fn files(cwd: &std::path::Path) -> Vec<String> {
    let mut git = std::process::Command::new("git");
    git.args(["ls-files", "--cached", "--others", "--exclude-standard"]).current_dir(cwd);
    crate::launch::quiet(&mut git);
    if let Ok(out) = git.output()
        && out.status.success()
    {
        return String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).take(20000).collect();
    }
    let mut found = Vec::new();
    walk(cwd, cwd, 0, &mut found);
    found
}

fn walk(root: &std::path::Path, dir: &std::path::Path, depth: usize, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "node_modules" || name == "target" || found.len() >= 2000 {
            continue;
        }
        if path.is_dir() {
            if depth < 3 {
                walk(root, &path, depth + 1, found);
            }
        } else if let Ok(rel) = path.strip_prefix(root) {
            found.push(rel.to_string_lossy().into_owned());
        }
    }
}

/// The files that fit: the name starting with it first, then the path containing it.
pub fn matching_files<'a>(all: &'a [String], typed: &str) -> Vec<&'a String> {
    let typed = typed.to_lowercase();
    let mut starts = Vec::new();
    let mut inside = Vec::new();
    for f in all {
        let lower = f.to_lowercase();
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        if name.starts_with(&typed) {
            starts.push(f);
        } else if lower.contains(&typed) {
            inside.push(f);
        }
        if starts.len() >= 50 {
            break;
        }
    }
    starts.sort_by_key(|f| f.len());
    starts.extend(inside);
    starts.truncate(50);
    starts
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_list_comes_from_claude() {
        let answer = json!({ "commands": [
            { "name": "k0-work", "description": "Does the work (user)", "descriptionEnding": " (user)", "argumentHint": "[K42]" },
            { "name": "__remote-workflow", "description": "" },
            { "name": "compact", "description": "Summarise", "argumentHint": "" },
        ], "models": [{ "value": "opus", "displayName": "Opus 5.5", "description": "Everyday" }] });
        let all = from_initialize(&answer);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].description, "Does the work");
        assert_eq!(all[0].hint, "[K42]");
        assert_eq!(models(&answer), vec![("opus".to_string(), "Opus 5.5 · Everyday".to_string())]);
    }

    #[test]
    fn what_was_typed_picks() {
        let all: Vec<Command> = ["k0-work", "k0-verify", "compact", "claude-seo:seo-audit", "work-isolated"]
            .iter()
            .map(|n| Command { name: n.to_string(), description: String::new(), hint: String::new(), own: false })
            .collect();
        let names = |q: &str| matching(&all, q).iter().map(|c| c.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("k0"), ["k0-work", "k0-verify"]);
        assert_eq!(names("work"), ["work-isolated", "k0-work"]);
        assert_eq!(names("seo"), ["claude-seo:seo-audit"]);
        assert_eq!(names("").len(), 5);
    }

    /// What is typed at the `|`, and the word it takes the place of.
    fn at(marked: &str) -> Option<(Typing, String, bool, bool)> {
        let cursor = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        typing(&text, cursor).map(|t| (t.what, text[t.range].to_string(), t.leads, t.alone))
    }

    fn command(name: &str, leads: bool, alone: bool) -> Option<(Typing, String, bool, bool)> {
        Some((Typing::Command(name.into()), format!("/{name}"), leads, alone))
    }

    #[test]
    fn at_the_start_of_the_message() {
        assert_eq!(at("/k0|"), command("k0", true, true));
        assert_eq!(at("/|"), command("", true, true));
        assert_eq!(at("/model op|"), Some((Typing::Model("op".into()), "/model op".into(), true, true)));
        assert_eq!(at("/k0-work K42|"), None);
        assert_eq!(at("/k0| and the rest"), command("k0", true, false), "gone back to it");
    }

    #[test]
    fn in_the_middle_of_the_message() {
        assert_eq!(at("fix this with /k0|"), command("k0", false, false));
        assert_eq!(at("perché è così /|"), command("", false, false), "accents before it");
        assert_eq!(at("first line\n/ver|\nlast"), command("ver", false, false));
        assert_eq!(at("then (/k0|)"), command("k0", false, false));
        assert_eq!(at("use /k0-work| now"), command("k0-work", false, false));
        assert_eq!(at("use /model op|"), None, "a model only as a message of its own");
    }

    #[test]
    fn what_is_not_a_command() {
        for text in ["15/12|", "and/or|", "open /Users/me|", "https://k0|", "look at @src/ma|", "mail me@home|", "plain words|", "/k0-|work", "/|Users", "|"] {
            assert_eq!(at(text), None, "{text}");
        }
        assert_eq!(typing("è", 1), None, "a cursor inside a letter is nowhere");
    }

    #[test]
    fn files_by_name_first() {
        let all = vec!["src/main.rs".to_string(), "docs/main-ideas.md".into(), "src/domain.rs".into()];
        let got = matching_files(&all, "main");
        assert_eq!(got, [&all[0], &all[1], &all[2]]);
    }
}

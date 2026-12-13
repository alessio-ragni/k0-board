//! What can be typed after a `/`.
//!
//! Claude Code answers the first message of every process with the commands it accepts there,
//! each with a line saying what it does: the skills, and the built-in commands that work without
//! a terminal. Everything else — `/help`, `/login`, `/resume` and the rest of the interactive
//! ones — it answers with "isn't available in this environment". Three of those K0 Desk does
//! itself, and they are added to the list here.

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

/// The part of the box a list is offered for: the command being typed, or the model after
/// `/model `. None once the line has moved on to arguments.
#[derive(Clone, Debug, PartialEq)]
pub enum Typing {
    Command(String),
    Model(String),
    File { start: usize, typed: String },
}

pub fn typing(text: &str) -> Option<Typing> {
    if let Some(rest) = text.strip_prefix('/') {
        if !rest.contains(char::is_whitespace) {
            return Some(Typing::Command(rest.to_string()));
        }
        if let Some(model) = rest.strip_prefix("model ")
            && !model.contains(char::is_whitespace)
        {
            return Some(Typing::Model(model.to_string()));
        }
    }
    // `@` starting a word, at the end of what is written: a file is being named.
    let at = text.rfind('@')?;
    let before = text[..at].chars().last();
    let typed = &text[at + 1..];
    if before.is_none_or(char::is_whitespace) && !typed.contains(char::is_whitespace) {
        return Some(Typing::File { start: at, typed: typed.to_string() });
    }
    None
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

    #[test]
    fn where_the_cursor_is() {
        assert_eq!(typing("/k0"), Some(Typing::Command("k0".into())));
        assert_eq!(typing("/"), Some(Typing::Command(String::new())));
        assert_eq!(typing("/model op"), Some(Typing::Model("op".into())));
        assert_eq!(typing("/k0-work K42"), None);
        assert_eq!(typing("look at @src/ma"), Some(Typing::File { start: 8, typed: "src/ma".into() }));
        assert_eq!(typing("mail me@home"), None);
        assert_eq!(typing("plain words"), None);
    }

    #[test]
    fn files_by_name_first() {
        let all = vec!["src/main.rs".to_string(), "docs/main-ideas.md".into(), "src/domain.rs".into()];
        let got = matching_files(&all, "main");
        assert_eq!(got, [&all[0], &all[1], &all[2]]);
    }
}

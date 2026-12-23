//! What can be typed after a `/` or an `@`, wherever in the message it is.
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

/// How many of the most used commands the list under a bare `/` opens with.
const FIRST: usize = 5;

/// The list under a `/`. With nothing typed after it, first the commands most used in this
/// repository — `recent`, the most used first — then all the others as ever; how many are the first
/// comes with it. With even one letter typed, `matching` and nothing else.
pub fn offered<'a>(all: &'a [Command], typed: &str, recent: &[String]) -> (Vec<&'a Command>, usize) {
    let mut list = matching(all, typed);
    if !typed.is_empty() {
        return (list, 0);
    }
    let first: Vec<&Command> = recent.iter().filter_map(|name| all.iter().find(|c| c.name == *name)).take(FIRST).collect();
    list.retain(|c| !first.iter().any(|f| f.name == c.name));
    let count = first.len();
    (first.into_iter().chain(list).collect(), count)
}

/// The commands whose values k0 can list.
pub const VALUED: [&str; 3] = ["model", "effort", "autocompact"];

/// What `/autocompact` is offered with. It takes any other size from 100k up, written by hand.
pub const COMPACT_SIZES: [(&str, &str); 4] = [
    ("auto", "The size Claude Code picks for the model"),
    ("200k", "Summarises early: lighter, forgets sooner"),
    ("500k", "Half of a million-token model"),
    ("1M", "All a million-token model holds"),
];

/// `500k`, `1m`, `200000`, or `200` for 200k: a size as `/autocompact` reads it, in tokens.
pub fn size(said: &str) -> Option<u64> {
    let said = said.trim().to_lowercase();
    let (digits, times) = match said.strip_suffix('k') {
        Some(d) => (d, 1000.),
        None => match said.strip_suffix('m') {
            Some(d) => (d, 1_000_000.),
            None => (said.as_str(), 1.),
        },
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let n = digits.parse::<f64>().ok()? * times;
    let n = if times == 1. && (100. ..=1000.).contains(&n) { n * 1000. } else { n };
    (n >= 100_000.).then_some(n.round() as u64)
}

/// A message that is a command with a value: `/effort high` is `("effort", "high")`.
pub fn value_of(text: &str) -> Option<(&'static str, &str)> {
    let (name, value) = text.trim().strip_prefix('/')?.split_once(char::is_whitespace)?;
    let name = VALUED.into_iter().find(|v| *v == name)?;
    let value = value.trim();
    (!value.is_empty() && !value.contains(char::is_whitespace)).then_some((name, value))
}

/// A command put after what the box already says, which stays: one clicked in the conversation, or
/// the one a button sends. Already the last thing there, it is not written twice, and one written
/// without its story takes it.
pub fn joined(before: &str, command: &str) -> String {
    let command = command.trim();
    let name = command.split_whitespace().next().unwrap_or_default();
    let written = before.trim_end();
    let rest = [command, name].into_iter().find_map(|end| {
        let rest = written.strip_suffix(end).filter(|_| !end.is_empty())?;
        (rest.is_empty() || rest.ends_with(char::is_whitespace)).then_some(rest)
    });
    match rest.unwrap_or(before) {
        rest if rest.trim().is_empty() => command.to_string(),
        rest if rest.ends_with(char::is_whitespace) => format!("{rest}{command}"),
        rest => format!("{rest} {command}"),
    }
}

/// The k0 action a message ends with, with its story when it names one: `/k0-verify K42`.
pub fn ending(text: &str) -> Option<&str> {
    let text = text.trim_end();
    let from = |end: &str| end.rfind(char::is_whitespace).map_or(0, |at| at + end[at..].chars().next().map_or(0, char::len_utf8));
    let last = from(text);
    let is_story = text[last..].strip_prefix('K').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let start = if is_story { from(text[..last].trim_end()) } else { last };
    let action = text[start..].strip_prefix("/k0-")?.split_whitespace().next()?;
    action.bytes().all(|b| b.is_ascii_lowercase() || b == b'-').then_some(&text[start..])
}

/// Whether this message changes a setting k0 shows.
pub fn sets_something(text: &str) -> bool {
    text.trim().strip_prefix('/').and_then(|t| t.split_once(char::is_whitespace)).is_some_and(|(name, _)| VALUED.contains(&name))
}

/// The command just written, waiting for what goes after it: its hint stays in sight.
pub fn waiting_for_more<'a>(all: &'a [Command], text: &str) -> Option<&'a Command> {
    let name = text.strip_prefix('/')?.strip_suffix(' ')?;
    all.iter().find(|c| c.name == name && !c.hint.is_empty() && !VALUED.contains(&name))
}

/// What a list is offered for: the command being typed, the value after `/model `, `/effort `
/// and `/autocompact `, or the name of another session after an `@`.
#[derive(Clone, Debug, PartialEq)]
pub enum Typing {
    Command(String),
    Value { command: &'static str, typed: String },
    Session(String),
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

/// What a word can begin after.
pub(crate) fn opens(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | '[' | '{' | '"' | '\'' | '`' | '«' | '“' | '‘')
}

/// What is being typed where the cursor is, at the start of the message or in the middle of it.
/// A command is a `/` that begins a word, up to the cursor: `15/12`, `and/or` and a path are not.
/// None once the word is over.
pub fn typing(text: &str, cursor: usize) -> Option<Typed> {
    let (before, after) = (text.get(..cursor)?, text.get(cursor..)?);
    if after.is_empty()
        && let Some((name, typed)) = before.strip_prefix('/').and_then(|t| t.split_once(' '))
        && let Some(command) = VALUED.into_iter().find(|v| *v == name)
        && !typed.contains(char::is_whitespace)
    {
        return Some(Typed { what: Typing::Value { command, typed: typed.into() }, range: 0..cursor, leads: true, alone: true });
    }
    // Inside a word, or with the rest of a path after it, nothing is being finished.
    if after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '/')) {
        return None;
    }
    let start = before.char_indices().rev().find(|(_, c)| opens(*c)).map_or(0, |(i, c)| i + c.len_utf8());
    let word = &before[start..];
    let what = match word.strip_prefix('@') {
        Some(name) if name.chars().all(crate::between::in_tag) => Typing::Session(name.to_string()),
        Some(_) => return None,
        None => Typing::Command(word.strip_prefix('/').filter(|n| !n.contains('/'))?.to_string()),
    };
    let leads = before[..start].trim().is_empty();
    Some(Typed {
        what,
        range: start..cursor,
        leads,
        alone: leads && after.trim().is_empty(),
    })
}

/// A repository is listed up to here.
pub const MOST_FILES: usize = 20000;

/// The files of a folder worth naming: what git tracks, or — outside a repository — a shallow
/// look, so a home folder is never walked whole.
pub fn files(cwd: &std::path::Path) -> Vec<String> {
    let mut git = std::process::Command::new("git");
    // NUL-separated, or git writes an accented name as octal escapes between quotes.
    git.args(["ls-files", "--cached", "--others", "--exclude-standard", "-z"]).current_dir(cwd);
    crate::launch::quiet(&mut git);
    if let Ok(out) = git.output()
        && out.status.success()
    {
        return String::from_utf8_lossy(&out.stdout).split('\0').filter(|p| !p.is_empty()).map(str::to_string).take(MOST_FILES).collect();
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
            // Written as git writes them, on Windows too: whoever reads the list splits it on `/`.
            found.push(rel.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"));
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
    fn a_bare_slash_opens_on_the_most_used() {
        let all: Vec<Command> = ["run", "mcp", "k0-done", "k0-plan", "a", "b", "c", "d"]
            .iter()
            .map(|n| Command { name: n.to_string(), description: String::new(), hint: String::new(), own: false })
            .collect();
        let names = |typed: &str, recent: &[&str]| {
            let recent: Vec<String> = recent.iter().map(|r| r.to_string()).collect();
            let (list, first) = offered(&all, typed, &recent);
            (list.iter().map(|c| c.name.clone()).collect::<Vec<_>>(), first)
        };
        let (list, first) = names("", &["k0-done", "not-here", "k0-plan"]);
        assert_eq!((&list[..3], first), (&["k0-done".to_string(), "k0-plan".into(), "a".into()][..], 2));
        assert_eq!(list.len(), all.len(), "nothing twice, nothing lost");
        assert_eq!(names("", &["k0-done", "k0-plan", "a", "b", "c", "d"]).1, 5);
        assert_eq!(names("k0", &["k0-plan"]), (vec!["k0-done".to_string(), "k0-plan".into()], 0), "a letter typed: as ever");
        assert_eq!(names("", &[]).0, matching(&all, "").iter().map(|c| c.name.clone()).collect::<Vec<_>>());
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
    fn sizes_as_autocompact_reads_them() {
        for (said, tokens) in [("500k", 500_000), ("1m", 1_000_000), ("1M", 1_000_000), ("1.5m", 1_500_000), ("200000", 200_000), ("200", 200_000)] {
            assert_eq!(size(said), Some(tokens), "{said}");
        }
        for said in ["", "auto", "50k", "99", "k", "-5m", "1e9", "lots"] {
            assert_eq!(size(said), None, "{said}");
        }
    }

    #[test]
    fn a_command_goes_after_what_is_written() {
        assert_eq!(joined("", "/k0-done K4"), "/k0-done K4");
        assert_eq!(joined("it works", "/k0-done K4"), "it works /k0-done K4");
        assert_eq!(joined("/release ", "/k0-verify K4"), "/release /k0-verify K4");
        assert_eq!(joined("> 5. Publish it\n\n", "/k0-done K4"), "> 5. Publish it\n\n/k0-done K4");
        assert_eq!(joined("fine /k0-done K4 ", "/k0-done K4"), "fine /k0-done K4", "never twice");
        assert_eq!(joined("fine /k0-done ", "/k0-done K4"), "fine /k0-done K4", "its story added");
        assert_eq!(joined("see docs/k0-done", "/k0-done"), "see docs/k0-done /k0-done", "a path is not it");
    }

    #[test]
    fn the_action_a_message_ends_with() {
        assert_eq!(ending("it works\n\n/k0-verify K42 "), Some("/k0-verify K42"));
        assert_eq!(ending("fine, /k0-done"), Some("/k0-done"));
        assert_eq!(ending("/k0-plan\u{a0}K4"), Some("/k0-plan\u{a0}K4"));
        for none in ["", "K42", "look at K42", "/k0-done when it is over", "docs/k0-done", "/release"] {
            assert_eq!(ending(none), None, "{none}");
        }
    }

    #[test]
    fn a_command_and_its_value() {
        assert_eq!(value_of("/effort high"), Some(("effort", "high")));
        assert_eq!(value_of("/effort"), None);
        assert_eq!(value_of("/effort ultracode on"), None, "Claude Code's to read");
        assert_eq!(value_of("/k0-work K42"), None);
        assert!(sets_something("/effort ultracode on") && !sets_something("set /effort high"));
        let all = [Command { name: "k0-work".into(), description: String::new(), hint: "[K42]".into(), own: false }];
        assert_eq!(waiting_for_more(&all, "/k0-work ").map(|c| c.hint.as_str()), Some("[K42]"));
        assert!(waiting_for_more(&all, "/k0-work").is_none() && waiting_for_more(&all, "/k0-work K").is_none());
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
        let value = |command, typed: &str, whole: &str| Some((Typing::Value { command, typed: typed.into() }, whole.to_string(), true, true));
        assert_eq!(at("/model op|"), value("model", "op", "/model op"));
        assert_eq!(at("/effort |"), value("effort", "", "/effort "));
        assert_eq!(at("/autocompact 5|"), value("autocompact", "5", "/autocompact 5"));
        assert_eq!(at("/effort ultracode on|"), None, "more than a value");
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
    fn another_session_after_an_at() {
        let session = |name: &str, leads, alone| Some((Typing::Session(name.into()), format!("@{name}"), leads, alone));
        assert_eq!(at("@|"), session("", true, true));
        assert_eq!(at("chiedi a @K4|"), session("K4", false, false));
        assert_eq!(at("chiedi (@perché|) ora"), session("perché", false, false));
        for text in ["me@ho|", "@src/ma|", "@K42 |", "@K4|2"] {
            assert_eq!(at(text), None, "{text}");
        }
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

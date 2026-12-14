//! The conversations opened here, so they can be found again without k0.
//!
//! One small file, in one folder that can be thrown away: deleting it and the program leaves
//! nothing behind. The conversations themselves belong to Claude Code and stay where it keeps them.

use std::path::PathBuf;

use k0_engine::commands::Command;
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub struct Remembered {
    pub session_id: String,
    pub cwd: PathBuf,
    pub name: String,
    pub mode: String,
    pub story: Option<i64>,
}

const KEPT: usize = 200;

fn file() -> PathBuf {
    folder().join("conversations.json")
}

/// The one folder this program writes in.
pub fn folder() -> PathBuf {
    match std::env::var_os("K0_DESK_HOME") {
        Some(dir) => PathBuf::from(dir),
        None if cfg!(windows) => {
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(k0_engine::launch::home).join("k0-desk")
        }
        // k0 Dev keeps its own tabs and layout: k0's stay as they are.
        None if crate::dev() => k0_engine::launch::home().join(".k0-desk-dev"),
        None => k0_engine::launch::home().join(".k0-desk"),
    }
}

/// The most recent first.
pub fn all() -> Vec<Remembered> {
    let read = std::fs::read(file()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    read.iter()
        .flat_map(|v| v.as_array().into_iter().flatten())
        .map(|v| Remembered {
            session_id: text(&v["session_id"]),
            cwd: PathBuf::from(text(&v["cwd"])),
            name: text(&v["name"]),
            mode: text(&v["mode"]),
            story: v["story"].as_i64(),
        })
        .filter(|r| !r.session_id.is_empty())
        .collect()
}

pub fn keep(one: Remembered) -> std::io::Result<()> {
    let mut list = all();
    list.retain(|r| r.session_id != one.session_id);
    list.insert(0, one);
    list.truncate(KEPT);
    let rows: Vec<Value> = list
        .iter()
        .map(|r| json!({ "session_id": r.session_id, "cwd": r.cwd, "name": r.name, "mode": r.mode, "story": r.story }))
        .collect();
    let file = file();
    std::fs::create_dir_all(file.parent().expect("the file is in a folder"))?;
    // Written beside and moved over: a crash half way must not cost the list.
    let fresh = file.with_extension("new");
    std::fs::write(&fresh, Value::Array(rows).to_string())?;
    std::fs::rename(fresh, file)
}

fn commands_file() -> PathBuf {
    folder().join("commands.json")
}

/// The list under `/` the last Claude in this folder gave.
/// The commands, and the models `/model` takes.
pub type Known = (Vec<Command>, Vec<(String, String)>);

pub fn commands_for(cwd: &std::path::Path) -> Option<Known> {
    let key = cwd.to_string_lossy().to_string();
    // This app's own memory, or — for k0 Dev, which runs no Claude to learn them — k0's.
    let k0 = k0_engine::launch::home().join(".k0-desk/commands.json");
    let all: Value = [commands_file(), k0]
        .into_iter()
        .filter_map(|f| std::fs::read(f).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()))
        .find(|all| all[key.as_str()]["commands"].as_array().is_some_and(|c| !c.is_empty()))?;
    let here = &all[key.as_str()];
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let known: Vec<Command> = here["commands"]
        .as_array()?
        .iter()
        .map(|c| Command {
            name: text(&c["name"]),
            description: text(&c["description"]),
            hint: text(&c["hint"]),
            own: false,
        })
        .collect();
    let models = here["models"].as_array().into_iter().flatten().map(|m| (text(&m[0]), text(&m[1]))).collect();
    Some((known, models))
}

pub fn keep_commands(cwd: &std::path::Path, known: &[Command], models: &[(String, String)]) -> std::io::Result<()> {
    let mut all: serde_json::Map<String, Value> =
        std::fs::read(commands_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let list: Vec<Value> =
        known.iter().map(|c| json!({ "name": c.name, "description": c.description, "hint": c.hint })).collect();
    let key = cwd.to_string_lossy().into_owned();
    let mut here = all.get(&key).and_then(Value::as_object).cloned().unwrap_or_default();
    here.insert("commands".into(), Value::Array(list));
    here.insert("models".into(), json!(models));
    all.insert(key, Value::Object(here));
    // A folder a hundred openings ago is forgotten.
    while all.len() > 100 {
        let first = all.keys().next().cloned().expect("not empty");
        all.remove(&first);
    }
    let file = commands_file();
    std::fs::create_dir_all(file.parent().expect("the file is in a folder"))?;
    let fresh = file.with_extension("new");
    std::fs::write(&fresh, Value::Object(all).to_string())?;
    std::fs::rename(fresh, file)
}

/// The model and the effort Claude last said it was using in a folder: shown on a session there
/// before its Claude has started and said so itself.
pub fn settings_for(cwd: &std::path::Path) -> (String, String) {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    // This app's own memory first; k0 Dev, which runs no Claude, reads k0's.
    let k0 = k0_engine::launch::home().join(".k0-desk/commands.json");
    let (mut model, mut effort) = (String::new(), String::new());
    for file in [commands_file(), k0] {
        let all: Value = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let here = &all[cwd.to_string_lossy().as_ref()];
        if model.is_empty() {
            model = text(&here["model"]);
        }
        if effort.is_empty() {
            effort = text(&here["effort"]);
        }
    }
    if model.is_empty() {
        // Never seen here: the model Claude Code is set to use, from its own settings.
        let settings = k0_engine::launch::claude_home().join("settings.json");
        let read: Value = std::fs::read(settings).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        model = text(&read["model"]);
    }
    (model, effort)
}

pub fn keep_settings(cwd: &std::path::Path, model: &str, effort: &str) -> std::io::Result<()> {
    let mut all: serde_json::Map<String, Value> =
        std::fs::read(commands_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let key = cwd.to_string_lossy().into_owned();
    let mut here = all.get(&key).and_then(Value::as_object).cloned().unwrap_or_default();
    here.insert("model".into(), model.into());
    here.insert("effort".into(), effort.into());
    all.insert(key, Value::Object(here));
    let file = commands_file();
    std::fs::create_dir_all(file.parent().expect("the file is in a folder"))?;
    let fresh = file.with_extension("new");
    std::fs::write(&fresh, Value::Object(all).to_string())?;
    std::fs::rename(fresh, file)
}

fn skills_file() -> PathBuf {
    folder().join("skills.json")
}

/// How many recent skills a project keeps as buttons.
pub const RECENT_SKILLS: usize = 4;

/// The commands this window already has a button for, or that are not work to repeat.
const NOT_SKILLS: [&str; 12] =
    ["k0-verify", "k0-done", "model", "effort", "clear", "compact", "login", "resume", "exit", "quit", "help", "cost"];

/// The skills and slash commands used in this project, the most recent first.
pub fn recent_skills(cwd: &std::path::Path) -> Vec<String> {
    let all: Value = std::fs::read(skills_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    all[cwd.to_string_lossy().as_ref()]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .take(RECENT_SKILLS)
        .collect()
}

/// The name of a skill as a button sends it: `release` from `/release now` or `release`.
pub fn skill_name(text: &str) -> Option<String> {
    let name = text.trim().trim_start_matches('/').split_whitespace().next()?.to_string();
    let ok = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'));
    (ok && !NOT_SKILLS.contains(&name.as_str())).then_some(name)
}

/// One more use: it goes to the front. Gives back the list as it is now.
pub fn used_skill(cwd: &std::path::Path, name: &str) -> std::io::Result<Vec<String>> {
    let mut all: serde_json::Map<String, Value> =
        std::fs::read(skills_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let key = cwd.to_string_lossy().into_owned();
    let mut list: Vec<String> = all
        .get(&key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .filter(|s| s != name)
        .collect();
    list.insert(0, name.to_string());
    list.truncate(RECENT_SKILLS * 2);
    all.remove(&key);
    all.insert(key, json!(list));
    while all.len() > 100 {
        let first = all.keys().next().cloned().expect("not empty");
        all.remove(&first);
    }
    let file = skills_file();
    std::fs::create_dir_all(file.parent().expect("the file is in a folder"))?;
    let fresh = file.with_extension("new");
    std::fs::write(&fresh, Value::Object(all).to_string())?;
    std::fs::rename(fresh, file)?;
    list.truncate(RECENT_SKILLS);
    Ok(list)
}

fn layout_file() -> PathBuf {
    folder().join("layout.json")
}

/// How wide the files panel was left, if it was ever dragged.
pub fn files_width() -> Option<f32> {
    let all: Value = serde_json::from_slice(&std::fs::read(layout_file()).ok()?).ok()?;
    all["files_width"].as_f64().map(|w| w as f32)
}

pub fn keep_files_width(width: f32) -> std::io::Result<()> {
    keep_layout("files_width", json!(width.round()))
}

/// Whether the files panel was left open: closed until it is opened once.
pub fn files_shown() -> bool {
    std::fs::read(layout_file())
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|all| all["files_shown"].as_bool())
        .unwrap_or(false)
}

pub fn keep_files_shown(shown: bool) -> std::io::Result<()> {
    keep_layout("files_shown", json!(shown))
}

fn keep_layout(key: &str, value: Value) -> std::io::Result<()> {
    let mut all: serde_json::Map<String, Value> =
        std::fs::read(layout_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    all.insert(key.into(), value);
    let file = layout_file();
    std::fs::create_dir_all(file.parent().expect("the file is in a folder"))?;
    let fresh = file.with_extension("new");
    std::fs::write(&fresh, Value::Object(all).to_string())?;
    std::fs::rename(fresh, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skills_are_names() {
        assert_eq!(skill_name("/release now").as_deref(), Some("release"));
        assert_eq!(skill_name("branch-commit-push").as_deref(), Some("branch-commit-push"));
        assert_eq!(skill_name("/k0-done"), None);
        assert_eq!(skill_name("/model haiku"), None);
        assert_eq!(skill_name("/what?"), None);
    }
}

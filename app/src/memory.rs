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
    /// The model and the effort this session runs on, when they are its own and not the defaults.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Its Claude had gone away halfway, and nobody had gone back to it.
    pub stopped: bool,
}

impl Remembered {
    pub fn read(v: &Value) -> Self {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let pick = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
        Remembered {
            session_id: text(&v["session_id"]),
            cwd: PathBuf::from(text(&v["cwd"])),
            name: text(&v["name"]),
            mode: text(&v["mode"]),
            story: v["story"].as_i64(),
            model: pick(&v["model"]),
            effort: pick(&v["effort"]),
            stopped: v["stopped"] == true,
        }
    }

    pub fn written(&self) -> Value {
        json!({ "session_id": self.session_id, "cwd": self.cwd, "name": self.name, "mode": self.mode,
            "story": self.story, "model": self.model, "effort": self.effort, "stopped": self.stopped })
    }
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
    all_in(file())
}

/// The model and the effort picked in a session: what it is opened with again.
pub fn picks_for(session_id: &str) -> (Option<String>, Option<String>) {
    // k0 Dev runs no Claude: a pick made there is carried out, and written down, by k0.
    let k0 = crate::dev().then(|| k0_engine::launch::home().join(".k0-desk/conversations.json"));
    k0.into_iter()
        .chain([file()])
        .find_map(|f| all_in(f).into_iter().find(|r| r.session_id == session_id))
        .map(|r| (r.model, r.effort))
        .unwrap_or_default()
}

fn all_in(file: PathBuf) -> Vec<Remembered> {
    let read = std::fs::read(file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    read.iter()
        .flat_map(|v| v.as_array().into_iter().flatten())
        .map(Remembered::read)
        .filter(|r| !r.session_id.is_empty())
        .collect()
}

pub fn keep(one: Remembered) -> std::io::Result<()> {
    // Every tab writes the same file, each from a thread of its own: one at a time, or a pick is lost.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = all();
    list.retain(|r| r.session_id != one.session_id);
    list.insert(0, one);
    list.truncate(KEPT);
    let rows: Vec<Value> = list.iter().map(Remembered::written).collect();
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

/// The model and the effort a session starts with in a folder when nobody picks any, as Claude
/// last said: shown on a session there before its Claude has started and said so itself.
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

/// The sessions whose tabs have a star, in their order. Those not open now are there too: opened
/// again, they find their star.
pub fn starred() -> Vec<String> {
    let all: Value = std::fs::read(layout_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    all["starred"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

pub fn keep_starred<'a>(sessions: impl Iterator<Item = &'a str>) -> std::io::Result<()> {
    // The oldest go when there are too many: most are sessions never opened again.
    let all: Vec<&str> = sessions.collect();
    keep_layout("starred", json!(all[all.len().saturating_sub(KEPT)..]))
}

fn keep_layout(key: &str, value: Value) -> std::io::Result<()> {
    // One file for several things, each written when it changes: one at a time, or one is lost.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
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
    fn a_session_keeps_its_model_and_effort() {
        let old = json!({ "session_id": "s", "cwd": "/x", "name": "n", "mode": "plan", "story": 3 });
        let mut one = Remembered::read(&old);
        assert_eq!((one.model.clone(), one.effort.clone(), one.story), (None, None, Some(3)), "written before there were any");
        one.model = Some("opus".into());
        one.effort = Some("xhigh".into());
        assert_eq!(Remembered::read(&one.written()), one);
    }
}

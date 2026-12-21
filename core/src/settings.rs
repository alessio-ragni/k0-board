//! `~/.k0/config.json`: the few things a person may change, read again whenever the file's mtime
//! moves. `server/settings.js`, rule for rule.

use crate::js;
use serde_json::{Map, Value};
use std::sync::Mutex;
use std::time::SystemTime;

pub const MIN_HOURS: f64 = 1.0;
pub const DEFAULT_HOURS: f64 = 12.0;
pub const TERMINALS: [&str; 2] = ["system", "k0-desk"];
pub const ENGINES: [&str; 2] = ["apple", "whisper"];

const NOTE: &str = "k0 wrote this file and reads it again by itself whenever it changes — nothing to restart. \
Delete a line to go back to its default. Hours at 0 switch that closing off entirely, and \
\"backlog\": false puts the board back to what it was before epics and stories existed, and \
\"updateCheck\": false stops the one question k0 asks npm, and the two dictation lines are set \
from the dictation page. See Settings in the README.";

#[derive(Debug, Clone, PartialEq)]
pub struct Values {
    pub close_idle_terminals_after_hours: f64,
    pub backlog: bool,
    pub update_check: bool,
    pub dictation: bool,
    pub dictation_engine: String,
    pub terminal: String,
    /// k0 Mobile on or off; `None`, and k0 does not speak of it, while the line is not in the file.
    pub mobile: Option<bool>,
    /// The folder every project is in. Empty while it is still to be chosen; `None`, the line not
    /// being there, for a k0 from before it was asked.
    pub projects_root: Option<String>,
}

impl Values {
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("closeIdleTerminalsAfterHours".into(), js::num(self.close_idle_terminals_after_hours));
        m.insert("backlog".into(), self.backlog.into());
        m.insert("updateCheck".into(), self.update_check.into());
        m.insert("dictation".into(), self.dictation.into());
        m.insert("dictationEngine".into(), self.dictation_engine.clone().into());
        m.insert("terminal".into(), self.terminal.clone().into());
        Value::Object(m)
    }
}

/// `idleHours(raw)`.
pub fn idle_hours(raw: Option<&Value>) -> f64 {
    match raw {
        None | Some(Value::Null) => DEFAULT_HOURS,
        Some(Value::String(s)) if s.is_empty() => DEFAULT_HOURS,
        Some(v) => {
            let n = js::to_number(v);
            if !n.is_finite() {
                DEFAULT_HOURS
            } else if n <= 0.0 {
                0.0
            } else {
                n.max(MIN_HOURS)
            }
        }
    }
}

/// `onOff(raw, fallback)`.
pub fn on_off(raw: Option<&Value>, fallback: bool) -> bool {
    match raw {
        None | Some(Value::Null) => fallback,
        Some(Value::String(s)) if s.is_empty() => fallback,
        Some(v) => {
            let s = js::trim(&js::to_string(v)).to_lowercase();
            !(s == "false" || s == "0" || s == "off" || s == "no")
        }
    }
}

/// `normalise(raw)`.
pub fn normalise(raw: Option<&Value>) -> Values {
    let empty = Map::new();
    let o = match raw {
        Some(Value::Object(m)) => m,
        _ => &empty,
    };
    let d = o.get("dictation");
    Values {
        close_idle_terminals_after_hours: idle_hours(o.get("closeIdleTerminalsAfterHours")),
        backlog: on_off(o.get("backlog"), true),
        update_check: on_off(o.get("updateCheck"), true),
        dictation: matches!(d, Some(Value::Bool(true))) || matches!(d, Some(Value::String(s)) if s == "true" || s == "on"),
        dictation_engine: o
            .get("dictationEngine")
            .and_then(|v| v.as_str())
            .filter(|s| ENGINES.contains(s))
            .unwrap_or("")
            .to_string(),
        terminal: o.get("terminal").and_then(|v| v.as_str()).filter(|s| TERMINALS.contains(s)).unwrap_or("system").to_string(),
        projects_root: o.get("projectsRoot").and_then(Value::as_str).map(|s| s.trim().to_string()),
        mobile: o.get("mobile").filter(|v| !v.is_null()).map(|v| on_off(Some(v), false)),
    }
}

fn defaults_object() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("//".into(), NOTE.into());
    m.insert("closeIdleTerminalsAfterHours".into(), 12.into());
    m.insert("backlog".into(), true.into());
    m.insert("updateCheck".into(), true.into());
    m.insert("dictation".into(), false.into());
    m.insert("dictationEngine".into(), "".into());
    m
}

struct Cache {
    values: Option<Values>,
    stamp: Option<SystemTime>,
    broken: bool,
}

pub struct Settings {
    pub path: String,
    cache: Mutex<Cache>,
}

impl Settings {
    pub fn new(path: impl Into<String>) -> Settings {
        Settings { path: path.into(), cache: Mutex::new(Cache { values: None, stamp: None, broken: false }) }
    }

    /// The settings in force, re-read only when the file's mtime moves.
    pub fn read(&self) -> Values {
        let mtime = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        let mut c = self.cache.lock().unwrap();
        if let Some(v) = &c.values {
            if c.stamp == mtime {
                return v.clone();
            }
        }
        c.stamp = mtime;
        let raw = if mtime.is_none() {
            c.broken = false;
            None
        } else {
            match std::fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
                Some(v) => {
                    c.broken = false;
                    Some(v)
                }
                None => {
                    c.broken = true;
                    None
                }
            }
        };
        let v = normalise(raw.as_ref());
        c.values = Some(v.clone());
        v
    }

    /// Writes the file with every default in it, when there is none yet.
    pub fn ensure(&self) -> bool {
        if std::path::Path::new(&self.path).exists() {
            return false;
        }
        if let Some(p) = std::path::Path::new(&self.path).parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let _ = std::fs::write(&self.path, js::stringify_pretty(&Value::Object(defaults_object()), 2) + "\n");
        true
    }

    /// Changes a few keys and keeps everything else in the file.
    pub fn write(&self, patch: &Map<String, Value>) -> Values {
        let mut current = match std::fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            Some(Value::Object(m)) => m,
            Some(_) => Map::new(),
            None => defaults_object(),
        };
        for (k, v) in patch {
            current.insert(k.clone(), v.clone());
        }
        if let Some(p) = std::path::Path::new(&self.path).parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let _ = std::fs::write(&self.path, js::stringify_pretty(&Value::Object(current), 2) + "\n");
        self.cache.lock().unwrap().values = None;
        self.read()
    }

    /// `{path, exists, broken, values}`.
    pub fn status(&self) -> Value {
        let values = self.read();
        let c = self.cache.lock().unwrap();
        serde_json::json!({"path": self.path, "exists": c.stamp.is_some(), "broken": c.broken, "values": values.to_json()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hours() {
        assert_eq!(idle_hours(None), 12.0);
        assert_eq!(idle_hours(Some(&json!(0))), 0.0);
        assert_eq!(idle_hours(Some(&json!(-3))), 0.0);
        assert_eq!(idle_hours(Some(&json!(0.25))), 1.0);
        assert_eq!(idle_hours(Some(&json!("6"))), 6.0);
        assert_eq!(idle_hours(Some(&json!("soon"))), 12.0);
        assert_eq!(idle_hours(Some(&json!(""))), 12.0);
    }

    #[test]
    fn switches() {
        for no in ["false", "0", "off", "no", " OFF "] {
            assert!(!on_off(Some(&json!(no)), true), "{no}");
        }
        assert!(!on_off(Some(&json!(false)), true));
        assert!(!on_off(Some(&json!(0)), true));
        assert!(on_off(Some(&json!("nope")), true));
        assert!(on_off(None, true));
        let v = normalise(Some(&json!({"dictation": "on", "dictationEngine": "whisper", "terminal": "k0-desk"})));
        assert!(v.dictation);
        assert_eq!(v.dictation_engine, "whisper");
        assert_eq!(v.terminal, "k0-desk");
        let v = normalise(Some(&json!({"dictation": 1, "dictationEngine": "x", "terminal": "iterm"})));
        assert!(!v.dictation);
        assert_eq!(v.dictation_engine, "");
        assert_eq!(v.terminal, "system");
        assert_eq!(normalise(Some(&json!([1]))), normalise(None));
    }

    #[test]
    fn the_folder_of_the_projects() {
        assert_eq!(normalise(None).projects_root, None, "a k0 from before it was asked");
        assert_eq!(normalise(Some(&json!({"projectsRoot": ""}))).projects_root.as_deref(), Some(""), "still to be chosen");
        assert_eq!(normalise(Some(&json!({"projectsRoot": "/work"}))).projects_root.as_deref(), Some("/work"));
    }

    #[test]
    fn the_file() {
        let dir = std::env::temp_dir().join(format!("k0-settings-{}", std::process::id()));
        let path = dir.join("config.json");
        let s = Settings::new(path.to_string_lossy().to_string());
        assert!(s.read().backlog);
        assert!(s.ensure());
        assert!(!s.ensure());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("{\n  \"//\": \"k0 wrote this file"));
        assert!(text.ends_with("  \"dictationEngine\": \"\"\n}\n"));
        let mut p = Map::new();
        p.insert("backlog".into(), false.into());
        assert!(!s.write(&p).backlog);
        std::fs::write(&path, "{ broken").unwrap();
        // mtime may not have moved within the same instant: force a re-read.
        s.cache.lock().unwrap().values = None;
        assert!(s.read().backlog);
        assert_eq!(s.status()["broken"], json!(true));
        let _ = std::fs::remove_dir_all(dir);
    }
}

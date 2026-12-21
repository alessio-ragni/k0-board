//! How the person likes to look at the board, kept between runs the way the web board kept it in
//! `localStorage`: the states switched off, the columns put away, Board or List, the repository,
//! the epic gone into, whether the weights show, where the view was and how far it was zoomed,
//! and the list's groups closed. One small file, `board.json`, in K0 Desk's own folder.

use std::collections::HashSet;
use std::path::PathBuf;

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub hidden: HashSet<String>,
    pub folded: HashSet<String>,
    pub list: bool,
    /// The Roadmap view, which stands over Board and List while it is on.
    pub roadmap: bool,
    /// The Tickets view, which stands over the others while it is on.
    pub tickets: bool,
    /// The repository Roadmap and Tickets are about; `""` is all of them. Board and List never look at it.
    pub repo: String,
    /// `(key, repository path)` of the epic the board is standing in.
    pub lane: Option<(String, String)>,
    pub load: bool,
    pub view: (f32, f32, f32),
    pub list_folded: HashSet<String>,
    /// The types switched off; `""` is the one for stories with no type.
    pub hidden_types: HashSet<String>,
    /// The module menu: `None` shows every story, `Some("")` only those with no module.
    pub module: Option<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            hidden: HashSet::from(["COMPLETED".to_string(), "OUT".to_string()]),
            folded: HashSet::new(),
            list: false,
            roadmap: false,
            tickets: false,
            repo: String::new(),
            lane: None,
            load: true,
            view: (0.0, 0.0, 1.0),
            list_folded: HashSet::new(),
            hidden_types: HashSet::new(),
            module: None,
        }
    }
}

pub fn folder() -> PathBuf {
    match std::env::var_os("K0_DESK_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => k0_engine::launch::home().join(".k0-desk"),
    }
}

fn set(v: &Value) -> Option<HashSet<String>> {
    v.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect())
}

impl Prefs {
    pub fn load() -> Prefs {
        let read = std::fs::read(folder().join("board.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let Some(v) = read else { return Prefs::default() };
        let d = Prefs::default();
        // Postponed and discarded stories are put away like the finished ones, also on a board
        // whose filters were saved before they existed.
        let mut hidden = set(&v["hidden"]).unwrap_or(d.hidden);
        if v["seen_out"] != true {
            hidden.insert("OUT".to_string());
        }
        let f = |k: &str| v["view"][k].as_f64().map(|n| n as f32);
        Prefs {
            hidden,
            folded: set(&v["folded"]).unwrap_or_default(),
            list: v["columns"] == "list",
            roadmap: v["roadmap"] == true,
            tickets: v["tickets"] == true,
            repo: v["repo"].as_str().unwrap_or_default().to_string(),
            lane: v["lane"]["key"]
                .as_str()
                .zip(v["lane"]["path"].as_str())
                .map(|(k, p)| (k.to_string(), p.to_string())),
            load: v["load"].as_bool().unwrap_or(true),
            view: (f("x").unwrap_or(0.0), f("y").unwrap_or(0.0), f("z").unwrap_or(1.0).clamp(0.3, 2.0)),
            list_folded: set(&v["list_folded"]).unwrap_or_default(),
            hidden_types: set(&v["hidden_types"]).unwrap_or_default(),
            module: v["module"].as_str().map(str::to_string),
        }
    }

    pub fn save(&self) {
        let sorted = |s: &HashSet<String>| {
            let mut v: Vec<&String> = s.iter().collect();
            v.sort();
            json!(v)
        };
        let body = json!({
            "hidden": sorted(&self.hidden),
            "folded": sorted(&self.folded),
            "columns": if self.list { "list" } else { "kanban" },
            "roadmap": self.roadmap,
            "tickets": self.tickets,
            "seen_out": true,
            "repo": self.repo,
            "lane": self.lane.as_ref().map(|(k, p)| json!({ "key": k, "path": p })),
            "load": self.load,
            "view": { "x": self.view.0, "y": self.view.1, "z": self.view.2 },
            "list_folded": sorted(&self.list_folded),
            "hidden_types": sorted(&self.hidden_types),
            "module": self.module,
        });
        let dir = folder();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("board.json"), serde_json::to_vec_pretty(&body).unwrap_or_default());
    }
}

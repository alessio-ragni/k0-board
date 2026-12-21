//! The first time: where the projects are, and the `k0-*` commands given to Claude Code.
//! `/api/setup` is what the window's first page and its Settings read and write.

use crate::App;
use crate::api::{Res, body_obj, send};
use crate::http::Req;
use crate::services::{cloud, sync};
use k0_core::Db;
use k0_core::projects::Scope;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Default)]
pub struct State {
    /// Why the commands could not be given to Claude Code, if they could not.
    trouble: Mutex<Option<String>>,
}

/// Before anything reads the projects. A settings file that is not there means nobody has used this
/// k0 yet: the folder is written down as still to be chosen. A k0 from before it was asked has a
/// file without that line, and on a Mac goes on as it was.
pub fn prepare(app: &App) {
    if app.cfg.installed && !app.cfg.config.exists() {
        app.settings.write(&Map::from_iter([("projectsRoot".to_string(), Value::from(""))]));
    } else {
        app.settings.ensure();
    }
    look(app);
    if app.cfg.installed {
        give(app);
    }
}

fn give(app: &App) {
    let own = app.cfg.k0_home.join("shipped");
    let mut said = crate::shipped::give(&app.cfg.claude_dir().join("skills"));
    if app.cfg.root == own {
        said = said.and(crate::shipped::give(&own.join("skills")));
    }
    *app.svc.setup.trouble.lock().unwrap() = said.err();
}

/// Has the projects looked for where the settings say, at every round: the file may be changed by hand.
pub fn look(app: &App) {
    app.projects.look_in(match app.settings.read().projects_root {
        Some(dir) if dir.is_empty() => Scope::Unchosen,
        Some(dir) => Scope::Folder(PathBuf::from(dir)),
        // On Windows there was no board to speak of before the folder was asked, and a home has
        // everything in it: whoever has one is asked too.
        None if cfg!(windows) && app.cfg.installed => Scope::Unchosen,
        None => Scope::Home,
    });
}

/// Where a story may go: a repository (`backlog_repo`), or any folder of the one chosen for the
/// projects, git or not, since each of them is a project on the board.
pub fn repo_of(app: &App, db: &Db, raw: Option<&Value>) -> k0_core::Result<Option<String>> {
    if let Some(repo) = k0_core::backlog::backlog_repo(db, raw)? {
        return Ok(Some(repo));
    }
    let Some(dir) = raw.and_then(Value::as_str) else { return Ok(None) };
    if !matches!(app.projects.scope(), Scope::Folder(_)) {
        return Ok(None);
    }
    Ok(app.projects.list(db)?.into_iter().find(|p| p.path == dir).map(|p| p.path))
}

/// `folder`: `chosen`, `missing` (chosen, and not there now), `unchosen`, or `home`. `account`: how
/// this computer stands with k0 Cloud (`cloud::account`); `needs_move`: the board was made before
/// signing in and still has to be given the account's numbers.
fn said(app: &App) -> Value {
    let (folder, path) = match app.projects.scope() {
        Scope::Home => ("home", app.cfg.home.to_string_lossy().into_owned()),
        Scope::Unchosen => ("unchosen", String::new()),
        Scope::Folder(p) => (if p.is_dir() { "chosen" } else { "missing" }, p.to_string_lossy().into_owned()),
    };
    let needs_move = sync::needs_move(app, &app.db.lock().unwrap());
    json!({"folder": folder, "projects_root": path, "commands_trouble": *app.svc.setup.trouble.lock().unwrap(),
        "account": cloud::account(app), "needs_move": needs_move})
}

pub fn api(app: &App, req: &Req) -> Res {
    if req.method == "POST" {
        let body = req.body()?;
        let dir = body_obj(&body, "projects_root")?.get("projects_root").and_then(Value::as_str).unwrap_or_default().trim().to_string();
        if !Path::new(&dir).is_absolute() || !Path::new(&dir).is_dir() {
            return send(400, json!({"error": "That folder is not on this computer."}));
        }
        if let Err(e) = std::fs::read_dir(&dir) {
            return send(400, json!({"error": format!("k0 cannot read that folder: {e}")}));
        }
        app.settings.write(&Map::from_iter([("projectsRoot".to_string(), Value::from(dir))]));
        look(app);
        if app.cfg.installed {
            give(app);
        }
    }
    send(200, said(app))
}

#[cfg(test)]
mod tests {
    use crate::testing::{call, scratch};
    use serde_json::json;

    #[test]
    fn the_folder_is_chosen_and_only_that_is_read() {
        let mut s = scratch("setup");
        std::fs::create_dir_all(s.dir.join("home/Contacts")).unwrap();
        std::fs::create_dir_all(s.dir.join("work/shop")).unwrap();
        assert_eq!(call(&s.app, "GET", "/api/setup", None).1["folder"], "home", "a test's k0, and one from before, are not asked");

        // A k0 nobody has used: no settings file yet.
        let cfg = crate::Config { installed: true, ..crate::Config::scratch(&s.dir.join("new")) };
        std::fs::create_dir_all(cfg.home.join("Contacts")).unwrap();
        s.app = crate::App::open_with(cfg, s.fake.clone()).unwrap();
        super::prepare(&s.app);
        assert_eq!(call(&s.app, "GET", "/api/setup", None).1["folder"], "unchosen");
        assert_eq!(call(&s.app, "GET", "/api/projects", None).1, json!([]), "nothing is read before");
        assert!(s.app.cfg.home.join(".claude/skills/k0-plan/SKILL.md").is_file(), "Claude Code has the commands");

        for wrong in ["", "work", "/not/there/at/all"] {
            assert_eq!(call(&s.app, "POST", "/api/setup", Some(json!({"projects_root": wrong}))).0, 400, "{wrong}");
        }
        let work = s.dir.join("work");
        let (code, said) = call(&s.app, "POST", "/api/setup", Some(json!({"projects_root": work})));
        assert_eq!((code, said["folder"].as_str()), (200, Some("chosen")), "{said}");
        let names = call(&s.app, "GET", "/api/projects", None).1;
        assert_eq!(names.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect::<Vec<_>>(), ["shop"]);

        let story = |dir: std::path::PathBuf| call(&s.app, "POST", "/api/backlog/story", Some(json!({"project_path": dir, "title": "First"}))).0;
        assert_eq!(story(work.join("shop")), 200, "a project without git takes stories too");
        assert_eq!(story(s.app.cfg.home.join("Contacts")), 400, "a folder outside does not");

        std::fs::rename(&work, s.dir.join("away")).unwrap();
        assert_eq!(call(&s.app, "GET", "/api/setup", None).1["folder"], "missing");
    }
}

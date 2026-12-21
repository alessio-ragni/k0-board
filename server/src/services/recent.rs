//! The commands a person uses in each repository, the most used of the last seven days first: what
//! the list under a `/` opens with.
//!
//! Nobody keeps this count. Claude Code writes every message in the transcripts under
//! `~/.claude/projects`, so it is read from there — which is why it is right from the first day,
//! whatever session or terminal the command was written in. The first look reads the transcripts
//! touched in the last seven days; after it, only what has been added to them. Kept in memory:
//! k0 opened again counts again.

use crate::App;
use crate::api::{Res, send};
use crate::http::Req;
use crate::services::{sessions, watcher};
use k0_core::js;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const WEEK: i64 = 7 * 86_400_000;

#[derive(Default)]
pub struct State(Mutex<Counted>);

/// A command somebody gave: the repository, its name without the `/`, when.
struct Given {
    repo: String,
    name: String,
    at: i64,
}

#[derive(Default)]
struct Transcript {
    /// How far it has been read: up to the end of its last whole line.
    read: u64,
    given: Vec<Given>,
}

#[derive(Default)]
struct Counted(HashMap<PathBuf, Transcript>);

impl Counted {
    /// Reads what the transcripts under `root` have more than the last time.
    fn look(&mut self, root: &Path, home: &Path, now: i64) {
        let since = now - WEEK;
        let mut repos = HashMap::new();
        let mut there = HashSet::new();
        for (dir, _) in watcher::read_dir_sorted(root).unwrap_or_default() {
            let dir = root.join(dir);
            for (name, _) in watcher::read_dir_sorted(&dir).unwrap_or_default() {
                let file = dir.join(&name);
                if !name.ends_with(".jsonl") {
                    continue;
                }
                let Ok(meta) = std::fs::metadata(&file) else { continue };
                if sessions::mtime_ms(&meta) < since as f64 {
                    continue;
                }
                let kept = self.0.entry(file.clone()).or_default();
                // Shorter than it was: written again from the start.
                if meta.len() < kept.read {
                    *kept = Transcript::default();
                }
                if meta.len() > kept.read {
                    kept.read_on(&file, since, home, &mut repos);
                }
                kept.given.retain(|g| g.at >= since);
                there.insert(file);
            }
        }
        self.0.retain(|file, _| there.contains(file));
    }

    /// The commands given in a repository, the most used first; used as much, the latest first.
    fn ranked(&self, repo: &str, now: i64) -> Vec<String> {
        let mut count: HashMap<&str, (usize, i64)> = HashMap::new();
        for g in self.0.values().flat_map(|t| &t.given).filter(|g| g.repo == repo && g.at >= now - WEEK) {
            let (times, last) = count.entry(&g.name).or_default();
            *times += 1;
            *last = g.at.max(*last);
        }
        let mut all: Vec<_> = count.into_iter().collect();
        all.sort_by(|(a, x), (b, y)| y.cmp(x).then(a.cmp(b)));
        all.into_iter().map(|(name, _)| name.to_string()).collect()
    }
}

impl Transcript {
    fn read_on(&mut self, file: &Path, since: i64, home: &Path, repos: &mut HashMap<String, Option<String>>) {
        let Ok(mut open) = std::fs::File::open(file) else { return };
        if open.seek(SeekFrom::Start(self.read)).is_err() {
            return;
        }
        let mut lines = std::io::BufReader::with_capacity(1 << 20, open);
        let mut line = Vec::new();
        loop {
            line.clear();
            match lines.read_until(b'\n', &mut line) {
                // The last line, still being written, is for the next time.
                Ok(n) if n > 0 && line.last() == Some(&b'\n') => self.read += n as u64,
                _ => return,
            }
            let text = String::from_utf8_lossy(&line);
            // Most lines are Claude's, or what a tool gave back: not worth taking apart.
            if !text.contains("\"user\"") || text.contains("\"tool_result\"") {
                continue;
            }
            let Ok(said) = serde_json::from_str::<Value>(&text) else { continue };
            let Some(at) = said["timestamp"].as_str().and_then(js::parse_date).filter(|at| *at >= since) else { continue };
            let names = commands_in(&said);
            if names.is_empty() {
                continue;
            }
            let Some(repo) = said["cwd"].as_str().and_then(|cwd| place(cwd, repos, home)) else { continue };
            self.given.extend(names.into_iter().map(|name| Given { repo: repo.clone(), name, at }));
        }
    }
}

/// The repository of a folder, by the one name it has on the disk: Claude Code writes down where a
/// link leads, k0 the way it was given.
fn place(folder: &str, repos: &mut HashMap<String, Option<String>>, home: &Path) -> Option<String> {
    let repo = sessions::repo_of(folder, repos, home)?;
    Some(std::fs::canonicalize(&repo).map_or(repo, |real| real.to_string_lossy().into_owned()))
}

/// The commands a person gave in a message, each once. Not what a skill, another session, a task
/// or a summary says, nor a line quoted from Claude.
fn commands_in(said: &Value) -> Vec<String> {
    let set = |key: &str| said[key] == true;
    let from_elsewhere = said["origin"]["kind"].as_str().is_some_and(|kind| kind != "human");
    if said["type"] != "user" || set("isMeta") || set("isSidechain") || set("isCompactSummary") || from_elsewhere {
        return Vec::new();
    }
    let text = sessions::text_of(said);
    if k0_engine::between::is_from(&text) {
        return Vec::new();
    }
    // One at the start of the message is kept apart from the words that go with it.
    let inside = |tag: &str| {
        let from = text.find(&format!("<{tag}>"))? + tag.len() + 2;
        Some(&text[from..from + text[from..].find(&format!("</{tag}>"))?])
    };
    let words = match inside("command-name") {
        Some(name) => format!("{name} {}", inside("command-args").unwrap_or_default()),
        None if sessions::noise(text.trim_start()) => return Vec::new(),
        None => k0_engine::between::said(&text).to_string(),
    };
    let mut names: Vec<String> = Vec::new();
    for word in words.lines().filter(|l| !l.trim_start().starts_with('>')).flat_map(str::split_whitespace) {
        let Some(name) = word.strip_prefix('/') else { continue };
        let name = name.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
        // A path is not a command.
        let fits = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'));
        if fits && !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    names
}

/// The commands used in the repository of a folder, the most used first.
pub fn commands(app: &App, folder: &str) -> Vec<String> {
    let home = &app.cfg.home;
    let Some(repo) = place(folder, &mut HashMap::new(), home) else { return Vec::new() };
    let now = js::now();
    let mut counted = app.svc.recent.0.lock().unwrap();
    counted.look(&watcher::projects_dir(app), home, now);
    counted.ranked(&repo, now)
}

/// `GET /api/commands/recent?repo=<folder>`.
pub fn api(app: &App, req: &Req) -> Res {
    send(200, json!({ "commands": commands(app, req.param("repo").unwrap_or_default()) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    const NOW: i64 = 1_797_840_000_000;

    fn iso(ago: i64) -> String {
        js::iso(NOW - ago)
    }

    fn said(cwd: &Path, ago: i64, text: &str) -> Value {
        json!({ "type": "user", "cwd": cwd, "timestamp": iso(ago), "message": { "role": "user", "content": text } })
    }

    fn command(cwd: &Path, name: &str) -> Value {
        said(cwd, 1000, &format!("<command-message>{name}</command-message>\n<command-name>/{name}</command-name>\n<command-args>K42</command-args>"))
    }

    fn write(file: &Path, lines: &[Value]) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mut open = std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
        for l in lines {
            writeln!(open, "{l}").unwrap();
        }
        open.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_millis(NOW as u64)).unwrap();
    }

    #[test]
    fn the_most_used_first_for_each_repository() {
        let home = std::env::temp_dir().join(format!("k0-recent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let (shop, site, root) = (home.join("shop"), home.join("site"), home.join("projects"));
        for repo in [&shop, &site] {
            std::fs::create_dir_all(repo.join(".git")).unwrap();
        }
        assert_eq!(
            place(&shop.to_string_lossy(), &mut HashMap::new(), &home),
            place(&shop.canonicalize().unwrap().to_string_lossy(), &mut HashMap::new(), &home),
            "one repository, however it is reached"
        );
        // Gone since: what was done in it still counts for its repository.
        let tree = shop.join(".claude/worktrees/K1-x");
        let mut old = command(&shop, "old");
        old["timestamp"] = iso(WEEK + 1000).into();
        write(&root.join("a/one.jsonl"), &[command(&shop, "k0-plan"), command(&shop, "k0-done"), old.clone(), old]);
        write(&root.join("b/two.jsonl"), &[said(&tree, 500, "it works, then /k0-done"), command(&site, "release")]);
        let mut counted = Counted::default();
        let ranked = |c: &Counted, repo: &Path| c.ranked(&place(&repo.to_string_lossy(), &mut HashMap::new(), &home).unwrap(), NOW);
        counted.look(&root, &home, NOW);
        assert_eq!(ranked(&counted, &shop), ["k0-done", "k0-plan"], "two sessions, one count");
        assert_eq!(ranked(&counted, &site), ["release"], "each repository its own");

        // Only what is new is read, and nothing is counted twice.
        write(&root.join("a/one.jsonl"), &[said(&shop, 10, "/k0-plan K2"), said(&shop, 5, "/k0-plan K3")]);
        counted.look(&root, &home, NOW);
        assert_eq!(ranked(&counted, &shop), ["k0-plan", "k0-done"]);
        assert_eq!(counted.0.values().map(|t| t.given.len()).sum::<usize>(), 6);

        // A week later nothing is left.
        assert!(counted.ranked(&place(&shop.to_string_lossy(), &mut HashMap::new(), &home).unwrap(), NOW + WEEK + 1).is_empty());
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn only_what_a_person_gave() {
        let one = |text: &str| commands_in(&said(Path::new("/r"), 0, text));
        assert_eq!(one("if it works /branch-commit-push, then /k0-done."), ["branch-commit-push", "k0-done"]);
        assert_eq!(one("/k0-done /k0-done"), ["k0-done"], "once for each message");
        assert_eq!(one("look in /srv/shop/k0 and and/or 15/12"), Vec::<String>::new());
        assert_eq!(one("> 4. Or run /k0-verify first.\n\nyes"), Vec::<String>::new(), "a line quoted from Claude");
        for (key, value) in [("isMeta", json!(true)), ("isSidechain", json!(true)), ("isCompactSummary", json!(true)), ("origin", json!({"kind": "peer"}))] {
            let mut line = said(Path::new("/r"), 0, "/k0-done");
            line[key] = value;
            assert!(commands_in(&line).is_empty(), "{key}");
        }
    }
}

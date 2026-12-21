//! The repositories k0 offers, and the rule that a story is kept alive by its directory:
//! `server/projects.js` (and `hasDocs` from `server/files.js`).

use crate::db::{Db, Result};
use crate::js::{self, Row};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const TTL: Duration = Duration::from_secs(30);
const SKIP: [&str; 7] = ["node_modules", "coverage", "vendor", "target", "Pods", "__pycache__", "venv"];
const DOC_EXT: [&str; 12] = [".md", ".markdown", ".mdx", ".html", ".htm", ".txt", ".rtf", ".pdf", ".docx", ".doc", ".odt", ".pages"];
const PROBE_DEPTH: usize = 2;
const PROBE_MAX: usize = 400;

/// What macOS keeps under a home directory that is never a project.
pub fn home_skip_list() -> HashSet<&'static str> {
    if cfg!(target_os = "macos") {
        ["Library", "Applications", "Desktop", "Documents", "Downloads", "Movies", "Music", "Pictures", "Public", "Sites"]
            .into_iter()
            .collect()
    } else {
        HashSet::new()
    }
}

pub fn is_dir(p: &str) -> bool {
    std::fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

/// `path.basename`.
pub fn project_name(p: &str) -> String {
    // On Windows a path is cut at a backslash as well as at `/`.
    let cut = |c: char| c == '/' || cfg!(windows) && c == '\\';
    let t = p.trim_end_matches(cut);
    t.rsplit(cut).next().unwrap_or("").to_string()
}

/// `path.extname`, lowercased.
fn ext(name: &str) -> String {
    match name.rfind('.') {
        Some(0) | None => String::new(),
        Some(i) => name[i..].to_lowercase(),
    }
}

pub fn has_docs(dir: &Path) -> bool {
    let mut seen = 0;
    look(dir, 0, &mut seen)
}

fn look(dir: &Path, depth: usize, seen: &mut usize) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    let mut sub = vec![];
    for e in entries.flatten() {
        *seen += 1;
        if *seen > PROBE_MAX {
            return false;
        }
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || SKIP.contains(&name.as_str()) {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_file() {
            if DOC_EXT.contains(&ext(&name).as_str()) {
                return true;
            }
        } else if ft.is_dir() && depth < PROBE_DEPTH {
            sub.push(name);
        }
    }
    sub.iter().any(|n| look(&dir.join(n), depth + 1, seen))
}

fn is_empty(dir: &str) -> bool {
    match std::fs::read_dir(dir) {
        Ok(entries) => {
            for e in entries {
                match e {
                    Ok(e) => {
                        if !e.file_name().to_string_lossy().starts_with('.') {
                            return false;
                        }
                    }
                    Err(_) => return false,
                }
            }
            true
        }
        Err(_) => false,
    }
}

/// An approximation of `String.prototype.localeCompare` (ICU root collation) good for names:
/// punctuation before digits before letters, letters by their base, lowercase before uppercase.
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    fn key(s: &str) -> Vec<(u8, String)> {
        s.chars()
            .map(|c| {
                let class = if c.is_whitespace() {
                    0
                } else if c.is_alphanumeric() {
                    if c.is_numeric() { 2 } else { 3 }
                } else {
                    1
                };
                (class, c.to_lowercase().collect())
            })
            .collect()
    }
    key(a).cmp(&key(b)).then_with(|| {
        // Tertiary: at the first difference in case, lowercase first.
        for (x, y) in a.chars().zip(b.chars()) {
            if x != y {
                return match (x.is_lowercase(), y.is_lowercase()) {
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    _ => x.cmp(&y),
                };
            }
        }
        a.len().cmp(&b.len())
    })
}

#[derive(Debug, Clone)]
pub struct Project {
    pub name: String,
    pub path: String,
    pub last_used: f64,
    pub known: bool,
}

impl Project {
    pub fn to_json(&self) -> Row {
        let mut m = Row::new();
        m.insert("name".into(), self.name.clone().into());
        m.insert("path".into(), self.path.clone().into());
        m.insert("last_used".into(), js::num(self.last_used));
        m.insert("known".into(), self.known.into());
        m
    }
}

/// Where the projects are looked for.
#[derive(Debug, Clone, PartialEq)]
pub enum Scope {
    /// The person's own folder and Claude Code's list: a k0 from before the folder was asked.
    Home,
    /// Nobody has said yet: nothing is read, only the repositories stories are in.
    Unchosen,
    /// Every folder directly inside this one, and the repositories stories are in.
    Folder(PathBuf),
}

/// Not a project whatever it is in: hidden, the system's own, or what tools leave behind.
fn passed_over(e: &std::fs::DirEntry, name: &str) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
        if e.metadata().is_ok_and(|m| m.file_attributes() & HIDDEN_OR_SYSTEM != 0) {
            return true;
        }
    }
    let _ = e;
    name.starts_with('.') || name.starts_with('$') || SKIP.contains(&name)
}

pub struct Projects {
    home: PathBuf,
    scope: Mutex<Scope>,
    seen: Mutex<Option<(Instant, Vec<Project>)>>,
}

impl Projects {
    pub fn new(home: impl Into<PathBuf>) -> Projects {
        Projects { home: home.into(), scope: Mutex::new(Scope::Home), seen: Mutex::new(None) }
    }

    pub fn forget(&self) {
        *self.seen.lock().unwrap() = None;
    }

    pub fn scope(&self) -> Scope {
        self.scope.lock().unwrap().clone()
    }

    /// Where to look from now on. What was found elsewhere is forgotten at once.
    pub fn look_in(&self, scope: Scope) {
        let mut now = self.scope.lock().unwrap();
        if *now != scope {
            *now = scope;
            drop(now);
            self.forget();
        }
    }

    fn last_used(&self) -> Vec<(String, f64)> {
        let file = self.home.join(".claude.json");
        let Some(Value::Object(data)) = std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()) else {
            return vec![];
        };
        let Some(Value::Object(projects)) = data.get("projects") else { return vec![] };
        let mut out = vec![];
        for (p, v) in projects {
            let pick = |k: &str| v.get(k).map(js::to_number).filter(|n| !n.is_nan() && *n != 0.0);
            if let Some(t) = pick("lastStartTime").or_else(|| pick("lastSessionModified")) {
                out.push((p.clone(), t));
            }
        }
        out
    }

    /// `listProjects()`, kept for thirty seconds.
    pub fn list(&self, db: &Db) -> Result<Vec<Project>> {
        let mut seen = self.seen.lock().unwrap();
        if let Some((at, list)) = seen.as_ref() {
            if at.elapsed() < TTL {
                return Ok(list.clone());
            }
        }
        let list = self.read(db)?;
        *seen = Some((Instant::now(), list.clone()));
        Ok(list)
    }

    fn read(&self, db: &Db) -> Result<Vec<Project>> {
        let from_claude: HashMap<String, f64> = self.last_used().into_iter().collect();
        let claude_order: Vec<String> = self.last_used().into_iter().map(|(p, _)| p).collect();
        let mut mine: Vec<(String, f64)> = vec![];
        for r in db.project_recency()? {
            let p = js::s(&r, "project_path").unwrap_or("").to_string();
            let at = js::f(&r, "at");
            mine.push((p, if at.is_nan() { 0.0 } else { at }));
        }
        let mine_map: HashMap<String, f64> = mine.iter().cloned().collect();
        // A Set in insertion order: the home scan, Claude Code's list, then the stories' own.
        let mut paths: Vec<String> = vec![];
        let mut have = HashSet::new();
        let mut add = |p: String, paths: &mut Vec<String>| {
            if have.insert(p.clone()) {
                paths.push(p);
            }
        };
        let scope = self.scope();
        if let Scope::Folder(root) = &scope {
            // A folder that is a repository itself is a project too: somebody may keep them all in one.
            if root.join(".git").exists() {
                add(root.to_string_lossy().to_string(), &mut paths);
            }
            for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let dir = root.join(&name).to_string_lossy().to_string();
                if !passed_over(&e, &name) && is_dir(&dir) {
                    add(dir, &mut paths);
                }
            }
        }
        let skip = home_skip_list();
        if scope == Scope::Home
            && let Ok(entries) = std::fs::read_dir(&self.home)
        {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') || skip.contains(name.as_str()) {
                    continue;
                }
                let dir = self.home.join(&name).to_string_lossy().to_string();
                if is_dir(&dir) {
                    add(dir, &mut paths);
                }
            }
        }
        for dir in claude_order.iter().filter(|_| scope == Scope::Home) {
            if dir.contains("/.claude-worktrees/") {
                continue;
            }
            if is_dir(dir) {
                add(dir.clone(), &mut paths);
            }
        }
        for (p, _) in &mine {
            if is_dir(p) {
                add(p.clone(), &mut paths);
            }
        }
        let home = self.home.to_string_lossy().to_string();
        paths.retain(|p| *p != home || scope == Scope::Folder(self.home.clone()));
        let mut list: Vec<Project> = paths
            .into_iter()
            .map(|dir| {
                let known = matches!(scope, Scope::Folder(_))
                    || from_claude.contains_key(&dir)
                    || mine_map.contains_key(&dir)
                    || Path::new(&dir).join(".git").exists()
                    || has_docs(Path::new(&dir))
                    || is_empty(&dir);
                Project {
                    name: project_name(&dir),
                    last_used: from_claude.get(&dir).copied().unwrap_or(0.0).max(mine_map.get(&dir).copied().unwrap_or(0.0)),
                    path: dir,
                    known,
                }
            })
            .collect();
        list.sort_by(|a, b| b.last_used.partial_cmp(&a.last_used).unwrap_or(Ordering::Equal).then_with(|| locale_compare(&a.name, &b.name)));
        Ok(list)
    }

    /// `rootOf(repo)`: a directory k0 knows, or None.
    pub fn root_of(&self, db: &Db, repo: &str) -> Result<Option<String>> {
        if repo.is_empty() {
            return Ok(None);
        }
        if self.list(db)?.iter().any(|p| p.path == repo) {
            return Ok(Some(repo.to_string()));
        }
        for s in db.list_stories()? {
            if js::s(&s, "project_path") == Some(repo) || js::s(&s, "work_path") == Some(repo) {
                return Ok(Some(repo.to_string()));
            }
        }
        // The same folder written another way — on Windows `\\?\C:\…` beside `C:\…`, or a short
        // name beside the long one: the folder on disk decides.
        let Ok(real) = std::fs::canonicalize(repo) else { return Ok(None) };
        let same = |p: &str| std::fs::canonicalize(p).is_ok_and(|q| q == real);
        if self.list(db)?.iter().any(|p| same(&p.path)) {
            return Ok(Some(repo.to_string()));
        }
        Ok(None)
    }
}

/// `onDisk(rows)`: only the rows whose `project_path` is a directory, asked once per path.
pub fn on_disk(rows: Vec<Row>) -> Vec<Row> {
    let mut alive: HashMap<String, bool> = HashMap::new();
    rows.into_iter()
        .filter(|r| {
            let p = js::s(r, "project_path").unwrap_or("").to_string();
            *alive.entry(p.clone()).or_insert_with(|| is_dir(&p))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_order() {
        assert_eq!(project_name("/Users/a/k0"), "k0");
        assert_eq!(locale_compare("alpha", "Beta"), Ordering::Less);
        assert_eq!(locale_compare("a", "A"), Ordering::Less);
        assert_eq!(locale_compare("k0-desk", "k0desk"), Ordering::Less);
        assert_eq!(locale_compare("x2", "xa"), Ordering::Less);
    }

    #[test]
    fn only_the_folder_that_was_chosen() {
        let dir = std::env::temp_dir().join(format!("k0-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["home/Contacts", "home/old", "work/shop/src", "work/notes", "work/.hidden", "work/node_modules"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("work/read me.txt"), "a file is not a project").unwrap();
        std::fs::write(dir.join("work/shop/main.rs"), "fn main() {}").unwrap();
        let claude = serde_json::json!({"projects": {(dir.join("home/old").to_string_lossy()): {"lastStartTime": 5}}});
        std::fs::write(dir.join("home/.claude.json"), claude.to_string()).unwrap();
        let db = Db::open(&dir.join("k0.db").to_string_lossy()).unwrap();
        let projects = Projects::new(dir.join("home"));
        let names = |p: &Projects| p.list(&db).unwrap().into_iter().map(|p| p.name).collect::<Vec<_>>();
        assert!(names(&projects).contains(&"old".to_string()), "as it always was");

        projects.look_in(Scope::Unchosen);
        assert_eq!(names(&projects), Vec::<String>::new(), "nothing is read before somebody says where");

        projects.look_in(Scope::Folder(dir.join("work")));
        assert_eq!(names(&projects), ["notes", "shop"], "the folders directly inside, git or not, and nothing of the home");
        assert!(projects.list(&db).unwrap().iter().all(|p| p.known), "each of them is on the board");

        projects.look_in(Scope::Folder(dir.join("gone")));
        assert_eq!(names(&projects), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn docs_are_found() {
        let dir = std::env::temp_dir().join(format!("k0-docs-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        assert!(!has_docs(&dir));
        assert!(is_empty(dir.join("a/b").to_str().unwrap()));
        std::fs::write(dir.join("a/b/notes.MD"), "x").unwrap();
        assert!(has_docs(&dir));
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}

//! `.k0/`, the readable copy of a repository's backlog: `server/mirror.js`, byte for byte. Files
//! old k0 writes and files this writes are the same files, and either reads the other's back.

use crate::db::{Db, NewEpic, NewStory};
use crate::js::{self, Row};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

const K0: &str = ".k0";
const STORY_SECTIONS: [&str; 10] = ["Why", "Prompt", "Discussion", "Decisions", "Out", "Themes", "Plan", "Verification", "UAT", "Log"];
const EPIC_SECTIONS: [&str; 6] = ["Why", "Discussion", "Decisions", "Out", "Themes", "Stories"];
const STORY_KEYS: [&str; 18] = [
    "key", "order", "epic", "parent", "state", "reason", "color", "type", "module", "starred", "keep_alive", "depends_on", "tickets", "sessions", "lang", "created",
    "updated", "completed",
];
const EPIC_KEYS: [&str; 7] = ["key", "order", "state", "reason", "lang", "created", "updated"];
/// What a `.k0/` file says when it puts something aside and gives no reason: k0 never lets that
/// happen, but a file written by hand can.
const NO_REASON: &str = "No reason was written down.";

type Fail = String;
type Out<T> = std::result::Result<T, Fail>;

fn io_sentence(e: &std::io::Error, op: &str, p: &Path) -> String {
    use std::io::ErrorKind::*;
    let what = match e.kind() {
        PermissionDenied => "permission denied",
        NotFound => "no such file or directory",
        AlreadyExists => "file already exists",
        ReadOnlyFilesystem => "read-only file system",
        IsADirectory => "illegal operation on a directory",
        NotADirectory => "not a directory",
        StorageFull => "no space left on device",
        _ => return format!("{e}, {op} '{}'", p.display()),
    };
    format!("{what}, {op} '{}'", p.display())
}

fn db_fail(e: crate::db::Error) -> Fail {
    e.0
}

// ── Where it may write ───────────────────────────────────────────────────────

fn real(p: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(p).ok()
}

/// `path.resolve(dir, ...parts)`: joined and normalised, without touching the disk.
fn resolve(dir: &Path, rel: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for c in dir.join(rel).components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

fn where_(repo: &str) -> Option<PathBuf> {
    let base = real(Path::new(repo))?;
    if !std::fs::metadata(&base).map(|m| m.is_dir()).unwrap_or(false) || !base.join(".git").exists() {
        return None;
    }
    let dir = base.join(K0);
    match real(&dir) {
        Some(found) if found != dir => None,
        _ => Some(dir),
    }
}

fn there(repo: &str) -> bool {
    where_(repo).is_some()
}

fn inside(repo: &str, rel: &str) -> Out<PathBuf> {
    let Some(dir) = where_(repo) else {
        return Err(format!("mirror.js has nowhere to write: {repo} is not a repository it may put a {K0}/ in"));
    };
    let target = if rel.is_empty() { dir.clone() } else { resolve(&dir, rel) };
    if target != dir && !target.starts_with(&dir) {
        return Err(format!("mirror.js will not touch {}: it is outside {}", target.display(), dir.display()));
    }
    if let Some(found) = real(&target) {
        if found != target && !found.starts_with(&dir) {
            return Err(format!("mirror.js will not touch {}: it leads to {}, outside {}", target.display(), found.display(), dir.display()));
        }
    }
    Ok(target)
}

fn put(repo: &str, rel: &str, text: &str) -> Out<PathBuf> {
    let file = inside(repo, rel)?;
    if let Some(p) = file.parent() {
        std::fs::create_dir_all(p).map_err(|e| io_sentence(&e, "mkdir", p))?;
    }
    std::fs::write(&file, text).map_err(|e| io_sentence(&e, "open", &file))?;
    Ok(file)
}

fn attempt_sentence(e: Fail) -> String {
    format!("The {K0}/ copy could not be written: {}", e)
}

// ── Names ────────────────────────────────────────────────────────────────────

/// `slug(title)`.
pub fn slug(title: &str) -> String {
    let lower = title.to_lowercase();
    let mut s = String::new();
    let mut dash = false;
    for c in lower.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            s.push(c);
            dash = false;
        } else if !dash {
            s.push('-');
            dash = true;
        }
    }
    let s = s.trim_matches('-');
    let cut: String = s.chars().take(40).collect();
    cut.trim_end_matches('-').to_string()
}

fn file_name(key: &str, title: &str) -> String {
    let s = slug(title);
    if s.is_empty() { format!("{key}.md") } else { format!("{key}-{s}.md") }
}

/// `^${key}(-.*)?\.md$`.
fn is_mine(name: &str, key: &str) -> bool {
    let Some(rest) = name.strip_prefix(key) else { return false };
    let Some(mid) = rest.strip_suffix(".md") else { return false };
    mid.is_empty() || (mid.starts_with('-') && !mid.contains('\n'))
}

fn list_dir(dir: &Path) -> Out<Vec<String>> {
    Ok(std::fs::read_dir(dir)
        .map_err(|e| io_sentence(&e, "scandir", dir))?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect())
}

fn place(repo: &str, folder: &str, key: &str, title: &str) -> Out<String> {
    let want = file_name(key, title);
    let dir = inside(repo, folder)?;
    if dir.exists() {
        for name in list_dir(&dir)? {
            if name == want || !is_mine(&name, key) {
                continue;
            }
            let from = inside(repo, &format!("{folder}/{name}"))?;
            let to = inside(repo, &format!("{folder}/{want}"))?;
            std::fs::rename(&from, &to).map_err(|e| io_sentence(&e, "rename", &from))?;
        }
    }
    Ok(format!("{folder}/{want}"))
}

// ── Headings inside a section ────────────────────────────────────────────────

fn fence_of(line: &str) -> Option<char> {
    let t = line.trim_start_matches(js::is_js_space_pub);
    if t.starts_with("```") {
        Some('`')
    } else if t.starts_with("~~~") {
        Some('~')
    } else {
        None
    }
}

/// Each line with whether it is inside a fenced block. Fence lines count as fenced.
fn walk(text: &str) -> Vec<(&str, bool)> {
    let mut fence: Option<char> = None;
    let mut out = vec![];
    for line in text.split('\n') {
        match fence_of(line) {
            None => out.push((line, fence.is_some())),
            Some(f) => {
                if fence.is_none() {
                    fence = Some(f);
                } else if fence == Some(f) {
                    fence = None;
                }
                out.push((line, true));
            }
        }
    }
    out
}

fn shift_headings(text: &str, by: i32) -> String {
    walk(text)
        .into_iter()
        .map(|(line, fenced)| {
            if fenced {
                return line.to_string();
            }
            let n = line.chars().take_while(|c| *c == '#').count();
            let after = &line[n..];
            if (2..=6).contains(&n) && after.chars().next().map(js::is_js_space_pub).unwrap_or(false) {
                let level = (n as i32 + by).clamp(2, 6) as usize;
                format!("{}{}", "#".repeat(level), after)
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn deepen(t: &str) -> String {
    shift_headings(t, 1)
}

fn lift(t: &str) -> String {
    shift_headings(t, -1)
}

fn is_h1(line: &str) -> bool {
    let mut cs = line.chars();
    cs.next() == Some('#')
        && {
            let rest: String = cs.collect();
            let ws = rest.chars().take_while(|c| js::is_js_space_pub(*c)).count();
            ws >= 1 && rest.chars().nth(ws).map(|c| !js::is_js_space_pub(c)).unwrap_or(false)
        }
}

/// `/^##\s+(.+?)\s*$/`.
fn heading(line: &str) -> Option<String> {
    let rest = line.strip_prefix("##")?;
    let ws = rest.chars().take_while(|c| js::is_js_space_pub(*c)).count();
    if ws == 0 {
        return None;
    }
    let tail: String = rest.chars().skip(ws).collect();
    if tail.is_empty() {
        // `.+?` takes the last of the blanks when there is nothing else.
        return if ws >= 2 { rest.chars().nth(ws - 1).map(|c| c.to_string()) } else { None };
    }
    Some(js::trim_end(&tail).to_string())
}

// ── Printing ─────────────────────────────────────────────────────────────────

fn page(blocks: Vec<Option<String>>) -> String {
    blocks
        .into_iter()
        .map(|b| b.map(|b| js::trim_end(&b).to_string()).unwrap_or_default())
        .filter(|b| !b.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
        + "\n"
}

fn front_matter(pairs: Vec<(String, Option<String>)>) -> String {
    let mut lines = vec!["---".to_string()];
    for (k, v) in pairs {
        if let Some(v) = v {
            lines.push(format!("{k}: {v}"));
        }
    }
    lines.push("---".into());
    lines.join("\n")
}

fn section(name: &str, text: &str) -> Option<String> {
    let body = js::trim(text);
    if body.is_empty() { None } else { Some(format!("## {name}\n\n{body}")) }
}

fn text_of(v: Option<&Value>) -> String {
    js::str_or_empty(v)
}

fn prose(name: &str, text: Option<&Value>) -> Option<String> {
    section(name, &deepen(js::trim(&text_of(text))))
}

fn stamp(v: Option<&Value>) -> Option<String> {
    let n = js::opt_number(v);
    if n.is_nan() || n == 0.0 { None } else { Some(js::iso(n as i64)) }
}

fn day(v: Option<&Value>) -> String {
    let n = js::opt_number(v);
    let n = if n.is_nan() { 0 } else { n as i64 };
    js::iso(n)[..10].to_string()
}

fn val(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "null".into(),
        Some(v) => js::to_string(v),
    }
}

/// The reason a postponed or discarded story or epic was given, on one line; None for anything
/// else.
fn reason_line(row: &Row) -> Option<String> {
    if !crate::db::is_parked(js::s(row, "state")) {
        return None;
    }
    let r = NL_RUN.replace_all(&text_of(row.get("state_reason")), " ").to_string();
    let r = js::trim(&r);
    Some(if r.is_empty() { NO_REASON.to_string() } else { r.to_string() })
}

fn rounds_block(rounds: &[Row]) -> String {
    rounds
        .iter()
        .map(|r| {
            let head = if js::t(r, "estimated_total") {
                format!("### Round {} of {}", val(r.get("n")), val(r.get("estimated_total")))
            } else {
                format!("### Round {}", val(r.get("n")))
            };
            let pick = |k: &str| match r.get(k) {
                Some(v) if js::truthy(v) => js::to_string(v),
                _ => String::new(),
            };
            let q = js::trim_end(&format!("**Q** {}", deepen(&pick("question")))).to_string();
            let a = js::trim_end(&format!("**A** {}", deepen(&pick("answer")))).to_string();
            [head, q, a].join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn kind_of(d: &Row) -> &str {
    js::s(d, "kind").filter(|k| !k.is_empty()).unwrap_or("rule")
}

/// The decisions of one kind, each on its line: a rule as it is, something left out with the
/// story it went to later, a theme with the theme's name in front. A decision superseded by one
/// of another kind still names it, which is why the whole list comes in.
fn decisions_block(decisions: &[Row], kind: &str) -> String {
    let label_of = |id: &Value| -> Option<String> {
        decisions.iter().find(|d| d.get("id") == Some(id)).and_then(|d| d.get("label")).map(js::to_string)
    };
    decisions
        .iter()
        .filter(|d| kind_of(d) == kind)
        .map(|d| {
            let by = match d.get("superseded_by") {
                Some(v) if js::truthy(v) => label_of(v),
                _ => None,
            };
            let from = match d.get("from") {
                Some(v) if js::truthy(v) => format!(" *(from {})*", js::to_string(v)),
                _ => String::new(),
            };
            let by = by.filter(|b| !b.is_empty()).map(|b| format!(" *(superseded by {b})*")).unwrap_or_default();
            let later = match d.get("later_key") {
                Some(v) if js::truthy(v) && kind == "out" => format!(" *(later {})*", js::to_string(v)),
                _ => String::new(),
            };
            let theme = match d.get("theme") {
                Some(v) if js::truthy(v) && kind == "theme" => format!("{} — ", js::to_string(v)),
                _ => String::new(),
            };
            format!("- **{}** {theme}{}{later}{from}{by}", val(d.get("label")), val(d.get("text")))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

static NL_RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\n\s*").unwrap());

fn checks_block(items: &[Row]) -> String {
    items
        .iter()
        .map(|c| {
            let mark = match js::s(c, "state") {
                Some("pass") => "x",
                Some("fail") => "!",
                Some("skip") => "-",
                _ => " ",
            };
            let t = NL_RUN.replace_all(&text_of(c.get("text")), " ").to_string();
            let line = format!("- [{mark}] {}. {}", val(c.get("n")), js::trim(&t));
            let ev = text_of(c.get("evidence"));
            let why = js::trim(&ev);
            if why.is_empty() { line } else { format!("{line}\n  {}", why.split('\n').collect::<Vec<_>>().join("\n  ")) }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn verification_block(db: &Db, story_id: i64, checks: &[Row]) -> Out<String> {
    let label: HashMap<Option<i64>, String> = db
        .effective_decisions(story_id)
        .map_err(db_fail)?
        .iter()
        .map(|d| (js::i(d, "id"), val(d.get("label"))))
        .collect();
    let mut runs: Vec<(f64, Vec<Row>)> = vec![];
    for c in db.list_decision_checks(story_id).map_err(db_fail)? {
        if !label.contains_key(&js::i(&c, "decision_id")) {
            continue;
        }
        let run = js::f(&c, "run");
        match runs.iter_mut().find(|(r, _)| *r == run) {
            Some((_, list)) => list.push(c),
            None => runs.push((run, vec![c])),
        }
    }
    runs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut blocks: Vec<String> = runs
        .iter()
        .map(|(run, list)| {
            let mut lines = vec![format!("### Run {}", js::number_text(*run))];
            for c in list {
                let ev = NL_RUN.replace_all(&text_of(c.get("evidence")), " ").to_string();
                let why = js::trim(&ev);
                lines.push(format!(
                    "- **{}** {}{}",
                    label[&js::i(c, "decision_id")],
                    val(c.get("verdict")),
                    if why.is_empty() { String::new() } else { format!(" — {why}") }
                ));
            }
            lines.join("\n")
        })
        .collect();
    if !checks.is_empty() {
        blocks.push(checks_block(checks));
    }
    Ok(blocks.join("\n\n"))
}

fn log_block(entries: &[Row]) -> String {
    entries
        .iter()
        .map(|e| {
            let who = match e.get("session_id") {
                Some(v) if js::truthy(v) => format!(" · session {}", js::to_string(v)),
                _ => String::new(),
            };
            let t = text_of(e.get("text"));
            let mut parts = t.split('\n');
            let first = parts.next().unwrap_or("").to_string();
            let mut lines = vec![first];
            for l in parts {
                lines.push(if js::trim(l).is_empty() { String::new() } else { format!("  {l}") });
            }
            format!("- {}{who} — {}", day(e.get("at")), lines.join("\n"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `matter(md)` from `web/md.js`: the front matter as lowercased keys, and the body.
pub fn matter(md: &str) -> (Map<String, Value>, String) {
    let text = md.replace('\0', "").replace("\r\n", "\n").replace('\r', "\n");
    static FM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^---\n((?s:.*?))\n---\n?").unwrap());
    static KV: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([A-Za-z_][A-Za-z0-9_ -]*):\s*(.*)$").unwrap());
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)^["'](.*)["']$"#).unwrap());
    let Some(m) = FM.captures(&text) else { return (Map::new(), text) };
    let mut data = Map::new();
    for line in m[1].split('\n') {
        let Some(kv) = KV.captures(line) else { continue };
        let key = js::trim(&kv[1]).to_lowercase();
        let v = js::trim(&kv[2]);
        let v = QUOTED.replace(v, "$1").to_string();
        data.insert(key, Value::String(v));
    }
    let body = text[m[0].len()..].to_string();
    (data, body)
}

struct Parsed {
    lead: Vec<String>,
    sections: Vec<(String, Vec<String>)>,
}

fn split(body: &str) -> Parsed {
    let mut lead = vec![];
    let mut sections: Vec<(String, Vec<String>)> = vec![];
    for (line, fenced) in walk(body) {
        if !fenced {
            if let Some(h) = heading(line) {
                sections.push((h, vec![]));
                continue;
            }
        }
        match sections.last_mut() {
            Some((_, lines)) => lines.push(line.to_string()),
            None => lead.push(line.to_string()),
        }
    }
    Parsed { lead, sections }
}

fn existing(file: &Path) -> (Map<String, Value>, String) {
    match std::fs::read(file) {
        Ok(b) => matter(&String::from_utf8_lossy(&b)),
        Err(_) => (Map::new(), String::new()),
    }
}

fn kept_sections(body: &str, known: &[&str]) -> Vec<Option<String>> {
    split(body)
        .sections
        .into_iter()
        .filter(|(h, _)| !known.contains(&h.as_str()))
        .map(|(h, lines)| {
            let mut all = vec![format!("## {h}")];
            all.extend(lines);
            Some(js::trim_end(&all.join("\n")).to_string())
        })
        .collect()
}

fn kept_keys(data: &Map<String, Value>, known: &[&str]) -> Vec<(String, Option<String>)> {
    data.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(k, v)| (k.clone(), Some(js::to_string(v)))).collect()
}

/// `/\n\s*\n/` splitting, as `String.prototype.split` with that regex does it.
fn paragraphs(lines: &[String]) -> Vec<String> {
    let joined = lines.join("\n");
    let t = js::trim(&joined);
    let chars: Vec<char> = t.chars().collect();
    let mut out = vec![];
    let mut cur = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\n' {
            // The furthest newline reachable through whitespace alone.
            let mut j = i + 1;
            let mut last_nl = None;
            while j < chars.len() && js::is_js_space_pub(chars[j]) {
                if chars[j] == '\n' {
                    last_nl = Some(j);
                }
                j += 1;
            }
            if let Some(end) = last_nl {
                out.push(std::mem::take(&mut cur));
                i = end + 1;
                continue;
            }
        }
        cur.push(chars[i]);
        i += 1;
    }
    out.push(cur);
    out.into_iter().filter(|p| !js::trim(p).is_empty()).collect()
}

fn after_heading(lead: &[String]) -> Vec<String> {
    let at = lead.iter().position(|l| is_h1(l)).map(|i| i + 1).unwrap_or(0);
    lead[at..].to_vec()
}

/// `keptLead(prev, printed)`: everything above the first heading except the standfirst, which is
/// printed from the database. `printed` says whether a standfirst goes out this time — an epic has
/// none, nor does a story with an empty description — and only then is the first paragraph of the
/// previous file left out.
///
/// Old k0 calls this without `printed` from `storyFile`, so the description it has just printed is
/// kept once more as a "hand-written" paragraph and the file grows by one copy per write. The Rust
/// engine passes it, as the comment in mirror.js intends: the description is written once. This is
/// the one place the two programs write a different `.k0/` file on purpose (`docs/contract.md` §10).
fn kept_lead(body: &str, printed: bool) -> String {
    paragraphs(&after_heading(&split(body).lead)).into_iter().skip(if printed { 1 } else { 0 }).collect::<Vec<_>>().join("\n\n")
}

// ── Writing ──────────────────────────────────────────────────────────────────

/// The outcome of a write: `Ok(())`, or the sentence for the answer's `mirror` key.
pub type Note = Option<String>;

pub fn write_story(db: &Db, enabled: bool, story_id: i64) -> Note {
    let Ok(Some(story)) = db.get_story(story_id) else { return None };
    let repo = js::s(&story, "project_path").unwrap_or("").to_string();
    if !enabled || !there(&repo) {
        return None;
    }
    let r = (|| -> Out<()> {
        story_file(db, &story)?;
        if let Some(e) = js::i(&story, "epic_id").filter(|e| *e != 0) {
            if let Some(epic) = db.get_epic(e).map_err(db_fail)? {
                epic_file(db, &epic)?;
            }
        }
        Ok(())
    })();
    r.err().map(attempt_sentence)
}

fn story_file(db: &Db, story: &Row) -> Out<PathBuf> {
    let repo = js::s(story, "project_path").unwrap_or("").to_string();
    let id = js::i(story, "id").unwrap_or(0);
    let key = val(story.get("key"));
    ensure_readme(&repo)?;
    let rel = place(&repo, "stories", &key, &text_of(story.get("title")))?;
    let (prev_data, prev_body) = existing(&inside(&repo, &rel)?);
    let epic = match js::i(story, "epic_id").filter(|e| *e != 0) {
        Some(e) => db.get_epic(e).map_err(db_fail)?,
        None => None,
    };
    let parent = match js::i(story, "parent_story_id").filter(|e| *e != 0) {
        Some(p) => db.get_story(p).map_err(db_fail)?,
        None => None,
    };
    let mut decisions: Vec<Row> = vec![];
    if let Some(e) = &epic {
        for mut d in db.epic_decisions(js::i(e, "id").unwrap_or(0)).map_err(db_fail)? {
            d.insert("from".into(), js::or_null(e, "key"));
            decisions.push(d);
        }
    }
    for mut d in db.list_decisions(id).map_err(db_fail)? {
        let n = val(d.get("n"));
        d.insert("label".into(), format!("D{n}").into());
        decisions.push(d);
    }
    let checks = db.list_check_items(id).map_err(db_fail)?;
    let sessions: Vec<String> = db
        .list_sessions(id)
        .map_err(db_fail)?
        .iter()
        .filter_map(|s| s.get("session_id").filter(|v| js::truthy(v)).map(js::to_string))
        .collect();
    let deps: Vec<String> = db.dependencies_of(id).map_err(db_fail)?.iter().map(|d| val(d.get("key"))).collect();

    // Their numbers and where they stand, and nothing else: what a client wrote, and who they are,
    // never go into a file that git keeps.
    let tickets: Vec<String> = db
        .tickets_of_story(id)
        .map_err(db_fail)?
        .iter()
        .map(|t| format!("{} {}", js::to_string(&t["key"]), js::to_string(&t["status"])))
        .collect();

    let order = match story.get("sort_hint") {
        None | Some(Value::Null) => "0".to_string(),
        Some(v) => js::to_string(v),
    };
    let color = match story.get("color") {
        Some(v) if js::truthy(v) => js::to_string(v),
        _ => "yellow".into(),
    };
    let lang = match story.get("lang") {
        Some(v) if js::truthy(v) => js::to_string(v),
        _ => String::new(),
    };
    let mut pairs: Vec<(String, Option<String>)> = vec![
        ("key".into(), Some(key.clone())),
        ("order".into(), Some(order)),
        ("epic".into(), epic.as_ref().map(|e| val(e.get("key")))),
        ("parent".into(), parent.as_ref().map(|p| val(p.get("key")))),
        ("state".into(), Some(val(story.get("state")))),
        ("reason".into(), reason_line(story)),
        ("color".into(), Some(color)),
        // Written only when there is one, so a story nobody labelled keeps the file it had.
        ("type".into(), Some(text_of(story.get("type"))).filter(|t| !t.is_empty())),
        ("module".into(), Some(text_of(story.get("module"))).filter(|m| !m.is_empty())),
        ("starred".into(), Some(if js::t(story, "starred") { "true" } else { "false" }.into())),
        ("keep_alive".into(), if js::t(story, "keep_alive") { Some("true".into()) } else { None }),
        ("depends_on".into(), Some(format!("[{}]", deps.join(", ")))),
        ("tickets".into(), Some(format!("[{}]", tickets.join(", "))).filter(|_| !tickets.is_empty())),
        ("sessions".into(), Some(format!("[{}]", sessions.join(", ")))),
        ("lang".into(), Some(lang)),
        ("created".into(), stamp(story.get("created_at"))),
        ("updated".into(), stamp(story.get("updated_at"))),
        ("completed".into(), stamp(story.get("completed_at"))),
    ];
    pairs.extend(kept_keys(&prev_data, &STORY_KEYS));

    let mut blocks = vec![
        Some(front_matter(pairs)),
        Some(format!("# {key} · {}", val(story.get("title")))),
        Some(deepen(js::trim(&text_of(story.get("description"))))),
        Some(kept_lead(&prev_body, !js::trim(&text_of(story.get("description"))).is_empty())),
        Some(js::trim_end(&format!("## Why\n\n{}", deepen(js::trim(&text_of(story.get("body")))))).to_string()),
        prose("Prompt", story.get("prompt")),
        section("Discussion", &rounds_block(&db.list_rounds(Some(id), None).map_err(db_fail)?)),
        section("Decisions", &decisions_block(&decisions, "rule")),
        section("Out", &decisions_block(&decisions, "out")),
        section("Themes", &decisions_block(&decisions, "theme")),
        prose("Plan", story.get("plan")),
        section("Verification", &verification_block(db, id, &checks)?),
        section("UAT", &crate::uat::written(&db.uat(id).map_err(db_fail)?)),
        section("Log", &log_block(&db.list_log(id).map_err(db_fail)?)),
    ];
    blocks.extend(kept_sections(&prev_body, &STORY_SECTIONS));
    put(&repo, &rel, &page(blocks))
}

pub fn write_epic(db: &Db, enabled: bool, epic_id: i64) -> Note {
    let Ok(Some(epic)) = db.get_epic(epic_id) else { return None };
    if !enabled || !there(js::s(&epic, "project_path").unwrap_or("")) {
        return None;
    }
    epic_file(db, &epic).err().map(attempt_sentence)
}

fn epic_file(db: &Db, epic: &Row) -> Out<PathBuf> {
    let repo = js::s(epic, "project_path").unwrap_or("").to_string();
    let id = js::i(epic, "id").unwrap_or(0);
    let key = val(epic.get("key"));
    ensure_readme(&repo)?;
    let rel = place(&repo, "epics", &key, &text_of(epic.get("title")))?;
    let (prev_data, prev_body) = existing(&inside(&repo, &rel)?);
    let stories: Vec<Row> = db.stories_of_epic(id).map_err(db_fail)?.into_iter().filter(|s| !js::t(s, "parent_story_id")).collect();
    // Put aside on purpose counts neither way, as on the board.
    let counted: Vec<&Row> = stories.iter().filter(|s| !crate::db::is_parked(js::s(s, "state"))).collect();
    let done = counted.iter().filter(|s| js::s(s, "state") == Some("Done")).count();
    let decisions: Vec<Row> = db
        .list_epic_decisions(id)
        .map_err(db_fail)?
        .into_iter()
        .map(|mut d| {
            let n = val(d.get("n"));
            d.insert("label".into(), format!("D{n}").into());
            d
        })
        .collect();
    let mut list = vec![format!("{done}/{} done", counted.len()), String::new()];
    for s in &stories {
        let why = reason_line(s).map(|r| format!(": {r}")).unwrap_or_default();
        list.push(format!("- **{}** · {} — {}{why}", val(s.get("key")), val(s.get("title")), val(s.get("state"))));
    }
    let order = match epic.get("sort_hint") {
        None | Some(Value::Null) => "0".to_string(),
        Some(v) => js::to_string(v),
    };
    let lang = match epic.get("lang") {
        Some(v) if js::truthy(v) => js::to_string(v),
        _ => String::new(),
    };
    let mut pairs: Vec<(String, Option<String>)> = vec![
        ("key".into(), Some(key.clone())),
        ("order".into(), Some(order)),
        ("state".into(), Some(val(epic.get("state")))),
        ("reason".into(), reason_line(epic)),
        ("lang".into(), Some(lang)),
        ("created".into(), stamp(epic.get("created_at"))),
        ("updated".into(), stamp(epic.get("updated_at"))),
    ];
    pairs.extend(kept_keys(&prev_data, &EPIC_KEYS));
    let mut blocks = vec![
        Some(front_matter(pairs)),
        Some(format!("# {key} · {}", val(epic.get("title")))),
        Some(kept_lead(&prev_body, false)),
        Some(js::trim_end(&format!("## Why\n\n{}", deepen(js::trim(&text_of(epic.get("body")))))).to_string()),
        section("Discussion", &rounds_block(&db.list_rounds(None, Some(id)).map_err(db_fail)?)),
        section("Decisions", &decisions_block(&decisions, "rule")),
        section("Out", &decisions_block(&decisions, "out")),
        section("Themes", &decisions_block(&decisions, "theme")),
        section("Stories", &list.join("\n")),
    ];
    blocks.extend(kept_sections(&prev_body, &EPIC_SECTIONS));
    put(&repo, &rel, &page(blocks))
}

pub const README: &str = "# .k0

This folder is k0's readable copy of the backlog for this repository. The board's database is
the source of truth: every file here is printed from it whenever the epic or the story changes,
whole, so a file can never end up claiming something the board does not.

- `epics/` — one file per epic: why it exists, the rounds of questions it came out of, the
  decisions taken, and the stories under it.
- `stories/` — one file per story or task: why, the discussion, the decisions, the plan, the
  counter-check and the log of what happened.

Write in them if you like: anything under a heading k0 does not print is left exactly where you
put it, and so is anything you add to the header at the top or to the notes under the title.
Everything else is rewritten on the next change.

Commit the folder. It is the only copy of this work that outlives the database, and k0 reads it
back when it opens a repository it has no stories for.

That is also why the board's git mark went from a tick to a dot the day this folder appeared:
it is honest — there is something here that is not committed yet — and committing it puts the
mark back. If you would rather k0 never wrote any of this, switch the backlog off in its
settings: no folder is created in any repository after that.
";

fn ensure_readme(repo: &str) -> Out<()> {
    if !inside(repo, "README.md")?.exists() {
        put(repo, "README.md", README)?;
    }
    Ok(())
}

/// `syncRepo(repo)`: every epic and story file, and the README once.
pub fn sync_repo(db: &Db, enabled: bool, repo: &str) -> Value {
    if !enabled || !there(repo) {
        return json!({"epics": 0, "stories": 0, "error": null});
    }
    let r = (|| -> Out<(usize, usize)> {
        let epics = db.list_epics(Some(repo)).map_err(db_fail)?;
        let stories = db.stories_of_project(repo).map_err(db_fail)?;
        if epics.is_empty() && stories.is_empty() {
            return Ok((0, 0));
        }
        ensure_readme(repo)?;
        for e in &epics {
            epic_file(db, e)?;
        }
        for s in &stories {
            story_file(db, s)?;
        }
        Ok((epics.len(), stories.len()))
    })();
    match r {
        Ok((e, s)) => json!({"epics": e, "stories": s, "error": null}),
        Err(e) => json!({"epics": 0, "stories": 0, "error": attempt_sentence(e)}),
    }
}

fn drop_file(folder: &str, key: &str, repo: &str) -> Note {
    if !there(repo) {
        return None;
    }
    let t = js::trim(key);
    let digits = t.strip_prefix('K').unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let r = (|| -> Out<()> {
        let dir = inside(repo, folder)?;
        if !dir.exists() {
            return Ok(());
        }
        let k = format!("K{digits}");
        for name in list_dir(&dir)? {
            if !is_mine(&name, &k) {
                continue;
            }
            let f = inside(repo, &format!("{folder}/{name}"))?;
            std::fs::remove_file(&f).map_err(|e| io_sentence(&e, "unlink", &f))?;
        }
        Ok(())
    })();
    r.err().map(attempt_sentence)
}

pub fn remove_story(key: &str, repo: &str) -> Note {
    drop_file("stories", key, repo)
}

pub fn remove_epic(key: &str, repo: &str) -> Note {
    drop_file("epics", key, repo)
}

/// A key that changed (`K~3` numbered by the cloud): the old file goes, the new one is written.
pub fn rename_key(db: &Db, enabled: bool, kind: &str, id: i64, old_key: &str) -> Note {
    let row = if kind == "epic" { db.get_epic(id) } else { db.get_story(id) };
    let Ok(Some(row)) = row else { return None };
    let repo = js::s(&row, "project_path").unwrap_or("").to_string();
    if !there(&repo) {
        return None;
    }
    let folder = if kind == "epic" { "epics" } else { "stories" };
    let _ = (|| -> Out<()> {
        let dir = inside(&repo, folder)?;
        if !dir.exists() {
            return Ok(());
        }
        for name in list_dir(&dir)? {
            if is_mine(&name, old_key) {
                let f = inside(&repo, &format!("{folder}/{name}"))?;
                let _ = std::fs::remove_file(f);
            }
        }
        Ok(())
    })();
    if kind == "epic" { write_epic(db, enabled, id) } else { write_story(db, enabled, id) }
}

// ── Reading ──────────────────────────────────────────────────────────────────

fn text_lines(lines: &[String]) -> String {
    js::trim(&lines.join("\n")).to_string()
}

fn section_lines<'a>(sections: &'a [(String, Vec<String>)], name: &str) -> &'a [String] {
    sections.iter().find(|(h, _)| h == name).map(|(_, l)| l.as_slice()).unwrap_or(&[])
}

fn prose_text(sections: &[(String, Vec<String>)], name: &str) -> String {
    lift(&text_lines(section_lines(sections, name)))
}

fn list_value(v: Option<&Value>) -> Vec<String> {
    let s = js::str_or_empty(v);
    let s = s.strip_prefix('[').unwrap_or(&s);
    let s = s.strip_suffix(']').unwrap_or(s);
    s.split(',').map(|x| js::trim(x).to_string()).filter(|x| !x.is_empty()).collect()
}

fn key_number(v: Option<&Value>) -> Option<i64> {
    crate::backlog::key_number(v).map(|f| f as i64)
}

fn moment(v: Option<&Value>) -> Option<i64> {
    js::parse_date(&js::str_or_empty(v))
}

struct Round {
    n: i64,
    estimated_total: i64,
    question: String,
    answer: String,
}

fn parse_rounds(lines: &[String]) -> Vec<Round> {
    static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^###\s+Round\s+([0-9]+)(?:\s+of\s+(?:about\s+)?([0-9]+))?").unwrap());
    static Q: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\*\*Q\*\*\s?(.*)$").unwrap());
    static A: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\*\*A\*\*\s?(.*)$").unwrap());
    let mut rounds: Vec<(i64, i64, Vec<String>, Vec<String>)> = vec![];
    let mut field: Option<bool> = None; // Some(true) = question
    for line in lines {
        if let Some(h) = HEAD.captures(line) {
            rounds.push((h[1].parse().unwrap_or(0), h.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(0), vec![], vec![]));
            field = None;
            continue;
        }
        let Some(cur) = rounds.last_mut() else { continue };
        if let Some(q) = Q.captures(line) {
            field = Some(true);
            cur.2.push(q[1].to_string());
            continue;
        }
        if let Some(a) = A.captures(line) {
            field = Some(false);
            cur.3.push(a[1].to_string());
            continue;
        }
        match field {
            Some(true) => cur.2.push(line.clone()),
            Some(false) => cur.3.push(line.clone()),
            None => {}
        }
    }
    rounds
        .into_iter()
        .map(|(n, e, q, a)| Round { n, estimated_total: e, question: lift(&text_lines(&q)), answer: lift(&text_lines(&a)) })
        .collect()
}

struct ParsedDecision {
    n: i64,
    text: String,
    superseded_by_n: Option<i64>,
    kind: &'static str,
    theme: Option<String>,
    later_key: Option<i64>,
}

fn parse_decisions(lines: &[String], kind: &'static str) -> Vec<ParsedDecision> {
    static D: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^-\s+\*\*D([0-9]+)\*\*\s+(.*?)(?:\s*\*\(superseded by D([0-9]+)\)\*)?\s*$").unwrap());
    static THEME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(costs|alarms|privacy)\s+—\s+(.*)$").unwrap());
    static LATER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.*?)\s*\*\(later K([0-9]+)\)\*$").unwrap());
    lines
        .iter()
        .filter_map(|l| D.captures(l))
        .map(|m| {
            let mut text = js::trim(&m[2]).to_string();
            let mut theme = None;
            let mut later_key = None;
            if kind == "theme" {
                let found = THEME.captures(&text).map(|t| (t[1].to_string(), js::trim(&t[2]).to_string()));
                if let Some((t, rest)) = found {
                    theme = Some(t);
                    text = rest;
                }
            }
            if kind == "out" {
                let found = LATER.captures(&text).map(|l| (l[2].parse::<i64>().ok(), js::trim(&l[1]).to_string()));
                if let Some((k, rest)) = found {
                    later_key = k;
                    text = rest;
                }
            }
            // A theme line that does not say which theme reads back as a rule, not as nothing.
            let kind = if kind == "theme" && theme.is_none() { "rule" } else { kind };
            ParsedDecision {
                n: m[1].parse().unwrap_or(0),
                text,
                superseded_by_n: m.get(3).and_then(|x| x.as_str().parse().ok()),
                kind,
                theme,
                later_key,
            }
        })
        .collect()
}

/// Every decision of a file: the rules under Decisions, what was left out under Out, the themes
/// under Themes. They share one numbering, as they do in the database.
fn parse_all_decisions(sections: &[(String, Vec<String>)]) -> Vec<ParsedDecision> {
    let mut all = parse_decisions(section_lines(sections, "Decisions"), "rule");
    all.extend(parse_decisions(section_lines(sections, "Out"), "out"));
    all.extend(parse_decisions(section_lines(sections, "Themes"), "theme"));
    all
}

struct Verdict {
    epic_key: Option<String>,
    decision_n: i64,
    verdict: String,
    evidence: String,
}

fn parse_verification(lines: &[String]) -> (Vec<(i64, Vec<Verdict>)>, Vec<Value>) {
    static RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^###\s+Run\s+([0-9]+)").unwrap());
    static V: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^-\s+\*\*(?:(K[0-9]+)·)?D([0-9]+)\*\*\s+(kept|violated|na)(?:\s+—\s+(.*))?\s*$").unwrap());
    static BOX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-\s+\[(.?)\]\s+(?:([0-9]+)\.\s+)?(.*)$").unwrap());
    static INDENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s{2,}\S").unwrap());
    let mut runs: Vec<(i64, Vec<Verdict>)> = vec![];
    let mut checks: Vec<Map<String, Value>> = vec![];
    let mut run: Option<i64> = None;
    let mut item: Option<usize> = None;
    for line in lines {
        if let Some(h) = RUN.captures(line) {
            let r: i64 = h[1].parse().unwrap_or(0);
            run = Some(r);
            item = None;
            if !runs.iter().any(|(x, _)| *x == r) {
                runs.push((r, vec![]));
            }
            continue;
        }
        if let (Some(v), Some(r)) = (V.captures(line), run.filter(|r| *r != 0)) {
            item = None;
            let list = &mut runs.iter_mut().find(|(x, _)| *x == r).unwrap().1;
            list.push(Verdict {
                epic_key: v.get(1).map(|m| m.as_str().to_string()),
                decision_n: v[2].parse().unwrap_or(0),
                verdict: v[3].to_string(),
                evidence: js::trim(v.get(4).map(|m| m.as_str()).unwrap_or("")).to_string(),
            });
            continue;
        }
        if let Some(b) = BOX.captures(line) {
            let state = match &b[1] {
                "x" | "X" => "pass",
                "!" => "fail",
                "-" => "skip",
                _ => "todo",
            };
            let mut m = Map::new();
            m.insert("text".into(), js::trim(&b[3]).into());
            m.insert("evidence".into(), "".into());
            m.insert("state".into(), state.into());
            checks.push(m);
            item = Some(checks.len() - 1);
            continue;
        }
        if let (Some(i), true) = (item, INDENT.is_match(line)) {
            let prev = js::s(&checks[i], "evidence").unwrap_or("").to_string();
            let joined = [prev, js::trim(line).to_string()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n");
            checks[i].insert("evidence".into(), joined.into());
        } else if !js::trim(line).is_empty() {
            item = None;
        }
    }
    runs.sort_by_key(|(r, _)| *r);
    (runs, checks.into_iter().map(Value::Object).collect())
}

fn parse_log(lines: &[String]) -> Vec<Row> {
    static L: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^-\s+([0-9]{4}-[0-9]{2}-[0-9]{2})(?:\s+·\s+session\s+(\S+))?\s+—\s+(.*)$").unwrap());
    static INDENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s{2,}\S").unwrap());
    let mut out: Vec<Row> = vec![];
    let mut blanks = 0;
    for line in lines {
        if let Some(m) = L.captures(line) {
            let mut r = Row::new();
            r.insert("at".into(), js::parse_date(&format!("{}T00:00:00.000Z", &m[1])).map(Value::from).unwrap_or(Value::Null));
            r.insert("session_id".into(), m.get(2).map(|x| Value::from(x.as_str())).unwrap_or(Value::Null));
            r.insert("text".into(), m[3].into());
            out.push(r);
            blanks = 0;
            continue;
        }
        let Some(last) = out.last_mut() else { continue };
        if js::trim(line).is_empty() {
            blanks += 1;
            continue;
        }
        if !INDENT.is_match(line) {
            blanks = 0;
            continue;
        }
        let t = format!("{}{}{}", js::s(last, "text").unwrap_or(""), "\n".repeat(blanks + 1), js::trim(line));
        last.insert("text".into(), t.into());
        blanks = 0;
    }
    out
}

fn title_from(lead: &[String], fallback: &str) -> String {
    static K: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^K[0-9]+\s+·\s+").unwrap());
    static H: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#\s+").unwrap());
    let Some(line) = lead.iter().find(|l| is_h1(l)) else { return fallback.to_string() };
    let t = H.replace(line, "").to_string();
    let t = K.replace(&t, "").to_string();
    let t = js::trim(&t);
    if t.is_empty() { fallback.to_string() } else { t.to_string() }
}

fn description_from(lead: &[String]) -> String {
    lift(paragraphs(&after_heading(lead)).first().map(|s| s.as_str()).unwrap_or(""))
}

fn title_from_name(name: &str) -> String {
    static K: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^K[0-9]+-?").unwrap());
    let t = K.replace(name, "").to_string();
    let t = t.strip_suffix(".md").unwrap_or(&t).replace('-', " ");
    js::trim(&t).to_string()
}

struct File {
    key: i64,
    data: Map<String, Value>,
    title: String,
    lead: Vec<String>,
    sections: Vec<(String, Vec<String>)>,
}

fn parse_file(name: &str, text: &str) -> std::result::Result<File, &'static str> {
    let (data, body) = matter(text);
    let Some(key) = key_number(data.get("key")).filter(|k| *k != 0) else { return Err("the front matter has no key") };
    let p = split(&body);
    let title = title_from(&p.lead, &title_from_name(name));
    if title.is_empty() {
        return Err("there is no title");
    }
    Ok(File { key, data, title, lead: p.lead, sections: p.sections })
}

fn usable(repo: &str, folder: &str, skipped: &mut Vec<Value>) -> Out<Vec<File>> {
    let dir = inside(repo, folder)?;
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut names: Vec<String> = list_dir(&dir)?.into_iter().filter(|n| n.ends_with(".md")).collect();
    names.sort();
    let mut seen: HashMap<i64, String> = HashMap::new();
    let mut out = vec![];
    for name in names {
        let f = inside(repo, &format!("{folder}/{name}"))?;
        let text = std::fs::read(&f).map_err(|e| io_sentence(&e, "open", &f))?;
        match parse_file(&name, &String::from_utf8_lossy(&text)) {
            Err(why) => skipped.push(json!({"file": format!("{folder}/{name}"), "why": why})),
            Ok(p) => {
                if let Some(clash) = seen.get(&p.key) {
                    skipped.push(json!({"file": format!("{folder}/{name}"), "why": format!("K{} is already claimed by {clash}", p.key)}));
                    continue;
                }
                seen.insert(p.key, format!("{folder}/{name}"));
                out.push(p);
            }
        }
    }
    Ok(out)
}

fn by_order(a: &File, b: &File) -> std::cmp::Ordering {
    let o = |f: &File| match f.data.get("order") {
        Some(v) => js::to_number(v),
        None => f.key as f64,
    };
    let d = o(a) - o(b);
    if d.is_nan() || d == 0.0 { a.key.cmp(&b.key) } else if d < 0.0 { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater }
}

/// `importRepo(repo)`: the `.k0/` files back into a database that has nothing for this repository.
pub fn import_repo(db: &Db, repo: &str) -> Value {
    let report = |epics: usize, stories: usize, skipped: Vec<Value>, already: bool, error: Value| {
        json!({"epics": epics, "stories": stories, "skipped": skipped, "already": already, "error": error})
    };
    if !there(repo) {
        return report(0, 0, vec![], false, Value::Null);
    }
    let r = (|| -> Out<Value> {
        if !inside(repo, "")?.exists() {
            return Ok(report(0, 0, vec![], false, Value::Null));
        }
        if !db.stories_of_project(repo).map_err(db_fail)?.is_empty() || !db.list_epics(Some(repo)).map_err(db_fail)?.is_empty() {
            return Ok(report(0, 0, vec![], true, Value::Null));
        }
        let mut skipped = vec![];
        let (e, s) = restore(db, repo, &mut skipped)?;
        Ok(report(e, s, skipped, false, Value::Null))
    })();
    r.unwrap_or_else(|e| report(0, 0, vec![], false, Value::from(attempt_sentence(e))))
}

fn restore_decisions(parsed: &[ParsedDecision], add: impl Fn(&Row) -> crate::db::Result<Row>, db: &Db) -> Out<HashMap<i64, Row>> {
    let mut rows = HashMap::new();
    let mut sorted: Vec<&ParsedDecision> = parsed.iter().collect();
    sorted.sort_by_key(|d| d.n);
    for d in sorted {
        let mut b = Row::new();
        b.insert("n".into(), d.n.into());
        b.insert("text".into(), d.text.clone().into());
        b.insert("kind".into(), d.kind.into());
        if let Some(t) = &d.theme {
            b.insert("theme".into(), t.clone().into());
        }
        rows.insert(d.n, add(&b).map_err(db_fail)?);
    }
    for d in parsed {
        if let (Some(row), Some(by)) = (rows.get(&d.n), d.superseded_by_n.and_then(|n| rows.get(&n))) {
            db.supersede_decision(js::i(row, "id").unwrap_or(0), Some(&js::or_null(by, "id"))).map_err(db_fail)?;
        }
    }
    Ok(rows)
}

/// The out decisions that name a later story, as `(decision id, key number)`: the story may only
/// be read back after them, so they are pointed at it at the end.
fn later_links(parsed: &[ParsedDecision], rows: &HashMap<i64, Row>) -> Vec<(i64, i64)> {
    parsed
        .iter()
        .filter_map(|d| Some((js::i(rows.get(&d.n)?, "id")?, d.later_key?)))
        .collect()
}

/// The state a file gives, with its reason when it is one that needs one.
fn state_patch(f: &File, state: &str) -> Row {
    let mut b = Row::new();
    b.insert("state".into(), state.into());
    if crate::db::is_parked(Some(state)) {
        let r = js::str_or_empty(f.data.get("reason"));
        let r = js::trim(&r);
        b.insert("reason".into(), (if r.is_empty() { NO_REASON } else { r }).into());
    }
    b
}

fn round_body(r: &Round) -> Row {
    let mut b = Row::new();
    b.insert("n".into(), r.n.into());
    b.insert("estimated_total".into(), r.estimated_total.into());
    b.insert("question".into(), r.question.clone().into());
    b.insert("answer".into(), r.answer.clone().into());
    b
}

fn restore(db: &Db, repo: &str, skipped: &mut Vec<Value>) -> Out<(usize, usize)> {
    let mut epic_ids: HashMap<i64, i64> = HashMap::new();
    let mut epic_decisions: HashMap<i64, HashMap<i64, Row>> = HashMap::new();
    let mut later: Vec<(i64, i64)> = vec![];
    let mut epic_files = usable(repo, "epics", skipped)?;
    epic_files.sort_by(by_order);
    let lang_of = |f: &File| match f.data.get("lang") {
        Some(v) if js::truthy(v) => v.clone(),
        _ => Value::from(""),
    };
    for (i, f) in epic_files.iter().enumerate() {
        let epic = db
            .create_epic(NewEpic {
                title: f.title.clone().into(),
                project_path: repo.to_string(),
                body: Some(prose_text(&f.sections, "Why").into()),
                lang: Some(lang_of(f)),
                sort_hint: Some(i as i64),
                key_num: Some(f.key),
                cloud_key: None,
            })
            .map_err(db_fail)?;
        let eid = js::i(&epic, "id").unwrap_or(0);
        if let Some(state) = js::s(&f.data, "state").filter(|s| *s != "Open" && crate::db::EPIC_STATES.contains(s)) {
            db.patch_epic(eid, &state_patch(f, state)).map_err(db_fail)?;
        }
        for r in parse_rounds(section_lines(&f.sections, "Discussion")) {
            db.add_epic_round(eid, &round_body(&r)).map_err(db_fail)?;
        }
        let parsed = parse_all_decisions(&f.sections);
        let rows = restore_decisions(&parsed, |b| db.add_epic_decision(eid, b), db)?;
        later.extend(later_links(&parsed, &rows));
        epic_ids.insert(f.key, eid);
        epic_decisions.insert(f.key, rows);
    }

    let mut story_ids: HashMap<i64, i64> = HashMap::new();
    let mut story_files = usable(repo, "stories", skipped)?;
    story_files.sort_by(by_order);
    for (i, f) in story_files.iter().enumerate() {
        let color = match f.data.get("color") {
            Some(v) if js::truthy(v) => v.clone(),
            _ => Value::from("yellow"),
        };
        let story = db
            .create_story(NewStory {
                title: f.title.clone().into(),
                project_path: repo.to_string(),
                description: Some(description_from(&f.lead).into()),
                body: Some(prose_text(&f.sections, "Why").into()),
                prompt: Some(prose_text(&f.sections, "Prompt").into()),
                lang: Some(lang_of(f)),
                color: Some(color),
                kind: f.data.get("type").filter(|v| js::truthy(v)).cloned(),
                module: f.data.get("module").filter(|v| js::truthy(v)).cloned(),
                epic_id: key_number(f.data.get("epic")).and_then(|k| epic_ids.get(&k).copied()),
                sort_hint: Some(i as i64),
                key_num: Some(f.key),
                ..Default::default()
            })
            .map_err(db_fail)?;
        let sid = js::i(&story, "id").unwrap_or(0);
        story_ids.insert(f.key, sid);
        let mut patch = Row::new();
        patch.insert("plan".into(), prose_text(&f.sections, "Plan").into());
        patch.insert("starred".into(), (js::s(&f.data, "starred") == Some("true")).into());
        patch.insert("keep_alive".into(), (js::s(&f.data, "keep_alive") == Some("true")).into());
        db.patch_story(sid, &patch).map_err(db_fail)?;
        if let Some(state) = js::s(&f.data, "state") {
            if crate::db::STATES.contains(&state) && Some(state) != js::s(&story, "state") {
                let b = state_patch(f, state);
                db.set_state_why(sid, &Value::from(state), js::s(&b, "reason")).map_err(db_fail)?;
            }
        }
        for r in parse_rounds(section_lines(&f.sections, "Discussion")) {
            db.add_round(sid, &round_body(&r)).map_err(db_fail)?;
        }
        let parsed = parse_all_decisions(&f.sections);
        let own = restore_decisions(&parsed, |b| db.add_decision(sid, b), db)?;
        later.extend(later_links(&parsed, &own));
        let (runs, checks) = parse_verification(section_lines(&f.sections, "Verification"));
        db.set_check_items(sid, &checks).map_err(db_fail)?;
        let empty = HashMap::new();
        for (run, results) in runs {
            let mut rows = vec![];
            for r in results {
                let map = match &r.epic_key {
                    Some(k) => key_number(Some(&Value::from(k.as_str()))).and_then(|k| epic_decisions.get(&k)).unwrap_or(&empty),
                    None => &own,
                };
                if let Some(row) = map.get(&r.decision_n) {
                    rows.push(json!({"decision_id": js::or_null(row, "id"), "verdict": r.verdict, "evidence": r.evidence}));
                }
            }
            db.record_run_checks(sid, run as f64, Some(&Value::Array(rows))).map_err(db_fail)?;
        }
        if let Some((body, accepted)) = crate::uat::read_back(section_lines(&f.sections, "UAT")) {
            match db.set_uat(sid, &body).map_err(db_fail)? {
                Ok(_) if accepted.is_some() => drop(db.accept_uat(sid, accepted).map_err(db_fail)?),
                Ok(_) => {}
                Err(why) => skipped.push(json!({"file": format!("stories/K{}", f.key), "why": format!("its UAT cannot be read: {why}")})),
            }
        }
        for entry in parse_log(section_lines(&f.sections, "Log")) {
            db.add_log_entry(sid, &entry).map_err(db_fail)?;
        }
        for s in list_value(f.data.get("sessions")) {
            db.attach_session(sid, &s, None).map_err(db_fail)?;
        }
    }

    for f in &story_files {
        let Some(&id) = story_ids.get(&f.key) else { continue };
        let parent = key_number(f.data.get("parent")).and_then(|k| story_ids.get(&k).copied());
        if let Some(p) = parent {
            if p != id && !descends(db, p, id)? {
                let mut b = Row::new();
                b.insert("parent_story_id".into(), p.into());
                db.patch_story(id, &b).map_err(db_fail)?;
            } else {
                skipped.push(json!({"file": format!("stories/K{}", f.key), "why": "its parent is one of its own tasks"}));
            }
        }
        for dep in list_value(f.data.get("depends_on")) {
            let k = key_number(Some(&Value::from(dep.as_str())));
            let on = match k.and_then(|k| story_ids.get(&k).copied()) {
                Some(x) => Some(x),
                None => match k {
                    Some(k) => db.get_story_by_key_anywhere(k as f64).map_err(db_fail)?.and_then(|s| js::i(&s, "id")),
                    None => db.get_story_by_key_anywhere(f64::NAN).map_err(db_fail)?.and_then(|s| js::i(&s, "id")),
                },
            };
            let Some(on) = on else { continue };
            if !db.add_dependency(id, on).map_err(db_fail)? {
                skipped.push(json!({"file": format!("stories/K{}", f.key), "why": format!("waiting on {dep} would close a ring of stories waiting on each other")}));
            }
        }
    }

    for (decision, key) in later {
        let to = match story_ids.get(&key) {
            Some(&x) => Some(x),
            None => db.get_story_by_key(repo, key as f64).map_err(db_fail)?.and_then(|s| js::i(&s, "id")),
        };
        if to.is_some() {
            db.set_decision_later(decision, to).map_err(db_fail)?;
        }
    }

    for f in &epic_files {
        if let Some(&id) = epic_ids.get(&f.key) {
            db.restore_times("epic", id, moment(f.data.get("created")), moment(f.data.get("updated")), moment(f.data.get("completed")))
                .map_err(db_fail)?;
        }
    }
    for f in &story_files {
        if let Some(&id) = story_ids.get(&f.key) {
            db.restore_times("story", id, moment(f.data.get("created")), moment(f.data.get("updated")), moment(f.data.get("completed")))
                .map_err(db_fail)?;
        }
    }
    Ok((epic_files.len(), story_files.len()))
}

fn descends(db: &Db, candidate: i64, id: i64) -> Out<bool> {
    let mut seen = std::collections::HashSet::new();
    let mut at = Some(candidate);
    while let Some(a) = at {
        if !seen.insert(a) {
            break;
        }
        if a == id {
            return Ok(true);
        }
        at = db.get_story(a).map_err(db_fail)?.and_then(|s| js::i(&s, "parent_story_id")).filter(|p| *p != 0);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Fix the API!"), "fix-the-api");
        assert_eq!(slug("  --  "), "");
        assert_eq!(slug(&("a".repeat(39) + " bc")), "a".repeat(39));
        assert_eq!(slug("Perché sì"), "perch-s");
    }

    #[test]
    fn headings_move_and_come_back() {
        let t = "## TLDR\n```\n## not\n```\n# top\n###### six";
        assert_eq!(deepen(t), "### TLDR\n```\n## not\n```\n# top\n###### six");
        assert_eq!(lift(&deepen("## a\n### b")), "## a\n### b");
    }

    #[test]
    fn front_matter_reads() {
        let (d, b) = matter("---\nkey: K4\nTicket: \"X-1\"\nnope\n---\n# K4 · t\n");
        assert_eq!(d.get("key").unwrap(), "K4");
        assert_eq!(d.get("ticket").unwrap(), "X-1");
        assert_eq!(b, "# K4 · t\n");
    }

    #[test]
    fn paragraphs_split_like_javascript() {
        let lines: Vec<String> = "a\nb\n\n  \n\nc\n".split('\n').map(String::from).collect();
        assert_eq!(paragraphs(&lines), vec!["a\nb", "c"]);
    }

    #[test]
    fn headings_parse() {
        assert_eq!(heading("## Why  "), Some("Why".into()));
        assert_eq!(heading("### Why"), None);
        assert_eq!(heading("##Why"), None);
    }
}

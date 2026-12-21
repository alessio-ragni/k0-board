//! `server/sessions.js`: Claude Code sessions that have already happened, ready to become stories.
//!
//! Nothing is written here: it only reads `~/.claude/projects`, where Claude Code keeps the
//! transcript of every session in a JSONL file.

use crate::App;
use crate::api::{Res, send};
use crate::http::Req;
use crate::services::watcher;
use k0_core::js;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// `HEAD`: how much is read from the head (and the tail) of a transcript to decide whether to
/// open all of it.
const HEAD: u64 = 64 * 1024;

const CLIP_FIRST: usize = 700;
const CLIP_RECENT: usize = 250;
const CLIP_REPLY: usize = 500;
const RECENT: usize = 3;
const DAY: f64 = 86_400_000.0;

/// `slice(file, from, len)`: a piece of a file as text, `""` if it disappeared in the meantime.
fn slice(file: &Path, from: u64, len: u64) -> String {
    let Ok(mut f) = std::fs::File::open(file) else { return String::new() };
    if f.seek(SeekFrom::Start(from)).is_err() {
        return String::new();
    }
    let mut buf = Vec::with_capacity(len as usize);
    if f.take(len).read_to_end(&mut buf).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// `MODE.test(text)`, `/^\{"type":"mode"/m`: the mark of a real session — Claude Code's interface
/// writes it, a `claude -p`, a subagent or a scripted skill does not. Usually at the top, but a
/// prompt pasted while Claude is starting up pushes it further down, so the tail is checked too.
fn has_mode(text: &str) -> bool {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}']).any(|l| l.starts_with("{\"type\":\"mode\""))
}

/// `firstCwd(text)`: the first `"cwd":"…"` in the text, unescaped; `None` when there is none or
/// it was cut in half by the edge of the window.
fn first_cwd(text: &str) -> Option<String> {
    const OPEN: &str = "\"cwd\":\"";
    let mut from = 0;
    while let Some(at) = text[from..].find(OPEN) {
        let start = from + at + OPEN.len();
        // `((?:[^"\\]|\\.)*)"` — `.` is anything but a line terminator.
        let mut chars = text[start..].char_indices();
        let mut end = None;
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    end = Some(start + i);
                    break;
                }
                '\\' => match chars.next() {
                    Some((_, n)) if !matches!(n, '\n' | '\r' | '\u{2028}' | '\u{2029}') => {}
                    _ => break,
                },
                _ => {}
            }
        }
        if let Some(end) = end {
            return serde_json::from_str::<String>(&format!("\"{}\"", &text[start..end])).ok();
        }
        from = from + at + 1;
    }
    None
}

/// `resolveRoot(cwd)`: from the `cwd` to a column on the board. It walks up to the first `.git`;
/// if that is a file we are inside a worktree, and the work belongs to the repository the worktree
/// came from. With no `.git` anywhere it falls back to the directory under the home.
fn resolve_root(cwd: &str, home: &Path) -> String {
    let mut dir = PathBuf::from(cwd);
    loop {
        let dot = dir.join(".git");
        if let Ok(st) = std::fs::metadata(&dot) {
            if st.is_dir() {
                return dir.to_string_lossy().into_owned();
            }
            if st.is_file() {
                let text = std::fs::read_to_string(&dot).unwrap_or_default();
                let base = gitdir(&text).map(|g| g.trim().split("/.git/worktrees/").next().unwrap_or("").to_string());
                return match base {
                    Some(b) if !b.is_empty() && Path::new(&b).exists() => b,
                    _ => dir.to_string_lossy().into_owned(),
                };
            }
        }
        match dir.parent() {
            Some(up) if up != dir => dir = up.to_path_buf(),
            _ => break,
        }
    }
    // No `.git` anywhere: a folder of notes belongs on the board like everything else, and the
    // directory under the home is what counts, so subdirectories do not each open a column.
    let home = home.to_string_lossy();
    if let Some(rest) = cwd.strip_prefix(&format!("{home}/")) {
        let first = rest.split('/').next().unwrap_or("");
        if !first.is_empty() {
            return Path::new(home.as_ref()).join(first).to_string_lossy().into_owned();
        }
    }
    cwd.to_string()
}

/// `/gitdir:\s*(.+)/`: what follows `gitdir:` and any white space, up to the end of that line.
fn gitdir(text: &str) -> Option<&str> {
    let at = text.find("gitdir:")?;
    let rest = text[at + 7..].trim_start_matches(|c: char| c.is_whitespace());
    let line = rest.split(['\n', '\r', '\u{2028}', '\u{2029}']).next().unwrap_or("");
    if line.is_empty() { None } else { Some(line) }
}

/// `repoOf(cwd, cache)`: the repository a session belongs to, or `None` when it is gone or is
/// a temporary worktree copy.
pub fn repo_of(cwd: &str, cache: &mut HashMap<String, Option<String>>, home: &Path) -> Option<String> {
    if let Some(hit) = cache.get(cwd) {
        return hit.clone();
    }
    let r = resolve_root(cwd, home);
    let ok = if !r.is_empty()
        && Path::new(&r).exists()
        && !r.contains("/.claude/worktrees/")
        && !r.contains("/.claude-worktrees/")
    {
        Some(r)
    } else {
        None
    };
    cache.insert(cwd.to_string(), ok.clone());
    ok
}

/// `eachLine(file, fn)`: a transcript line by line without holding all of it in memory.
fn each_line(file: &Path, mut f: impl FnMut(&str)) {
    let Ok(fh) = std::fs::File::open(file) else { return };
    let mut r = std::io::BufReader::with_capacity(1 << 20, fh);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match r.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if buf.last() == Some(&b'\n') {
                    buf.pop();
                }
                f(&String::from_utf8_lossy(&buf));
            }
        }
    }
}

/// `NOISE`: lines that are not your words but the program's scaffolding.
pub(crate) fn noise(t: &str) -> bool {
    const P: [&str; 10] = [
        "<command-name>",
        "<command-message>",
        "<command-args>",
        "<local-command",
        "<user-prompt-submit-hook",
        "<system-reminder>",
        "<bash-input>",
        "<bash-stdout>",
        "Caveat: The messages below",
        "[Request interrupted",
    ];
    P.iter().any(|p| t.starts_with(p))
}

/// `textOf(o)`: the words of a message.
pub(crate) fn text_of(o: &Value) -> String {
    match o.get("message").and_then(|m| m.get("content")) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .filter(|x| x.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|x| x.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// `clean(s)`: system reminders out, trailing blanks off the lines, no more than one empty line.
fn clean(s: &str) -> String {
    // `/<system-reminder>[\s\S]*?<\/system-reminder>/g`
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find("<system-reminder>") {
        match rest[at..].find("</system-reminder>") {
            Some(end) => {
                out.push_str(&rest[..at]);
                rest = &rest[at + end + "</system-reminder>".len()..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    // `/[ \t]+\n/g` → `\n`
    let mut lines: Vec<&str> = out.split('\n').collect();
    let last = lines.len() - 1;
    for (i, l) in lines.iter_mut().enumerate() {
        if i < last {
            *l = l.trim_end_matches([' ', '\t']);
        }
    }
    let joined = lines.join("\n");
    // `/\n{3,}/g` → `\n\n`
    let mut squeezed = String::with_capacity(joined.len());
    let mut run = 0;
    for c in joined.chars() {
        if c == '\n' {
            run += 1;
            if run <= 2 {
                squeezed.push(c);
            }
        } else {
            run = 0;
            squeezed.push(c);
        }
    }
    js::trim(&squeezed).to_string()
}

/// `clip(s, n)`: at most `n` UTF-16 units, then `…`. A character cut in half by the edge is left
/// out (JavaScript would keep half of it, which no JSON reader makes sense of).
fn clip(s: &str, n: usize) -> String {
    if s.encode_utf16().count() <= n {
        return s.to_string();
    }
    let mut units = 0;
    let mut end = 0;
    for (i, c) in s.char_indices() {
        if units + c.len_utf16() > n {
            break;
        }
        units += c.len_utf16();
        end = i + c.len_utf8();
    }
    format!("{}…", js::trim_end(&s[..end]))
}

/// What `digest(file)` makes of a transcript.
#[derive(Default)]
struct Digest {
    turns: i64,
    first_prompt: String,
    recent_prompts: Vec<String>,
    last_reply: String,
    title_hint: Value,
    started_at: Option<i64>,
    ended_at: Option<i64>,
}

/// `digest(file)`: the gist of a session — what it was about and where it got to.
fn digest(file: &Path) -> Digest {
    let mut out = Digest { title_hint: Value::Null, ..Default::default() };
    let mut ai: Option<Value> = None;
    let mut custom: Option<Value> = None;
    each_line(file, |line| {
        if !line.starts_with('{') {
            return;
        }
        let Ok(o) = serde_json::from_str::<Value>(line) else { return };
        let ty = o.get("type").and_then(Value::as_str);
        // The title Claude Code has already written for itself: one set by hand wins.
        if ty == Some("ai-title") {
            if let Some(t) = o.get("aiTitle").filter(|v| js::truthy(v)) {
                ai = Some(t.clone());
                return;
            }
        }
        if ty == Some("custom-title") {
            if let Some(t) = o.get("customTitle").filter(|v| js::truthy(v)) {
                custom = Some(t.clone());
                return;
            }
        }
        if let Some(ts) = o.get("timestamp").filter(|v| js::truthy(v)) {
            if let Some(t) = ts.as_str().and_then(js::parse_date).filter(|t| *t != 0) {
                if out.started_at.is_none_or(|s| t < s) {
                    out.started_at = Some(t);
                }
                if out.ended_at.is_none_or(|e| t > e) {
                    out.ended_at = Some(t);
                }
            }
        }
        // Subagents talk among themselves: that is not the conversation with you.
        if o.get("isSidechain").map(js::truthy).unwrap_or(false) {
            return;
        }
        if ty == Some("user") {
            let t = clean(&text_of(&o));
            if t.is_empty() || noise(&t) {
                return;
            }
            out.turns += 1;
            if out.first_prompt.is_empty() {
                out.first_prompt = clip(&t, CLIP_FIRST);
            }
            out.recent_prompts.push(clip(&t, CLIP_RECENT));
            if out.recent_prompts.len() > RECENT {
                out.recent_prompts.remove(0);
            }
            return;
        }
        if ty == Some("assistant") {
            let t = clean(&text_of(&o));
            if !t.is_empty() {
                out.last_reply = clip(&t, CLIP_REPLY);
            }
        }
    });
    out.title_hint = custom.or(ai).unwrap_or(Value::Null);
    out
}

/// What `scanSessions` is asked.
pub struct ScanOpts {
    pub days: f64,
    pub per_repo: usize,
    /// The session ids already on a story: re-importing must not make duplicates.
    pub exclude: HashSet<String>,
    /// The sessions still running, which can be attached too.
    pub live: HashSet<String>,
    /// `~/.claude/projects` (another directory in the tests).
    pub root: PathBuf,
    /// The home directory a folder with no `.git` is placed under.
    pub home: PathBuf,
}

pub(crate) fn mtime_ms(m: &std::fs::Metadata) -> f64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

fn basename(p: &str) -> String {
    Path::new(p).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
}

struct Candidate {
    session_id: String,
    file: PathBuf,
    cwd: String,
    mtime: f64,
}

/// `scanSessions({days, perRepo, exclude, live, root})`: the sessions worth offering as stories,
/// most recent first.
///
/// Two passes, because the second one is expensive: first the head (and if need be the tail) of
/// every transcript in the window is checked, to keep only the real sessions and work out which
/// repository they belong to; then only the ones under the per-repository cap are read in full.
pub fn scan_sessions(o: &ScanOpts) -> Vec<Value> {
    let cutoff = js::now() as f64 - o.days * DAY;
    let mut by_repo: Vec<(String, Vec<Candidate>)> = vec![];
    let mut roots = HashMap::new();
    let Some(dirs) = watcher::read_dir_sorted(&o.root) else {
        return vec![]; // no transcripts on this machine: nothing to import
    };
    for (dir, _) in dirs {
        let full = o.root.join(&dir);
        let Some(files) = watcher::read_dir_sorted(&full) else { continue };
        for (name, _) in files {
            let Some(session_id) = name.strip_suffix(".jsonl") else { continue };
            if o.exclude.contains(session_id) {
                continue;
            }
            let file = full.join(&name);
            let Ok(st) = std::fs::metadata(&file) else { continue };
            let mtime = mtime_ms(&st);
            if st.len() == 0 || mtime < cutoff {
                continue;
            }
            // Two reads of 64 KB at most, head and tail, and the tail only if it is needed.
            let head = slice(&file, 0, HEAD);
            let mut tail_text: Option<String> = None;
            let mut tail = || {
                tail_text
                    .get_or_insert_with(|| if st.len() > HEAD { slice(&file, st.len() - HEAD, HEAD) } else { String::new() })
                    .clone()
            };
            if !has_mode(&head) && !has_mode(&tail()) {
                continue;
            }
            // Always read from the transcript, never by reversing the directory name: that name
            // is lossy — `my_project` and `my-project` become the same slug.
            let Some(cwd) = first_cwd(&head).or_else(|| first_cwd(&tail())) else { continue };
            let Some(repo) = repo_of(&cwd, &mut roots, &o.home) else { continue };
            let c = Candidate { session_id: session_id.to_string(), file, cwd, mtime };
            match by_repo.iter_mut().find(|(r, _)| *r == repo) {
                Some((_, list)) => list.push(c),
                None => by_repo.push((repo, vec![c])),
            }
        }
    }
    let mut out: Vec<(f64, Value)> = vec![];
    for (repo, mut list) in by_repo {
        list.sort_by(|a, b| b.mtime.partial_cmp(&a.mtime).unwrap_or(std::cmp::Ordering::Equal));
        let mut taken = 0;
        for c in list {
            if taken >= o.per_repo {
                break;
            }
            let d = digest(&c.file);
            // Not one word of yours in the transcript: there is nothing for a story to say.
            if d.turns == 0 {
                continue;
            }
            taken += 1;
            let ended = d.ended_at.map(|t| t as f64).unwrap_or(c.mtime);
            let mut m = Map::new();
            m.insert("session_id".into(), c.session_id.clone().into());
            m.insert("project_path".into(), repo.clone().into());
            m.insert("project_name".into(), basename(&repo).into());
            m.insert("cwd".into(), c.cwd.into());
            m.insert("alive".into(), o.live.contains(&c.session_id).into());
            m.insert("started_at".into(), js::num(d.started_at.map(|t| t as f64).unwrap_or(c.mtime)));
            m.insert("ended_at".into(), js::num(ended));
            m.insert("turns".into(), d.turns.into());
            m.insert("title_hint".into(), d.title_hint);
            m.insert("first_prompt".into(), d.first_prompt.into());
            m.insert("recent_prompts".into(), json!(d.recent_prompts));
            m.insert("last_reply".into(), d.last_reply.into());
            out.push((ended, Value::Object(m)));
        }
    }
    out.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    out.into_iter().map(|(_, v)| v).collect()
}

/// `clamp(raw, fallback, min, max)` of index.js.
fn clamp(raw: Option<&str>, fallback: f64, min: f64, max: f64) -> f64 {
    let n = raw.map(js::str_to_number).unwrap_or(0.0).floor();
    if n.is_finite() && n > 0.0 { max.min(min.max(n)) } else { fallback }
}

/// `GET /api/sessions/candidates?days=&per_repo=`: the ones opened outside k0, or before k0
/// existed, ready to be looked at and imported.
pub fn candidates_api(app: &App, req: &Req) -> Res {
    let days = clamp(req.param("days"), 14.0, 1.0, 365.0);
    let per_repo = clamp(req.param("per_repo"), 10.0, 1.0, 100.0);
    let exclude: HashSet<String> = {
        let db = app.db.lock().unwrap();
        db.session_ids().unwrap_or_default().into_iter().collect()
    };
    let live = crate::tick::live_sessions(app).into_keys().collect();
    let found = scan_sessions(&ScanOpts {
        days,
        per_repo: per_repo as usize,
        exclude,
        live,
        root: watcher::projects_dir(app),
        home: app.cfg.home.clone(),
    });
    send(200, Value::Array(found))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces() {
        assert!(has_mode("{\"type\":\"queue\"}\n{\"type\":\"mode\",\"mode\":\"normal\"}"));
        assert!(!has_mode(" {\"type\":\"mode\"}"));
        assert_eq!(first_cwd(r#"{"cwd":"/a/b\"c","x":1}"#).as_deref(), Some("/a/b\"c"));
        assert_eq!(first_cwd(r#"{"cwd":"/a/b"#), None, "cut in half by the edge of the window");
        assert_eq!(first_cwd(r#"x "cwd":"/aè" "#).as_deref(), Some("/aè"));
        assert_eq!(clean("a  \n\n\n\nb <system-reminder>x\ny</system-reminder> "), "a\n\nb");
        assert_eq!(clip("abcdef", 3), "abc…");
        assert_eq!(clip("ab cdef", 3), "ab…");
        assert_eq!(clip("abc", 3), "abc");
        assert!(noise("<command-name>/clear</command-name>"));
        assert!(!noise("fix the bug"));
        assert_eq!(clamp(None, 14.0, 1.0, 365.0), 14.0);
        assert_eq!(clamp(Some("0"), 14.0, 1.0, 365.0), 14.0);
        assert_eq!(clamp(Some("999"), 14.0, 1.0, 365.0), 365.0);
        assert_eq!(clamp(Some("2.7"), 14.0, 1.0, 365.0), 2.0);
        assert_eq!(clamp(Some("x"), 10.0, 1.0, 100.0), 10.0);
        assert_eq!(gitdir("gitdir: /r/.git/worktrees/wt\n"), Some("/r/.git/worktrees/wt"));
    }
}

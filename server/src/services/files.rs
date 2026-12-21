//! `server/files.js` and the routes `/api/files`, `/api/file/...`, `/api/site/...` of index.js:
//! a repository's files. The only place that reads the projects' disk, as git.rs is the only one
//! that talks to git. It answers two questions: what is in here, and what does this file say. No
//! index and no search server: the listing is rebuilt every few seconds and the page does the
//! searching on the names.
//!
//! The module-level caches of files.js (the listing, the probe) are process-wide statics here,
//! as they were process-wide in Node: they are keyed by path, so two apps in one process (tests)
//! do not see each other's entries.
use crate::App;
use crate::api::{Res, body_obj, send};
use crate::http::{Reply, Req};
use crate::services::platform::{self, shell};
use crate::services::run::{Cmd, Runner, which};
use crate::services::pdf;
use k0_core::js::{self, Row};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

/// `OPTS.timeout` for the git calls here.
const GIT_TIMEOUT: Duration = Duration::from_millis(8000);
/// How long a listing is worth before it is rebuilt.
const TTL: i64 = 5000;
/// Past that, the listing is cut and says so.
const MAX_FILES: usize = 20000;
const MAX_DEPTH: usize = 12;
/// 2 MB: above that it is no longer a document to read.
const MAX_TEXT: u64 = 2 << 20;
/// How many paths `exist` accepts in a single question.
const MAX_ASK: usize = 60;
/// `MAX_SAVE` of index.js: how much a save may carry, well under the body reader's megabyte.
pub const MAX_SAVE: usize = 1 << 18;
/// `SANDBOX` of index.js: a page off the disk shows, but executes nothing and touches nothing.
pub const SANDBOX: &str = "sandbox";

/// Directories that are nobody's work and hold nothing anybody reads: never entered.
const SKIP: [&str; 7] = ["node_modules", "coverage", "vendor", "target", "Pods", "__pycache__", "venv"];
/// Generated, but walked into: the documents in them are listed like any others.
const GENERATED: [&str; 3] = ["out", "dist", "build"];
/// A document that is done — what a build produces on purpose and a person then prints.
const FINISHED: [&str; 6] = [".pdf", ".docx", ".doc", ".odt", ".pages", ".rtf"];
/// Only documents go in the listing: things you read and print.
const DOC_EXT: [&str; 12] = [".md", ".markdown", ".mdx", ".html", ".htm", ".txt", ".rtf", ".pdf", ".docx", ".doc", ".odt", ".pages"];
const CONFIG_EXT: [&str; 7] = [".json", ".yml", ".yaml", ".toml", ".ini", ".cfg", ".conf"];
const NOTE_EXT: [&str; 4] = [".md", ".markdown", ".mdx", ".txt"];
const MARKDOWN: [&str; 3] = [".md", ".markdown", ".mdx"];
const IMAGE: [(&str, &str); 9] = [
    (".png", "image/png"),
    (".jpg", "image/jpeg"),
    (".jpeg", "image/jpeg"),
    (".gif", "image/gif"),
    (".webp", "image/webp"),
    (".svg", "image/svg+xml"),
    (".avif", "image/avif"),
    (".bmp", "image/bmp"),
    (".ico", "image/x-icon"),
];
const WEB_PAGE: [&str; 2] = [".html", ".htm"];
const TEXT_EXT: [&str; 37] = [
    ".txt", ".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx", ".json", ".jsonl", ".css", ".scss", ".xml", ".yml", ".yaml",
    ".toml", ".ini", ".cfg", ".conf", ".sh", ".zsh", ".bash", ".py", ".rb", ".go", ".rs", ".swift", ".java", ".kt",
    ".c", ".h", ".cpp", ".hpp", ".sql", ".csv", ".tsv", ".env", ".log",
];
// `.gitignore` is in TEXT_EXT in Node but `path.extname('.gitignore')` is '' — it can never
// match, so it is left out here and such a file is tasted, exactly as in Node.
const BINARY_EXT: [&str; 29] = [
    ".docx", ".doc", ".xlsx", ".xls", ".pptx", ".ppt", ".pages", ".numbers", ".key", ".zip", ".gz", ".tgz", ".tar",
    ".dmg", ".pkg", ".db", ".sqlite", ".woff", ".woff2", ".ttf", ".otf", ".mp4", ".mov", ".mp3", ".wav", ".heic",
    ".psd", ".ai", ".eps",
];
const ASSET: [(&str, &str); 16] = [
    (".html", "text/html; charset=utf-8"),
    (".htm", "text/html; charset=utf-8"),
    (".css", "text/css; charset=utf-8"),
    (".js", "text/javascript; charset=utf-8"),
    (".mjs", "text/javascript; charset=utf-8"),
    (".json", "application/json; charset=utf-8"),
    (".xml", "application/xml; charset=utf-8"),
    (".txt", "text/plain; charset=utf-8"),
    (".csv", "text/csv; charset=utf-8"),
    (".woff", "font/woff"),
    (".woff2", "font/woff2"),
    (".ttf", "font/ttf"),
    (".otf", "font/otf"),
    (".mp4", "video/mp4"),
    (".mp3", "audio/mpeg"),
    (".wav", "audio/wav"),
];

// ── Names ────────────────────────────────────────────────────────────────────

/// `path.extname(p)`: the last `.something` of the last segment; a name that only starts with a
/// dot (`.env`) has none.
pub fn extname(p: &str) -> &str {
    let base = basename(p);
    if base.chars().all(|c| c == '.') {
        return "";
    }
    match base.rfind('.') {
        Some(i) if i > 0 => &base[i..],
        Some(_) | None => "",
    }
}

/// `path.basename(p)` (a trailing slash is ignored, as Node does).
pub fn basename(p: &str) -> &str {
    // On Windows a path is cut at a backslash as well as at `/`.
    let cut = |c: char| c == '/' || cfg!(windows) && c == '\\';
    let p = p.trim_end_matches(cut);
    p.rsplit(cut).next().unwrap_or("")
}

fn ext_lower(p: &str) -> String {
    extname(p).to_lowercase()
}

/// `isDoc(p)`.
pub fn is_doc(p: &str) -> bool {
    DOC_EXT.contains(&ext_lower(p).as_str())
}

/// `isFinished(p)`: a document that was produced to be kept, not a step on the way to one.
pub fn is_finished(p: &str) -> bool {
    FINISHED.contains(&ext_lower(p).as_str())
}

/// `inGenerated(p)`: is one of the directories above this file a generated one?
pub fn in_generated(p: &str) -> bool {
    let parts: Vec<&str> = p.split('/').collect();
    parts[..parts.len().saturating_sub(1)].iter().any(|s| GENERATED.contains(s))
}

/// `ENV_NAME`: `/^\.env(\..+)?$/` on the name.
fn is_env_name(name: &str) -> bool {
    name == ".env" || (name.starts_with(".env.") && name.len() > 5 && !name[5..].contains('\n'))
}

/// `isConfig(p)`: `.json`, `.yml`… or an `.env` read by its name.
pub fn is_config(p: &str) -> bool {
    CONFIG_EXT.contains(&ext_lower(p).as_str()) || is_env_name(basename(p))
}

/// `isListed(p)`: out of a generated directory only the documents, elsewhere documents and
/// configuration.
pub fn is_listed(p: &str) -> bool {
    if in_generated(p) { is_doc(p) } else { is_doc(p) || is_config(p) }
}

/// `isEditable(p)`: configuration and notes — never code.
pub fn is_editable(p: &str) -> bool {
    NOTE_EXT.contains(&ext_lower(p).as_str()) || is_config(p)
}

/// `kindOf(file, head)`: by the extension, and only when it says nothing by tasting the bytes.
pub fn kind_of(file: &str, head: &[u8]) -> &'static str {
    let ext = ext_lower(file);
    let ext = ext.as_str();
    if MARKDOWN.contains(&ext) {
        return "markdown";
    }
    if IMAGE.iter().any(|(e, _)| *e == ext) {
        return "image";
    }
    if ext == ".pdf" {
        return "pdf";
    }
    if WEB_PAGE.contains(&ext) {
        return "html";
    }
    if TEXT_EXT.contains(&ext) {
        return "text";
    }
    if BINARY_EXT.contains(&ext) {
        return "binary";
    }
    if looks_like_text(head) { "text" } else { "binary" }
}

/// A zero byte does not belong in a text file, and neither does broken UTF-8.
fn looks_like_text(head: &[u8]) -> bool {
    if head.is_empty() {
        return true;
    }
    if head.contains(&0) {
        return false;
    }
    !String::from_utf8_lossy(head).contains('\u{FFFD}')
}

/// `mimeOf(file)`.
pub fn mime_of(file: &str) -> &'static str {
    let ext = ext_lower(file);
    if let Some((_, m)) = IMAGE.iter().find(|(e, _)| *e == ext) {
        return m;
    }
    if ext == ".pdf" {
        return "application/pdf";
    }
    if let Some((_, m)) = ASSET.iter().find(|(e, _)| *e == ext) {
        return m;
    }
    "application/octet-stream"
}

/// `isPage(file)`: a real page, one the browser would draw instead of showing its text.
pub fn is_page(file: &str) -> bool {
    mime_of(file).starts_with("text/html")
}

/// `encodeURIComponent`.
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `decodeURIComponent`: `Err` where JavaScript throws a URIError.
pub fn decode_uri_component(s: &str) -> Result<String, ()> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).ok_or(())?;
            out.push(u8::from_str_radix(h, 16).map_err(|_| ())?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| ())
}

/// `attachment(name)`: "download it, and call it this" — the name twice, the plain form for old
/// browsers and the `filename*` form that carries accents; never a slash, never a newline.
pub fn attachment(name: &str) -> String {
    let mut clean = String::new();
    let mut in_slash = false;
    for c in name.chars() {
        if c == '/' || c == '\\' {
            if !in_slash {
                clean.push('-');
            }
            in_slash = true;
            continue;
        }
        in_slash = false;
        if c == '\r' || c == '\n' || c == '"' {
            continue;
        }
        clean.push(c);
    }
    let clean = js::trim(&clean).to_string();
    let clean = if clean.is_empty() { "file".to_string() } else { clean };
    let mut plain_name = String::new();
    let mut in_run = false;
    for c in clean.chars() {
        if (' '..='~').contains(&c) {
            plain_name.push(c);
            in_run = false;
        } else if !in_run {
            plain_name.push('_');
            in_run = true;
        }
    }
    format!("attachment; filename=\"{plain_name}\"; filename*=UTF-8''{}", encode_uri_component(&clean))
}

// ── The path guard ───────────────────────────────────────────────────────────

fn realpath(p: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(p).ok()
}

fn inside(base: &Path, p: &Path) -> bool {
    p == base || p.starts_with(base)
}

/// `path.resolve(base, rel)`: lexically, `.` and `..` folded away.
fn resolve(base: &Path, rel: &str) -> PathBuf {
    let joined = if rel.starts_with('/') { PathBuf::from(rel) } else { base.join(rel) };
    let mut out = PathBuf::from("/");
    for c in joined.components() {
        match c {
            // A Windows drive, `C:`, and its root: kept, or every path loses its drive and none
            // is inside the repository any more.
            Component::Prefix(drive) => out = PathBuf::from(drive.as_os_str()),
            Component::RootDir => out.push(Component::RootDir),
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(n) => out.push(n),
            Component::CurDir => {}
        }
    }
    out
}

/// `safePath(root, rel)`: the path of `rel` inside `root`, or None if it tries to get out —
/// checked as written (`../../.ssh/id_rsa`) and where it really points (a planted symbolic link).
/// That the root is one of the allowed ones is the caller's job.
pub fn safe_path(root: &str, rel: &str) -> Option<PathBuf> {
    if rel.contains('\0') {
        return None;
    }
    let base = realpath(Path::new(root))?;
    let target = resolve(&base, rel);
    if !inside(&base, &target) {
        return None;
    }
    if let Some(real) = realpath(&target) {
        if !inside(&base, &real) {
            return None;
        }
    }
    Some(target)
}

// ── Rows ─────────────────────────────────────────────────────────────────────

/// One row of the listing: `{p, m, s}` and `c: 1` on configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct FileRow {
    pub p: String,
    pub m: i64,
    pub s: u64,
    pub c: bool,
}

impl FileRow {
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("p".into(), self.p.clone().into());
        m.insert("m".into(), self.m.into());
        m.insert("s".into(), self.s.into());
        if self.c {
            m.insert("c".into(), 1.into());
        }
        Value::Object(m)
    }
}

/// `stat.mtimeMs`, unrounded.
pub fn mtime_ms(meta: &std::fs::Metadata) -> f64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        meta.mtime() as f64 * 1000.0 + meta.mtime_nsec() as f64 / 1e6
    }
    #[cfg(not(unix))]
    {
        meta.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
}

fn entry(p: &str, meta: &std::fs::Metadata) -> FileRow {
    FileRow { p: p.to_string(), m: mtime_ms(meta).floor() as i64, s: meta.len(), c: is_config(p) }
}

/// `exist(root, paths)`: which of these named paths really exist and are documents, as listing
/// rows. Hidden paths never pass, and `safePath` keeps everything inside the repository.
pub fn exist(root: &str, paths: &Value) -> Vec<FileRow> {
    let Value::Array(list) = paths else { return vec![] };
    let mut out = vec![];
    for rel in list.iter().take(MAX_ASK) {
        let Some(rel) = rel.as_str() else { continue };
        if !is_doc(rel) || rel.split('/').any(|s| s.starts_with('.')) {
            continue;
        }
        let Some(abs) = safe_path(root, rel) else { continue };
        if let Ok(meta) = std::fs::metadata(&abs) {
            if meta.is_file() {
                out.push(entry(rel, &meta));
            }
        }
    }
    out
}

// ── The listing ──────────────────────────────────────────────────────────────

/// What `list` answers: `{git, files, truncated}`.
#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub git: bool,
    pub files: Vec<FileRow>,
    pub truncated: bool,
}

#[derive(Default)]
struct Cached {
    at: i64,
    value: Option<Listing>,
    scanning: bool,
}

static CACHE: LazyLock<Mutex<HashMap<String, Cached>>> = LazyLock::new(Default::default);

fn git_bin() -> Option<String> {
    which("git", &["/usr/bin/git", "/usr/local/bin/git"])
}

fn is_repo(root: &str) -> bool {
    git_bin().is_some() && Path::new(root).join(".git").exists()
}

/// `scan(root)`: git's listing where there is git (plus a second walk for what git never names:
/// an ignored `.env`, the finished PDFs of an ignored `out/`), the disk walk where there is not.
fn scan(run: &dyn Runner, root: &str) -> Listing {
    let names = if is_repo(root) { tracked(run, root) } else { None };
    let Some(names) = names else {
        let (files, truncated) = walk(root, &is_listed);
        return Listing { git: false, files, truncated };
    };
    let (mut files, t1) = with_stats(root, &names);
    let seen: HashSet<String> = files.iter().map(|f| f.p.clone()).collect();
    let (extra, t2) = walk(root, &|p: &str| if in_generated(p) { is_finished(p) } else { is_config(p) });
    for f in extra {
        if !seen.contains(&f.p) {
            files.push(f);
        }
    }
    Listing { git: true, files, truncated: t1 || t2 }
}

fn tracked(run: &dyn Runner, root: &str) -> Option<Vec<String>> {
    let git = git_bin()?;
    let out = run.run(
        &Cmd::new(git)
            .args(["--no-optional-locks", "-C", root, "ls-files", "-co", "--exclude-standard", "-z"])
            .timeout(GIT_TIMEOUT),
    );
    if !out.ok() {
        return None;
    }
    Some(out.text().split('\0').filter(|s| !s.is_empty()).map(String::from).collect())
}

fn with_stats(root: &str, names: &[String]) -> (Vec<FileRow>, bool) {
    let mut files = vec![];
    for p in names {
        if !is_listed(p) {
            continue;
        }
        if files.len() >= MAX_FILES {
            return (files, true);
        }
        if let Ok(meta) = std::fs::metadata(Path::new(root).join(p)) {
            if meta.is_file() {
                files.push(entry(p, &meta));
            }
        }
    }
    (files, false)
}

/// The entries of a directory in the order Node's `readdirSync` hands them back (libuv sorts
/// them bytewise).
fn sorted_dir(dir: &Path) -> Option<Vec<std::fs::DirEntry>> {
    let mut v: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().collect();
    v.sort_by(|a, b| a.file_name().as_encoded_bytes().cmp(b.file_name().as_encoded_bytes()));
    Some(v)
}

/// `walk(root, pick)`: everything under `root` that `pick` accepts, asked with the path.
/// Dotted directories and `SKIP` are never entered; symbolic links are never followed.
fn walk(root: &str, pick: &dyn Fn(&str) -> bool) -> (Vec<FileRow>, bool) {
    let mut files = vec![];
    let mut truncated = false;
    fn rec(
        dir: &Path,
        rel: &str,
        depth: usize,
        pick: &dyn Fn(&str) -> bool,
        files: &mut Vec<FileRow>,
        truncated: &mut bool,
    ) {
        if *truncated || depth > MAX_DEPTH {
            return;
        }
        let Some(entries) = sorted_dir(dir) else { return };
        for e in entries {
            if files.len() >= MAX_FILES {
                *truncated = true;
                return;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let child = dir.join(&name);
            let child_rel = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if !name.starts_with('.') && !SKIP.contains(&name.as_str()) {
                    rec(&child, &child_rel, depth + 1, pick, files, truncated);
                }
                continue;
            }
            if !ft.is_file() || !pick(&child_rel) {
                continue;
            }
            if let Ok(meta) = std::fs::metadata(&child) {
                files.push(entry(&child_rel, &meta));
            }
        }
    }
    rec(Path::new(root), "", 0, pick, &mut files, &mut truncated);
    (files, truncated)
}

/// `list(root)`: this directory's listing. Whoever asks gets what is there while the re-read
/// starts, on a thread, for the next round; only the first time is there a real wait.
pub fn list(run: &Arc<dyn Runner>, root: &str) -> Listing {
    let now = js::now();
    {
        let mut c = CACHE.lock().unwrap();
        let e = c.entry(root.to_string()).or_default();
        if let Some(v) = e.value.clone() {
            if !e.scanning && now - e.at >= TTL {
                e.scanning = true;
                let (run, root) = (run.clone(), root.to_string());
                std::thread::spawn(move || {
                    let value = scan(run.as_ref(), &root);
                    CACHE.lock().unwrap().insert(root, Cached { at: js::now(), value: Some(value), scanning: false });
                });
            }
            return v;
        }
        e.scanning = true;
    }
    let value = scan(run.as_ref(), root);
    CACHE.lock().unwrap().insert(root.to_string(), Cached { at: js::now(), value: Some(value.clone()), scanning: false });
    value
}

// ── Is there anything to read in here? ───────────────────────────────────────

const PROBE_TTL: i64 = 300_000;
static PROBED: LazyLock<Mutex<HashMap<PathBuf, (i64, bool)>>> = LazyLock::new(Default::default);

/// `hasDocs(dir)`: a document within two levels of the surface, kept for five minutes. The probe
/// itself is `k0_core::projects::has_docs`, which the repository list already uses.
pub fn has_docs(dir: &Path) -> bool {
    let now = js::now();
    if let Some((at, v)) = PROBED.lock().unwrap().get(dir) {
        if now - at < PROBE_TTL {
            return *v;
        }
    }
    let v = k0_core::projects::has_docs(dir);
    PROBED.lock().unwrap().insert(dir.to_path_buf(), (now, v));
    v
}

// ── What has changed ─────────────────────────────────────────────────────────

/// `parseChanged(out)`: the paths of `git status --porcelain=v2 -z`. Shared with git.rs.
pub fn parse_changed(out: &str) -> Vec<String> {
    let rec: Vec<&str> = out.split('\0').collect();
    let mut paths = vec![];
    let mut i = 0;
    while i < rec.len() {
        let r = rec[i];
        if !r.is_empty() {
            match r.as_bytes()[0] {
                b'1' => paths.push(after(r, 8)),
                b'2' => {
                    paths.push(after(r, 9));
                    i += 1;
                }
                b'u' => paths.push(after(r, 10)),
                b'?' => paths.push(after(r, 1)),
                _ => {}
            }
        }
        i += 1;
    }
    paths.into_iter().filter(|p| !p.is_empty()).collect()
}

fn after(line: &str, n: usize) -> String {
    let mut at = None;
    let mut from = 0;
    for _ in 0..n {
        match line[from..].find(' ') {
            Some(k) => {
                at = Some(from + k);
                from = from + k + 1;
            }
            None => return String::new(),
        }
    }
    at.map(|i| line[i + 1..].to_string()).unwrap_or_default()
}

/// `changed(root, headAtStart)`: what is hanging in the working tree plus what the commits since
/// the session started touched, keeping only what the listing would carry.
pub fn changed(run: &dyn Runner, root: &str, head_at_start: Option<&str>) -> Vec<String> {
    if !is_repo(root) {
        return vec![];
    }
    let git = git_bin().unwrap_or_default();
    let status = run.run(
        &Cmd::new(&git).args(["--no-optional-locks", "-C", root, "status", "--porcelain=v2", "-z"]).timeout(GIT_TIMEOUT),
    );
    let now = if status.ok() { parse_changed(&status.text()) } else { vec![] };
    let mine: Vec<String> = match head_at_start.filter(|h| !h.is_empty()) {
        Some(h) => {
            let o = run.run(
                &Cmd::new(&git)
                    .args(["--no-optional-locks", "-C", root, "diff", "--name-only", "-z", h, "HEAD"])
                    .timeout(GIT_TIMEOUT),
            );
            if o.ok() { o.text().split('\0').filter(|s| !s.is_empty()).map(String::from).collect() } else { vec![] }
        }
        None => vec![],
    };
    let mut seen = HashSet::new();
    now.into_iter().chain(mine).filter(|p| seen.insert(p.clone())).filter(|p| is_listed(p)).collect()
}

// ── Searching inside the files ───────────────────────────────────────────────

const TEXTY: [&str; 6] = [".md", ".markdown", ".mdx", ".txt", ".html", ".htm"];
const TEXTY_CONFIG: [&str; 7] = [".json", ".yml", ".yaml", ".toml", ".ini", ".cfg", ".conf"];
const GREP_FILES: usize = 80;
const GREP_BYTES: u64 = 1 << 20;
const SNIPPET: usize = 200;

/// The first letter of the canonical decomposition of U+00C0..U+024F, in order.
const BASES: &str = "AAAAAAÆCEEEEIIIIÐNOOOOO×ØUUUUYÞßaaaaaaæceeeeiiiiðnooooo÷øuuuuyþyAaAaAaCcCcCcCcDdĐđEeEeEeEeEeGgGgGgGgHhĦħIiIiIiIiIıĲĳJjKkĸLlLlLlĿŀŁłNnNnNnŉŊŋOoOoOoŒœRrRrRrSsSsSsSsTtTtŦŧUuUuUuUuUuUuWwYyYZzZzZzſƀƁƂƃƄƅƆƇƈƉƊƋƌƍƎƏƐƑƒƓƔƕƖƗƘƙƚƛƜƝƞƟOoƢƣƤƥƦƧƨƩƪƫƬƭƮUuƱƲƳƴƵƶƷƸƹƺƻƼƽƾƿǀǁǂǃǄǅǆǇǈǉǊǋǌAaIiOoUuUuUuUuUuǝAaAaÆæǤǥGgKkOoOoƷʒjǱǲǳGgǶǷNnAaÆæØøAaAaEeEeIiIiOoOoRrRrUuUuSsTtȜȝHhȠȡȢȣȤȥAaEeOoOoOoOoYyȴȵȶȷȸȹȺȻȼȽȾȿɀɁɂɃɄɅɆɇɈɉɊɋɌɍɎɏ";

static BASE_CHARS: LazyLock<Vec<char>> = LazyLock::new(|| BASES.chars().collect());

/// `plain(s)`: lower case and without accents, letter by letter — `é` becomes `e` and stays one
/// character, so positions found on it hold on the real text.
pub fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| {
            let n = c as u32;
            if (0xC0..=0x24F).contains(&n) { BASE_CHARS[(n - 0xC0) as usize] } else { c }
        })
        .collect()
}

/// One search hit: `{p, m, s, line, at, len}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub p: String,
    pub m: i64,
    pub s: u64,
    pub line: String,
    pub at: i64,
    pub len: i64,
}

impl Hit {
    pub fn to_json(&self) -> Value {
        json!({"p": self.p, "m": self.m, "s": self.s, "line": self.line, "at": self.at, "len": self.len})
    }
}

fn split_ws(s: &str) -> Vec<&str> {
    s.split(js::is_js_space_pub).filter(|w| !w.is_empty()).collect()
}

/// `grep(root, query, nerd)`: the documents that contain every word searched for (anywhere in the
/// file), with the line the first one is on. With `nerd`, configuration is looked inside too.
pub fn grep(run: &Arc<dyn Runner>, root: &str, query: &str, nerd: bool) -> Vec<Hit> {
    let q = plain(query);
    let words = split_ws(&q);
    if words.is_empty() {
        return vec![];
    }
    let listing = list(run, root);
    let mut hits = vec![];
    for f in &listing.files {
        if hits.len() >= GREP_FILES {
            break;
        }
        if f.c && !nerd {
            continue;
        }
        let ext = ext_lower(&f.p);
        let texty = TEXTY.contains(&ext.as_str())
            || (nerd && (TEXTY_CONFIG.contains(&ext.as_str()) || is_env_name(basename(&f.p))));
        if !texty || f.s > GREP_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(Path::new(root).join(&f.p)) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let flat = plain(&text);
        if !words.iter().all(|w| flat.contains(w)) {
            continue;
        }
        let (line, at, len) = quote(&text, words[0]);
        hits.push(Hit { p: f.p.clone(), m: f.m, s: f.s, line, at, len });
    }
    hits
}

fn find16(hay: &[u16], needle: &[u16]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The line the word appears on, cut to size, and where it sits inside that piece — in UTF-16
/// units, as the page measures it.
fn quote(text: &str, word: &str) -> (String, i64, i64) {
    let w: Vec<u16> = word.encode_utf16().collect();
    for row in text.split('\n') {
        let flat: Vec<u16> = plain(row).encode_utf16().collect();
        let Some(i) = find16(&flat, &w) else { continue };
        let r: Vec<u16> = row.encode_utf16().collect();
        let from = i.saturating_sub(60);
        let lo = from.min(r.len());
        let hi = (from + SNIPPET).min(r.len());
        let cut = String::from_utf16_lossy(&r[lo..hi]);
        let start = cut.trim_start_matches(js::is_js_space_pub);
        let lead = cut.encode_utf16().count() - start.encode_utf16().count();
        return (js::trim(&cut).to_string(), i as i64 - from as i64 - lead as i64, w.len() as i64);
    }
    (String::new(), 0, 0)
}

// ── Reading and writing a file ───────────────────────────────────────────────

/// An `fs` error the way Node words it: `ENOENT: no such file or directory, open '<path>'`.
fn fs_error(e: &std::io::Error, syscall: &str, p: &Path) -> String {
    let (code, what) = match e.raw_os_error() {
        Some(libc::ENOENT) => ("ENOENT", "no such file or directory"),
        Some(libc::EACCES) => ("EACCES", "permission denied"),
        Some(libc::EISDIR) => ("EISDIR", "illegal operation on a directory"),
        Some(libc::ENOTDIR) => ("ENOTDIR", "not a directory"),
        Some(libc::EPERM) => ("EPERM", "operation not permitted"),
        Some(libc::ENOSPC) => ("ENOSPC", "no space left on device"),
        Some(libc::EROFS) => ("EROFS", "read-only file system"),
        _ => return e.to_string(),
    };
    format!("{code}: {what}, {syscall} '{}'", p.display())
}

/// `read(abs)`: `{kind, size, mtime}` and, for what can be read, `text` and `truncated`.
/// `abs` has already passed the guard.
pub fn read(abs: &Path) -> Result<Row, String> {
    let meta = std::fs::metadata(abs).map_err(|e| fs_error(&e, "stat", abs))?;
    if !meta.is_file() {
        return Err("Not a file".into());
    }
    let mut head = vec![0u8; (meta.len().min(4096)) as usize];
    if !head.is_empty() {
        use std::io::Read;
        let mut f = std::fs::File::open(abs).map_err(|e| fs_error(&e, "open", abs))?;
        let mut n = 0;
        while n < head.len() {
            match f.read(&mut head[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) => return Err(fs_error(&e, "read", abs)),
            }
        }
    }
    let kind = kind_of(&abs.to_string_lossy(), &head);
    let mut row = Row::new();
    row.insert("kind".into(), kind.into());
    row.insert("size".into(), meta.len().into());
    row.insert("mtime".into(), (mtime_ms(&meta).floor() as i64).into());
    if kind != "markdown" && kind != "text" {
        return Ok(row);
    }
    let truncated = meta.len() > MAX_TEXT;
    let mut bytes = std::fs::read(abs).map_err(|e| fs_error(&e, "open", abs))?;
    if truncated {
        bytes.truncate(MAX_TEXT as usize);
    }
    row.insert("text".into(), String::from_utf8_lossy(&bytes).into_owned().into());
    row.insert("truncated".into(), truncated.into());
    Ok(row)
}

/// Why `write` refused.
#[derive(Debug, PartialEq)]
pub enum WriteError {
    /// The file moved on since the page read it: 409.
    Conflict(String),
    Other(String),
}

impl WriteError {
    pub fn message(&self) -> &str {
        match self {
            WriteError::Conflict(m) | WriteError::Other(m) => m,
        }
    }
}

/// `write(abs, text, was)`: writes the file back, or refuses if it changed on disk since the page
/// read it (`was` is the mtime the page was handed). Written to a neighbour and renamed over the
/// original, with the mode carried over.
pub fn write(abs: &Path, text: &str, was: f64) -> Result<Value, WriteError> {
    use std::io::Write;
    let meta = std::fs::metadata(abs).map_err(|e| WriteError::Other(fs_error(&e, "stat", abs)))?;
    if !meta.is_file() {
        return Err(WriteError::Other("Not a file".into()));
    }
    if mtime_ms(&meta).floor() != was {
        return Err(WriteError::Conflict(
            "This file changed on disk while you were editing it. Nothing was saved.".into(),
        ));
    }
    let tmp = PathBuf::from(format!("{}.k0-tmp", abs.to_string_lossy()));
    let attempt = (|| -> Result<(), String> {
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            open.mode(meta.permissions().mode() & 0o777);
        }
        let mut f = open.open(&tmp).map_err(|e| fs_error(&e, "open", &tmp))?;
        f.write_all(text.as_bytes()).map_err(|e| fs_error(&e, "write", &tmp))?;
        drop(f);
        std::fs::rename(&tmp, abs).map_err(|e| fs_error(&e, "rename", &tmp))
    })();
    if let Err(e) = attempt {
        let _ = std::fs::remove_file(&tmp);
        return Err(WriteError::Other(e));
    }
    let now = std::fs::metadata(abs).map_err(|e| WriteError::Other(fs_error(&e, "stat", abs)))?;
    Ok(json!({"size": now.len(), "mtime": mtime_ms(&now).floor() as i64}))
}

/// `reveal(abs)`: shown in the file manager — the way to open what cannot be shown here.
pub fn reveal(app: &App, abs: &str) -> Result<String, String> {
    shell::reveal_in_file_manager(app, abs)
}

/// `openFolder(abs)`: a folder is opened rather than pointed at.
pub fn open_folder(app: &App, abs: &str) -> Result<String, String> {
    shell::open_in_file_manager(app, abs)
}

// ── The routes ───────────────────────────────────────────────────────────────

/// `rootOf(repo)`: a directory k0 knows, or None. Anything but a string is nobody's directory.
fn root_of(app: &App, repo: Option<&Value>) -> Result<Option<String>, String> {
    let Some(Value::String(repo)) = repo else { return Ok(None) };
    let db = app.db.lock().unwrap();
    app.projects.root_of(&db, repo).map_err(crate::api::e)
}

fn root_of_str(app: &App, repo: Option<&str>) -> Result<Option<String>, String> {
    root_of(app, repo.map(|s| Value::String(s.to_string())).as_ref())
}

/// `GET /api/site/<repo>/<path>`: a file served with its real path in the address, so whatever a
/// page asks for next to itself is found. Pages come with `content-security-policy: sandbox`.
pub fn site(app: &App, _req: &Req, seg: &[&str]) -> Res {
    let decoded = (|| -> Result<(String, String), ()> {
        let repo = decode_uri_component(seg.get(2).copied().unwrap_or(""))?;
        let rel = seg.iter().skip(3).map(|s| decode_uri_component(s)).collect::<Result<Vec<_>, _>>()?.join("/");
        Ok((repo, rel))
    })();
    let Ok((repo, rel)) = decoded else {
        return send(400, json!({"error": "That address does not mean anything"}));
    };
    let root = root_of_str(app, Some(&repo))?;
    let abs = match root {
        Some(root) if !rel.is_empty() => safe_path(&root, &rel),
        _ => None,
    };
    let Some(abs) = abs else { return send(400, json!({"error": "That file is outside the repository"})) };
    let is_file = std::fs::metadata(&abs).map(|m| m.is_file()).unwrap_or(false);
    if !is_file {
        return send(404, json!({"error": "File not found"}));
    }
    let name = abs.to_string_lossy().into_owned();
    let bytes = std::fs::read(&abs).map_err(|e| fs_error(&e, "open", &abs))?;
    let mut head = vec![
        ("content-type".to_string(), mime_of(&name).to_string()),
        ("content-length".to_string(), bytes.len().to_string()),
        ("cache-control".to_string(), "no-store".to_string()),
    ];
    if is_page(&name) {
        head.push(("content-security-policy".into(), SANDBOX.into()));
    }
    Ok(Reply::raw(200, head, bytes))
}

/// `GET /api/files...` and `POST /api/files/exist`, `/api/file...`.
pub fn api(app: &App, req: &Req, seg: &[&str]) -> Res {
    let resource = seg.get(1).copied();
    let id_raw = seg.get(2).copied();
    let m = req.method.as_str();
    if resource == Some("files") && id_raw == Some("exist") && m == "POST" {
        let b = body_obj(&req.body()?, "repo")?;
        let Some(root) = root_of(app, b.get("repo"))? else {
            return send(400, json!({"error": "Unknown repository"}));
        };
        let found = exist(&root, b.get("paths").unwrap_or(&Value::Null));
        let paths: Vec<Value> = found.iter().map(|f| f.p.clone().into()).collect();
        let files: Vec<Value> = found.iter().map(FileRow::to_json).collect();
        return send(200, json!({"paths": paths, "files": files}));
    }
    if resource == Some("files") && m == "GET" {
        return files_get(app, req);
    }
    if resource == Some("file") {
        return file(app, req, id_raw);
    }
    send(404, json!({"error": "No such endpoint"}))
}

fn files_get(app: &App, req: &Req) -> Res {
    let Some(root) = root_of_str(app, req.param("repo"))? else {
        return send(400, json!({"error": "Unknown repository"}));
    };
    let asked = req.param("story").filter(|s| !s.is_empty()).or_else(|| req.param("card"));
    let story_id = asked.map(js::str_to_number).unwrap_or(0.0);
    let story = if js::is_integer(story_id) && story_id > 0.0 {
        let db = app.db.lock().unwrap();
        db.get_story(story_id as i64).map_err(crate::api::e)?
    } else {
        None
    };
    let nerd = req.param("nerd") == Some("1");
    if req.param("only") == Some("text") {
        let hits: Vec<Value> = grep(&app.run, &root, req.param("q").unwrap_or(""), nerd).iter().map(Hit::to_json).collect();
        return send(200, json!({"hits": hits}));
    }
    let head = story.as_ref().and_then(|s| js::s(s, "head_at_start")).map(String::from);
    let changed = changed(app.run.as_ref(), &root, head.as_deref());
    if req.param("only") == Some("changed") {
        return send(200, json!({"changed": changed, "now": js::now()}));
    }
    let all = list(&app.run, &root);
    let caps = platform::capabilities(app);
    let why_not = platform::why(app, "revealInFileManager").or_else(|| platform::why(app, "openInFileManager"));
    send(
        200,
        json!({
            "root": root,
            "name": k0_core::projects::project_name(&root),
            "title": story.as_ref().map(|s| js::or_null(s, "title")).unwrap_or(Value::Null),
            "git": all.git,
            "truncated": all.truncated,
            "changed": changed,
            "files": all.files.iter().map(FileRow::to_json).collect::<Vec<_>>(),
            "can": {
                "reveal": caps.get("revealInFileManager").cloned().unwrap_or(Value::Null),
                "open": caps.get("openInFileManager").cloned().unwrap_or(Value::Null),
                "whyNot": why_not,
            },
            "now": js::now(),
        }),
    )
}

/// `body.x` the way JavaScript reads it off whatever the body is (`null` throws).
fn prop(body: &Value, key: &str) -> Result<Value, String> {
    match body {
        Value::Null => Err(format!("Cannot read properties of null (reading '{key}')")),
        Value::Object(m) => Ok(m.get(key).cloned().unwrap_or(Value::Null)),
        _ => Ok(Value::Null),
    }
}

fn file(app: &App, req: &Req, id_raw: Option<&str>) -> Res {
    let m = req.method.as_str();
    // `reveal` and `save` carry the path in the body, the others in the query: read from wherever
    // it arrives, then all through the same guard. A body that is falsy falls back to the query.
    let body = if m == "POST" { Some(req.body()?) } else { None };
    let (repo, rel) = match &body {
        Some(b) if js::truthy(b) => (prop(b, "repo")?, prop(b, "path")?),
        _ => (
            req.param("repo").map(|s| Value::String(s.into())).unwrap_or(Value::Null),
            req.param("path").map(|s| Value::String(s.into())).unwrap_or(Value::Null),
        ),
    };
    let root = root_of(app, Some(&repo))?;
    let rel_s = rel.as_str().map(String::from);
    let abs = match (&root, &rel_s) {
        (Some(root), Some(rel)) if !rel.is_empty() => safe_path(root, rel),
        _ => None,
    };
    let (Some(abs), Some(rel)) = (abs, rel_s) else {
        return send(400, json!({"error": "That file is outside the repository"}));
    };
    let root = root.unwrap_or_default();
    if !abs.exists() {
        return send(404, json!({"error": "File not found"}));
    }
    let name = abs.to_string_lossy().into_owned();

    if id_raw == Some("raw") && m == "GET" {
        let bytes = std::fs::read(&abs).map_err(|e| fs_error(&e, "read", &abs))?;
        let mut head = vec![
            ("content-type".to_string(), mime_of(&name).to_string()),
            ("content-length".to_string(), bytes.len().to_string()),
            ("cache-control".to_string(), "no-store".to_string()),
        ];
        if req.param("dl").is_some_and(|d| !d.is_empty()) {
            head.push(("content-disposition".into(), attachment(basename(&name))));
        } else if is_page(&name) {
            head.push(("content-security-policy".into(), SANDBOX.into()));
        }
        return Ok(Reply::raw(200, head, bytes));
    }

    if id_raw == Some("pdf") && m == "GET" {
        let f = read(&abs)?;
        let kind = js::s(&f, "kind").unwrap_or("");
        if kind != "markdown" && kind != "text" {
            return send(400, json!({"error": "Only documents come out on paper"}));
        }
        // The document laid out for paper, served by this same server (`print.rs`).
        let page = crate::services::print::url(app.cfg.port, &root, &rel);
        let out = match pdf::render(app, &page) {
            Ok(b) => b,
            Err(e) => return send(500, json!({"error": e})),
        };
        // The name the viewer puts on the page: the title in the front matter, failing that the
        // file's name without its extension.
        let named = if kind == "markdown" {
            let (data, _) = k0_core::mirror::matter(js::s(&f, "text").unwrap_or(""));
            title_of(&data)
        } else {
            None
        };
        let base = basename(&name);
        let base = base.strip_suffix(extname(base)).unwrap_or(base).to_string();
        let head = vec![
            ("content-type".to_string(), "application/pdf".to_string()),
            ("content-length".to_string(), out.len().to_string()),
            ("cache-control".to_string(), "no-store".to_string()),
            ("content-disposition".to_string(), attachment(&format!("{}.pdf", named.unwrap_or(base)))),
        ];
        return Ok(Reply::raw(200, head, out));
    }

    if id_raw == Some("reveal") && m == "POST" {
        let dir = std::fs::metadata(&abs).map(|m| m.is_dir()).map_err(|e| fs_error(&e, "stat", &abs))?;
        if dir { open_folder(app, &name)? } else { reveal(app, &name)? };
        return send(200, json!({"ok": true}));
    }

    if id_raw == Some("save") && m == "POST" {
        if !is_editable(&rel) {
            return send(400, json!({"error": "This kind of file is not edited here"}));
        }
        let b = body.unwrap_or(Value::Null);
        let text = prop(&b, "text")?;
        let Value::String(text) = text else { return send(400, json!({"error": "Nothing to save"})) };
        if text.len() > MAX_SAVE {
            return send(400, json!({"error": "That is too big to save from here"}));
        }
        let was = match &b {
            Value::Object(o) => o.get("mtime").map(js::to_number).unwrap_or(f64::NAN),
            _ => f64::NAN,
        };
        return match write(&abs, &text, was) {
            Ok(v) => send(200, v),
            Err(WriteError::Conflict(e)) => send(409, json!({"error": e})),
            Err(WriteError::Other(e)) => send(500, json!({"error": e})),
        };
    }

    if id_raw.is_none() && m == "GET" {
        let mut out = Row::new();
        out.insert("path".into(), rel.into());
        out.extend(read(&abs)?);
        return send(200, Value::Object(out));
    }
    send(404, json!({"error": "No such endpoint"}))
}

/// `titleOf(data)` of web/md.js: `data.title || data.name || null`.
pub fn title_of(data: &Map<String, Value>) -> Option<String> {
    ["title", "name"].iter().find_map(|k| data.get(*k).filter(|v| js::truthy(v)).map(js::to_string))
}

/// `URLSearchParams` serialisation of one value (`application/x-www-form-urlencoded`).
pub fn form_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b' ' => out.push('+'),
            b if b.is_ascii_alphanumeric() || b"*-._".contains(&b) => out.push(b as char),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests;

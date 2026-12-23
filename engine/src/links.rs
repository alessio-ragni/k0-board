//! What in an answer can be clicked, and what happens when it is.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Destination {
    Web(String),
    /// Opened with whatever this computer opens it with.
    Open(PathBuf),
    /// Shown in its folder, and not opened.
    Reveal(PathBuf),
    /// A story of the board, by its key: `K1700`.
    Story(String),
    /// A command to put in the box (or, with ⌘, to send): `/k0-verify K1702`.
    Command(String),
    Nowhere,
}

/// A story as the board knows it: its whole name (`K1700-Terminal-UI`), its state, and the colour of
/// its note, which is the colour of the dot after its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoryRef {
    pub name: String,
    pub state: String,
    pub id: i64,
    /// What its note's colour says: `ASK`, `IDLE`, `WORKING`, `POSTPONED`… `EPIC` for an epic, whose
    /// colour is its own and whose `id` is 0.
    pub status: &'static str,
    /// That colour as it is drawn now, `0xrrggbb`, and whether only the edge of the dot is.
    pub colour: u32,
    pub ring: bool,
}

/// The dot after a story's name. Its colour is in the link's address, and the window draws it.
const DOT: &str = "●";
const RING: &str = "○";

/// The nearest a plain text gets to a note's colour, for what is copied out of k0.
fn emoji(status: &str) -> &'static str {
    match status {
        "STOPPED" | "ASK" => "🔴",
        "PLANNED" => "🟠",
        "IDLE" => "🟡",
        "WORKING" | "PLANNING" => "🔵",
        "COMPLETED" => "🟢",
        "POSTPONED" => "🟣",
        "DISCARDED" => "⚫",
        _ => "⚪",
    }
}

/// A Markdown text on its way out of k0: the dots of its stories' links as emoji, since nobody else
/// can draw their colours.
pub fn dots_for_others(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(at) = rest.find([DOT.chars().next().unwrap(), RING.chars().next().unwrap()]) {
        let after = &rest[at + DOT.len()..];
        // `●](k0:story/K1700?IDLE#fde68a)`, with marks between the two or none.
        let status = after
            .find("](")
            .filter(|n| after[..*n].chars().all(|c| matches!(c, '*' | '_' | '~')))
            .map(|n| after[n + 2..].trim_start_matches('<'))
            .and_then(|url| url.strip_prefix(STORY))
            .and_then(|url| url.split(['#', ')', '>']).next())
            .and_then(|url| url.split_once('?'))
            .map(|(_, status)| status);
        out.push_str(&rest[..at]);
        let mark = match status {
            // An epic's colour says which one it is, and no emoji would: its name goes out alone.
            Some("EPIC") => {
                out.truncate(out.trim_end().len());
                ""
            }
            Some(status) => emoji(status),
            None => &rest[at..at + DOT.len()],
        };
        out.push_str(mark);
        rest = after;
    }
    out + rest
}

/// A line of a list as it goes in the box when it is clicked, with its number if it has one:
/// `> 5. Say “publish”`. The dot [`linkify_named`] put after a story's name comes off: sent, the
/// name becomes a link again and gets it back.
pub fn quote(text: &str, number: Option<&str>) -> String {
    let mut said = String::with_capacity(text.len() + 8);
    if let Some(number) = number {
        said.push_str(number);
        said.push(' ');
    }
    let mut rest = text.trim();
    while let Some((at, mark)) = STATES.iter().filter_map(|m| rest.find(m).map(|at| (at, m))).min() {
        let before = &rest[..at];
        let word = before.trim_end().rsplit(char::is_whitespace).next().unwrap_or_default();
        let story = before.ends_with(' ') && story_key(word.split('-').next().unwrap_or_default());
        said.push_str(if story { before.trim_end() } else { &rest[..at + mark.len()] });
        rest = &rest[at + mark.len()..];
    }
    said.push_str(rest);
    let lines: Vec<String> =
        said.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| format!("> {l}")).collect();
    lines.join("\n")
}

/// Every dot a story's name may have after it: ours, and those in a text copied out of k0.
const STATES: [&str; 11] = [DOT, RING, "🟡", "🟠", "🔵", "🔴", "🟢", "🟣", "⚫", "🟤", "⚪"];

/// What a command becomes as a link: `k0:command//k0-verify%20K1702`.
const COMMAND: &str = "k0:command/";

/// A command as a link's address: the spaces and the few characters an address cannot hold, escaped.
fn command_link(command: &str) -> String {
    let mut out = String::from(COMMAND);
    for c in command.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '%' => out.push_str("%25"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("%20", " ").replace("%3C", "<").replace("%3E", ">").replace("%25", "%")
}

/// The command a `/…` names, when it names one: its first word, without the slash.
fn command_name(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('/')?;
    let name = &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())];
    let ok = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '_'));
    ok.then_some(name)
}

/// What a story's key becomes as a link: `k0:story/K1700`, and `k0:story/K1700?IDLE#fde68a` for one the
/// board knows: the status of its note and the colour of its dot.
const STORY: &str = "k0:story/";

/// `K1700`: a K and up to six digits, as the board numbers its stories.
fn story_key(word: &str) -> bool {
    let digits = word.strip_prefix('K').unwrap_or_default();
    !digits.is_empty() && digits.len() <= 6 && digits.bytes().all(|b| b.is_ascii_digit())
}

const DOCUMENTS: [&str; 26] = [
    "md", "markdown", "txt", "log", "csv", "tsv", "json", "jsonl", "yaml", "yml", "toml", "pdf", "png", "jpg", "jpeg",
    "gif", "webp", "svg", "html", "css", "doc", "docx", "xls", "xlsx", "ppt", "pptx",
];

/// A document to read, by its extension: what "Only documents" keeps.
pub fn is_document(path: &str) -> bool {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    DOCUMENTS.contains(&ext.as_str())
}

/// Text to an editor on a Mac; on Windows a double click on some of these runs them.
const SOURCES: [&str; 22] = [
    "js", "mjs", "cjs", "ts", "tsx", "jsx", "vue", "rs", "py", "rb", "go", "java", "kt", "swift", "c", "h", "cpp",
    "cs", "php", "sql", "xml", "ini",
];

/// Where a link leads. What Claude writes can come from a page it read, so a click never starts a
/// program: a file that is not plainly a document is shown in its folder instead.
pub fn destination(target: &str, cwd: &Path) -> Destination {
    if let Some(command) = target.strip_prefix(COMMAND) {
        return Destination::Command(unescape(command));
    }
    let target = target.trim();
    if let Some(key) = target.strip_prefix(STORY).and_then(|t| t.split(['?', '#']).next())
        && story_key(key)
    {
        return Destination::Story(key.to_string());
    }
    if target.starts_with("https://") || target.starts_with("http://") || target.starts_with("mailto:") {
        return Destination::Web(target.to_string());
    }
    let path = target.strip_prefix("file://").unwrap_or(target);
    // A drive letter is the one colon early in a target that is not a scheme.
    let scheme = path.split_once(':').is_some_and(|(s, rest)| {
        s.len() > 1 && !s.contains(['/', '\\', '.']) && !rest.starts_with(|c: char| c.is_ascii_digit())
    });
    if path.is_empty() || scheme {
        return Destination::Nowhere;
    }
    let Some(path) = existing(path, cwd) else {
        return web_address(target).map_or(Destination::Nowhere, Destination::Web);
    };
    if path.is_dir() {
        return Destination::Reveal(path);
    }
    if is_to_read(&path) { Destination::Open(path) } else { Destination::Reveal(path) }
}

/// Whether a file is plainly one to read, by its extension.
pub fn is_to_read(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    DOCUMENTS.contains(&ext.as_str()) || (!cfg!(windows) && SOURCES.contains(&ext.as_str()))
}

/// Endings that make an address of a domain with more to it: `k0-board.com/app`, `www.a.it`,
/// `a.dev:8080`. Never one that is a file's extension too (`rs`, `md`, `py`, `sh`).
const ENDINGS: [&str; 27] = [
    "com", "it", "org", "net", "eu", "io", "ai", "gov", "edu", "dev", "app", "co", "info", "cloud", "me", "tv", "uk",
    "de", "fr", "es", "ch", "at", "nl", "be", "us", "ca", "biz",
];

/// Those of [`ENDINGS`] that are enough with the domain alone: `logger.info` and `config.dev` are code.
const SURE_ENDINGS: usize = 9;

/// The whole address a piece of text means, when all of it is one, with the scheme added where it
/// was left out: `http` for this computer and for bare numbers, `https` for a domain.
pub fn web_address(text: &str) -> Option<String> {
    if text.contains(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '*' | '{' | '}' | '`' | '|' | '"' | '…')) {
        return None;
    }
    if let Some(rest) = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")) {
        return (!rest.is_empty()).then(|| text.to_string());
    }
    let (place, path) = text.split_at(text.find(['/', '?', '#']).unwrap_or(text.len()));
    let (host, port) = match place.split_once(':') {
        Some((host, port)) => {
            port.parse::<u16>().ok().filter(|_| port.bytes().all(|b| b.is_ascii_digit()))?;
            (host, true)
        }
        None => (place, false),
    };
    let more = port || !path.is_empty();
    let numbers = host.split('.').count() == 4 && host.split('.').all(|n| n.parse::<u8>().is_ok());
    // `10.0.0.0/8` is a range of addresses, not a page.
    let range = numbers && !port && path.len() > 1 && path[1..].bytes().all(|b| b.is_ascii_digit());
    if host == "localhost" || numbers {
        return (more && !range).then(|| format!("http://{text}"));
    }
    let (_, ending) = host.rsplit_once('.')?;
    let labels = host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    });
    let endings = if more || host.starts_with("www.") { &ENDINGS[..] } else { &ENDINGS[..SURE_ENDINGS] };
    (labels && endings.contains(&ending)).then(|| format!("https://{text}"))
}

/// Whether what follows says we are inside a link's own text: `[see ‸ here](…)`.
fn in_link_text(after: &str) -> bool {
    after.find(['[', ']']).is_some_and(|at| after[at..].starts_with("]("))
}

/// The file a piece of text names, if it is there: `server/index.js`, `server/index.js:12`.
fn existing(text: &str, cwd: &Path) -> Option<PathBuf> {
    // A file may have a `#` in its own name.
    if text.contains('#') && Path::new(text).is_absolute() && Path::new(text).exists() {
        return Some(text.into());
    }
    let text = text.split('#').next().unwrap_or_default();
    let home = text.strip_prefix("~/").map(|rest| crate::launch::home().join(rest));
    let mut name = text;
    loop {
        let path = home.clone().filter(|_| name == text).unwrap_or_else(|| cwd.join(name));
        if path.exists() {
            return Some(path);
        }
        // Off with the line number, and with the column if there is one.
        let (rest, last) = name.rsplit_once(':')?;
        if last.is_empty() || !last.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            return None;
        }
        name = rest;
    }
}

/// The files of a repository by their name, so that one written without its folder is found.
#[derive(Debug, Default, PartialEq)]
pub struct RepoFiles {
    root: PathBuf,
    /// `links.rs` → `engine/src/links.rs`, and every other file called that.
    by_name: HashMap<String, Vec<String>>,
}

impl RepoFiles {
    /// The files below `root`, as [`crate::commands::files`] lists them. Of a list that was cut nothing
    /// is kept: nobody could say that a name in it is the only one.
    pub fn new(root: PathBuf, files: Vec<String>) -> Self {
        let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
        if files.len() < crate::commands::MOST_FILES {
            for file in files {
                // A folder with a repository of its own is listed as `name/`.
                if let Some(name) = file.rsplit('/').next().filter(|n| !n.is_empty()) {
                    by_name.entry(name.to_string()).or_default().push(file);
                }
            }
        }
        RepoFiles { root, by_name }
    }
}

/// Where a file named in a message is looked for.
#[derive(Clone, Copy)]
pub struct Places<'a> {
    pub cwd: &'a Path,
    /// What Claude wrote in this conversation, by its full path.
    pub touched: &'a [PathBuf],
    pub repo: Option<&'a RepoFiles>,
}

impl<'a> From<&'a Path> for Places<'a> {
    fn from(cwd: &'a Path) -> Self {
        Places { cwd, touched: &[], repo: None }
    }
}

impl<'a> From<&'a PathBuf> for Places<'a> {
    fn from(cwd: &'a PathBuf) -> Self {
        cwd.as_path().into()
    }
}

/// A file as it may be written, the likeliest first: whole, without `#L3`, without `:12` and `:12:3`.
fn spellings(text: &str) -> Vec<&str> {
    let mut all = vec![text];
    let mut name = text.split('#').next().unwrap_or_default();
    if name.len() < text.len() {
        all.push(name);
    }
    while let Some((rest, last)) = name.rsplit_once(':') {
        if last.is_empty() || !last.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            break;
        }
        name = rest;
        all.push(name);
    }
    all.retain(|n| !n.is_empty());
    all
}

/// The same file by whatever way one gets to it, counted once.
fn distinct(files: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let one: BTreeMap<PathBuf, PathBuf> = files.map(|f| (f.canonicalize().unwrap_or_else(|_| f.clone()), f)).collect();
    one.into_values().collect()
}

/// A path as the address of a link, when it can be one.
fn address_of(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    // Markdown takes `\\` before a point or a dash for its own; Windows reads `/` as well.
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path.to_string() };
    (!path.contains(['<', '>', '\\', '\n'])).then_some(path)
}

/// A message being read for its links: where to look, and the folders it names itself.
struct Reading<'a> {
    places: Places<'a>,
    folders: Vec<PathBuf>,
}

impl<'a> Reading<'a> {
    fn new(markdown: &str, places: Places<'a>) -> Self {
        let mut folders = Vec::new();
        for (line, _) in lines(markdown).into_iter().filter(|(_, code)| !code) {
            let ends = |c: char| c.is_whitespace() || matches!(c, '`' | '<' | '>' | '"' | '«' | '»' | '“' | '”' | '(' | ')' | '[' | ']' | '*');
            for word in line.split(ends).map(|w| w.trim_end_matches(['.', ',', ';', ':', '!', '?'])) {
                if !word.contains(['/', '\\']) || !names_something(word) {
                    continue;
                }
                let full = word.starts_with("~/") || Path::new(word).is_absolute();
                match existing(word, places.cwd) {
                    Some(path) if path.is_dir() => folders.push(path),
                    // A file written whole says its folder too.
                    Some(path) if full => folders.extend(path.parent().map(Path::to_path_buf)),
                    _ => {}
                }
            }
        }
        Reading { places, folders: distinct(folders.into_iter()) }
    }

    /// Where the link of a file written in code leads, when it can only be one file: from the
    /// session's folder and those the message names, then among what Claude wrote here and the
    /// files of the repository. Two that fit are none: a click never opens the wrong one.
    fn file(&self, code: &str) -> Option<String> {
        let here = existing(code, self.places.cwd);
        let full = code.starts_with("~/") || Path::new(code).is_absolute();
        // With its folder, and there: that one and no other.
        if full || (here.is_some() && code.contains(['/', '\\'])) {
            return here.map(|_| code.to_string());
        }
        for name in spellings(code) {
            let near = self.folders.iter().map(|f| f.join(name)).filter(|p| p.exists());
            let found = distinct(here.clone().into_iter().chain(near));
            match found.as_slice() {
                [] => {}
                [one] => return if here.is_some() { Some(code.to_string()) } else { address_of(one) },
                _ => return None,
            }
        }
        for name in spellings(code) {
            match self.further(name).as_slice() {
                [] => {}
                [one] => return address_of(one),
                _ => return None,
            }
        }
        None
    }

    /// The files whose path ends with this name, by whole folders: `src/links.rs`, never `mysrc/links.rs`.
    fn further(&self, name: &str) -> Vec<PathBuf> {
        let name = Path::new(name.trim_start_matches("./"));
        let plain = name.components().all(|c| matches!(c, Component::Normal(_)));
        let Some(last) = name.file_name().and_then(|n| n.to_str()).filter(|_| plain) else { return Vec::new() };
        let touched: Vec<&PathBuf> = self.places.touched.iter().filter(|p| p.ends_with(name) && p.is_file()).collect();
        let mut all: Vec<PathBuf> = touched.iter().map(|p| p.to_path_buf()).collect();
        if let Some(repo) = self.places.repo {
            let copies = repo.root.join(".claude").join("worktrees");
            for file in repo.by_name.get(last).into_iter().flatten().map(Path::new).filter(|f| f.ends_with(name)) {
                // The same file in a worktree of the repository is the one Claude is writing.
                let copied = touched.iter().any(|t| {
                    t.strip_prefix(&copies).is_ok_and(|t| t.components().skip(1).collect::<PathBuf>() == file)
                });
                let path = repo.root.join(file);
                if !copied && path.is_file() {
                    all.push(path);
                }
            }
        }
        distinct(all.into_iter())
    }
}

/// Never `/`, `~` or `.` alone, which would open the whole disk.
fn names_something(text: &str) -> bool {
    !text.trim_matches(['/', '~', '.', '\\']).is_empty()
}

/// The lines of a text, and whether each is part of a block of code.
fn lines(markdown: &str) -> Vec<(&str, bool)> {
    let mut fence: Option<&str> = None;
    let read = |line| {
        let start = str::trim_start(line);
        let mark = ["```", "~~~"].into_iter().find(|m| start.starts_with(m));
        match (fence, mark) {
            (Some(open), Some(m)) if open == m => fence = None,
            (None, Some(m)) => fence = Some(m),
            (None, None) => return (line, false),
            _ => {}
        }
        (line, true)
    };
    markdown.split_inclusive('\n').map(read).collect()
}

/// Turns the files named in `code` into links, when they exist, and web addresses, in code or not,
/// with their `https://` or without. Blocks of code are left alone.
pub fn linkify<'a>(markdown: &str, places: impl Into<Places<'a>>) -> String {
    linkify_named(markdown, places, &|_| None, &|_| false)
}

/// As [`linkify`], and a story is always one link, shown by its whole name and a dot
/// in the colour of its note: `K1700` and `K1700-Terminal-UI` both become
/// `[K1700-Terminal-UI ●](<k0:story/K1700?IDLE#fde68a>)`.
/// A key inside another story's name is part of that name, not a link of its own.
///
/// A command the session knows (`commands` says which), written as `/name` or in code with what
/// follows it (`/k0-verify K1702`), becomes a link that puts it in the box.
pub fn linkify_named<'a>(
    markdown: &str,
    places: impl Into<Places<'a>>,
    names: &dyn Fn(&str) -> Option<StoryRef>,
    commands: &dyn Fn(&str) -> bool,
) -> String {
    let mut out = String::with_capacity(markdown.len() + 64);
    let reading = Reading::new(markdown, places.into());
    for (line, code) in lines(markdown) {
        if code {
            out.push_str(line);
        } else {
            linkify_line(line, &reading, names, commands, &mut out);
        }
    }
    out
}

/// A file put in a message: where it is, for Claude to open. [`linkify`] shows its name alone.
pub fn file_mark(path: &Path) -> String {
    format!("{FILE}{}]", path.display())
}

const FILE: &str = "[File: ";

/// A line with each [`file_mark`] in it as the name of its file: `[Agenda.pdf]`.
pub fn files_by_name(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some((range, path)) = marked_file(rest) {
        let name = Path::new(path).file_name().map_or(path.into(), |n| n.to_string_lossy());
        out.push_str(&format!("{}[{name}]", &rest[..range.start]));
        rest = &rest[range.end..];
    }
    out + rest
}

/// The first [`file_mark`] of a line whose file is there: where it stands, and its path. A name
/// may have a `]` of its own, so the mark ends at the first one that makes a file.
fn marked_file(line: &str) -> Option<(std::ops::Range<usize>, &str)> {
    line.match_indices(FILE).find_map(|(at, _)| {
        let from = at + FILE.len();
        let (end, _) = line[from..].match_indices(']').find(|(end, _)| {
            let path = Path::new(&line[from..from + end]);
            path.is_absolute() && path.exists()
        })?;
        Some((at..from + end + 1, &line[from..from + end]))
    })
}

fn linkify_line(
    line: &str,
    reading: &Reading,
    names: &dyn Fn(&str) -> Option<StoryRef>,
    commands: &dyn Fn(&str) -> bool,
    out: &mut String,
) {
    let mut rest = line;
    while let Some((range, path)) = marked_file(rest) {
        // `<` and `>` would close the link early: such a name stays as it is written.
        if path.contains(['<', '>', '\\']) && !cfg!(windows) {
            break;
        }
        linkify_rest(&rest[..range.start], reading, names, commands, out);
        let name = Path::new(path).file_name().map_or(path.into(), |n| n.to_string_lossy());
        out.push('[');
        for c in name.chars() {
            if c.is_ascii_punctuation() && c != '.' && c != '-' {
                out.push('\\');
            }
            out.push(c);
        }
        out.push_str(&format!("](<{path}>)"));
        rest = &rest[range.end..];
    }
    linkify_rest(rest, reading, names, commands, out);
}

fn linkify_rest(
    line: &str,
    reading: &Reading,
    names: &dyn Fn(&str) -> Option<StoryRef>,
    commands: &dyn Fn(&str) -> bool,
    out: &mut String,
) {
    let mut rest = line;
    while let Some(at) = rest.find('`') {
        let ticks = rest[at..].bytes().take_while(|b| *b == b'`').count();
        let open = &rest[at..at + ticks];
        let body = &rest[at + ticks..];
        let Some(len) = body.find(open) else { break };
        let code = &body[..len];
        let end = at + ticks + len + ticks;
        bare(&rest[..at], reading, names, commands, out);
        let in_link = out.ends_with('[') && rest[end..].starts_with(']');
        let is_path = names_something(code)
            && code.contains(['/', '.', '\\'])
            && !code.contains([' ', '<', '>', '*', '(', '{'])
            && code.len() < 300;
        let command = command_name(code).is_some_and(commands) && !code.contains(['`', '\n']);
        if ticks == 1 && !in_link && command {
            out.push_str(&format!("[`{code}`](<{}>)", command_link(code)));
        } else if ticks == 1 && !in_link && is_path && let Some(file) = reading.file(code) {
            out.push_str(&format!("[`{code}`](<{file}>)"));
        } else if ticks == 1
            && !in_link
            && !in_link_text(&rest[end..])
            && let Some(address) = web_address(code)
        {
            out.push_str(&format!("[`{code}`](<{address}>)"));
        } else {
            out.push_str(&rest[at..end]);
        }
        rest = &rest[end..];
    }
    bare(rest, reading, names, commands, out);
}

/// A full path as Windows writes it: `C:\\Users\\…`.
fn on_a_drive(text: &str) -> bool {
    matches!(text.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
}

/// Addresses and full paths written as they are, outside `code`: `https://…`, `localhost:8084/…`,
/// `k0-board.com`, `/Users/…`, `~/…`.
/// They become links where they stand. One already inside a link is left as it is.
fn bare(
    text: &str,
    reading: &Reading,
    names: &dyn Fn(&str) -> Option<StoryRef>,
    commands: &dyn Fn(&str) -> bool,
    out: &mut String,
) {
    let mut from = 0;
    let mut ix = 0;
    while ix < text.len() {
        let here = &text[ix..];
        let starts_word = ix == 0
            || text[..ix].ends_with(|c: char| c.is_whitespace() || matches!(c, '(' | '*' | '_' | '«' | '“'))
            || (text[..ix].ends_with('"') && !text[..ix].ends_with("=\""));
        let path = here.starts_with('/') || here.starts_with("~/") || cfg!(windows) && on_a_drive(here);
        // A story's key, as a word of its own or the head of a name (`K1700-Terminal-UI`). After a
        // hyphen it is part of another story's name.
        let after_letters =
            ix > 0 && text[..ix].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '[' | '/' | '_' | '-'));
        if here.starts_with('K') && !after_letters {
            let len = 1 + here[1..].bytes().take_while(u8::is_ascii_digit).count();
            let word = &here[..len];
            let next = here[len..].chars().next();
            let ends_word = next.is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != ']');
            if story_key(word) && ends_word && !text[..ix].ends_with("](") {
                // The name as written: the key and every word joined to it by a hyphen.
                let mut len = written_name(here, len);
                let (shown, colour, again) = match names(word) {
                    Some(story) => {
                        let title = story.name.strip_prefix(word).unwrap_or_default();
                        let dot = if story.ring { RING } else { DOT };
                        (format!("{} {dot}", story.name), format!("?{}#{:06x}", story.status, story.colour), name_again(&here[len..], title))
                    }
                    None => (here[..len].to_string(), String::new(), None),
                };
                out.push_str(&text[from..ix]);
                out.push_str(&format!("[{shown}](<{STORY}{word}{colour}>)"));
                if let Some((kept, again)) = again {
                    out.push_str(kept);
                    len += again;
                }
                from = ix + len;
                ix += len;
                continue;
            }
        }
        // A command the session knows, written as a word of its own: `/branch-commit-push`.
        if starts_word && here.starts_with('/') && !text[..ix].ends_with("](") && !text[..ix].ends_with('[') {
            let name_len = 1 + here[1..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '_')).count();
            let after = here[name_len..].chars().next();
            let alone = after.is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '/' | '.' | '-' | '_' | '`'));
            let alone = alone || here[name_len..].starts_with(". ") || here[name_len..].trim_end() == ".";
            if name_len > 1 && alone && commands(&here[1..name_len]) {
                let word = &here[..name_len];
                out.push_str(&text[from..ix]);
                out.push_str(&format!("[{word}](<{}>)", command_link(word)));
                from = ix + name_len;
                ix += name_len;
                continue;
            }
        }
        if !starts_word {
            ix += here.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let before = &text[..ix];
        // Already a link: `[x](https://…)`, `<https://…>`, or the text of one.
        let linked = before.ends_with("](") || before.ends_with('<') || before.ends_with('[');
        let mut len = here.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '”' | '»' | '`' | '[' | ']')).unwrap_or(here.len());
        let mut word = &here[..len];
        // Closing punctuation belongs to the sentence, a closing bracket to the sentence unless it opened inside.
        loop {
            let trimmed = word.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '*', '_']);
            let trimmed = if trimmed.ends_with(')') && trimmed.matches('(').count() < trimmed.matches(')').count() {
                &trimmed[..trimmed.len() - 1]
            } else {
                trimmed
            };
            if trimmed.len() == word.len() {
                break;
            }
            word = trimmed;
        }
        len = word.len();
        let schemed = word.starts_with("https://") || word.starts_with("http://");
        // `my_site.com` is one word: the `_` there opens no italics.
        let inside_word = !schemed && text[..ix].trim_end_matches(['*', '_']).len() < ix && {
            text[..ix].trim_end_matches(['*', '_']).ends_with(char::is_alphanumeric)
        };
        let address = if path || inside_word { None } else { web_address(word) };
        if !path && address.is_none() {
            ix += here.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let after_is_link_text = here[len..].starts_with(']');
        let good = !linked
            && !after_is_link_text
            && if address.is_some() { !in_link_text(&here[len..]) } else { word.len() > 2 && existing(word, reading.places.cwd).is_some() };
        if good {
            out.push_str(&text[from..ix]);
            if let Some(address) = address {
                // A folder here that has a domain's name is the folder.
                let target = if !schemed && existing(word, reading.places.cwd).is_some() { word } else { &address };
                out.push_str(&format!("[{word}](<{target}>)"));
            } else {
                out.push_str(&format!("[`{word}`](<{word}>)"));
            }
            from = ix + len;
        }
        ix += len.max(1);
    }
    out.push_str(&text[from..]);
}

/// Whether a story's key is written in this text, wherever it stands.
pub fn names_a_story(text: &str) -> bool {
    text.match_indices('K').any(|(at, _)| text[at + 1..].starts_with(|c: char| c.is_ascii_digit()))
}

/// The marks a name can be written in, and what closes each.
const AROUND: [(&str, &str); 8] =
    [("**", "**"), ("__", "__"), ("*", "*"), ("_", "_"), ("«", "»"), ("“", "”"), ("\"", "\""), ("(", ")")];

/// A story's link shows its whole name, so the same name written again right after the key says it
/// twice: `K42 · Fix-It`, `K42 «Fix it»`, `**K42** (Fix-It)`. How much of `after` that is, with the
/// marks that held it, and the mark closing the key's own bold, which stays.
///
/// Only the same words count, whatever joins them and whatever their capitals — except after a
/// space or a comma alone, where a title of common words could be the sentence going on.
fn name_again<'a>(after: &'a str, title: &str) -> Option<(&'a str, usize)> {
    let kept = if after.starts_with("**") { "**" } else { "" };
    let mut rest = &after[kept.len()..];
    let spaced = |s: &'a str| s.trim_start_matches([' ', '\u{a0}']);
    let start = rest;
    rest = spaced(rest);
    let mut sure = false;
    if let Some(mark) = rest.chars().next().filter(|c| matches!(c, '·' | '—' | '–' | '-' | ':' | ',')) {
        sure = mark != ',';
        rest = spaced(&rest[mark.len_utf8()..]);
    }
    if rest.len() == start.len() {
        return None;
    }
    let mut open = Vec::new();
    while let Some((mark, close)) = AROUND.iter().find(|(mark, _)| rest.starts_with(mark)) {
        open.push(*close);
        rest = &rest[mark.len()..];
    }
    sure |= !open.is_empty();
    rest = &rest[same_words(rest, title, sure)?..];
    while let Some(close) = open.pop() {
        rest = rest.strip_prefix(close)?;
    }
    Some((kept, after.len() - rest.len()))
}

/// How much of the start of `text` is `title`, its words joined by spaces or by hyphens. A longer
/// name that only begins the same way is another name.
fn same_words(text: &str, title: &str, any_case: bool) -> Option<usize> {
    let mut letters = title.chars().filter(|c| c.is_alphanumeric()).peekable();
    letters.peek()?;
    let mut len = 0;
    for c in text.chars() {
        let Some(wanted) = letters.peek() else { break };
        if c.is_alphanumeric() {
            if c != *wanted && !(any_case && c.to_lowercase().eq(wanted.to_lowercase())) {
                return None;
            }
            letters.next();
        } else if len == 0 || !(c == ' ' || title.contains(c)) {
            return None;
        }
        len += c.len_utf8();
    }
    if letters.peek().is_some() {
        return None;
    }
    // What the title itself ends with: `Why?`, `Search (again)`.
    let tail = &title[title.trim_end_matches(|c: char| !c.is_alphanumeric()).len()..];
    if text[len..].starts_with(tail) {
        len += tail.len();
    }
    let mut next = text[len..].chars();
    let goes_on = match next.next() {
        Some(c) if c.is_alphanumeric() => true,
        Some('-' | '_' | '.' | '/' | '\'' | '’') => next.next().is_some_and(char::is_alphanumeric),
        _ => false,
    };
    (!goes_on).then_some(len)
}

/// How long the name written after a key is: `K42-Fix-The-Thing` whole, without the punctuation
/// that ends the sentence after it.
fn written_name(here: &str, key: usize) -> usize {
    let mut len = key;
    while here[len..].starts_with('-') {
        let word = here[len + 1..].chars().take_while(|c| c.is_alphanumeric() || matches!(c, ',' | '\'' | '.')).map(char::len_utf8).sum::<usize>();
        if word == 0 {
            break;
        }
        len += 1 + word;
    }
    let trimmed = here[..len].trim_end_matches(['.', ',', '\'']);
    trimmed.len().max(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("k0-desk-links-{:?}", std::thread::current().id()));
        std::fs::create_dir_all(dir.join("server")).unwrap();
        for f in ["server/a.md", "run.command", "setup.exe", "notes.txt"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        dir
    }

    #[test]
    fn commands_the_session_knows_can_be_clicked() {
        let d = dir();
        let known = |name: &str| matches!(name, "k0-verify" | "branch-commit-push");
        let none = |_: &str| None;
        assert_eq!(
            linkify_named("scrivi `/k0-verify K1702` per il controllo", &d, &none, &known),
            "scrivi [`/k0-verify K1702`](<k0:command//k0-verify%20K1702>) per il controllo",
            "in code, with what follows it"
        );
        assert_eq!(
            linkify_named("lancia /branch-commit-push in my-shop", &d, &none, &known),
            "lancia [/branch-commit-push](<k0:command//branch-commit-push>) in my-shop"
        );
        assert_eq!(linkify_named("lancia /unknown-thing", &d, &none, &known), "lancia /unknown-thing", "only the ones it knows");
        assert_eq!(linkify_named("see /Users/x", &d, &none, &known), "see /Users/x", "a path is not a command");
        assert_eq!(linkify_named("compare sia dopo `/` sia dopo `~`", &d, &none, &known), "compare sia dopo `/` sia dopo `~`", "a slash alone is never a link");
        assert_eq!(destination("k0:command//k0-verify%20K1702", &d), Destination::Command("/k0-verify K1702".into()));
    }

    #[test]
    fn documents_are_told_by_their_extension() {
        assert!(is_document("docs/Plan.MD") && is_document("a/report.pdf") && is_document("index.html"));
        assert!(!is_document("src/main.rs") && !is_document("Makefile") && !is_document("a.tar.gz"));
    }

    #[test]
    fn a_line_is_quoted_as_it_reads() {
        assert_eq!(quote("Say publish.", Some("5.")), "> 5. Say publish.");
        assert_eq!(quote(" Say publish.\n", None), "> Say publish.");
        assert_eq!(quote("One\n\ntwo", Some("1.")), "> 1. One\n> two", "every line of it is quoted");
        assert_eq!(quote("", None), "");
        assert_eq!(
            quote("Close K1712-Handover 🔵 with /k0-done, then K7 ⚪.", Some("7.")),
            "> 7. Close K1712-Handover with /k0-done, then K7.",
            "the dots k0 added come off"
        );
        assert_eq!(quote("Close K1712-Handover ● and K7 ○.", None), "> Close K1712-Handover and K7.");
        assert_eq!(quote("The 🔴 light, or Kite 🔵", None), "> The 🔴 light, or Kite 🔵", "any other dot was written");
    }

    #[test]
    fn a_known_story_is_shown_by_its_whole_name() {
        let d = dir();
        let names = |key: &str| {
            (key == "K1700").then(|| StoryRef { name: "K1700-Terminal-UI".into(), state: "Working".into(), id: 1, status: "WORKING", colour: 0xa9c9f5, ring: false })
        };
        assert_eq!(linkify_named("See K1700.", &d, &names, &|_| false), "See [K1700-Terminal-UI ●](<k0:story/K1700?WORKING#a9c9f5>).");
        assert_eq!(linkify_named("K1700-Terminal-UI is done", &d, &names, &|_| false), "[K1700-Terminal-UI ●](<k0:story/K1700?WORKING#a9c9f5>) is done");
        assert_eq!(
            linkify_named("K1700-Old-Name, then", &d, &names, &|_| false),
            "[K1700-Terminal-UI ●](<k0:story/K1700?WORKING#a9c9f5>), then",
            "an old name written whole is the story's link too, under the name it has now"
        );
        assert_eq!(linkify_named("K42 too", &d, &names, &|_| false), "[K42](<k0:story/K42>) too", "unknown: the key alone");
        assert_eq!(
            linkify_named("la scheda «K1703-PROVA-Rele-K1700-Da-Cancellare», chiudila", &d, &names, &|_| false),
            "la scheda «[K1703-PROVA-Rele-K1700-Da-Cancellare](<k0:story/K1703>)», chiudila",
            "a key inside another story's name is part of that name: one link, not two"
        );
        assert_eq!(
            linkify_named("del K1703 dal board e nel Log della K1700.", &d, &names, &|_| false),
            "del [K1703](<k0:story/K1703>) dal board e nel Log della [K1700-Terminal-UI ●](<k0:story/K1700?WORKING#a9c9f5>)."
        );
    }

    #[test]
    fn the_dot_of_a_story_goes_out_as_an_emoji() {
        let d = dir();
        let story = |status, ring| StoryRef { name: "K1-Fix-It".into(), status, colour: 0x1c1c1c, ring, ..Default::default() };
        let said = |status, ring| linkify_named("See K1.", &d, &|_| Some(story(status, ring)), &|_| false);
        assert_eq!(said("DISCARDED", true), "See [K1-Fix-It ○](<k0:story/K1?DISCARDED#1c1c1c>).");
        for (status, mark) in [
            ("STOPPED", "🔴"), ("ASK", "🔴"), ("PLANNED", "🟠"), ("IDLE", "🟡"), ("WORKING", "🔵"), ("PLANNING", "🔵"),
            ("BACKLOG", "⚪"), ("COMPLETED", "🟢"), ("POSTPONED", "🟣"), ("DISCARDED", "⚫"),
        ] {
            assert!(dots_for_others(&said(status, false)).starts_with(&format!("See [K1-Fix-It {mark}](")), "{status}");
        }
        assert_eq!(dots_for_others(&said("EPIC", false)), "See [K1-Fix-It](<k0:story/K1?EPIC#1c1c1c>).");
        assert_eq!(dots_for_others("● a point ○ of mine"), "● a point ○ of mine");
        assert_eq!(destination("k0:story/K1700?IDLE#fde68a", &d), Destination::Story("K1700".into()));
    }

    #[test]
    fn a_storys_name_is_not_said_twice() {
        let d = dir();
        let names = |key: &str| {
            let name = match key {
                "K1751" => "K1751-Migration-Venditori-K1617",
                "K1617" => "K1617-Consulenza-In-Diretta",
                "K5" => "K5-Release",
                "K6" => "K6-Why-Not?",
                _ => return None,
            };
            Some(StoryRef { name: name.into(), state: "Working".into(), id: 1, status: "WORKING", colour: 0xa9c9f5, ring: false })
        };
        let said = |text: &str| linkify_named(text, &d, &names, &|_| false);
        let seller = "[K1751-Migration-Venditori-K1617 ●](<k0:story/K1751?WORKING#a9c9f5>)";
        for (written, shown) in [
            ("la storia **K1751 · Migration-Venditori-K1617** su x", format!("la storia **{seller}** su x")),
            ("K1751 Migration-Venditori-K1617.", format!("{seller}.")),
            ("K1751 «Migration-Venditori-K1617», poi", format!("{seller}, poi")),
            ("K1751 (migration venditori K1617) è", format!("{seller} è")),
            ("K1751, Migration-Venditori-K1617, è", format!("{seller}, è")),
            ("K1751, «Migration venditori K1617», è", format!("{seller}, è")),
            ("K1751: migration venditori k1617", seller.to_string()),
            ("K1751 — Migration-Venditori-K1617. È", format!("{seller}. È")),
            ("- **K1751** Migration-Venditori-K1617 in y", format!("- **{seller}** in y")),
            ("**K1751** «Migration-Venditori-K1617» in y", format!("**{seller}** in y")),
            ("**K1751 Migration-Venditori-K1617:** è", format!("**{seller}:** è")),
            ("K1751 · **Migration-Venditori-K1617** è", format!("{seller} è")),
            ("K1751-Migration-Venditori-K1617 · Migration-Venditori-K1617", seller.to_string()),
            ("K6 (Why not?) e", "[K6-Why-Not? ●](<k0:story/K6?WORKING#a9c9f5>) e".to_string()),
        ] {
            assert_eq!(said(written), shown, "{written}");
        }
        for (written, left) in [
            ("K1751 (le migration dei venditori) è", " (le migration dei venditori) è"),
            ("K1751 · Migration-Venditori", " · Migration-Venditori"),
            ("K1751 · Migration-Venditori-K1617-Bis", " · Migration-Venditori-K1617-Bis"),
            ("K1751 (Migration-Venditori-K1617, ieri)", " (Migration-Venditori-K1617, ieri)"),
            ("K1751 è pronta", " è pronta"),
            ("K1751\nMigration-Venditori-K1617", "\nMigration-Venditori-K1617"),
        ] {
            assert_eq!(said(written), format!("{seller}{left}"), "{written}");
        }
        assert_eq!(said("K5 release is out"), "[K5-Release ●](<k0:story/K5?WORKING#a9c9f5>) release is out", "the sentence going on");
        assert_eq!(said("K42 · Something"), "[K42](<k0:story/K42>) · Something", "a story the board does not know");
        assert!(names_a_story("see K42") && !names_a_story("OK, Kite"));
    }

    #[test]
    fn story_keys_become_links() {
        let d = dir();
        assert_eq!(linkify("See K1700 and K42.", &d), "See [K1700](<k0:story/K1700>) and [K42](<k0:story/K42>).");
        assert_eq!(linkify("K1700-Terminal-UI", &d), "[K1700-Terminal-UI](<k0:story/K1700>)");
        for alone in ["OK12", "K", "Kx1", "K12a", "`K12`", "[K12](x)", "2K12"] {
            assert_eq!(linkify(alone, &d), alone, "{alone}");
        }
        assert_eq!(destination("k0:story/K1700", &d), Destination::Story("K1700".into()));
        assert_eq!(destination("k0:story/nope", &d), Destination::Nowhere);
    }

    #[test]
    fn a_click_never_runs_anything() {
        let d = dir();
        assert_eq!(destination("https://k0-board.com", &d), Destination::Web("https://k0-board.com".into()));
        assert_eq!(destination("server/a.md:12", &d), Destination::Open(d.join("server/a.md")));
        assert_eq!(destination("server/a.md#L3", &d), Destination::Open(d.join("server/a.md")));
        assert_eq!(destination("run.command", &d), Destination::Reveal(d.join("run.command")));
        assert_eq!(destination("setup.exe", &d), Destination::Reveal(d.join("setup.exe")));
        assert_eq!(destination("server", &d), Destination::Reveal(d.join("server")));
        for nowhere in ["javascript:alert(1)", "ms-settings:x", "k0-nothing.md", "", "vscode://x"] {
            assert_eq!(destination(nowhere, &d), Destination::Nowhere, "{nowhere}");
        }
    }

    #[test]
    fn files_that_exist_become_links() {
        let d = dir();
        let text =
            "See `server/a.md:4`, `nope.md`, `npm test` and [`notes.txt`](x).\n```\n`notes.txt`\n```\n`notes.txt`";
        let want = "See [`server/a.md:4`](<server/a.md:4>), `nope.md`, `npm test` and [`notes.txt`](x).\n```\n`notes.txt`\n```\n[`notes.txt`](<notes.txt>)";
        assert_eq!(linkify(text, &d), want);
        assert_eq!(linkify("one ` alone", &d), "one ` alone");
    }

    #[test]
    fn addresses_and_paths_written_bare_become_links_where_they_stand() {
        let d = dir();
        let abs = d.join("notes.txt").display().to_string();
        let text = format!("Open https://claude.ai/artifact/Cw1. Or (https://a.it/x_(y)) and {abs}, then /nope/x.");
        let want = format!(
            "Open [https://claude.ai/artifact/Cw1](<https://claude.ai/artifact/Cw1>). Or ([https://a.it/x_(y)](<https://a.it/x_(y)>)) and [`{abs}`](<{abs}>), then /nope/x."
        );
        assert_eq!(linkify(&text, &d), want);
        // Links already made are left alone, and so is code.
        for same in ["[here](https://a.it)", "<https://a.it>", "[https://a.it](https://a.it)", "a/b and 1/2"] {
            assert_eq!(linkify(same, &d), same, "{same}");
        }
        assert_eq!(linkify("```\nhttps://a.it\n```\n", &d), "```\nhttps://a.it\n```\n");
    }

    #[test]
    fn a_path_on_a_drive_is_known() {
        assert!(on_a_drive("C:\\Users\\a\\notes.txt, then"));
        for other in ["https://a.it", "C: no", "localhost:8084/x", "é:\\x", ""] {
            assert!(!on_a_drive(other), "{other}");
        }
    }

    #[test]
    fn addresses_in_code_and_without_their_scheme_become_links() {
        let d = dir();
        for (written, address) in [
            ("localhost:8084/orders/view/a1b2c3d4-0000", "http://localhost:8084/orders/view/a1b2c3d4-0000"),
            ("https://my-shop.com", "https://my-shop.com"),
            ("http://localhost:8084", "http://localhost:8084"),
            ("localhost:8084", "http://localhost:8084"),
            ("127.0.0.1:4319/x?a=1", "http://127.0.0.1:4319/x?a=1"),
            ("my-shop.com", "https://my-shop.com"),
            ("www.k0.dev", "https://www.k0.dev"),
            ("k0-board.com/app/keys.html", "https://k0-board.com/app/keys.html"),
        ] {
            assert_eq!(linkify(&format!("Open `{written}` now"), &d), format!("Open [`{written}`](<{address}>) now"));
            assert_eq!(linkify(&format!("Open {written}, now"), &d), format!("Open [{written}](<{address}>), now"));
            assert_eq!(linkify(&format!("È «{written}»."), &d), format!("È «[{written}](<{address}>)»."));
            assert_eq!(linkify(&format!("(**{written}**)"), &d), format!("(**[{written}](<{address}>)**)"));
            assert_eq!(destination(written, &d), Destination::Web(address.into()));
        }
        for text in [
            "main.rs", "main.rs:12", "README.md", "logger.info", "config.dev", "1.2.3", "1.2.3.4", "10.0.0.0/8", "localhost",
            "localhost:port", "a@gmail.com", "npm run dev", "curl localhost:8084", "https://a.it/{id}", "https://",
        ] {
            assert_eq!(web_address(text), None, "{text}");
            assert_eq!(linkify(&format!("`{text}`"), &d), format!("`{text}`"));
        }
        for same in [
            "a@gmail.com", "my_site.com/x", "in main.rs and README.md", "[here](localhost:80)", "[`a.it`](x)",
            "[see a.it now](x)", "[see `a.it` now](x)", "<a href=\"https://a.it\">", "```\nlocalhost:8084\n```\n",
        ] {
            assert_eq!(linkify(same, &d), same, "{same}");
        }
    }

    #[test]
    fn a_folder_with_the_name_of_a_domain_is_the_folder() {
        let d = dir();
        std::fs::create_dir_all(d.join("mysite.com")).unwrap();
        assert_eq!(linkify("`mysite.com` and mysite.com", &d), "[`mysite.com`](<mysite.com>) and [mysite.com](<mysite.com>)");
        assert_eq!(destination("mysite.com", &d), Destination::Reveal(d.join("mysite.com")));
    }

    #[test]
    fn a_file_put_in_a_message_is_shown_by_its_name() {
        let d = dir();
        for (name, shown) in [
            ("Agenda Nord (perché).pdf", "Agenda Nord \\(perché\\).pdf"),
            ("a [1] b.pdf", "a \\[1\\] b.pdf"),
            ("K42_n #3.pdf", "K42\\_n \\#3.pdf"),
        ] {
            let file = d.join(name);
            std::fs::write(&file, "x").unwrap();
            let path = file.display();
            assert_eq!(linkify(&format!("Read {} and `x`", file_mark(&file)), &d), format!("Read [{shown}](<{path}>) and `x`"));
            assert_eq!(destination(&path.to_string(), &d), Destination::Open(file.clone()));
        }
        let file = file_mark(&d.join("a [1] b.pdf"));
        assert_eq!(files_by_name(&format!("{file} and {file}")), "[a [1] b.pdf] and [a [1] b.pdf]");
        let gone = file_mark(&d.join("not there.pdf"));
        assert_eq!(linkify(&gone, &d), gone);
        assert_eq!(linkify("[File: x.pdf]", &d), "[File: x.pdf]");
    }

    /// A repository and a folder outside it, new for each test.
    fn outside_and_in(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("k0-places-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        for f in ["repo/engine/src/links.rs", "repo/app/README.md", "repo/board/README.md", "repo/notes.md", "launch/1-article.md", "launch/x#3.md", "other/1-article.md"] {
            let f = root.join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "x").unwrap();
        }
        (root.join("repo"), root.join("launch"))
    }

    fn link(shown: &str, to: &Path) -> String {
        format!("[`{shown}`](<{}>)", address_of(to).unwrap())
    }

    #[test]
    fn a_file_is_found_in_a_folder_the_message_names() {
        let (repo, launch) = outside_and_in("named");
        let folder = launch.display().to_string();
        let article = link("1-article.md", &launch.join("1-article.md"));
        for (written, shown) in [
            ("in `{}`: `1-article.md`", "in [`{}`](<{}>): #"),
            ("`1-article.md` is\nin `{}`", "# is\nin [`{}`](<{}>)"),
        ] {
            assert_eq!(linkify(&written.replace("{}", &folder), &repo), shown.replace("{}", &folder).replace('#', &article));
        }
        let whole = launch.join("x#3.md").display().to_string();
        assert!(linkify(&format!("`{whole}`, `1-article.md:12`"), &repo).ends_with(&link("1-article.md:12", &launch.join("1-article.md"))), "a file written whole says its folder");
        assert!(linkify(&format!("`{folder}` `x#3.md`"), &repo).ends_with(&link("x#3.md", &launch.join("x#3.md"))));
        for left in ["`1-article.md`", "`nope.md`"] {
            assert_eq!(linkify(left, &repo), left, "no folder says where it is");
        }
        assert!(linkify(&format!("`{folder}` `nope.md`"), &repo).ends_with(" `nope.md`"), "not there");
        let other = launch.with_file_name("other").display().to_string();
        assert!(linkify(&format!("`{folder}`, `{other}`: `1-article.md`"), &repo).ends_with(": `1-article.md`"), "in both: which one?");
        assert!(linkify(&format!("```\n{folder}\n```\n`1-article.md`"), &repo).ends_with("\n`1-article.md`"), "a block of code names nothing");
    }

    #[test]
    fn a_file_is_found_by_its_name_when_it_is_the_only_one() {
        let (repo, launch) = outside_and_in("only");
        let files = |all: &[&str]| RepoFiles::new(repo.clone(), all.iter().map(|f| f.to_string()).collect());
        let index = files(&["engine/src/links.rs", "app/README.md", "board/README.md", "notes.md", "gone.md", "inner/"]);
        let touched = [launch.join("1-article.md")];
        let places = Places { cwd: &repo, touched: &touched, repo: Some(&index) };
        let links = repo.join("engine/src/links.rs");
        for name in ["links.rs", "src/links.rs", "./src/links.rs", "links.rs:12", "links.rs:12:3", "links.rs#L3"] {
            assert_eq!(linkify(&format!("`{name}`"), places), link(name, &links));
        }
        assert_eq!(destination(&address_of(&links).unwrap(), &repo), if cfg!(windows) { Destination::Reveal(links.clone()) } else { Destination::Open(links.clone()) });
        assert_eq!(linkify("`app/README.md`", places), "[`app/README.md`](<app/README.md>)");
        assert_eq!(linkify("`1-article.md`", places), link("1-article.md", &touched[0]), "written by Claude, outside the repository");
        assert_eq!(linkify("`notes.md`", places), "[`notes.md`](<notes.md>)");
        for left in ["`README.md`", "`gone.md`", "`c/links.rs`", "`../links.rs`", "`links`", "```\n`links.rs`\n```\n"] {
            assert_eq!(linkify(left, places), left, "{left}");
        }
        // One of the two being Claude's own does not say which is meant.
        let mine = [repo.join("app/README.md")];
        assert_eq!(linkify("`README.md`", Places { touched: &mine, ..places }), "`README.md`");
        let cut = RepoFiles::new(repo.clone(), vec!["engine/src/links.rs".into(); crate::commands::MOST_FILES]);
        assert_eq!(linkify("`links.rs`", Places { repo: Some(&cut), ..places }), "`links.rs`", "a list that was cut");
    }

    #[test]
    fn a_file_claude_writes_in_a_worktree_is_that_one() {
        let (repo, _) = outside_and_in("worktree");
        let copy = repo.join(".claude/worktrees/K1-Fix/engine/src/links.rs");
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::write(&copy, "x").unwrap();
        let index = RepoFiles::new(repo.clone(), vec!["engine/src/links.rs".into()]);
        let touched = [copy.clone()];
        let places = Places { cwd: &repo, touched: &touched, repo: Some(&index) };
        assert_eq!(linkify("`links.rs`", places), link("links.rs", &copy));
        std::fs::remove_file(&copy).unwrap();
        assert_eq!(linkify("`links.rs`", places), link("links.rs", &repo.join("engine/src/links.rs")), "the worktree gone");
    }
}

//! What in an answer can be clicked, and what happens when it is.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Destination {
    Web(String),
    /// Opened with whatever this computer opens it with.
    Open(PathBuf),
    /// Shown in its folder, and not opened.
    Reveal(PathBuf),
    /// A story of the board, by its key: `K1700`.
    Story(String),
    Nowhere,
}

/// What a story's key becomes as a link: `k0:story/K1700`.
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
    let target = target.trim();
    if let Some(key) = target.strip_prefix(STORY)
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
    let Some(path) = existing(path, cwd) else { return Destination::Nowhere };
    if path.is_dir() {
        return Destination::Reveal(path);
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    if DOCUMENTS.contains(&ext.as_str()) || (!cfg!(windows) && SOURCES.contains(&ext.as_str())) {
        Destination::Open(path)
    } else {
        Destination::Reveal(path)
    }
}

/// The file a piece of text names, if it is there: `server/index.js`, `server/index.js:12`.
fn existing(text: &str, cwd: &Path) -> Option<PathBuf> {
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

/// Turns the files named in `code` into links, when they exist. Blocks of code are left alone.
pub fn linkify(markdown: &str, cwd: &Path) -> String {
    linkify_named(markdown, cwd, &|_| None)
}

/// As [`linkify`], and a story's key the board knows is shown by its whole name: `K1700` becomes
/// `[K1700-Terminal-UI](<k0:story/K1700>)`. Written whole already, the link covers it all.
pub fn linkify_named(markdown: &str, cwd: &Path, names: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(markdown.len() + 64);
    let mut fence: Option<&str> = None;
    for line in markdown.split_inclusive('\n') {
        let start = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| start.starts_with(m));
        match (fence, mark) {
            (Some(open), Some(m)) if open == m => fence = None,
            (None, Some(m)) => fence = Some(m),
            (None, None) => {
                linkify_line(line, cwd, names, &mut out);
                continue;
            }
            _ => {}
        }
        out.push_str(line);
    }
    out
}

fn linkify_line(line: &str, cwd: &Path, names: &dyn Fn(&str) -> Option<String>, out: &mut String) {
    let mut rest = line;
    while let Some(at) = rest.find('`') {
        let ticks = rest[at..].bytes().take_while(|b| *b == b'`').count();
        let open = &rest[at..at + ticks];
        let body = &rest[at + ticks..];
        let Some(len) = body.find(open) else { break };
        let code = &body[..len];
        let end = at + ticks + len + ticks;
        bare(&rest[..at], cwd, names, out);
        let in_link = out.ends_with('[') && rest[end..].starts_with(']');
        let is_path =
            code.contains(['/', '.', '\\']) && !code.contains([' ', '<', '>', '*', '(', '{']) && code.len() < 300;
        if ticks == 1 && !in_link && is_path && existing(code, cwd).is_some() {
            out.push_str(&format!("[`{code}`](<{code}>)"));
        } else {
            out.push_str(&rest[at..end]);
        }
        rest = &rest[end..];
    }
    bare(rest, cwd, names, out);
}

/// Addresses and full paths written as they are, outside `code`: `https://…`, `/Users/…`, `~/…`.
/// They become links where they stand. One already inside a link is left as it is.
fn bare(text: &str, cwd: &Path, names: &dyn Fn(&str) -> Option<String>, out: &mut String) {
    let mut from = 0;
    let mut ix = 0;
    while ix < text.len() {
        let here = &text[ix..];
        let starts_word = ix == 0 || text[..ix].ends_with(|c: char| c.is_whitespace() || c == '(' || c == '*' || c == '_');
        let url = here.starts_with("https://") || here.starts_with("http://");
        let path = here.starts_with('/') || here.starts_with("~/");
        // A story's key, as a word of its own or the head of a name (`K1700-Terminal-UI`).
        let after_letters = ix > 0 && text[..ix].ends_with(|c: char| c.is_alphanumeric() || c == '[' || c == '/' || c == '_');
        if here.starts_with('K') && !after_letters {
            let len = 1 + here[1..].bytes().take_while(u8::is_ascii_digit).count();
            let word = &here[..len];
            let next = here[len..].chars().next();
            let ends_word = next.is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != ']');
            if story_key(word) && ends_word && !text[..ix].ends_with("](") {
                let (shown, len) = match names(word) {
                    // The name written whole after the key: the link takes all of it.
                    Some(name) if here.starts_with(name.as_str()) => (name.clone(), name.len()),
                    Some(name) => (name, len),
                    None => (word.to_string(), len),
                };
                out.push_str(&text[from..ix]);
                out.push_str(&format!("[{shown}](<{STORY}{word}>)"));
                from = ix + len;
                ix += len;
                continue;
            }
        }
        if !(starts_word && (url || path)) {
            ix += here.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let before = &text[..ix];
        // Already a link: `[x](https://…)`, `<https://…>`, or the text of one.
        let linked = before.ends_with("](") || before.ends_with('<') || before.ends_with('[');
        let mut len = here.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`' | '[' | ']')).unwrap_or(here.len());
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
        let after_is_link_text = here[len..].starts_with(']');
        let good = !linked
            && !after_is_link_text
            && if url { word.len() > "https://".len() } else { word.len() > 2 && existing(word, cwd).is_some() };
        if good {
            out.push_str(&text[from..ix]);
            if url {
                out.push_str(&format!("[{word}](<{word}>)"));
            } else {
                out.push_str(&format!("[`{word}`](<{word}>)"));
            }
            from = ix + len;
        }
        ix += len.max(1);
    }
    out.push_str(&text[from..]);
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
    fn documents_are_told_by_their_extension() {
        assert!(is_document("docs/Plan.MD") && is_document("a/report.pdf") && is_document("index.html"));
        assert!(!is_document("src/main.rs") && !is_document("Makefile") && !is_document("a.tar.gz"));
    }

    #[test]
    fn a_known_story_is_shown_by_its_whole_name() {
        let d = dir();
        let names = |key: &str| (key == "K1700").then(|| "K1700-Terminal-UI".to_string());
        assert_eq!(linkify_named("See K1700.", &d, &names), "See [K1700-Terminal-UI](<k0:story/K1700>).");
        assert_eq!(linkify_named("K1700-Terminal-UI is done", &d, &names), "[K1700-Terminal-UI](<k0:story/K1700>) is done");
        assert_eq!(linkify_named("K42 too", &d, &names), "[K42](<k0:story/K42>) too", "unknown: the key alone");
    }

    #[test]
    fn story_keys_become_links() {
        let d = dir();
        assert_eq!(linkify("See K1700 and K42.", &d), "See [K1700](<k0:story/K1700>) and [K42](<k0:story/K42>).");
        assert_eq!(linkify("K1700-Terminal-UI", &d), "[K1700](<k0:story/K1700>)-Terminal-UI");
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
        for same in ["[here](https://a.it)", "<https://a.it>", "[https://a.it](https://a.it)", "`https://a.it`", "a/b and 1/2"] {
            assert_eq!(linkify(same, &d), same, "{same}");
        }
        assert_eq!(linkify("```\nhttps://a.it\n```\n", &d), "```\nhttps://a.it\n```\n");
    }
}

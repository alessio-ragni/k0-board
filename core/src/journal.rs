//! k0's own record of what went wrong: `<k0 home>/logs/k0.log`, one line each, the last 24 hours
//! and no more. It is what goes with a problem somebody reports (`services::report` in the server).
//!
//! What a line can say is held by the type: a sentence written in this repository, and a detail of
//! a few plain characters — a code, a route, a place in the source. Never the words of an error:
//! they carry paths, titles and pieces of conversations.

use crate::js;
use regex::Regex;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};

/// How far back it goes.
pub const KEPT: i64 = 24 * 60 * 60 * 1000;
/// However much goes wrong, the file is never bigger than this.
const BIGGEST: usize = 1_000_000;
/// The same line again within this is not written: something failing every two seconds says it once.
const AGAIN: i64 = 60_000;
const LONGEST_DETAIL: usize = 80;

static HOME: OnceLock<PathBuf> = OnceLock::new();
/// One writer at a time, and the last lines written, to leave out the ones said again.
static LAST: Mutex<Vec<(PathBuf, String, i64)>> = Mutex::new(Vec::new());

pub fn file(k0_home: &Path) -> PathBuf {
    k0_home.join("logs").join("k0.log")
}

/// For the program somebody uses: from here on [`note`] knows where to write, and a panic leaves
/// the place it happened in.
pub fn begin(k0_home: &Path) {
    if HOME.set(k0_home.to_path_buf()).is_err() {
        return;
    }
    trim(k0_home);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Only the place: the words of a panic can quote the text it stumbled on.
        note("k0 stumbled", &info.location().map(|l| place(l.file(), l.line())).unwrap_or_default());
        before(info);
    }));
}

/// The end of a source path, without the folders of whoever built it.
fn place(file: &str, line: u32) -> String {
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    format!("{}:{line}", parts[parts.len().saturating_sub(3)..].join("/"))
}

/// A line in the record of the k0 that runs here; nothing before [`begin`].
pub fn note(what: &'static str, detail: &str) {
    if let Some(home) = HOME.get() {
        note_in(home, what, detail);
    }
}

pub fn note_in(k0_home: &Path, what: &'static str, detail: &str) {
    let detail: String = detail
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || " ./:_-".contains(*c))
        .take(LONGEST_DETAIL)
        .collect();
    let said = if detail.is_empty() { what.to_string() } else { format!("{what} ({detail})") };
    let now = js::now();
    // Written from a panic too, perhaps one that happened while this was held.
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    last.retain(|(_, _, at)| now - at < AGAIN);
    if last.iter().any(|(h, s, _)| h == k0_home && *s == said) {
        return;
    }
    last.push((k0_home.to_path_buf(), said.clone(), now));
    let path = file(k0_home);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() as usize > BIGGEST) {
        keep_recent(&path, now);
    }
    let _ = std::fs::create_dir_all(k0_home.join("logs"))
        .and_then(|_| std::fs::OpenOptions::new().create(true).append(true).open(&path))
        .and_then(|mut f| f.write_all(format!("{} {said}\n", js::iso(now)).as_bytes()));
}

/// Takes away what is older than a day: when k0 starts, and every hour.
pub fn trim(k0_home: &Path) {
    let _one = LAST.lock().unwrap_or_else(|e| e.into_inner());
    keep_recent(&file(k0_home), js::now());
}

fn keep_recent(path: &Path, now: i64) {
    let Ok(text) = std::fs::read_to_string(path) else { return };
    let kept = recent(&text, now);
    if kept.len() != text.len() {
        let _ = std::fs::write(path, kept);
    }
}

/// The lines of the last day, the latest half of what fits when there are too many.
fn recent(text: &str, now: i64) -> String {
    let since = js::iso(now - KEPT);
    // The time in front is written always the same way, so it is compared as it is.
    let lines: Vec<&str> = text.lines().filter(|l| l.get(..since.len()).is_some_and(|at| at >= since.as_str())).collect();
    let mut size: usize = lines.iter().map(|l| l.len() + 1).sum();
    let room = if size > BIGGEST { BIGGEST / 2 } else { BIGGEST };
    let mut out = String::new();
    for l in lines {
        if size <= room {
            out.push_str(l);
            out.push('\n');
        } else {
            size -= l.len() + 1;
        }
    }
    out
}

/// What went wrong in the last day, oldest first.
pub fn last_day(k0_home: &Path) -> String {
    recent(&std::fs::read_to_string(file(k0_home)).unwrap_or_default(), js::now())
}

/// Folders, addresses and keys taken out of a text. Nothing k0 writes in its record has any: this
/// is the second lock, for what the versions of other programs say. Done twice it changes nothing.
pub fn scrub(text: &str, home: &Path) -> String {
    static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"[\w.+-]+@[\w-]+(\.[\w-]+)+", "<email>"),
            (r"\beyJ[\w-]+\.[\w-]+\.[\w-]*", "<key>"),
            (r"\b(sk|pk|rk|gh[pousr]|github_pat|whsec|xox[a-z])[-_][A-Za-z0-9_-]{8,}", "<key>"),
            (r"\b(sb_|k0_|AKIA|AIza)[A-Za-z0-9_-]{12,}", "<key>"),
            (r"\b[A-Za-z0-9_-]{40,}\b", "<key>"),
            (r"~[/\\][^\s,;)]*", "<path>"),
            (r"\b[A-Za-z]:\\[^\s,;)]*", "<path>"),
            (r"/(Users|home|root|private|var|tmp|Volumes|opt|usr|etc|mnt|Applications|Library)/[^\s,;)]*", "<path>"),
        ]
        .into_iter()
        .map(|(r, to)| (Regex::new(r).expect("a rule of ours"), to))
        .collect()
    });
    let home = home.to_string_lossy();
    let mut out = if home.len() > 1 { text.replace(home.as_ref(), "~") } else { text.to_string() };
    for (rule, to) in RULES.iter() {
        out = rule.replace_all(&out, *to).into_owned();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("k0-journal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("logs")).unwrap();
        d
    }

    #[test]
    fn only_the_last_day_is_kept() {
        let d = folder("day");
        let now = js::now();
        let old = format!("{} long ago\n", js::iso(now - KEPT - 1000));
        let fresh = format!("{} just now\n", js::iso(now - KEPT + 60_000));
        std::fs::write(file(&d), format!("not a line of ours\n{old}{fresh}")).unwrap();
        assert_eq!(last_day(&d), fresh, "an old line is not told even before it is taken away");
        trim(&d);
        assert_eq!(std::fs::read_to_string(file(&d)).unwrap(), fresh);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_line_says_a_sentence_of_ours_and_a_plain_detail_once() {
        let d = folder("line");
        note_in(&d, "k0 answered with an error", "GET /api/usage 500");
        note_in(&d, "k0 answered with an error", "GET /api/usage 500");
        note_in(&d, "Claude Code ended by itself", "«it said» <1>\nnext");
        let text = last_day(&d);
        let said: Vec<&str> = text.lines().map(|l| l.split_once(' ').unwrap().1).collect();
        assert_eq!(said, ["k0 answered with an error (GET /api/usage 500)", "Claude Code ended by itself (it said 1next)"]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn too_much_keeps_the_latest() {
        let now = js::now();
        let line = |n: usize| format!("{} {n:0>80}\n", js::iso(now));
        let text: String = (0..12_000).map(line).collect();
        let kept = recent(&text, now);
        assert!(kept.len() <= BIGGEST / 2 && kept.ends_with(&line(11_999)), "{}", kept.len());
    }

    #[test]
    fn where_it_stumbled_names_no_folder_of_whoever_built_it() {
        assert_eq!(place("/Users/somebody/k0/app/src/desk.rs", 12), "app/src/desk.rs:12");
        assert_eq!(place(r"C:\work\k0\core\src\db.rs", 7), "core/src/db.rs:7");
        assert_eq!(place("src/db.rs", 7), "src/db.rs:7");
    }

    #[test]
    fn nothing_private_gets_through() {
        let home = Path::new("/Users/a b");
        // Made up, and put together here: written whole they would look like real ones to private-check.sh.
        let keys = [("sk-ant-", "Abcdefgh1234"), ("ghp_", "abcdefghijklmnopqrstuvwxyz0123456789"), ("k0_", "0123456789abcdef0123456789abcdef"), ("eyJ", "hbGciOi.eyJzdWIi.abc")];
        let keys: Vec<String> = keys.iter().map(|(a, b)| format!("{a}{b}")).collect();
        let raw = format!(
            "a /Users/a b/shop/secret.rs b ada.love+x@example.test c C:\\Users\\ada\\shop d /private/tmp/x e ~/shop f {}",
            keys.join(" g ")
        );
        let said = scrub(&raw, home);
        for gone in ["ada", "love", "shop", "secret", "example", "sk-ant", "eyJ", "ghp_", "k0_0", "/private"] {
            assert!(!said.contains(gone), "{gone} is still in: {said}");
        }
        assert_eq!(scrub(&said, home), said, "twice is the same as once");
        assert_eq!(scrub("macOS 26.6, git version 2.51.0, 2.1.216 (Claude Code)", home), "macOS 26.6, git version 2.51.0, 2.1.216 (Claude Code)");
    }
}

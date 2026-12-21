//! `platform/darwin/shell.js`: reveal in Finder, open a folder or a browser, find Chrome, find
//! `claude`.
//!
//! Everything that starts a program goes through `app.run`; finding one only looks at the disk.
use crate::App;
use crate::services::run::{Cmd, which};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const OPEN_TIMEOUT: Duration = Duration::from_millis(4000);

/// `OPEN()`: `open`, by its absolute path first.
fn open_bin() -> String {
    which("open", &["/usr/bin/open"]).unwrap_or_else(|| "open".into())
}

fn open(app: &App, args: &[&str]) -> Result<String, String> {
    app.run.run(&Cmd::new(open_bin()).args(args.iter().copied()).timeout(OPEN_TIMEOUT)).result()
}

/// `revealInFileManager(abs)`: `open -R`, the file picked out inside its folder.
pub fn reveal_in_file_manager(app: &App, abs: &str) -> Result<String, String> {
    open(app, &["-R", abs])
}

/// `openInFileManager(abs)`: without `-R` the Finder opens the directory instead of picking it
/// out in the one above.
pub fn open_in_file_manager(app: &App, abs: &str) -> Result<String, String> {
    open(app, &[abs])
}

/// `openBrowser(url)`.
pub fn open_browser(app: &App, url: &str) -> Result<String, String> {
    open(app, &[url])
}

/// `CHROME_CANDIDATES`: absolute paths, as everywhere else — the server may run with a thin PATH.
pub const CHROME_CANDIDATES: [&str; 5] = [
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
];

/// `findChrome()`: a Chromium-family browser that can print, or nothing. Only the disk is
/// looked at; nothing is started.
pub fn find_chrome(_app: &App) -> Option<String> {
    CHROME_CANDIDATES.iter().find(|p| Path::new(p).exists()).map(|p| p.to_string())
}

/// `homeSkipList()`: directories under `$HOME` that are never projects. macOS's own, in English
/// on disk whatever language the Finder shows them in.
pub fn home_skip_list() -> HashSet<&'static str> {
    ["Library", "Applications", "Desktop", "Documents", "Downloads", "Movies", "Music", "Pictures", "Public", "Sites"]
        .into_iter()
        .collect()
}

/// `claudeBin`: the answer, once found, per home directory (one per process in Node; keyed here
/// so scratch apps in tests do not see each other's).
static CLAUDE_BIN: Mutex<Option<HashMap<PathBuf, String>>> = Mutex::new(None);

/// `findClaude()`: where Claude Code is. The known install locations first, then a login shell
/// (`$SHELL -lc 'command -v claude'`, through `app.run`) — which is what finds it when it came
/// from a version manager whose PATH only exists inside a shell — then `PATH`, then `"claude"`.
pub fn find_claude(app: &App) -> String {
    let home = app.cfg.home.clone();
    if let Some(hit) = CLAUDE_BIN.lock().unwrap().get_or_insert_with(HashMap::new).get(&home) {
        return hit.clone();
    }
    if cfg!(windows) {
        // No login shell to ask, and nothing kept while it is not there: it may be installed any moment.
        return k0_engine::launch::find_claude().map_or_else(|| "claude".into(), |p| p.to_string_lossy().into_owned());
    }
    let candidates = [
        home.join(".local/bin/claude").to_string_lossy().into_owned(),
        "/usr/local/bin/claude".to_string(),
        "/opt/homebrew/bin/claude".to_string(),
    ];
    let found = candidates.into_iter().find(|c| Path::new(c).exists()).unwrap_or_else(|| {
        let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/zsh".into());
        let from_shell = app.run.run(&Cmd::new(shell).args(["-lc", "command -v claude"])).quiet();
        let from_shell = k0_core::js::trim(&from_shell).to_string();
        if !from_shell.is_empty() {
            from_shell
        } else {
            which("claude", &[]).unwrap_or_else(|| "claude".into())
        }
    });
    CLAUDE_BIN.lock().unwrap().get_or_insert_with(HashMap::new).insert(home, found.clone());
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::run::Output;
    use crate::testing::scratch;

    #[test]
    fn reveal_and_open_go_through_open() {
        let s = scratch("shell-open");
        s.fake.answer("", Output::success(""));
        reveal_in_file_manager(&s.app, "/tmp/a b.md").unwrap();
        open_in_file_manager(&s.app, "/tmp/dir").unwrap();
        open_browser(&s.app, "http://127.0.0.1:1/").unwrap();
        let lines = s.fake.lines();
        assert!(lines[0].ends_with("open -R /tmp/a b.md"), "{lines:?}");
        assert!(lines[1].ends_with("open /tmp/dir"));
        assert!(lines[2].ends_with("open http://127.0.0.1:1/"));
    }

    #[test]
    fn claude_is_found_in_the_home_first_and_remembered() {
        let s = scratch("shell-claude");
        let bin = s.home().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("claude"), "#!/bin/sh\n").unwrap();
        let found = find_claude(&s.app);
        assert_eq!(found, bin.join("claude").to_string_lossy());
        std::fs::remove_file(bin.join("claude")).unwrap();
        assert_eq!(find_claude(&s.app), found, "remembered");
        assert!(s.fake.lines().is_empty(), "no shell was asked");
    }

    #[test]
    fn the_home_skip_list() {
        assert!(home_skip_list().contains("Library"));
        assert_eq!(home_skip_list().len(), 10);
    }
}

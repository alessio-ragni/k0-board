//! Shift+Enter starts a new line in Terminal — only for sessions still opened in Terminal.
//!
//! Terminal.app (up to macOS 26) sends the same byte for Shift+Enter and Enter, so Claude Code
//! sends the message instead of starting a line. The profile is taught to send Esc+Enter on
//! Shift+Enter. The WHEN matters: Terminal reads key bindings only at startup and on quitting
//! rewrites its preferences from memory, erasing our entry — so it is written right after
//! Terminal has quit (see [`crate::terminal::watch_quit`]), never while it runs.
//!
//! Ported from `shiftEnter` in `platform/darwin/extras.js` and `watchTerminal` in
//! `menubar/K0MenuBar.swift`. Behind a setting: the app calls [`apply`] only when it is on.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::cmd::{self, Cmd};

/// How Terminal writes a key in a profile: modifiers first (`$` = Shift), then the key code.
pub const KEY: &str = "$000D";
/// Esc then carriage return: what Claude Code reads as "new line".
pub const ESC_ENTER: &str = "\u{1b}\r";
const DEFAULTS: &str = "/usr/bin/defaults";
const PLUTIL: &str = "/usr/bin/plutil";
const KILLALL: &str = "/usr/bin/killall";

/// From macOS 27 Terminal does it by itself and nothing is touched.
pub fn supported(macos_major: u32) -> bool {
    macos_major > 0 && macos_major < 27
}

pub fn prefs(home: &Path) -> PathBuf {
    home.join("Library/Preferences/com.apple.Terminal.plist")
}

pub fn backup(home: &Path) -> PathBuf {
    let mut p = prefs(home).into_os_string();
    p.push(".k0.bak");
    PathBuf::from(p)
}

/// plutil uses the dot as a path separator: dots inside a profile name are protected.
fn escaped(profile: &str) -> String {
    profile.replace('.', "\\.")
}

pub fn dict_path(profile: &str) -> String {
    format!("Window Settings.{}.keyMapBoundKeys", escaped(profile))
}

pub fn entry_path(profile: &str) -> String {
    format!("{}.{KEY}", dict_path(profile))
}

/// The profiles to touch: the default one and, if different, the one new windows open with —
/// the same two Claude Code's /terminal-setup reads.
pub fn profiles(default: &str, startup: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in [default.trim(), startup.trim()] {
        if !p.is_empty() && !out.iter().any(|o| o == p) {
            out.push(p.to_owned());
        }
    }
    out
}

/// Whether Terminal is running, from `ps -Ao comm=` (pgrep cannot see it by name).
pub fn terminal_running_in(ps: &str) -> bool {
    ps.contains("Terminal.app/Contents/MacOS/Terminal")
}

pub fn read_profile(which: &str) -> Cmd {
    Cmd::new(DEFAULTS, &["read", "com.apple.Terminal", which]).may_fail()
}

pub fn has_binding(profile: &str, prefs: &Path) -> Cmd {
    Cmd::new(PLUTIL, &["-extract", &entry_path(profile), "raw", "-o", "-", &prefs.to_string_lossy()]).may_fail()
}

/// The writes for one profile: the bindings dictionary (fails harmlessly when it exists), then
/// the entry.
pub fn insert(profile: &str, prefs: &Path) -> Vec<Cmd> {
    let p = prefs.to_string_lossy();
    vec![
        Cmd::new(PLUTIL, &["-insert", &dict_path(profile), "-dictionary", &p]).may_fail(),
        Cmd::new(PLUTIL, &["-insert", &entry_path(profile), "-string", ESC_ENTER, &p]).may_fail(),
    ]
}

/// A backup of Terminal's preferences, made once before the first write.
pub fn export_backup(home: &Path) -> Cmd {
    Cmd::new(DEFAULTS, &["export", "com.apple.Terminal", &backup(home).to_string_lossy()]).may_fail()
}

/// cfprefsd caches preferences: woken before writing so it flushes what a dead Terminal left,
/// and after, so somebody sees what was written.
pub fn flush_prefs() -> Cmd {
    Cmd::new(KILLALL, &["cfprefsd"]).may_fail()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// macOS 27 or later: nothing to do.
    NotNeeded,
    /// Terminal is open: try again once it has quit.
    TerminalOpen,
    NoPreferences,
    /// Every profile has it (`wrote`: this call added it somewhere).
    Done {
        wrote: bool,
    },
    /// These profiles refused the write: by hand, Terminal → Settings → Profiles → Keyboard →
    /// "+", key Return, modifier Shift, action "Send Text" with Esc and Enter.
    Failed(Vec<String>),
}

/// Puts the binding back in every profile that lost it. Blocking (sleeps a second): call it off
/// the main thread. Run by the app only.
pub fn apply(home: &Path) -> Outcome {
    if !supported(cmd::macos_major()) {
        return Outcome::NotNeeded;
    }
    let ps = Cmd::new("/bin/ps", &["-Ao", "comm="]).run().unwrap_or_default();
    if terminal_running_in(&ps) {
        return Outcome::TerminalOpen;
    }
    let prefs = prefs(home);
    if !prefs.exists() {
        return Outcome::NoPreferences;
    }
    let _ = flush_prefs().run();
    std::thread::sleep(Duration::from_secs(1));

    let list = profiles(
        &read_profile("Default Window Settings").run().unwrap_or_default(),
        &read_profile("Startup Window Settings").run().unwrap_or_default(),
    );
    let mut wrote = false;
    let mut failed = Vec::new();
    for profile in &list {
        if has_binding(profile, &prefs).run().is_ok() {
            continue;
        }
        if !backup(home).exists() {
            let _ = export_backup(home).run();
        }
        let _ = cmd::run_all(&insert(profile, &prefs));
        if has_binding(profile, &prefs).run().is_ok() {
            wrote = true;
        } else {
            failed.push(profile.clone());
        }
    }
    if wrote {
        let _ = flush_prefs().run();
    }
    if failed.is_empty() { Outcome::Done { wrote } } else { Outcome::Failed(failed) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_before_macos_27() {
        assert!(supported(26));
        assert!(supported(15));
        assert!(!supported(27));
        assert!(!supported(0));
    }

    #[test]
    fn paths_protect_dots_in_profile_names() {
        assert_eq!(entry_path("Basic"), "Window Settings.Basic.keyMapBoundKeys.$000D");
        assert_eq!(dict_path("My.Profile"), "Window Settings.My\\.Profile.keyMapBoundKeys");
    }

    #[test]
    fn default_and_startup_once_each() {
        assert_eq!(profiles("Basic\n", "Basic"), ["Basic"]);
        assert_eq!(profiles("Basic", "Pro"), ["Basic", "Pro"]);
        assert_eq!(profiles("", "Pro\n"), ["Pro"]);
        assert!(profiles("", "").is_empty());
    }

    #[test]
    fn sees_terminal_in_ps() {
        assert!(terminal_running_in(
            "/sbin/launchd\n/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal\n"
        ));
        assert!(!terminal_running_in("/Applications/iTerm.app/Contents/MacOS/iTerm2\n"));
    }

    #[test]
    fn the_writes() {
        let home = Path::new("/Users/me");
        let p = prefs(home);
        assert_eq!(p, PathBuf::from("/Users/me/Library/Preferences/com.apple.Terminal.plist"));
        assert_eq!(backup(home), PathBuf::from("/Users/me/Library/Preferences/com.apple.Terminal.plist.k0.bak"));
        let cmds = insert("Basic", &p);
        assert_eq!(
            cmds[0].args,
            ["-insert", "Window Settings.Basic.keyMapBoundKeys", "-dictionary", &*p.to_string_lossy()]
        );
        assert_eq!(cmds[1].args[3], "\u{1b}\r");
        assert!(cmds.iter().all(|c| c.may_fail));
        assert_eq!(flush_prefs().to_string(), "/usr/bin/killall cfprefsd");
    }

    /// The writes really work on a copy of a Terminal-shaped plist (never the real one).
    #[test]
    fn writes_into_a_scratch_plist() {
        let dir = std::env::temp_dir().join(format!("k0-mac-shift-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.plist");
        std::fs::write(
            &file,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>Window Settings</key><dict><key>My.Profile</key><dict/></dict></dict></plist>"#,
        )
        .unwrap();
        assert!(has_binding("My.Profile", &file).run().is_err());
        cmd::run_all(&insert("My.Profile", &file)).unwrap();
        let got = has_binding("My.Profile", &file).run();
        // Running the inserts again changes nothing and fails harmlessly.
        let again = cmd::run_all(&insert("My.Profile", &file));
        std::fs::remove_dir_all(&dir).unwrap();
        // plutil ends raw output with a newline of its own.
        assert_eq!(got.unwrap().strip_suffix('\n'), Some(ESC_ENTER));
        assert!(again.is_ok());
    }
}

//! `platform/darwin/dictate.js`: k0 Dictate, the helper app.
//!
//! In this k0 the helper is not built from source by the server, as old k0 did: it ships inside
//! the bundle (`k0.app/Contents/Library/LoginItems/k0 Dictate.app`), and the app registers its
//! launch agent itself (`app/src/serving.rs`, `k0_mac::dictate`; see docs/mac.md). So nothing here
//! builds, opens or runs launchctl: `enable` and `disable` leave the switch to the setting the route
//! has already written, and `launch` names the helper the app owns without starting it.

use crate::App;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

const NOTE: &str = "Dictation needs macOS 26 or later: the speech engine it relies on is built into macOS \
from that version, and this Mac is older.";

/// The Darwin kernel's major version (`os.release()`): 25 is macOS 26. A system call, not a
/// process.
pub fn darwin_major() -> u32 {
    static MAJOR: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MAJOR.get_or_init(|| {
        // Not a Mac: no Darwin, so no dictation.
        #[cfg(not(unix))]
        {
            0
        }
        #[cfg(unix)]
        {
            // SAFETY: uname(3) fills a zeroed struct of plain byte arrays.
            let mut u: libc::utsname = unsafe { std::mem::zeroed() };
            if unsafe { libc::uname(&mut u) } != 0 {
                return 0;
            }
            let release: String = u.release.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
            release.split('.').next().and_then(|m| m.parse().ok()).unwrap_or(0)
        }
    })
}

/// Apple's on-device speech engine, SpeechAnalyzer, arrived with macOS 26.
pub fn supported(major: u32) -> bool {
    major >= 25
}

/// `capabilities.dictation`.
pub fn capabilities(_app: &App) -> Value {
    Value::Bool(supported(darwin_major()))
}

/// `notes`: why not, where it is a no.
pub fn notes(_app: &App) -> Map<String, Value> {
    notes_for(darwin_major())
}

pub fn notes_for(major: u32) -> Map<String, Value> {
    let mut m = Map::new();
    if !supported(major) {
        m.insert("dictation".into(), NOTE.into());
    }
    m
}

/// The `k0.app` an executable runs from (`…/k0.app/Contents/MacOS/<exe>`), as
/// `k0_mac::dictate::desk_bundle` finds it. `None` from `cargo run` and the tests.
pub fn desk_bundle(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let ok = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension().is_some_and(|e| e == "app");
    ok.then(|| app.to_path_buf())
}

/// The helper inside the running k0 app, when there is one.
pub fn helper_app() -> Option<PathBuf> {
    let desk = desk_bundle(&std::env::current_exe().ok()?)?;
    Some(desk.join("Contents/Library/LoginItems/k0 Dictate.app"))
}

/// `launch()`: `{app}` in Node's shape — the helper the k0 app carries (null outside a bundle). It is
/// started by the app's launch agent, not from here.
pub fn launch(_app: &App) -> Result<Value, String> {
    Ok(json!({"app": helper_app().map(|p| p.to_string_lossy().into_owned())}))
}

/// `enable()`: the setting is already written by the route; the k0 app registers the helper.
pub fn enable(_app: &App) -> Result<(), String> {
    Ok(())
}

/// `disable()`: likewise.
pub fn disable(_app: &App) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictation_is_a_yes_or_a_no_and_a_no_says_why() {
        assert!(notes_for(25).is_empty());
        assert_eq!(notes_for(24).get("dictation").and_then(Value::as_str), Some(NOTE));
        assert!(supported(26) && !supported(24));
    }

    #[test]
    fn the_helper_lives_inside_the_bundle() {
        assert_eq!(
            desk_bundle(Path::new("/Applications/k0.app/Contents/MacOS/k0-desk")),
            Some(PathBuf::from("/Applications/k0.app"))
        );
        assert_eq!(desk_bundle(Path::new("/tmp/target/debug/k0-server")), None);
    }
}

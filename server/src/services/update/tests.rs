//! `test/update.test.mjs`, with its labels: the version jump, the ordering of versions and the
//! changelog as data. The npm sections are gone with npm itself: the check asks nobody, which is
//! what the last test here proves.
use super::*;
use crate::services::run::Call;
use crate::testing::scratch;

#[test]
fn the_version_jump() {
    let _turn = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    let s = scratch("update-jump");
    let db = s.app.db.lock().unwrap();
    let now = version(&s.app).unwrap();
    assert_eq!(now, env!("CARGO_PKG_VERSION"), "the running version is the one K0 Desk was built as");
    assert!(compare_versions(&now, "0.14.0") > 0, "and it continues old k0's numbering");
    assert_eq!(jump(&s.app, &db), None, "a board that has never run before has not jumped");
    assert_eq!(db.get_pref("update.last_seen").unwrap().as_deref(), Some(VERSION), "and the version it saw is written down");
    db.set_pref("update.last_seen", "0.0.1").unwrap();
    assert_eq!(jump(&s.app, &db), Some(("0.0.1".into(), now.clone())), "a different version is a jump");
    assert!(jump(&s.app, &db).is_some(), "and the mark stays until it has been looked at");
    seen(&s.app, &db);
    assert_eq!(jump(&s.app, &db), None, "having looked at it clears the mark");
    assert_eq!(db.get_pref("update.last_seen").unwrap().as_deref(), Some(VERSION), "by agreeing with what is running");
}

/// The updater's word is one for the whole process: the tests that read or set it take turns.
static TURNS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn what_old_k0_heard_from_npm_is_still_shown_and_the_switch_hides_it() {
    let _turn = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    let s = scratch("update-latest");
    let db = s.app.db.lock().unwrap();
    assert_eq!(latest(&s.app, &db), Value::Null, "nothing heard, nothing to mention");
    db.set_pref("update.latest", r#"{"version":"99.0.0","at":5,"asked":6}"#).unwrap();
    assert_eq!(latest(&s.app, &db), json!({"version": "99.0.0", "at": 5, "newer": true}));
    db.set_pref("update.latest", "not json").unwrap();
    assert_eq!(latest(&s.app, &db), Value::Null, "a hand-edited preference is not a crash");
    let part = board_part(&s.app, &db);
    assert_eq!(part, json!({"version": VERSION, "jump": null, "latest": null}));
}

#[test]
fn ordering_two_versions() {
    assert_eq!(compare_versions("0.5.0", "0.4.9"), 1, "a bigger minor is newer");
    assert_eq!(compare_versions("0.4.10", "0.4.9"), 1, "a bigger patch is newer");
    assert_eq!(compare_versions("1.2.3", "1.2.3"), 0, "the same version is the same version");
    assert_eq!(compare_versions("0.5.0-rc.1", "0.5.0"), -1, "a release candidate comes before its release");
    assert_eq!(compare_versions("tomorrow", "0.4.0"), 0, "and something unreadable is never called newer");
}

const CHANGELOG: &str = "# Changelog

All notable changes are documented here.

## [Unreleased]

## [0.4.0] - 2026-09-07

The file viewer stops being read-only.

### Added

- **Folders, at last.** The listing starts with the folders, and clicking one
  takes you inside it.
- Open in Finder.

### Changed

- The git mark sits against the right edge.

## [0.3.0]

### Added

- The terminals you have stopped using close themselves.

## [0.2.0]

### Fixed

- A tab left open no longer shows you the old interface.

### Fixed

- A second block of the same name joins the first.

[0.3.0]: https://example.invalid/compare/v0.2.0...v0.3.0
";

#[test]
fn reading_the_changelog() {
    let versions = |from: Option<&str>, to: Option<&str>| {
        entries_between(from, to, CHANGELOG).iter().map(|e| e.version.clone()).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(versions(Some("0.2.0"), Some("0.4.0")), "0.4.0 0.3.0", "the range leaves out the version you were on");
    assert_eq!(versions(Some("0.3.0"), Some("0.4.0")), "0.4.0", "and takes in the one you are on now");
    assert_eq!(versions(None, Some("0.3.0")), "0.3.0 0.2.0", "no start means everything up to here");
    assert_eq!(versions(Some("0.2.0"), None), "0.4.0 0.3.0", "no end means everything since");
    assert_eq!(versions(Some("0.4.0"), Some("0.4.0")), "", "a version nobody has jumped is an empty range");
    assert_eq!(versions(Some("0.4.0"), Some("0.2.0")), "0.4.0 0.3.0", "going back a version still shows the stretch between");
    assert!(!versions(None, None).contains("Unreleased"), "and Unreleased belongs to no range");

    let release = entries_between(Some("0.3.0"), Some("0.4.0"), CHANGELOG).remove(0);
    assert_eq!(release.date.as_deref(), Some("2026-09-07"), "a release keeps its date");
    assert_eq!(release.intro, "The file viewer stops being read-only.", "and the sentence it opens with");
    let j = release.to_json();
    let keys: Vec<&String> = j["sections"].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["Added", "Changed"], "the sections come out in order");
    assert_eq!(j["sections"]["Added"].as_array().unwrap().len(), 2, "and are reached by their name");
    assert!(
        j["sections"]["Added"][0].as_str().unwrap().ends_with("the folders, and clicking one takes you inside it."),
        "with the wrapping undone"
    );
    let keys: Vec<&String> = j.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["version", "date", "intro", "sections"]);

    let old = parse_changelog(CHANGELOG).into_iter().find(|e| e.version == "0.2.0").unwrap();
    assert_eq!(old.sections.len(), 1, "the same heading twice is one section");
    assert_eq!(old.sections[0].1.len(), 2, "holding both blocks");
    assert_eq!(old.sections[0].1[1], "A second block of the same name joins the first.", "and the links at the foot of the file join nothing");
    let unreleased = parse_changelog(CHANGELOG).into_iter().find(|e| e.version == "Unreleased");
    assert!(unreleased.is_some(), "Unreleased is parsed, it only belongs to no range");
}

#[test]
fn languages_and_levels() {
    assert_eq!(language(Some("IT")), "it");
    assert_eq!(language(Some("ita")), "ita");
    assert_eq!(language(Some("italian")), "en");
    assert_eq!(language(Some("i1")), "en");
    assert_eq!(language(None), "en");
}

#[test]
fn the_routes_answer_like_index_js() {
    let _turn = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    let s = scratch("update-routes");
    let (code, v) = s.call("GET", "/api/whatsnew", None);
    assert_eq!(code, 200);
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["from", "to", "latest", "entries", "writer"]);
    assert_eq!(v["to"], VERSION);
    assert!(!v["entries"].as_array().unwrap().is_empty(), "K0 Desk's own changelog is read");
    // A fresh board: the jump writes the version down, and `seen` was read before it.
    assert_eq!(v["from"], Value::Null, "a fresh install has no earlier version");
    assert!(v["entries"].is_array());
    assert!(v["writer"].as_object().unwrap().contains_key("can"));

    s.app.db.lock().unwrap().set_pref("update.last_seen", "0.13.0").unwrap();
    let (_, v) = s.call("GET", "/api/whatsnew", None);
    assert_eq!(v["from"], "0.13.0", "after an upgrade the span starts where the reader was");

    let (code, v) = s.call("GET", "/api/whatsnew/write?lang=IT&level=nerd", None);
    assert_eq!((code, v), (200, json!({"running": false, "text": null, "error": null})));
    *s.app.svc.writer.claude.lock().unwrap() = Some("/no/such/claude".into());
    let (code, v) = s.call("POST", "/api/whatsnew/write?lang=it&level=nerd", None);
    assert_eq!(code, 200);
    assert_eq!(v["running"], false);
    assert!(v["error"].as_str().unwrap().contains("Claude Code is not on this machine"));
    let (_, v) = s.call("GET", "/api/whatsnew/write?lang=it&level=nerd", None);
    assert_eq!(v["running"], false, "the refusal is remembered under its key");
    assert!(v["error"].is_string());

    let (code, v) = s.call("POST", "/api/whatsnew/seen", None);
    assert_eq!((code, v), (200, json!({"version": VERSION})));
    let (_, v) = s.call("GET", "/api/whatsnew", None);
    assert_eq!(v["from"], VERSION, "once read, the span is the running version alone");

    let (code, v) = s.call("POST", "/api/update/check", None);
    assert_eq!((code, v), (200, json!({"latest": null, "version": VERSION})), "no updater, no update");
    check(&s.app);
    assert!(!s.fake.calls().iter().any(|c| matches!(c, Call::Http(_))), "nothing ever asks npm");
    // The app's updater found a newer release and has it ready: the check says so, and so does
    // the board. One that is not newer is not offered.
    tell(Some("99.1.0"), true, 1234);
    let (_, v) = s.call("POST", "/api/update/check", None);
    assert_eq!(v, json!({"latest": "99.1.0", "version": VERSION, "ready": true, "checked_at": 1234}));
    {
        let db = s.app.db.lock().unwrap();
        assert_eq!(latest(&s.app, &db), json!({"version": "99.1.0", "at": 1234, "newer": true, "ready": true}));
    }
    tell(Some(VERSION), false, 1300);
    let (_, v) = s.call("POST", "/api/update/check", None);
    assert_eq!(v["latest"], Value::Null, "the version running is no update");
    *UPDATER.write().unwrap() = None;
}

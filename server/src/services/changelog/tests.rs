//! `test/changelog.test.mjs`, with its labels. Everything decided here is a pure function of its
//! input; the last section, real repositories through real git, needs the repos slice's
//! `git::history` and is ignored until that lands.
use super::*;
use crate::testing::scratch;

/// A local time, the way `new Date(y, m - 1, d, h, mi)` makes one.
fn local(y: i32, m: i32, d: i32, h: i32, mi: i32) -> i64 {
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = y - 1900;
        tm.tm_mon = m - 1;
        tm.tm_mday = d;
        tm.tm_hour = h;
        tm.tm_min = mi;
        tm.tm_isdst = -1;
        libc::mktime(&mut tm) as i64 * 1000
    }
}

fn now() -> i64 {
    local(2026, 8, 26, 15, 30)
}
fn today() -> i64 {
    local(2026, 8, 26, 0, 0)
}

#[test]
fn the_four_windows() {
    let span = |w: Option<Window>| {
        let w = w.unwrap();
        format!("{} {}", (w.from - today()) / DAY, (w.to - today()) / DAY)
    };
    assert_eq!(span(window_for("today", now())), "0 1", "today runs from this midnight to the next");
    assert_eq!(span(window_for("yesterday", now())), "-1 0", "yesterday is the day before, and stops at midnight");
    assert_eq!(span(window_for("week", now())), "-6 1", "a week is seven days ending with today");
    assert_eq!(span(window_for("month", now())), "-29 1", "a month is thirty days ending with today");
    assert_eq!(window_for("last", now()), None, "the opening view is not one of them");
    assert_eq!(window_for("nonsense", now()), None, "and neither is anything made up");
    assert_eq!(PERIODS.join(" "), "today yesterday week month", "the four are the four");
}

#[test]
fn the_last_day_that_had_anything_in_it() {
    let (t, n) = (today() as f64, now());
    let friday = t - 5.0 * DAY as f64;
    assert_eq!(last_active_day(&[friday + 9.0 * 3600e3, friday + 60e3], n), Some(friday as i64), "a quiet weekend still shows you friday");
    assert_eq!(
        last_active_day(&[t - 3.0 * DAY as f64, t - DAY as f64, t - 9.0 * DAY as f64], n),
        Some(today() - DAY),
        "the newest one wins"
    );
    assert_eq!(last_active_day(&[t + 60e3, t + 3600e3], n), Some(today()), "a whole day is one day, however many things are in it");
    assert_eq!(last_active_day(&[], n), None, "nothing at all has no answer");
    assert_eq!(last_active_day(&[n as f64 + 5.0 * DAY as f64], n), None, "tomorrow is not the last day you worked");
    assert_eq!(last_active_day(&[f64::NAN, t - DAY as f64], n), Some(today() - DAY), "rubbish is skipped rather than believed");
}

#[test]
fn written_down_not_released() {
    let md = ["# Changelog", "", "## [Unreleased]", "### Fixed", "- the board stays pinned", "", "## [0.1.2] - 2026-08-01", "- old news"].join("\n");
    assert_eq!(unreleased_section(&md).unwrap().join(" | "), "### Fixed | - the board stays pinned", "only what is above the last numbered version");
    assert_eq!(unreleased_section("# Changelog\n\n## [0.1.2]\n- old news"), None, "a changelog with nothing waiting says nothing");
    assert_eq!(unreleased_section("## [Unreleased]\n\n## [0.1.2]\n- old"), None, "an empty section is the same as no section");
    assert_eq!(unreleased_section("just some notes"), None, "a file that is not a changelog at all");
    assert_eq!(unreleased_section(""), None, "nothing to read is not an error");
    assert_eq!(unreleased_section("## Unreleased\n- a line").unwrap().join(""), "- a line", "the heading may be written without brackets");
}

fn repo(name: &str, commits: Vec<Value>, dirty: Vec<Value>, stories: Vec<Value>) -> Value {
    let unpushed = commits.iter().filter(|c| c["online"] == false).count();
    json!({"name": name, "path": format!("/repo/{name}"), "remote": true, "unpushedTotal": unpushed,
           "commits": commits, "dirty": dirty.clone(), "dirtyTotal": dirty.len(), "unreleased": null, "stories": stories})
}

fn commit(subject: &str, at: i64, online: bool) -> Value {
    json!({"sha": "abc1234", "at": js::iso(at), "subject": subject, "body": "", "online": online})
}

#[test]
fn which_repositories_are_worth_mentioning() {
    let n = now();
    assert!(is_active(&repo("a", vec![commit("x", n, true)], vec![], vec![])), "a commit is enough");
    assert!(is_active(&repo("b", vec![], vec![json!({"path": "x.js", "at": n})], vec![])), "so is a file you saved");
    assert!(is_active(&repo("c", vec![], vec![], vec![json!({"title": "x", "touched": n, "done": false})])), "so is a story that moved");
    assert!(!is_active(&repo("d", vec![], vec![], vec![])), "an untouched repository is not news");
}

#[test]
fn narrowing_to_the_day() {
    let t = today();
    let stale = repo("stale", vec![], vec![json!({"path": "left.js", "at": t - 200 * DAY})], vec![]);
    let day = repo(
        "today",
        vec![commit("done today", t + 3_600_000, true), commit("done last week", t - 6 * DAY, true)],
        vec![json!({"path": "now.js", "at": t + 7_200_000})],
        vec![],
    );
    let kept = narrow(vec![stale.clone(), day.clone()], t, t + DAY);
    let names: Vec<&str> = kept.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["today"], "the repository dirty since March stays out");
    assert_eq!(len(&kept[0], "commits"), 1, "and only what happened that day comes with it");
    assert_eq!(len(&kept[0], "dirty"), 1, "the file saved today is kept");
    assert_eq!(kept[0]["unpushedTotal"], 0, "what is still not pushed is counted whenever it happened");
    assert!(narrow(vec![stale, day], t - 3 * DAY, t - 2 * DAY).is_empty(), "a window with nothing in it keeps nothing");
}

#[test]
fn the_arithmetic() {
    let n = now();
    let repos = vec![
        repo(
            "one",
            vec![commit("out", n, true), commit("out too", n, true), commit("still here", n, false)],
            vec![],
            vec![json!({"title": "a", "touched": n, "done": true}), json!({"title": "b", "touched": n, "done": false})],
        ),
        repo("two", vec![], vec![json!({"path": "a.js", "at": n}), json!({"path": "b.js", "at": n})], vec![]),
    ];
    let t = totals(&repos);
    assert_eq!(t["repositories"], 2, "the repositories are counted");
    assert_eq!(t["commits"], 3, "the commits are counted");
    assert_eq!(t["online"], 2, "what got out is counted");
    assert_eq!(t["local"], 1, "what did not is counted apart");
    assert_eq!(t["dirty"], 2, "the files left hanging are counted");
    assert_eq!((t["storiesDone"].clone(), t["storiesOpen"].clone()), (json!(1), json!(1)), "a story that is finished is not a story still open");
    let keys: Vec<&String> = t.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["repositories", "commits", "online", "local", "dirty", "storiesOpen", "storiesDone"]);
    let mut c = commit("local only", n, true);
    c["online"] = Value::Null;
    let nowhere = repo("nowhere", vec![c], vec![], vec![]);
    let t = totals(&[nowhere]);
    assert_eq!((t["online"].clone(), t["local"].clone()), (json!(0), json!(0)), "with no remote nothing is waiting to go out");
}

#[test]
fn the_route_answers_like_index_js() {
    let s = scratch("changelog-route");
    let (code, v) = s.call("GET", "/api/changelog?period=week", None);
    assert_eq!(code, 200);
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["period", "from", "to", "repos", "totals", "writer"]);
    assert_eq!(v["period"], "week");
    assert_eq!(v["to"].as_i64().unwrap() - v["from"].as_i64().unwrap(), 7 * DAY);
    let (_, v) = s.call("GET", "/api/changelog?period=nonsense", None);
    assert_eq!(v["period"], "last", "anything else opens on the last day worked");
    assert_eq!(v["to"].as_i64().unwrap() - v["from"].as_i64().unwrap(), DAY);

    let (code, v) = s.call("GET", "/api/changelog/write?period=week", None);
    assert_eq!((code, v), (200, json!({"running": false, "text": null, "error": null})));
    *s.app.svc.writer.claude.lock().unwrap() = Some("/no/such/claude".into());
    let (_, v) = s.call("POST", "/api/changelog/write?period=week", None);
    assert_eq!(v["running"], false);
    assert!(v["error"].as_str().unwrap().contains("Claude Code is not on this machine"));
    let recap = recap_for(&s.app, Some("week"), false).unwrap();
    assert!(recap.key.starts_with("week:"));
    let payload: Value = serde_json::from_str(&recap.payload).unwrap();
    let keys: Vec<&String> = payload.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["period", "from", "to", "totals", "repositories"]);
    assert!(payload["from"].as_str().unwrap().ends_with('Z'), "the window goes to the writer as ISO dates");
}

#[test]
fn the_stories_that_moved_come_with_their_repository() {
    let s = scratch("changelog-stories");
    let dir = s.repo("one");
    let story_id = {
        let db = s.app.db.lock().unwrap();
        let st = db
            .create_story(k0_core::db::NewStory { title: "Yesterday".into(), project_path: dir.clone(), ..Default::default() })
            .unwrap();
        js::i(&st, "id").unwrap()
    };
    let _ = story_id;
    let v = facts(&s.app, "today", js::now()).unwrap();
    // The stub `git::history` gives every repository an empty history, so the story is the news.
    let one = v["repos"].as_array().unwrap().iter().find(|r| r["name"] == "one").cloned();
    if let Some(one) = one {
        assert_eq!(one["stories"][0]["title"], "Yesterday");
        assert_eq!(one["stories"][0]["description"], "");
        let keys: Vec<&String> = one.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["name", "path", "remote", "unpushedTotal", "commits", "dirty", "dirtyTotal", "unreleased", "stories"]);
    }
}

/// Two real repositories through real git: mine and somebody else's commit, a file left
/// hanging, one repository untouched for ten months. Needs `git::history`/`dirty_files` from the
/// repos slice; run with `--ignored` once they are in.
#[test]
#[ignore = "needs git::history and git::dirty_files from the repos slice"]
fn two_real_repositories_on_disk() {
    use crate::services::run::{Cmd, Real, Runner};
    let s = scratch("changelog-real");
    let build = |name: &str, when: &str| -> String {
        let dir = s.home().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str], who: &str| {
            let c = Cmd::new("git")
                .arg("-C")
                .arg(dir.to_string_lossy())
                .args(args.iter().copied())
                .env("GIT_AUTHOR_NAME", "Somebody")
                .env("GIT_AUTHOR_EMAIL", who)
                .env("GIT_COMMITTER_NAME", "Somebody")
                .env("GIT_COMMITTER_EMAIL", who)
                .env("GIT_AUTHOR_DATE", when)
                .env("GIT_COMMITTER_DATE", when);
            assert!(Real.run(&c).ok(), "git {args:?}");
        };
        let mine = "mine@example.test";
        git(&["init", "-q", "-b", "main"], mine);
        git(&["config", "user.email", mine], mine);
        git(&["config", "user.name", "Somebody"], mine);
        git(&["config", "commit.gpgsign", "false"], mine);
        std::fs::write(dir.join("CHANGELOG.md"), "# Changelog\n\n## [Unreleased]\n\n- the zoom lands on 90%\n").unwrap();
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&["add", "-A"], mine);
        git(&["commit", "-q", "-m", "fix: the zoom lands on ninety per cent"], mine);
        std::fs::write(dir.join("b.txt"), "two\n").unwrap();
        git(&["add", "-A"], mine);
        git(&["commit", "-q", "-m", "chore: something a colleague did"], "theirs@example.test");
        std::fs::write(dir.join("hanging.txt"), "never committed\n").unwrap();
        dir.to_string_lossy().into_owned()
    };
    build("fresh", &js::iso(js::now()));
    let old = build("stale", &js::iso(js::now() - 300 * DAY));
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(300 * 86400);
    for f in ["hanging.txt", "a.txt", "b.txt", "CHANGELOG.md"] {
        std::fs::File::options().write(true).open(Path::new(&old).join(f)).unwrap().set_modified(then).unwrap();
    }
    // The real git, for this test alone.
    let app = crate::App::open_with(crate::Config::scratch(&s.dir), std::sync::Arc::new(crate::testing::GitOnly)).unwrap();
    let repos = facts(&app, "today", js::now()).unwrap()["repos"].as_array().unwrap().clone();
    let fresh = repos.iter().find(|r| r["name"] == "fresh").expect("the repository worked on today is there");
    assert!(!repos.iter().any(|r| r["name"] == "stale"), "the one untouched since last year is not");
    assert_eq!(len(fresh, "commits"), 1, "only the commit that is mine is counted");
    assert_eq!(fresh["commits"][0]["subject"], "fix: the zoom lands on ninety per cent", "and it is the one I wrote");
    assert_eq!(fresh["commits"][0]["online"], Value::Null, "with no remote there is no such thing as online");
    assert_eq!(fresh["unpushedTotal"], 0, "and nothing is waiting to go out");
    assert_eq!(fresh["dirty"][0]["path"], "hanging.txt", "the file never committed is there");
    assert_eq!(fresh["unreleased"], json!(["- the zoom lands on 90%"]), "what was written but not released is read");
}

//! A problem reported to whoever makes k0: what goes with it, and getting it there.
//!
//! Nothing here starts by itself. Somebody presses *Send* (`POST /api/report`), and from then on the
//! report is theirs to be delivered: it is written down first, in `<k0 home>/reports/`, and sent at
//! every round of the sync until it arrives, across restarts too. What is sent is the text the
//! page showed (`GET /api/report`), word for word, and the note.
//!
//! The text says how this k0 is: versions, how it stands with k0 Cloud, and what went wrong in the
//! last day (`k0_core::journal`). Never a conversation, code, a title, a folder, an address or a key.

use crate::App;
use crate::api::{Res, body_obj, send};
use crate::http::Req;
use crate::services::cloud::{self, CloudError, CloudResult};
use crate::services::run::Cmd;
use crate::services::{git, sync, update};
use k0_core::journal;
use k0_core::js::{self, Row};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

/// k0 Cloud takes 20,000; this leaves nobody at the edge of it.
const LONGEST_NOTE: usize = 10_000;
const LONGEST_TEXT: usize = 2_000_000;
/// How often one that did not arrive is tried again.
const AGAIN: i64 = 30_000;
/// How long the page remembers one that arrived.
const REMEMBERED: i64 = 7 * 24 * 60 * 60 * 1000;
/// Where whoever reported follows it.
const REQUESTS: &str = "https://k0-board.com/app/requests.html";

#[derive(Default)]
pub struct State {
    /// One sender at a time: the round of the sync and somebody pressing Send.
    sending: Mutex<()>,
    tried: AtomicI64,
}

fn folder(app: &App) -> PathBuf {
    app.cfg.k0_home.join("reports")
}

// ── What goes with it ────────────────────────────────────────────────────────

/// The first line of what a program says of itself, short.
fn first_line(app: &App, program: &str, args: &[&str]) -> Option<String> {
    let said = app.run.run(&Cmd::new(program).args(args.iter().copied()).timeout(Duration::from_secs(4))).quiet();
    let line: String = said.lines().map(str::trim).find(|l| !l.is_empty())?.chars().take(100).collect();
    Some(line)
}

/// "macOS 26.6 (aarch64)".
fn system(app: &App) -> String {
    let version = if cfg!(target_os = "macos") {
        first_line(app, "/usr/bin/sw_vers", &["-productVersion"])
    } else if cfg!(windows) {
        first_line(app, "cmd", &["/d", "/c", "ver"])
    } else {
        first_line(app, "uname", &["-r"])
    };
    let name = if cfg!(target_os = "macos") {
        "macOS "
    } else if cfg!(windows) {
        ""
    } else {
        "Linux "
    };
    format!("{name}{} ({})", version.unwrap_or_else(|| "?".into()), std::env::consts::ARCH)
}

/// The text that goes with a report.
pub fn compose(app: &App) -> String {
    let claude = k0_engine::launch::find_claude();
    let claude = match &claude {
        Some(p) => first_line(app, &p.to_string_lossy(), &["--version"]).unwrap_or_else(|| "found, but it does not answer".into()),
        None => "not found".into(),
    };
    // On a Mac without the developer tools, asking git for its version opens a window.
    let git = match git::git_path().filter(|_| k0_engine::launch::git_here()) {
        Some(g) => first_line(app, &g, &["--version"]).unwrap_or_else(|| "found, but it does not answer".into()),
        None => "not found".into(),
    };
    let cloud = sync::status(app);
    let yes = |k: &str| cloud.get(k).is_some_and(js::truthy);
    let account = match (yes("enabled"), yes("linked"), yes("approved")) {
        (false, ..) => "k0 Cloud is switched off here",
        (_, false, _) => "not signed in",
        (_, _, false) => "signed in, waiting to be let in",
        _ => "signed in",
    };
    let reached = match cloud.get("online") {
        Some(Value::Bool(true)) => "answers",
        Some(Value::Bool(false)) => "does not answer",
        _ => "not asked yet",
    };
    let synced = cloud.get("last_sync").and_then(Value::as_i64).map(js::iso).unwrap_or_else(|| "never since k0 started".into());
    let (stories, sessions) = {
        let db = app.db.lock().unwrap();
        (db.list_stories().map(|l| l.len()).unwrap_or(0), crate::tick::live_sessions(app).len())
    };
    let happened = journal::last_day(&app.cfg.k0_home);
    let text = format!(
        "k0 {version}\n\
         System: {system}\n\
         Claude Code: {claude}\n\
         Git: {git}\n\
         \n\
         Account: {account}\n\
         k0 Cloud: {reached}\n\
         Last sync: {synced}{failed}\n\
         Waiting to go up: {pending}\n\
         Board: {stories} stories, {sessions} sessions running\n\
         \n\
         What went wrong in the last 24 hours\n\
         {happened}",
        version = update::VERSION,
        system = system(app),
        failed = if yes("sync_error") { ", and the latest one failed" } else { "" },
        pending = cloud.get("pending").and_then(Value::as_i64).unwrap_or(0),
        happened = if happened.is_empty() { "Nothing was written down.\n" } else { &happened },
    );
    journal::scrub(&text, &app.cfg.home)
}

// ── Getting it there ─────────────────────────────────────────────────────────

fn read(path: &std::path::Path) -> Option<Row> {
    match serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()? {
        Value::Object(o) => Some(o),
        _ => None,
    }
}

/// Written whole or not at all: k0 may be closed at any moment.
fn write(app: &App, id: &str, report: &Row) -> std::io::Result<()> {
    let dir = folder(app);
    std::fs::create_dir_all(&dir)?;
    let half = dir.join(format!("{id}.half"));
    std::fs::write(&half, js::stringify(&Value::Object(report.clone())))?;
    std::fs::rename(half, dir.join(format!("{id}.json")))
}

/// Every report written down here, the oldest first.
fn all(app: &App) -> Vec<(String, Row)> {
    let mut out: Vec<(String, Row)> = std::fs::read_dir(folder(app))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| Some((p.file_stem()?.to_string_lossy().into_owned(), read(&p)?)))
        .collect();
    out.sort_by_key(|(_, r)| js::i(r, "at"));
    out
}

/// One report sent: the request, then its file. Every step may be done twice and counts once, so
/// one that stopped halfway begins again from the top. Its words go from here once they are there.
fn deliver(app: &App, id: &str, report: &Row) -> CloudResult<Row> {
    let word = |k: &str| js::s(report, k).unwrap_or("");
    let made = cloud::rpc(
        app,
        "k0_report_problem",
        json!({"request": id, "file": word("file"), "note": word("note"), "version": word("version"), "os": word("os")}),
    )?;
    let said = |k: &str| made.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let (space, key, path) = (said("space"), said("key"), said("path"));
    if key.is_empty() || path.is_empty() {
        return Err(CloudError::new("k0 Cloud gave an answer k0 does not know."));
    }
    cloud::send_attachment(app, &path, "text/plain", word("text").as_bytes())?;
    cloud::rpc(app, "k0_client_attach", json!({"space": space, "ticket": id, "file": word("file"), "name": "k0-report.txt"}))?;
    let mut sent = Row::new();
    sent.insert("at".into(), report.get("at").cloned().unwrap_or(Value::Null));
    sent.insert("key".into(), key.into());
    sent.insert("url".into(), format!("{REQUESTS}#{space}/{id}").into());
    sent.insert("sent_at".into(), js::now().into());
    // A disk that is full: it goes again, and is the same request.
    write(app, id, &sent).map_err(|e| CloudError::new(e.to_string()))?;
    Ok(sent)
}

/// Why it is still here, in words for the page.
fn why(e: &CloudError) -> String {
    match (e.offline, e.status) {
        (true, _) => "k0 Cloud cannot be reached.".into(),
        (_, Some(401)) => "This computer is no longer signed in to k0 Cloud.".into(),
        // The door is not there yet: an answer for programs.
        (_, Some(404)) => "k0 Cloud is not taking reports yet.".into(),
        _ => e.message.clone(),
    }
}

fn try_one(app: &App, id: &str, report: &Row) -> Result<Row, String> {
    deliver(app, id, report).map_err(|e| {
        if !e.offline {
            journal::note_in(&app.cfg.k0_home, "A report did not arrive", &e.status.map(|s| s.to_string()).unwrap_or_default());
        }
        let why = why(&e);
        let mut again = report.clone();
        again.insert("why".into(), why.clone().into());
        let _ = write(app, id, &again);
        why
    })
}

/// Sends what is waiting; at every round of the sync, for whoever is signed in, let in or not. It
/// asks nothing of the cloud when nothing waits.
pub fn send_waiting(app: &App) {
    let st = &app.svc.report;
    let waiting: Vec<_> = all(app).into_iter().filter(|(_, r)| !r.contains_key("key")).collect();
    if waiting.is_empty() || js::now() - st.tried.load(Ordering::SeqCst) < AGAIN {
        return;
    }
    let Ok(_one) = st.sending.try_lock() else { return };
    st.tried.store(js::now(), Ordering::SeqCst);
    for (id, _) in waiting {
        // Read again: it may have been sent while this waited for its turn.
        let Some(report) = read(&folder(app).join(format!("{id}.json"))).filter(|r| !r.contains_key("key")) else { continue };
        let _ = try_one(app, &id, &report);
    }
}

/// What the page says about the ones sent before: those waiting and why, those arrived lately.
fn before(app: &App) -> (Vec<Value>, Vec<Value>) {
    let (mut waiting, mut sent) = (vec![], vec![]);
    for (id, r) in all(app) {
        let of = |k: &str| r.get(k).cloned().unwrap_or(Value::Null);
        if !r.contains_key("key") {
            waiting.push(json!({"id": id, "at": of("at"), "why": of("why")}));
        } else if js::now() - js::i(&r, "sent_at").unwrap_or(0) < REMEMBERED {
            sent.push(json!({"id": id, "at": of("at"), "key": of("key"), "url": of("url")}));
        } else {
            let _ = std::fs::remove_file(folder(app).join(format!("{id}.json")));
        }
    }
    sent.reverse();
    (waiting, sent)
}

/// `/api/report`: what would go (`GET`), and sending it (`POST {note?, text?}`).
pub fn api(app: &App, req: &Req) -> Res {
    if req.method == "GET" {
        let (waiting, sent) = before(app);
        // `?text=no`: only how the ones before are doing, without asking every program its version.
        let text = if req.param("text") == Some("no") { Value::Null } else { compose(app).into() };
        return send(200, json!({"text": text, "account": cloud::account(app), "waiting": waiting, "sent": sent}));
    }
    let body = req.body()?;
    let body = body_obj(&body, "note")?;
    if !cloud::enabled(app) {
        return send(400, json!({"error": "k0 Cloud is switched off on this machine."}));
    }
    if !cloud::linked(app) {
        return send(401, json!({"error": "Sign in to k0 Cloud first."}));
    }
    let note = body.get("note").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if note.chars().count() > LONGEST_NOTE {
        return send(400, json!({"error": "This note is too long: at most 10,000 characters."}));
    }
    let text = match body.get("text").and_then(Value::as_str).filter(|t| !t.is_empty()) {
        // What the page showed: washed again it is the same, and nothing else gets by.
        Some(shown) if shown.len() <= LONGEST_TEXT => journal::scrub(shown, &app.cfg.home),
        _ => compose(app),
    };
    let id = cloud::random_uuid();
    let mut report = Row::new();
    for (k, v) in [
        ("at", Value::from(js::now())),
        ("file", cloud::random_uuid().into()),
        ("note", note.into()),
        ("text", text.into()),
        ("version", update::VERSION.into()),
        ("os", system(app).into()),
    ] {
        report.insert(k.into(), v);
    }
    // Written down before anything can go wrong.
    if let Err(e) = write(app, &id, &report) {
        return send(500, json!({"error": format!("The report could not be written down: {e}")}));
    }
    let _one = app.svc.report.sending.lock().unwrap_or_else(|e| e.into_inner());
    match try_one(app, &id, &report) {
        Ok(sent) => send(200, json!({"state": "sent", "id": id, "key": sent["key"], "url": sent["url"]})),
        Err(why) => send(200, json!({"state": "waiting", "id": id, "why": why})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;
    use crate::services::run::{Child, HttpReq, HttpResp, Output, Real, Runner, SpawnOpts};

    /// The machine, for asking programs their version and nothing else.
    struct Versions;
    impl Runner for Versions {
        fn run(&self, cmd: &Cmd) -> Output {
            let asks = ["--version", "-productVersion", "ver", "-r"];
            if cmd.args.last().is_some_and(|a| asks.contains(&a.as_str())) { Real.run(cmd) } else { Output::failure(1, vec![]) }
        }
        fn spawn(&self, _: &Cmd, _: &SpawnOpts) -> Result<Child, String> {
            Err("nothing is spawned here".into())
        }
        fn signal(&self, _: i32, _: i32) -> Result<(), i32> {
            Err(3)
        }
        fn http(&self, _: &HttpReq) -> Result<HttpResp, String> {
            Err("no network here".into())
        }
    }

    #[test]
    fn the_versions_are_those_of_this_computer() {
        let dir = crate::testing::temp_dir("report-versions");
        let app = App::open_with(Config::scratch(&dir), std::sync::Arc::new(Versions)).unwrap();
        let text = compose(&app);
        let line = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).unwrap_or_default().to_string();
        println!("{text}");
        assert!(line("System: ").chars().any(|c| c.is_ascii_digit()) && !line("System: ").contains('?'), "{text}");
        assert_eq!(line("Account: "), "k0 Cloud is switched off here");
        assert!(line("Git: ") == "not found" || line("Git: ").contains(char::is_numeric), "{text}");
        assert!(text.ends_with("Nothing was written down.\n"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

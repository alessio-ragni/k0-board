//! k0 Mobile: the second door, for the phone, the tablet and the browser of whoever owns this Mac.
//!
//! The first door, `127.0.0.1:4319`, stays what it was: everything, for this machine alone. This one
//! listens on the machine too, on a port of its own, and Tailscale carries it — encrypted, with a
//! certificate — to the devices of the person's own network (`tailscale serve`). Nothing of it is
//! there until it is switched on, and then:
//!
//! - the address has to be the one Tailscale gives this Mac, and a page has to come from there;
//! - a device has to have been let in, with a code read off the Mac's screen ([`devices`]);
//! - only the routes listed in [`answer`] exist. Everything else is a 404, whatever the first door does.
//!
//! Hidden until `"mobile"` is in `~/.k0/config.json`: see `docs/mobile/README.md`.

pub mod car;
pub mod devices;
pub mod drive;
pub mod voice;
pub mod wants;

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use k0_core::js::{self, Row};
use k0_core::projects::{on_disk, project_name};
use k0_core::{backlog, names};
use k0_engine::relay::Op;
use serde_json::{Map, Value, json};

use crate::App;
use crate::api::{Res, send};
use crate::http::{self, Reply, Req};
use crate::services::run::Cmd;
use crate::services::{dictate, git, watcher};
use crate::{desk, relay, tick};
use devices::Device;

#[derive(Default)]
pub struct State {
    pub devices: devices::Devices,
    wants: wants::Wants,
    car: car::Summaries,
    drive: drive::Drive,
    voice: voice::Voice,
    open: Mutex<Option<Open>>,
    /// Why it is not reachable although it is switched on, in words for the person.
    problem: Mutex<Option<String>>,
}

struct Open {
    server: Arc<tiny_http::Server>,
    port: u16,
    /// `https://your-mac.tailnet.ts.net`, with the port when it is not 443.
    address: String,
    https: u16,
}

/// One line in `<k0 home>/logs/mobile.log`: what went wrong with a device, for whoever asks why later.
/// It keeps about the last megabyte.
pub fn jot(app: &App, what: &str) {
    use std::io::Write as _;
    let dir = app.cfg.k0_home.join("logs");
    let file = dir.join("mobile.log");
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::rename(&file, dir.join("mobile.log.old"));
    }
    let line = format!("{} {}\n", js::iso(js::now()), what.replace('\n', " "));
    let _ = std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::OpenOptions::new().create(true).append(true).open(&file))
        .and_then(|mut f| f.write_all(line.as_bytes()));
}

fn file(app: &App) -> PathBuf {
    app.cfg.k0_home.join("mobile.json")
}

// ── Tailscale ────────────────────────────────────────────────────────────────

/// The command, wherever it was installed from: an app opened from the Finder has no `PATH`.
fn tailscale() -> String {
    let places = [
        "/usr/local/bin/tailscale",
        "/opt/homebrew/bin/tailscale",
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        "/usr/bin/tailscale",
    ];
    places.into_iter().find(|p| Path::new(p).exists()).unwrap_or("tailscale").to_string()
}

fn ask_tailscale(app: &App, args: &[&str]) -> Result<String, String> {
    let out = app.run.run(&Cmd::new(tailscale()).args(args.iter().copied()).timeout(Duration::from_secs(15)));
    if out.code == Some(0) {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let why = said.lines().find(|l| !l.trim().is_empty()).unwrap_or("it did not answer").trim().to_string();
    Err(format!("Tailscale: {why}"))
}

/// The name this Mac has in its network, when it can have a certificate for it.
fn name_here(app: &App) -> Result<String, String> {
    let said = ask_tailscale(app, &["status", "--json"])?;
    let v: Value = serde_json::from_str(&said).map_err(|_| "Tailscale answered something k0 cannot read.".to_string())?;
    if v["BackendState"].as_str().is_some_and(|s| s != "Running") {
        return Err("Tailscale is not connected on this Mac.".into());
    }
    let name = v["Self"]["DNSName"].as_str().unwrap_or_default().trim_end_matches('.').to_string();
    if name.is_empty() {
        return Err("Tailscale gives this Mac no name: MagicDNS is off in its DNS page.".into());
    }
    if v["CertDomains"].as_array().is_none_or(Vec::is_empty) {
        return Err("Turn on “HTTPS Certificates” in Tailscale’s DNS page, then try again.".into());
    }
    Ok(name)
}

/// Which port Tailscale is to serve on: the ordinary one, unless somebody else's page is there.
fn free_https(serving: &Value, name: &str, ours: &str) -> Option<u16> {
    [443, 8443, 10443].into_iter().find(|port| {
        let there = &serving["Web"][format!("{name}:{port}")]["Handlers"];
        match there.as_object() {
            None => serving["TCP"][port.to_string()].is_null(),
            Some(pages) => pages.values().all(|p| p["Proxy"] == ours),
        }
    })
}

// ── On and off ───────────────────────────────────────────────────────────────

/// At start, when it was left on. Away from k0's own start: Tailscale may take its time.
pub fn startup(app: &App) {
    if app.settings.read().mobile == Some(true) {
        let me = app.arc();
        std::thread::spawn(move || start(&me));
    }
}

/// Opens the second door. What goes wrong is kept, for Settings to show.
pub fn start(app: &App) {
    let done = open(app);
    *app.svc.mobile.problem.lock().unwrap() = done.err();
}

fn open(app: &App) -> Result<(), String> {
    let mut held = app.svc.mobile.open.lock().unwrap();
    if held.is_some() || app.stopping.load(Ordering::SeqCst) {
        return Ok(());
    }
    // Tried on this machine alone, with no Tailscale in the way: the tests, and the simulator.
    let alone = std::env::var("K0_MOBILE_ALONE").is_ok_and(|v| v == "1");
    let wanted = app.cfg.port.saturating_add(1);
    let server = tiny_http::Server::http(("127.0.0.1", wanted))
        .map_err(|e| format!("Another program is on port {wanted}, which k0 Mobile needs: {e}"))?;
    let (address, https) = if alone {
        (format!("http://127.0.0.1:{wanted}"), 0)
    } else {
        let name = name_here(app)?;
        let ours = format!("http://127.0.0.1:{wanted}");
        let serving = ask_tailscale(app, &["serve", "status", "--json"])
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let https = free_https(&serving, &name, &ours)
            .ok_or("Tailscale is already serving something else on every port k0 could use.")?;
        ask_tailscale(app, &["serve", "--bg", "--yes", &format!("--https={https}"), &ours])?;
        (if https == 443 { format!("https://{name}") } else { format!("https://{name}:{https}") }, https)
    };
    let server = Arc::new(server);
    *held = Some(Open { server: server.clone(), port: wanted, address: address.clone(), https });
    let me = app.arc();
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            let (app, address) = (me.clone(), address.clone());
            std::thread::spawn(move || handle(&app, request, &address));
        }
    });
    Ok(())
}

/// Closes the door. `for_good` also takes it off Tailscale; when k0 only stops, it is left there for
/// the next start.
pub fn stop(app: &App, for_good: bool) {
    let Some(was) = app.svc.mobile.open.lock().unwrap().take() else { return };
    was.server.unblock();
    relay::nudge();
    if for_good && was.https != 0 {
        let _ = ask_tailscale(app, &["serve", &format!("--https={}", was.https), "off"]);
    }
}

// ── What Settings asks, on the first door ────────────────────────────────────

fn state(app: &App) -> Value {
    let on = app.settings.read().mobile;
    let open = app.svc.mobile.open.lock().unwrap();
    json!({
        "shown": on.is_some(),
        "on": on == Some(true),
        "address": open.as_ref().map(|o| o.address.clone()),
        "port": open.as_ref().map(|o| o.port),
        "problem": *app.svc.mobile.problem.lock().unwrap(),
        "voice": dictate::find_whisper(app).is_some() && dictate::find_model(app).is_some(),
        "devices": app.svc.mobile.devices.list(&file(app)),
    })
}

/// `/api/mobile`, for this Mac alone.
pub fn local_api(app: &App, req: &Req, seg: &[&str]) -> Res {
    match (req.method.as_str(), seg.get(2).copied(), seg.get(3).copied()) {
        ("GET", None, _) => send(200, state(app)),
        ("POST", None, _) => {
            let on = req.body()?["on"] == true;
            app.settings.write(&Map::from_iter([("mobile".to_string(), Value::Bool(on))]));
            if on {
                start(app);
            } else {
                stop(app, true);
                *app.svc.mobile.problem.lock().unwrap() = None;
            }
            send(200, state(app))
        }
        ("POST", Some("code"), None) => {
            let Some(address) = app.svc.mobile.open.lock().unwrap().as_ref().map(|o| o.address.clone()) else {
                return send(409, json!({"error": "Turn k0 Mobile on first."}));
            };
            let (code, until) = app.svc.mobile.devices.new_code(js::now());
            let link = format!("k0://pair?address={address}&code={code}");
            send(200, json!({"code": code, "until": until, "address": address, "link": link, "qr": qr(&link)}))
        }
        ("DELETE", Some("device"), Some(id)) => {
            let gone = app.svc.mobile.devices.forget(&file(app), id);
            // What it was listening to closes now, not at the next beat.
            relay::nudge();
            send(if gone { 200 } else { 404 }, state(app))
        }
        _ => send(404, json!({"error": "No such endpoint"})),
    }
}

/// The squares of a QR code, a row a string, `#` where it is dark.
fn qr(text: &str) -> Vec<String> {
    let Ok(code) = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium) else { return Vec::new() };
    (0..code.size()).map(|y| (0..code.size()).map(|x| if code.get_module(x, y) { '#' } else { ' ' }).collect()).collect()
}

// ── The door itself ──────────────────────────────────────────────────────────

/// A recording is the biggest thing a device sends, a piece at a time.
const MOST: u64 = 4_000_000;

/// Something asked through the second door.
struct Asked {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    body: Vec<u8>,
    device: Device,
}

impl Asked {
    fn json(&self) -> Result<Value, String> {
        if self.body.is_empty() {
            return Ok(json!({}));
        }
        serde_json::from_slice(&self.body).map_err(|_| "That is not something k0 can read.".to_string())
    }
}

/// Whether a request was sent to this door, and by a page of its own.
fn at_the_door(address: &str, host: Option<&str>, origin: Option<&str>) -> bool {
    let name = address.split_once("://").map_or(address, |(_, n)| n);
    host.is_some_and(|h| h.eq_ignore_ascii_case(name))
        && origin.is_none_or(|o| o.is_empty() || o.eq_ignore_ascii_case(address))
}

/// What the device shows: an app in `authorization`, a browser in a cookie no page can read.
fn secret(authorization: Option<&str>, cookie: Option<&str>) -> String {
    let bearer = authorization.and_then(|a| a.strip_prefix("Bearer "));
    let kept = || cookie?.split(';').find_map(|c| c.trim().strip_prefix("k0="));
    bearer.or_else(kept).unwrap_or_default().trim().to_string()
}

fn handle(app: &Arc<App>, mut request: tiny_http::Request, address: &str) {
    let header = |r: &tiny_http::Request, name: &str| http::header(r, name).map(str::to_string);
    let (host, origin) = (header(&request, "host"), header(&request, "origin"));
    // Funnel would put this in front of the whole internet. k0 never asks for it, and does not answer it.
    if !at_the_door(address, host.as_deref(), origin.as_deref()) || header(&request, "tailscale-funnel-request").is_some() {
        return http::respond(request, Reply::text(403, None, "k0 does not answer here."), false);
    }
    let zip = header(&request, "accept-encoding").is_some_and(|a| a.contains("gzip"));
    let url = request.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let path = http::remove_dot_segments(path);
    let path_said = path.clone();
    let query = http::parse_query(query);
    let method = request.method().as_str().to_uppercase();
    if !path.starts_with("/api/") {
        let known = header(&request, "if-none-match");
        let reply = if method == "GET" { page(app, &path, known.as_deref(), zip) } else { Reply::text(404, None, "Not found") };
        return http::respond(request, reply, false);
    }
    let shown = secret(header(&request, "authorization").as_deref(), header(&request, "cookie").as_deref());
    let device = app.svc.mobile.devices.of(&file(app), &shown, js::now());
    if let (Some(device), Some(session)) = (&device, http::stream_of(&method, &url)) {
        let (me, id) = (app.clone(), device.id.clone());
        let over = move || {
            me.stopping.load(Ordering::Relaxed)
                || me.svc.mobile.open.lock().unwrap().is_none()
                || !me.svc.mobile.devices.still_in(&file(&me), &id)
        };
        return relay::stream(request.into_writer(), &session, over);
    }
    let mut body = Vec::new();
    let read = request.as_reader().take(MOST + 1).read_to_end(&mut body);
    let who = device.as_ref().map(|d| d.name.clone());
    let reply = if read.is_err() || body.len() as u64 > MOST {
        Reply::json(413, &json!({"error": "That is too much at once."}))
    } else if path == "/api/pair" && method == "POST" {
        pair(app, &body, address)
    } else if let Some(device) = device {
        let asked = Asked { method: method.clone(), path, query, body, device };
        answer(app, &asked).unwrap_or_else(|e| Reply::json(500, &json!({"error": e})))
    } else {
        Reply::json(401, &json!({"error": "This device is not connected to k0."}))
    };
    if reply.code >= 400 && reply.code != 401 {
        let said = serde_json::from_slice::<Value>(&reply.body).ok().and_then(|v| v["error"].as_str().map(str::to_string));
        jot(app, &format!("{} {} {path_said} from {}: {}", reply.code, method, who.as_deref().unwrap_or("a device not connected"), said.unwrap_or_default()));
    }
    http::respond(request, reply, zip);
    if method != "GET" {
        tick::wake(app, 0);
    }
}

fn pair(app: &App, body: &[u8], address: &str) -> Reply {
    let Ok(said) = serde_json::from_slice::<Value>(body) else { return Reply::json(400, &json!({"error": "Which code?"})) };
    let text = |key: &str| said[key].as_str().unwrap_or_default();
    let kind = text("kind");
    match app.svc.mobile.devices.pair(&file(app), text("code"), text("name"), kind, js::now()) {
        Err(why) => {
            jot(app, &format!("pair refused: {why}"));
            Reply::json(403, &json!({"error": why}))
        }
        Ok((secret, device)) => {
            let mut out = json!({"device": device.id, "name": device.name});
            if kind != "web" {
                out["secret"] = secret.into();
                return Reply::json(200, &out);
            }
            // A page never sees it: nothing a page runs can carry it away.
            let safe = if address.starts_with("https") { "; Secure" } else { "" };
            let mut reply = Reply::json(200, &out);
            let cookie = format!("k0={secret}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Strict{safe}");
            reply.headers.push(("set-cookie".into(), cookie));
            reply
        }
    }
}

/// Everything a device may ask. A route that is not here does not exist.
fn answer(app: &App, asked: &Asked) -> Res {
    let seg: Vec<&str> = asked.path.split('/').filter(|s| !s.is_empty()).skip(1).collect();
    match (asked.method.as_str(), seg.as_slice()) {
        ("GET", ["me"]) => send(200, json!({"device": asked.device.id, "name": asked.device.name, "voice": voice::ready(app)})),
        ("DELETE", ["me"]) => {
            app.svc.mobile.devices.forget(&file(app), &asked.device.id);
            relay::nudge();
            send(200, json!({"ok": true}))
        }
        ("GET", ["home"]) => {
            let q = |key: &str| asked.query.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
            home(app, q("since"), q("car"))
        }
        ("GET", ["session", id, "history"]) => past(app, id),
        ("POST", ["session", id, "send"]) => tell(app, id, &asked.json()?),
        ("POST", ["story"]) => new_story(app, &asked.json()?),
        ("POST", ["story", id, "start"]) => start_story(app, id, &asked.json()?),
        ("POST", ["voice"]) => voice::begin(app, &asked.device.id),
        ("POST", ["voice", id]) => {
            let at = asked.query.iter().find(|(k, _)| k == "at").and_then(|(_, v)| v.parse().ok());
            voice::more(app, &asked.device.id, id, at, &asked.body)
        }
        ("POST", ["voice", id, "end"]) => {
            voice::end(app, &asked.device.id, id, asked.query.iter().find(|(k, _)| k == "lang").map(|(_, v)| v.as_str()))
        }
        ("DELETE", ["voice", id]) => voice::forget(app, &asked.device.id, id),
        ("POST", ["drive"]) => drive::warm(app),
        ("POST", ["drive", "turn"]) => drive::turn(app, &asked.json()?),
        ("DELETE", ["drive"]) => drive::over(app),
        // What went wrong on the device, where nobody can read it: the sound of the car, above all.
        ("POST", ["log"]) => {
            let what: String = asked.json()?["what"].as_str().unwrap_or_default().chars().take(400).collect();
            jot(app, &format!("{}: {what}", asked.device.name));
            send(200, json!({"ok": true}))
        }
        _ => send(404, json!({"error": "No such endpoint"})),
    }
}

fn number(id: &str) -> Result<i64, String> {
    id.parse().map_err(|_| "That is not a story.".to_string())
}

/// Asked of the first door, from in here: the one place each thing is done.
fn through(app: &App, method: &str, path: &str, body: Value) -> Res {
    Ok(crate::api::api(
        app,
        &Req {
            method: method.into(),
            path: path.into(),
            query: Vec::new(),
            raw_body: Ok(js::stringify(&body)),
            host: String::new(),
        },
    ))
}

// ── The first screen and the stories ─────────────────────────────────────────

/// The mockup's word for where a session stands, from the board's.
fn stand(alive: bool, status: &str) -> &'static str {
    match status {
        _ if !alive => "none",
        "ASK" => "ask",
        "PLANNED" => "approve",
        "IDLE" => "turn",
        "PLANNING" => "planning",
        _ => "work",
    }
}

/// The colour of a story's note with no session there: what the last one left, or nothing begun.
fn note(status: &str) -> &'static str {
    match status {
        "ASK" | "PLANNED" | "IDLE" => stand(true, status),
        _ => "none",
    }
}

/// `car`: the language the car speaks, when the car asks; then each session blocked or done has
/// `spoken`, what the car says of it, once Claude has written it.
fn home(app: &App, since: Option<&str>, car: Option<&str>) -> Res {
    *app.pace.last_board.lock().unwrap() = js::now();
    tick::wake(app, tick::BUSY);
    let (rows, repos, next) = {
        let db = app.db.lock().unwrap();
        let rows: Vec<Row> = on_disk(db.list_stories().map_err(|e| e.0)?)
            .into_iter()
            .filter(|s| {
                js::t(s, "session_alive")
                    || !matches!(js::s(s, "state"), Some("Done" | "Postponed" | "Discarded")) && !js::t(s, "completed_at")
            })
            .collect();
        let repos: Vec<Value> = app
            .projects
            .list(&db)
            .map_err(|e| e.0)?
            .into_iter()
            .filter(|p| p.known)
            .map(|p| json!({"path": p.path, "name": project_name(&p.path)}))
            .collect();
        let next: Vec<Value> = rows.iter().map(|s| backlog::next_step(&db, s, None).unwrap_or(Value::Null)).collect();
        (rows, repos, next)
    };
    // Conversations are read with the database let go: some are long.
    let stories: Vec<Value> = rows
        .iter()
        .zip(next)
        .map(|(s, next)| {
            let text = |k: &str| js::s(s, k).unwrap_or_default();
            let alive = js::t(s, "session_alive");
            let transcript = alive
                .then(|| watcher::find_transcript(app, text("session_id"), &[js::s(s, "work_path"), js::s(s, "project_path")]))
                .flatten();
            let wants = transcript.as_ref().map(|f| app.svc.mobile.wants.of(f, text("status"))).unwrap_or_default();
            let mut git = git::story_git(app, s);
            // The branch its bar has on the Mac: a copy of the repository made by hand is not on the board.
            if let Some(place) = transcript.and_then(|f| app.svc.mobile.wants.place(&f, Path::new(text("project_path")))) {
                if !git.is_object() {
                    git = json!({});
                }
                git["branch"] = place.branch.into();
            }
            let spoken = car.filter(|_| alive && matches!(text("status"), "ASK" | "PLANNED" | "IDLE")).and_then(|lang| {
                app.svc.mobile.car.of(app, text("session_id"), &js::or_null(s, "status_since").to_string(), lang, &wants.full)
            });
            let stands = match stand(alive, text("status")) {
                _ if alive && app.desk.stopped(text("session_id")) => "stopped",
                // The board has one word for a question and a permission; the colours are two.
                "ask" if wants.approval => "approve",
                other => other,
            };
            json!({
                "id": js::i(s, "id"), "key": text("key"), "title": text("title"), "name": names::session_name(s),
                "repo": project_name(text("project_path")), "repo_path": text("project_path"),
                "state": text("state"), "stand": stands,
                // The colour of its note, which is its colour wherever it is named: kept while the session sleeps.
                "note": if alive { stands } else { note(text("status")) },
                "planned": js::t(s, "plan"), "since": js::or_null(s, "status_since"),
                "session": alive.then(|| text("session_id")), "here": reachable(app, s),
                "wants": wants.said, "about": backlog::tldr(text("body")), "spoken": spoken,
                "type": js::or_null(s, "type"), "module": js::or_null(s, "module"),
                "git": git, "next": next, "closing": js::t(s, "close_asked_at"),
            })
        })
        .collect();
    let settled = json!({"stories": stories, "repos": repos, "open": app.desk.connected()});
    let stamp = sha1_smol::Sha1::from(js::stringify(&settled)).digest().to_string();
    if since == Some(stamp.as_str()) {
        return send(200, json!({"same": true, "stamp": stamp, "now": js::now()}));
    }
    let mut out = settled;
    out["stamp"] = stamp.into();
    out["now"] = js::now().into();
    send(200, out)
}

/// Whether the session can be spoken to from here: it runs in k0, or sleeps. One open in a Terminal
/// is that Terminal's, and opening it here too would split the conversation in two.
pub(crate) fn reachable(app: &App, story: &Row) -> bool {
    !js::t(story, "session_alive")
        || !js::t(story, "session_pid")
        || desk::is_desk(js::s(story, "terminal_window_id"))
        || !app.desk.connected()
}

fn new_story(app: &App, body: &Value) -> Res {
    let said = body["text"].as_str().unwrap_or_default().trim();
    let title = body["title"].as_str().unwrap_or_default().trim();
    if title.is_empty() {
        return send(400, json!({"error": "It needs a title."}));
    }
    let mut asked = json!({
        "title": title, "body": said, "project_path": body["repo_path"], "prompt": "/k0-plan",
    });
    // The car asks what kind of story it is; one it does not know is left out.
    if let Some(kind) = body["type"].as_str().filter(|t| k0_core::db::STORY_TYPES.contains(t)) {
        asked["type"] = kind.into();
    }
    through(app, "POST", "/api/backlog/story", asked)
}

/// The steps the app offers, and nothing else: `command` goes to a terminal in the end.
fn start_story(app: &App, id: &str, body: &Value) -> Res {
    let id = number(id)?;
    if body["resume"] == true {
        return through(app, "POST", &format!("/api/story/{id}/resume"), json!({}));
    }
    let command = body["command"].as_str().unwrap_or("k0-plan").trim_start_matches('/').to_string();
    if !["k0-discuss", "k0-plan", "k0-work", "k0-ultrawork", "k0-verify"].contains(&command.as_str()) {
        return send(400, json!({"error": "k0 cannot start that from here."}));
    }
    through(app, "POST", &format!("/api/backlog/story/{id}/start"), json!({"command": format!("/{command}"), "auto_send": true}))
}

// ── A session ────────────────────────────────────────────────────────────────

/// The story a session is of. A device names a session; where it runs is for k0 to say.
fn story_of(app: &App, session: &str) -> Result<Option<Row>, String> {
    let db = app.db.lock().unwrap();
    let Some(id) = db.story_of_session(session).map_err(|e| e.0)? else { return Ok(None) };
    Ok(db.get_story(id).map_err(|e| e.0)?.filter(|s| js::s(s, "session_id") == Some(session)))
}

/// How much of a conversation is read for a device, before it is made slim.
const PAST: u64 = 3 * 1024 * 1024;
const LINES: usize = 600;

fn past(app: &App, session: &str) -> Res {
    let Some(story) = story_of(app, session)? else { return send(404, json!({"error": "k0 does not know that session."})) };
    let hints = [js::s(&story, "work_path"), js::s(&story, "project_path")];
    let (mut lines, mut cut) = (Vec::new(), false);
    if let Some(file) = watcher::find_transcript(app, session, &hints) {
        let (all, short) = k0_engine::history::tail(&file, PAST).map_err(|e| e.to_string())?;
        lines = all.iter().filter_map(k0_engine::history::slim).collect();
        cut = short || lines.len() > LINES;
        lines.drain(..lines.len().saturating_sub(LINES));
    }
    let recent = hints[1].or(hints[0]).map(|repo| crate::services::recent::commands(app, repo)).unwrap_or_default();
    send(200, json!({"lines": lines, "cut": cut, "cwd": hints[0].or(hints[1]), "recent": recent}))
}

/// Something done to a session: told to k0, which does it on the session's tab.
fn tell(app: &App, session: &str, body: &Value) -> Res {
    let Some(story) = story_of(app, session)? else { return send(404, json!({"error": "k0 does not know that session."})) };
    let op = match Op::from_json(&body["op"]) {
        // No pictures in the first version, whoever sends them.
        Some(Op::Say { text, .. }) if text.trim().is_empty() => return send(400, json!({"error": "There is nothing to send."})),
        Some(Op::Say { text, .. }) => Op::Say { text, pictures: Vec::new() },
        Some(op) => op,
        None => return send(400, json!({"error": "k0 does not know what to do with that."})),
    };
    if !reachable(app, &story) {
        return send(409, json!({"error": "This session is open in a Terminal on the Mac, and can only be answered there."}));
    }
    let cwd = js::s(&story, "work_path").filter(|w| Path::new(w).is_dir()).or(js::s(&story, "project_path"));
    let order = json!({"op": op.to_json(), "cwd": cwd, "name": names::session_name(&story), "story": js::i(&story, "id")});
    through(app, "POST", &format!("/api/session/{session}/send"), order)
}

// ── The page a browser opens ─────────────────────────────────────────────────

/// A file of the web version, built by `scripts/mobile.sh web` into `web-mobile/`.
fn page(app: &App, path: &str, known: Option<&str>, zip: bool) -> Reply {
    let root = app.cfg.root.join("web-mobile");
    let wanted = path.trim_start_matches('/');
    let safe = wanted.split('/').all(|p| !p.starts_with('.') && !p.contains('\\') && !p.contains('%'));
    let file = if wanted.is_empty() || !safe { root.join("index.html") } else { root.join(wanted) };
    let Ok(meta) = std::fs::metadata(&file).and_then(|m| if m.is_file() { Ok(m) } else { Err(std::io::ErrorKind::NotFound.into()) })
    else {
        return Reply::text(404, Some("text/plain; charset=utf-8"), "This k0 was built without the web version.");
    };
    let when = meta.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    let tag = format!("\"{}-{when}-{}\"", meta.len(), u8::from(zip));
    let kind = match file.extension().and_then(|e| e.to_str()).unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "wasm" => "application/wasm",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "ttf" | "otf" => "font/ttf",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    };
    let mut headers: Vec<(String, String)> = [
        ("content-type", kind),
        // Asked again every time, and answered with nothing when it has not changed.
        ("cache-control", "no-cache"),
        ("etag", tag.as_str()),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        (
            "content-security-policy",
            "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
             font-src 'self' data:; connect-src 'self'; worker-src 'self' blob:; media-src 'self' blob:; frame-ancestors 'none'; base-uri 'self'",
        ),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .to_vec();
    if known == Some(tag.as_str()) {
        return Reply::raw(304, headers, Vec::new());
    }
    let Ok(mut body) = std::fs::read(&file) else { return Reply::text(404, None, "Not found") };
    if zip && body.len() >= http::COMPRESS_OVER && !matches!(kind, "image/png" | "font/woff2") {
        use std::io::Write as _;
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        if z.write_all(&body).is_ok()
            && let Ok(small) = z.finish()
        {
            body = small;
            headers.push(("content-encoding".into(), "gzip".into()));
        }
    }
    Reply::raw(200, headers, body)
}

#[cfg(test)]
mod tests;

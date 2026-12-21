//! `server/launcher.js`, the terminal half of `server/desk.js`, `web/knife.js`, and the routes of
//! index.js that open, focus, close and rename a story's terminal window (or its K0 Desk window):
//! `startSession`, `closeStorySession`, `renameNow`, the story and backlog start routes, the knife
//! and the relayout.
//!
//! A window handle is either a Terminal.app window id or `desk:<session id>`; `via` sends each
//! gesture to the right one. Nothing here holds `app.db` across a slow call: the database is taken,
//! read or written, and let go before a terminal is opened, waited for or closed.

use crate::App;
use crate::api::{self, Res, body_obj, mirror_story, send, wrote};
use crate::desk::{self as desk_chan, is_desk};
use crate::http::Req;
use crate::services::platform::{shell, terminal};
use crate::services::run::{Cmd, SIGTERM, SpawnOpts};
use crate::services::{git, mode, watcher};
use crate::tick;
use k0_core::finish::Live;
use k0_core::js::{self, Row};
use k0_core::{backlog, names};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What launcher.js (and the terminal adapter) keep at module level.
#[derive(Default)]
pub struct State {
    /// `attempted`: session id → (the name typed, until when it is left alone).
    attempted: Mutex<HashMap<String, (String, i64)>>,
    /// The renames under way, one per session: `renameNow` is not awaited by the loop.
    renaming: Mutex<HashSet<String>>,
    /// terminal.js's `defaultFont`: the profile's font size, asked once.
    pub(crate) default_font: Mutex<Option<f64>>,
    /// index.js's `sweeping`: one idle sweep at a time.
    pub(crate) sweeping: AtomicBool,
}

/// The window handle of every story, the list the mode and the relayout pass over.
pub fn window_handles(app: &App) -> Vec<Option<String>> {
    let db = app.db.lock().unwrap();
    db.list_stories()
        .map(|l| l.iter().map(|s| js::s(s, "terminal_window_id").map(String::from)).collect())
        .unwrap_or_default()
}

fn obj(pairs: Vec<(&str, Value)>) -> Map<String, Value> {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// `{...a, ...b}`.
fn spread(mut a: Map<String, Value>, b: &Value) -> Map<String, Value> {
    if let Some(m) = b.as_object() {
        for (k, v) in m {
            a.insert(k.clone(), v.clone());
        }
    }
    a
}

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

// ── Names ────────────────────────────────────────────────────────────────────

/// `titleName(title)`.
pub fn title_name(title: &str) -> String {
    names::title_name(title)
}

/// `sessionName(story)`.
pub fn session_name(story: &Row) -> String {
    names::session_name(story)
}

/// `promptText(screen)`: the text after the `❯` of the last line that has one, or `None`.
pub fn prompt_text(screen: Option<&str>) -> Option<String> {
    let screen = screen.filter(|s| !s.is_empty())?;
    for line in screen.split('\n').rev() {
        let rest = line.trim_start_matches(js::is_js_space_pub);
        if let Some(after) = rest.strip_prefix('❯') {
            return Some(js::trim(after).to_string());
        }
    }
    None
}

/// `promptIsEmpty(screen)`: nothing under the cursor, or only the grey hint.
pub fn prompt_is_empty(screen: Option<&str>) -> bool {
    match prompt_text(screen) {
        Some(t) => t.is_empty() || t.starts_with("Try \""),
        None => false,
    }
}

// ── Renaming a live session ──────────────────────────────────────────────────

/// `RENAME_RETRY_MS` and `RENAME_REFUSED_MS`.
pub const RENAME_RETRY_MS: i64 = 60_000;
pub const RENAME_REFUSED_MS: i64 = 5_000;

/// `forgetRenameAttempts(alive)`: attempts against sessions that have ended are forgotten.
pub fn forget_rename_attempts(app: &App, live: &HashMap<String, Live>) {
    app.svc.launcher.attempted.lock().unwrap().retain(|sid, _| live.contains_key(sid));
}

/// `renameDue(story, session, now)`: idle, saying its name, in a window k0 can type into, under
/// the wrong name, and not tried a moment ago.
pub fn rename_due(app: &App, story: &Row, session: Option<&Live>, now: i64) -> bool {
    let Some(session) = session else { return false };
    if session.status != "idle" {
        return false;
    }
    let Some(live_name) = &session.name else { return false };
    if !js::t(story, "terminal_window_id") {
        return false;
    }
    let handle = js::s(story, "terminal_window_id");
    if !is_desk(handle) && terminal::capabilities(app)["commands"] != true {
        return false;
    }
    let name = session_name(story);
    if *live_name == name {
        return false;
    }
    let sid = js::s(story, "session_id").unwrap_or("");
    let last = app.svc.launcher.attempted.lock().unwrap().get(sid).cloned();
    !matches!(last, Some((n, until)) if n == name && until > now)
}

/// `renameLive(story)`: `/rename <name>` typed into the session's window, if it is in front.
pub fn rename_live(app: &App, story: &Row) -> Value {
    let name = session_name(story);
    let line = format!("/rename {name}");
    let sid = js::s(story, "session_id").unwrap_or("").to_string();
    let st = &app.svc.launcher;
    st.attempted.lock().unwrap().insert(sid.clone(), (name.clone(), js::now() + RENAME_REFUSED_MS));
    let handle = js::s(story, "terminal_window_id");
    let res = command(app, &line, handle);
    let sent = res["sent"] == true;
    st.attempted
        .lock()
        .unwrap()
        .insert(sid, (name.clone(), js::now() + if sent { RENAME_RETRY_MS } else { RENAME_REFUSED_MS }));
    let mut out = spread(Map::new(), &res);
    out.insert("name".into(), name.into());
    Value::Object(out)
}

/// `renameDue(story, session)` and, when due, `renameNow(story)` — from the watching loop, which
/// does not wait: the typing happens on a thread of its own, one per session at a time.
pub fn rename_if_due(app: &App, story: &Row, session: Option<&Live>) {
    if !rename_due(app, story, session, js::now()) {
        return;
    }
    let sid = js::s(story, "session_id").unwrap_or("").to_string();
    if !app.svc.launcher.renaming.lock().unwrap().insert(sid.clone()) {
        return;
    }
    let app = app.arc();
    let story = story.clone();
    std::thread::spawn(move || {
        rename_now(&app, &story);
        app.svc.launcher.renaming.lock().unwrap().remove(&sid);
    });
}

/// `renameNow(story)`: the rename, and a line in the log about what came of it.
pub fn rename_now(app: &App, story: &Row) -> Value {
    let res = rename_live(app, story);
    if res["sent"] == true {
        eprintln!(
            "k0 — \"{}\": its session is now called {}",
            js::s(story, "title").unwrap_or(""),
            js::to_string(&res["name"])
        );
    }
    res
}

// ── K0 Desk as a terminal (the `terminal` object of desk.js) ─────────────────

/// `START_MS`: how long K0 Desk gets to start and ask for its first order.
pub const DESK_START_MS: u64 = 8000;

/// `desk.enabled()`.
pub fn desk_enabled(app: &App) -> bool {
    app.settings.read().terminal == "k0-desk"
}

fn session_of(handle: Option<&str>) -> Value {
    match handle.and_then(|h| h.strip_prefix(desk_chan::PREFIX)) {
        Some(s) => s.into(),
        None => Value::Null,
    }
}

fn order(app: &App, kind: &str, payload: Map<String, Value>) -> Value {
    app.desk.order(kind, payload, Duration::from_millis(desk_chan::ANSWER_MS))
}

/// `desk.findApp()`: `K0_DESK_APP`, else where it is installed (only read, never written):
/// `k0.app`, or `K0 Desk.app` as it was called before.
pub fn find_desk_app(app: &App) -> Option<PathBuf> {
    if let Ok(own) = std::env::var("K0_DESK_APP") {
        if !own.is_empty() {
            let p = PathBuf::from(own);
            return p.exists().then_some(p);
        }
    }
    let places: Vec<PathBuf> = if cfg!(target_os = "macos") {
        ["k0.app", "K0 Desk.app"]
            .iter()
            .flat_map(|name| [app.cfg.home.join("Applications").join(name), PathBuf::from("/Applications").join(name)])
            .collect()
    } else {
        vec![app.cfg.home.join(".local/bin/k0-desk")]
    };
    places.into_iter().find(|p| p.exists())
}

/// `startApp(app)`: `open -g -a` on macOS, the program itself elsewhere; detached.
fn start_desk_app(app: &App, path: &std::path::Path) {
    let p = path.to_string_lossy().to_string();
    let cmd = if cfg!(target_os = "macos") && p.ends_with(".app") {
        Cmd::new("/usr/bin/open").args(["-g", "-a", &p])
    } else {
        Cmd::new(p)
    };
    let _ = app.run.spawn(&cmd, &SpawnOpts { detached: true, ..Default::default() });
}

/// `desk.ensureRunning()`: K0 Desk listening, started when it is not.
pub fn ensure_desk(app: &App, timeout: Duration) -> bool {
    if app.desk.connected() {
        return true;
    }
    let Some(path) = find_desk_app(app) else { return false };
    start_desk_app(app, &path);
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline && !app.stopping.load(Ordering::SeqCst) {
        sleep_ms(200);
        if app.desk.connected() {
            return true;
        }
    }
    false
}

/// `desk.open({cwd, sessionId, story, resume, mode, name, draft, send})`.
pub fn desk_open(app: &App, payload: Map<String, Value>, session_id: &str) -> Value {
    if !ensure_desk(app, Duration::from_millis(DESK_START_MS)) {
        return json!({"ok": false, "error": "The k0 app is not running and could not be started"});
    }
    let out = order(app, "open", payload);
    if out["ok"] == true {
        let mut m = spread(Map::new(), &out);
        m.insert("handle".into(), desk_chan::handle_for(session_id).into());
        Value::Object(m)
    } else {
        out
    }
}

fn desk_focus(app: &App, handle: Option<&str>) -> Value {
    if !ensure_desk(app, Duration::from_millis(DESK_START_MS)) {
        return json!({"ok": false, "error": "The k0 app is not running"});
    }
    let out = order(app, "focus", obj(vec![("session", session_of(handle))]));
    if out["ok"] == true {
        return json!({"ok": true});
    }
    let error = out.get("error").filter(|e| js::truthy(e)).cloned().unwrap_or_else(|| "The k0 app has no window for it".into());
    json!({"ok": false, "error": error})
}

fn desk_close(app: &App, handle: Option<&str>, pid: Option<i64>) -> Value {
    if app.desk.connected() {
        let out = order(app, "close", obj(vec![("session", session_of(handle))]));
        if out["ok"] == true {
            return json!({"closed": true});
        }
    }
    // K0 Desk gone but its Claude still there: stopped the way a terminal's is.
    if let Some(pid) = pid.filter(|p| *p > 0 && *p <= i32::MAX as i64) {
        let _ = app.run.signal(pid as i32, SIGTERM);
    }
    json!({"closed": false})
}

fn desk_set_title(app: &App, handle: Option<&str>, title: &str) -> bool {
    if !app.desk.connected() {
        return false;
    }
    order(app, "rename", obj(vec![("session", session_of(handle)), ("name", title.into())]))["ok"] == true
}

/// `desk.terminal.command`: `/rename` is K0 Desk's to do; anything else is sent.
fn desk_command(app: &App, text: &str, handle: Option<&str>) -> Value {
    if !app.desk.connected() {
        return json!({"sent": false, "why": "The k0 app is not running"});
    }
    let t = js::trim(text);
    let rename = t.strip_prefix("/rename").filter(|r| r.starts_with(js::is_js_space_pub)).map(js::trim).filter(|r| !r.is_empty());
    let out = match rename {
        Some(name) => order(app, "rename", obj(vec![("session", session_of(handle)), ("name", name.into())])),
        None => order(app, "send", obj(vec![("session", session_of(handle)), ("text", text.into())])),
    };
    if out["ok"] == true {
        return json!({"sent": true});
    }
    let mut m = obj(vec![("sent", false.into())]);
    if let Some(e) = out.get("error") {
        m.insert("why".into(), e.clone());
    }
    Value::Object(m)
}

// ── via(handle) ──────────────────────────────────────────────────────────────

/// `command(line, handle, {ready, verify})` through the adapter the window belongs to.
fn command(app: &App, line: &str, handle: Option<&str>) -> Value {
    if is_desk(handle) {
        return desk_command(app, line, handle);
    }
    let want = line.to_string();
    terminal::command(app, line, handle, &prompt_is_empty, &move |screen| prompt_text(screen).as_deref() == Some(want.as_str()))
}

/// `DRIVING_FONT_SIZE`: readable from across the room.
pub const DRIVING_FONT_SIZE: f64 = 22.0;

/// `fontSize()`: it depends only on the mode in force.
fn font_size(app: &App) -> f64 {
    if mode::is_driving(app) { DRIVING_FONT_SIZE } else { terminal::default_font_size(app) }
}

/// `ownWindows(handles)`: the terminal's own windows; K0 Desk takes no orders about fonts.
fn own_windows(handles: &[Option<String>]) -> Vec<Option<String>> {
    handles.iter().filter(|h| !is_desk(h.as_deref())).cloned().collect()
}

/// `applyModeToWindows(handles)`: every window k0 owns the way the mode in force wants it.
pub fn apply_mode_to_windows(app: &App, handles: &[Option<String>]) -> Value {
    let own = own_windows(handles);
    terminal::apply_mode(app, &own, Some(font_size(app)), None)
}

/// `relayoutWindows(handles)`.
pub fn relayout_windows(app: &App, handles: &[Option<String>]) -> Value {
    terminal::relayout(app, &own_windows(handles), None)
}

/// `setWindowTitle(handle, title)`.
pub fn set_window_title(app: &App, handle: &str, title: &str) -> bool {
    if is_desk(Some(handle)) { desk_set_title(app, Some(handle), title) } else { terminal::set_title(app, Some(handle), title) }
}

/// `focusWindow(handle, title)`.
pub fn focus_window(app: &App, handle: Option<&str>, title: &str) -> Value {
    if is_desk(handle) { desk_focus(app, handle) } else { terminal::focus(app, handle, title) }
}

/// `closeTerminal({winId, pid})`: the session stopped (up to two seconds for it to go), then the
/// window closed. `{closed}`.
pub fn close_terminal(app: &App, win_id: Option<&str>, pid: Option<i64>) -> Value {
    if is_desk(win_id) { desk_close(app, win_id, pid) } else { terminal::close(app, win_id, pid) }
}

// ── One story, one session ───────────────────────────────────────────────────

/// The session a story had before another took it: its id and its window.
pub struct Leftover {
    pub session_id: String,
    pub window: Option<String>,
}

/// The story passes to `session_id` (started by `command`). A story has one session and one tab:
/// the session that had it is let go here, and closed by `close_leftover` once the database is free.
pub fn take_over(app: &App, db: &k0_core::Db, id: i64, session_id: &str, command: Option<&str>) -> k0_core::Result<Option<Leftover>> {
    let old = db.current_session(id)?.and_then(|s| {
        let sid = js::s(&s, "session_id").filter(|o| !o.is_empty() && *o != session_id)?.to_string();
        Some(Leftover { session_id: sid, window: js::s(&s, "terminal_window_id").map(String::from) })
    });
    if let Some(o) = &old {
        watcher::forget_session(app, &o.session_id);
    }
    db.attach_session(id, session_id, command)?;
    Ok(old)
}

/// Closes, tab included, the session a story was taken from — only while it still runs its own
/// conversation in a process of its own. After `/clear` the same terminal carries the new session
/// on, and closing it would close the session that just took the story. `true` when it was closed.
pub fn close_leftover(app: &App, left: &Leftover, new_session: &str) -> bool {
    let live = tick::live_sessions(app);
    let Some(old) = live.get(&left.session_id) else { return false };
    if old.pid.is_some() && live.get(new_session).and_then(|n| n.pid) == old.pid {
        return false;
    }
    // A tab opened in the window ties itself to its story, and no window is written down for it:
    // the k0 app is the one that knows it has it.
    let tab = app.desk.holds(&left.session_id).then(|| desk_chan::handle_for(&left.session_id));
    close_terminal(app, tab.as_deref().or(left.window.as_deref()), old.pid);
    true
}

/// `close_leftover` on its own thread: closing waits up to two seconds for the session to stop,
/// and the request that handed the story over does not wait for it.
pub fn close_leftover_later(app: &App, left: Option<Leftover>, new_session: &str) {
    let Some(left) = left else { return };
    let (app, new_session) = (app.arc(), new_session.to_string());
    std::thread::spawn(move || close_leftover(&app, &left, &new_session));
}

// ── Launching ────────────────────────────────────────────────────────────────

/// `SESSION_ENV`: without it a newer model starts with no task tools.
pub const SESSION_ENV: [(&str, &str); 1] = [("CLAUDE_CODE_ENABLE_TODO_TOOLS", "1")];

const CHROME: &str = "--chrome";

/// `startArgs({sessionId, permissionMode})`: plan mode with the bypass within reach, or every
/// question skipped for a session nobody watches.
pub fn start_args(session_id: &str, permission_mode: &str) -> Vec<String> {
    let v: Vec<&str> = if permission_mode == "bypassPermissions" {
        vec!["--dangerously-skip-permissions", CHROME, "--session-id", session_id]
    } else {
        vec!["--allow-dangerously-skip-permissions", "--permission-mode", "plan", CHROME, "--session-id", session_id]
    };
    v.into_iter().map(String::from).collect()
}

/// `resumeArgs({sessionId})`.
pub fn resume_args(session_id: &str) -> Vec<String> {
    ["--dangerously-skip-permissions", CHROME, "--resume", session_id].into_iter().map(String::from).collect()
}

/// How long `launch` waits for the session file, and for the input box (`waitForSession`,
/// `waitForPrompt`).
pub const SESSION_WAIT: Duration = Duration::from_millis(30_000);
pub const PROMPT_WAIT: Duration = Duration::from_millis(15_000);

/// `waitForSession(sessionId)`: Claude is up when its session shows up.
fn wait_for_session(app: &App, session_id: &str, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline && !app.stopping.load(Ordering::SeqCst) {
        if tick::live_sessions(app).contains_key(session_id) {
            return true;
        }
        sleep_ms(300);
    }
    false
}

/// `waitForPrompt(handle)`: the input box visible in the window, or a fixed moment where the
/// screen cannot be read.
fn wait_for_prompt(app: &App, handle: &str, timeout: Duration) -> bool {
    if terminal::capabilities(app)["readScreen"] != true {
        sleep_ms(3500);
        return false;
    }
    if handle.is_empty() {
        return false;
    }
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let Some(screen) = terminal::read_screen(app, Some(handle)) else { return false };
        if screen.contains('❯') {
            sleep_ms(400);
            return true;
        }
        sleep_ms(300);
    }
    false
}

/// `story.prompt?.trim()`, empty when there is none.
fn prompt_of(story: &Row) -> String {
    match story.get("prompt") {
        Some(Value::String(s)) => js::trim(s).to_string(),
        _ => String::new(),
    }
}

/// `launchInDesk(...)`: the launch as an order to K0 Desk; `None` when it could not be reached
/// and a terminal opens instead.
fn launch_in_desk(app: &App, story: &Row, session_id: &str, resume: bool, permission_mode: &str, name: &str) -> Option<Value> {
    let prompt = prompt_of(story);
    let auto_send = !resume && js::t(story, "auto_send") && !prompt.is_empty();
    let mut payload = Map::new();
    payload.insert("session".into(), session_id.into());
    payload.insert("story".into(), js::or_null(story, "id"));
    if let Some(cwd) = story.get("project_path") {
        payload.insert("cwd".into(), cwd.clone());
    }
    payload.insert("resume".into(), resume.into());
    payload.insert("mode".into(), (if resume { "bypassPermissions" } else { permission_mode }).into());
    payload.insert("name".into(), name.into());
    payload.insert("draft".into(), (if !resume && !auto_send && !prompt.is_empty() { prompt.clone() } else { String::new() }).into());
    payload.insert("send".into(), (if auto_send { prompt.clone() } else { String::new() }).into());
    let out = desk_open(app, payload, session_id);
    if out["ok"] != true {
        eprintln!(
            "k0 — the k0 app could not open \"{name}\" ({}): opening a terminal instead",
            js::to_string(out.get("error").unwrap_or(&Value::Null))
        );
        return None;
    }
    Some(json!({
        "name": name,
        "up": true,
        "winId": out["handle"],
        "pasted": !resume && !prompt.is_empty() && !auto_send,
        "autoSent": auto_send,
    }))
}

/// `launch({story, sessionId, mode, permissionMode, terminal})`: a story's session started or
/// resumed — in K0 Desk when that is the terminal of choice, in Terminal.app otherwise — and the
/// prompt sent, pasted or typed. `Err` is the sentence a failed open threw.
pub fn launch(
    app: &App,
    story: &Row,
    session_id: &str,
    mode_: &str,
    permission_mode: &str,
    where_: Option<&str>,
) -> Result<Value, String> {
    let name = session_name(story);
    let resume = mode_ == "resume";
    if where_ != Some("system") && desk_enabled(app) {
        if let Some(out) = launch_in_desk(app, story, session_id, resume, permission_mode, &name) {
            return Ok(out);
        }
    }
    let bin = shell::find_claude(app);
    let mut args = if resume { resume_args(session_id) } else { start_args(session_id, permission_mode) };
    args.push("-n".into());
    args.push(name.clone());
    let prompt = prompt_of(story);
    let auto_send = mode_ == "start" && js::t(story, "auto_send") && !prompt.is_empty();
    if auto_send {
        args.push(prompt.clone());
    }
    let cwd = js::s(story, "project_path").unwrap_or("");
    let command = terminal::build_command(cwd, &bin, &args, &SESSION_ENV)?;
    let win_id = terminal::open(app, &command, &name, Some(font_size(app)), None)?;
    let up = wait_for_session(app, session_id, SESSION_WAIT);
    let head = |pasted: bool| obj(vec![("name", name.clone().into()), ("up", up.into()), ("winId", win_id.clone().into()), ("pasted", pasted.into())]);
    if auto_send {
        let mut m = head(true);
        m.insert("autoSent".into(), true.into());
        return Ok(Value::Object(m));
    }
    if resume || !up || prompt.is_empty() {
        return Ok(Value::Object(head(false)));
    }
    wait_for_prompt(app, &win_id, PROMPT_WAIT);
    if terminal::capabilities(app)["pasteWithoutSending"] == true {
        let res = terminal::paste(app, &prompt, Some(&win_id))?;
        if res["pasted"] == true {
            let m = obj(vec![("name", name.clone().into()), ("up", up.into()), ("winId", win_id.clone().into())]);
            return Ok(Value::Object(spread(m, &res)));
        }
    }
    let fallback = terminal::type_text(app, &prompt, Some(&win_id));
    let mut m = head(false);
    m.insert("autoSent".into(), fallback["written"].clone());
    Ok(Value::Object(spread(m, &fallback)))
}

/// `crypto.randomUUID()`, from the kernel's random source.
pub fn random_uuid() -> String {
    use std::io::Read;
    let mut b = [0u8; 16];
    let ok = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).is_ok();
    if !ok {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let mix = t ^ ((std::process::id() as u128) << 64);
        b = mix.to_le_bytes();
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

// ── startSession and closeStorySession of index.js ───────────────────────────

/// `closeStorySession(story)` without the database held across the close: the session stopped,
/// the window shut, the window forgotten (Resume opens a new one), and not marked as k0's doing.
pub fn close_story_session(app: &App, story: &Row) -> Value {
    let pid = js::s(story, "session_id").and_then(|s| tick::live_sessions(app).get(s).and_then(|l| l.pid));
    let out = close_terminal(app, js::s(story, "terminal_window_id"), pid);
    let id = js::i(story, "id").unwrap_or(0);
    let db = app.db.lock().unwrap();
    let _ = db.set_terminal_window(id, None);
    let _ = db.set_auto_closed(id, false);
    out
}

fn e(err: k0_core::Error) -> String {
    err.0
}

fn row_or_null(r: Option<Row>) -> Value {
    r.map(Value::Object).unwrap_or(Value::Null)
}

/// `startSession(res, id, body, {resume, prompt, command})`: a session attached (or the old one
/// resumed), HEAD marked, the terminal opened, and the story answered with its session.
pub fn start_session(
    app: &App,
    id: f64,
    body: &Value,
    resume: bool,
    prompt: Option<String>,
    command: Option<String>,
) -> Res {
    let story = {
        let db = app.db.lock().unwrap();
        db.get_story_f(id).map_err(e)?
    };
    let Some(story) = story else { return send(404, json!({"error": "Story not found"})) };
    let body = body_obj(body, "permission_mode")?;
    let asked = match backlog::permission_mode(body.get("permission_mode")) {
        Ok(m) => m,
        Err(msg) => return send(400, json!({"error": msg})),
    };
    let id = js::i(&story, "id").unwrap_or(0);
    let old_session = js::s(&story, "session_id").map(String::from);
    let mut resuming = resume && old_session.is_some() && js::t(&story, "session_id");
    let was_done = js::t(&story, "completed_at");
    let name = session_name(&story);

    if watcher::resume_finds_it_running(&story, &tick::live_sessions(app), resuming) {
        let note = {
            let db = app.db.lock().unwrap();
            db.set_completed(id, false).map_err(e)?;
            tick::tick_locked(app, &db);
            mirror_story(app, &db, id)
        };
        let shown = focus_window(app, js::s(&story, "terminal_window_id"), &name);
        let db = app.db.lock().unwrap();
        if let Some(h) = shown.get("handle").filter(|h| js::truthy(h)) {
            if js::to_string(h) != js::to_string(&js::or_null(&story, "terminal_window_id")) {
                db.set_terminal_window(id, Some(&js::to_string(h))).map_err(e)?;
            }
        }
        let answer = json!({
            "name": name,
            "up": true,
            "focused": js::truthy(&shown["ok"]),
            "reopened": true,
            "story": row_or_null(db.get_story(id).map_err(e)?),
            "session": row_or_null(db.current_session(id).map_err(e)?),
        });
        return wrote(answer, note);
    }

    let restarted = resuming && !watcher::conversation_saved(app, &story);
    if restarted {
        resuming = false;
    }
    let session_id = if resuming { old_session.clone().unwrap_or_default() } else { random_uuid() };
    let mut leftover = None;
    {
        let db = app.db.lock().unwrap();
        if body.contains_key("auto_send") {
            db.set_auto_send(id, js::t(&body, "auto_send")).map_err(e)?;
        }
        if let Some(Value::String(p)) = body.get("prompt") {
            if !js::trim(p).is_empty() {
                db.patch_story(id, &obj(vec![("prompt", p.clone().into())])).map_err(e)?;
            }
        }
        if !resuming {
            leftover = take_over(app, &db, id, &session_id, command.as_deref()).map_err(e)?;
        }
    }
    if !resuming || !js::t(&story, "head_at_start") {
        let head = git::head(app, js::s(&story, "project_path").unwrap_or(""));
        app.db.lock().unwrap().set_head_at_start(id, head.as_deref()).map_err(e)?;
    }

    let attempt = || -> Result<Value, String> {
        let opening = {
            let db = app.db.lock().unwrap();
            let mut row = db.get_story(id).map_err(e)?.unwrap_or_default();
            if let Some(p) = &prompt {
                row.insert("prompt".into(), p.clone().into());
                row.insert("auto_send".into(), true.into());
            }
            if resuming {
                db.cancel_close(id).map_err(e)?;
            }
            row
        };
        let where_ = (body.get("terminal").and_then(|v| v.as_str()) == Some("system")).then_some("system");
        if where_.is_some() && is_desk(js::s(&story, "terminal_window_id")) {
            let pid = old_session.as_deref().and_then(|s| tick::live_sessions(app).get(s).and_then(|l| l.pid));
            close_terminal(app, js::s(&story, "terminal_window_id"), pid);
            app.db.lock().unwrap().set_terminal_window(id, None).map_err(e)?;
        }
        launch(app, &opening, &session_id, if resuming { "resume" } else { "start" }, &asked, where_)
    };
    let out = match attempt() {
        Ok(out) => out,
        Err(msg) => {
            if !resuming {
                let _ = app.db.lock().unwrap().detach_session(id, old_session.as_deref());
            }
            return send(500, json!({"error": msg}));
        }
    };
    let db = app.db.lock().unwrap();
    let win = out.get("winId").filter(|w| !w.is_null()).map(js::to_string);
    db.set_terminal_window(id, win.as_deref()).map_err(e)?;
    db.set_auto_closed(id, false).map_err(e)?;
    if was_done {
        db.set_completed(id, false).map_err(e)?;
    }
    tick::tick_locked(app, &db);
    let note = mirror_story(app, &db, id);
    // The new session is up: the one it replaced goes, tab and all, unless it is the same window.
    close_leftover_later(app, leftover.filter(|l| l.window.is_none() || l.window != win), &session_id);
    let mut m = spread(Map::new(), &out);
    m.insert("reopened".into(), was_done.into());
    m.insert("restarted".into(), restarted.into());
    m.insert("story".into(), row_or_null(db.get_story(id).map_err(e)?));
    m.insert("session".into(), row_or_null(db.current_session(id).map_err(e)?));
    wrote(Value::Object(m), note)
}

/// `readBody(req).catch(() => ({}))`.
fn body_or_empty(req: &Req) -> Value {
    req.body().unwrap_or_else(|_| Value::Object(Map::new()))
}

/// `POST /api/story/:id/(focus|close|start|resume)`. The database is NOT held.
pub fn story_api(app: &App, req: &Req, id: f64, action: &str) -> Res {
    let story = {
        let db = app.db.lock().unwrap();
        db.get_story_f(id).map_err(e)?
    };
    let Some(story) = story else { return send(404, json!({"error": "Story not found"})) };
    let sid = js::i(&story, "id").unwrap_or(0);
    match action {
        "focus" => {
            let out = focus_window(app, js::s(&story, "terminal_window_id"), &session_name(&story));
            if let Some(h) = out.get("handle").filter(|h| js::truthy(h)) {
                if js::to_string(h) != js::to_string(&js::or_null(&story, "terminal_window_id")) {
                    app.db.lock().unwrap().set_terminal_window(sid, Some(&js::to_string(h))).map_err(e)?;
                }
            }
            if out["ok"] == true {
                return send(200, json!({"ok": true}));
            }
            let alive = js::s(&story, "session_id")
                .filter(|_| js::t(&story, "session_id"))
                .map(|s| tick::live_sessions(app).contains_key(s))
                .unwrap_or(false);
            let mut m = spread(Map::new(), &out);
            let error = if alive { "Its window was closed, but the session is still running.".into() } else { out.get("error").cloned() .unwrap_or(Value::Null) };
            if error.is_null() && !alive && !out.as_object().map(|o| o.contains_key("error")).unwrap_or(false) {
                m.remove("error");
            } else {
                m.insert("error".into(), error);
            }
            m.insert("resumable".into(), js::t(&story, "session_id").into());
            send(200, Value::Object(m))
        }
        "close" => {
            let b = body_or_empty(req);
            if !js::t(&story, "session_id") {
                return send(400, json!({"error": "This story has no session"}));
            }
            if watcher::busy(js::s(&story, "status")) {
                return send(409, json!({"error": "It is working: let it finish"}));
            }
            let out = close_story_session(app, &story);
            let db = app.db.lock().unwrap();
            db.cancel_close(sid).map_err(e)?;
            let downstream = b.as_object().and_then(|o| o.get("downstream")).map(js::truthy).unwrap_or(false);
            let group = if downstream { Some(api::over_downstream(app, &db, sid, true)?) } else { None };
            tick::tick_locked(app, &db);
            let mut m = spread(Map::new(), &out);
            if let Some((done, skipped)) = group {
                m.insert("done".into(), done);
                m.insert("skipped".into(), skipped);
            }
            m.insert("story".into(), row_or_null(db.get_story(sid).map_err(e)?));
            send(200, Value::Object(m))
        }
        "start" | "resume" => {
            let b = body_or_empty(req);
            start_session(app, id, &b, action == "resume", None, None)
        }
        _ => send(404, json!({"error": "No such endpoint"})),
    }
}

/// `/api/backlog/epic/start`, `/api/backlog/epic/:id/start`, `/api/backlog/story/:id/start`,
/// reached with the database NOT held and the backlog on. `None` when the request is not one of
/// these.
pub fn backlog_api(app: &App, req: &Req, seg: &[&str]) -> Option<Res> {
    if req.method != "POST" {
        return None;
    }
    let kind = seg.get(2).copied();
    let second = seg.get(3).copied();
    let third = seg.get(4).copied();
    let id = second.map(js::str_to_number).unwrap_or(f64::NAN);
    let has_id = !id.is_nan() && id != 0.0;
    if kind == Some("epic") && second == Some("start") {
        return Some(epic_start(app, req));
    }
    if kind == Some("epic") && has_id && third == Some("start") {
        return Some(epic_id_start(app, req, id));
    }
    if kind == Some("story") && has_id && third == Some("start") {
        return Some(story_start(app, req, id));
    }
    None
}

/// `POST /api/backlog/epic/start`: a session running `/k0-epic` in a repository, with no row.
fn epic_start(app: &App, req: &Req) -> Res {
    let body = body_obj(&req.body()?, "project_path")?;
    let repo = crate::services::setup::repo_of(app, &app.db.lock().unwrap(), body.get("project_path")).map_err(e)?;
    let Some(repo) = repo else {
        return send(400, json!({"error": "That is not a repository k0 can put a backlog in."}));
    };
    let (prompt, _) = backlog::command_prompt(Some(&Value::from("k0-epic")), None)?;
    let stand_in = obj(vec![
        ("title", format!("New epic in {}", k0_core::projects::project_name(&repo)).into()),
        ("project_path", repo.clone().into()),
        ("prompt", prompt.into()),
        ("auto_send", true.into()),
    ]);
    match launch(app, &stand_in, &random_uuid(), "start", "plan", None) {
        Ok(out) => {
            let mut m = spread(Map::new(), &out);
            m.insert("project_path".into(), repo.into());
            send(200, Value::Object(m))
        }
        Err(msg) => send(500, json!({"error": msg})),
    }
}

/// `POST /api/backlog/epic/:id/start`: a command on a whole epic, `/k0-ultrawork K7`.
fn epic_id_start(app: &App, req: &Req, id: f64) -> Res {
    let raw = req.body()?;
    let epic = app.db.lock().unwrap().get_epic_f(id).map_err(e)?;
    let Some(epic) = epic else { return send(404, json!({"error": "Epic not found"})) };
    let body = body_obj(&raw, "command")?;
    let (prompt, _) = match backlog::command_prompt(body.get("command"), js::s(&epic, "key")) {
        Ok(p) => p,
        Err(msg) => return send(400, json!({"error": msg})),
    };
    let title = format!("{} {}", js::to_string(&js::or_null(&epic, "key")), js::to_string(&js::or_null(&epic, "title")));
    let stand_in = obj(vec![
        ("title", title.into()),
        ("project_path", js::or_null(&epic, "project_path")),
        ("prompt", prompt.clone().into()),
        ("auto_send", true.into()),
    ]);
    let permission = if prompt.starts_with("/k0-ultrawork") || prompt.starts_with("/k0-ultracode") { "bypassPermissions" } else { "plan" };
    match launch(app, &stand_in, &random_uuid(), "start", permission, None) {
        Ok(out) => {
            let db = app.db.lock().unwrap();
            let mut m = spread(Map::new(), &out);
            m.insert("epic".into(), backlog::public_epic(&db, &epic).map_err(e)?);
            send(200, Value::Object(m))
        }
        Err(msg) => send(500, json!({"error": msg})),
    }
}

/// `POST /api/backlog/story/:id/start`: the post-it's button, with an optional command checked
/// against the closed list.
fn story_start(app: &App, req: &Req, id: f64) -> Res {
    let raw = req.body()?;
    let story = app.db.lock().unwrap().get_story_f(id).map_err(e)?;
    let Some(story) = story else { return send(404, json!({"error": "Story not found"})) };
    let body = body_obj(&raw, "command")?;
    let cmd = body.get("command").filter(|v| !v.is_null() && v.as_str() != Some(""));
    let asked = match cmd {
        None => None,
        Some(c) => match backlog::command_prompt(Some(c), js::s(&story, "key")) {
            Ok(p) => Some(p),
            Err(msg) => return send(400, json!({"error": msg})),
        },
    };
    let (prompt, command) = match asked {
        Some((p, n)) => (Some(p), Some(n)),
        None => (None, None),
    };
    start_session(app, id, &raw, false, prompt, command)
}

// ── The knife (web/knife.js) ─────────────────────────────────────────────────

/// `closable(stories, project, {all})`: the terminals of one repository the knife would close —
/// yellow ones only, or with `all` everything that is not working; never one marked always active.
pub fn closable(stories: &[Row], project: &Value, all: bool) -> Vec<Row> {
    stories
        .iter()
        .filter(|s| {
            s.get("project_path").unwrap_or(&Value::Null) == project
                && js::t(s, "session_id")
                && js::t(s, "session_alive")
                && !js::t(s, "completed_at")
                && !js::t(s, "keep_alive")
                && !matches!(js::s(s, "status"), Some("WORKING") | Some("PLANNING"))
                && (all || js::s(s, "status") == Some("IDLE"))
        })
        .cloned()
        .collect()
}

/// `POST /api/projects/close-terminals`: `Close` on every post-it the knife counts, each looked at
/// once more before its window goes.
pub fn close_terminals_api(app: &App, req: &Req) -> Res {
    let b = body_or_empty(req);
    let project = b.get("project_path").cloned().unwrap_or(Value::Null);
    if !js::truthy(&project) {
        return send(400, json!({"error": "Which repository?"}));
    }
    let all = b.get("all").map(js::truthy).unwrap_or(false);
    let list = {
        let db = app.db.lock().unwrap();
        closable(&db.list_stories().map_err(e)?, &project, all)
    };
    let mut closed = vec![];
    let mut skipped = vec![];
    for s in list {
        let sid = js::i(&s, "id").unwrap_or(0);
        let now = app.db.lock().unwrap().get_story(sid).map_err(e)?;
        let entry = |why: Option<&str>| {
            let mut m = obj(vec![("key", js::or_null(&s, "key")), ("title", js::or_null(&s, "title"))]);
            if let Some(w) = why {
                m.insert("why".into(), w.into());
            }
            Value::Object(m)
        };
        let Some(now) = now.filter(|n| js::t(n, "session_alive") && !watcher::busy(js::s(n, "status"))) else {
            skipped.push(entry(Some("it started working")));
            continue;
        };
        close_story_session(app, &now);
        closed.push(entry(None));
    }
    tick::tick_locked(app, &app.db.lock().unwrap());
    send(200, json!({"closed": closed, "skipped": skipped}))
}

/// `POST /api/windows/relayout`: every window back in the middle of the screen there is now.
pub fn relayout_api(app: &App, _req: &Req) -> Res {
    send(200, relayout_windows(app, &window_handles(app)))
}

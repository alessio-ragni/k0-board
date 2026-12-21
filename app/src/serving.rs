//! k0's server, one at a time. At launch K0 Desk looks at k0's port (`K0_PORT`, 4319): with
//! nobody there it starts its own Rust server inside itself (`k0_server::start`), and stops it
//! cleanly on quit; with the old k0 there it
//! starts nothing and works as that k0's client, and the board says so with a Switch beside it.
//!
//! The switch — stopping the old k0's launch agents, waiting for the port, starting ours — is
//! data ([`switch_plan`]) run through a [`Runner`], so it is tested without running anything. It
//! runs only after the person confirms it inside the window.

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::{App, Global};
use k0_mac::cmd::Cmd;

/// k0's port: `K0_PORT`, or 4319.
pub fn port() -> u16 {
    std::env::var("K0_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(4319)
}

/// One answer over HTTP/1.0 on the loopback address.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub code: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or(serde_json::Value::Null)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// Nobody listens on the port.
    Nobody,
    /// Somebody does, and the conversation went wrong.
    Broken(String),
}

/// `method path` on `127.0.0.1:port`, waiting at most `wait` for the answer.
pub fn request(port: u16, method: &str, path: &str, body: Option<&serde_json::Value>, wait: Duration) -> Result<Answer, Trouble> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(400)).map_err(|_| Trouble::Nobody)?;
    let _ = stream.set_read_timeout(Some(wait));
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let head = format!(
        "{method} {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let broken = |e: std::io::Error| Trouble::Broken(e.to_string());
    stream.write_all(head.as_bytes()).map_err(broken)?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(broken)?;
    parse(&raw).ok_or_else(|| Trouble::Broken("an answer that is not HTTP".into()))
}

pub fn get(port: u16, path: &str) -> Result<Answer, Trouble> {
    request(port, "GET", path, None, Duration::from_secs(20))
}

fn parse(raw: &[u8]) -> Option<Answer> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let code = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    Some(Answer { code, headers, body: raw[split + 4..].to_vec() })
}

/// Who answers on k0's port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listener {
    Nobody,
    /// The Rust server: ours, in this program or in another (k0-server, another K0 Desk).
    Rust,
    /// The old k0, in Node.
    OldK0,
    /// Something that is not k0 at all.
    Stranger,
}

/// Reads who it is from an answer to `GET /api/status`. The Rust server says so on every answer,
/// with the `x-k0-engine: rust` header, and in the status itself (`"engine": "rust"`); the old k0
/// says neither.
pub fn classify(answer: &Result<Answer, Trouble>) -> Listener {
    match answer {
        Err(Trouble::Nobody) => Listener::Nobody,
        Err(Trouble::Broken(_)) => Listener::Stranger,
        Ok(a) if a.header("x-k0-engine").is_some_and(|s| s.eq_ignore_ascii_case("rust")) => Listener::Rust,
        Ok(a) if a.code == 200 && a.json().get("engine").and_then(|e| e.as_str()) == Some("rust") => Listener::Rust,
        Ok(a) if a.code == 200 && a.json().get("waiting").is_some() => Listener::OldK0,
        Ok(_) => Listener::Stranger,
    }
}

pub fn probe(port: u16) -> Listener {
    classify(&request(port, "GET", "/api/status", None, Duration::from_secs(3)))
}

/// The server running inside this program. [`Handle::stop`] stops it cleanly — no new request,
/// the watching loop ended, the power mode released, sync and writer jobs stopped — and so does
/// dropping it.
pub struct Handle {
    inner: Option<k0_server::Handle>,
}

impl Handle {
    /// The port it really listens on.
    pub fn port(&self) -> u16 {
        self.inner.as_ref().map_or(0, |h| h.port())
    }

    /// On quit. Idempotent.
    pub fn stop(&mut self) {
        if let Some(h) = self.inner.take() {
            h.shutdown();
        }
    }

    pub fn running(&self) -> bool {
        self.inner.is_some()
    }
}

/// The settings our server starts with: the environment's, the way k0 reads them, on `port`.
pub fn config(port: u16) -> k0_server::Config {
    k0_server::Config { port, ..k0_server::Config::from_env() }
}

/// A server on scratch paths, everything under `dir` (`<dir>/k0`, `<dir>/home`), the cloud off.
pub fn scratch_config(port: u16, dir: &std::path::Path) -> k0_server::Config {
    k0_server::Config { port, ..k0_server::Config::scratch(dir) }
}

/// Whatever carries out the server's effects on the machine: the one `K0_RUNNER` names (the
/// machine itself, or `sandbox`).
pub type ServerRunner = std::sync::Arc<dyn k0_server::services::run::Runner>;

/// The runner the environment asks for.
pub fn server_runner() -> ServerRunner {
    k0_server::services::run::from_env()
}

/// Starts the Rust server in this process, on threads of its own, and checks it answers. The
/// only place that knows how the server is started.
pub fn start_ours(cfg: k0_server::Config) -> Result<Handle, String> {
    start_ours_with(cfg, server_runner())
}

pub fn start_ours_with(cfg: k0_server::Config, runner: ServerRunner) -> Result<Handle, String> {
    let handle = k0_server::start_with(cfg, runner).map_err(|e| e.to_string())?;
    let port = handle.port();
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        if probe(port) == Listener::Rust {
            return Ok(Handle { inner: Some(handle) });
        }
        if Instant::now() > end {
            handle.shutdown();
            return Err(format!("it did not answer on port {port}"));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Where K0 Desk stands with k0's server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerRole {
    /// Still looking.
    Looking,
    /// Ours, inside this program.
    Serving,
    /// Another Rust server already answers (k0-server, another K0 Desk): we are its client.
    ClientOfRust,
    /// The old k0 answers: we are its client until the person switches.
    ClientOfOld,
    /// Something that is not k0 holds the port.
    Blocked,
    /// Ours would not start.
    Failed(String),
}

/// What launch does about a listener: start ours only on a free port.
pub fn decide(listener: Listener) -> ServerRole {
    match listener {
        Listener::Nobody => ServerRole::Serving,
        Listener::Rust => ServerRole::ClientOfRust,
        Listener::OldK0 => ServerRole::ClientOfOld,
        Listener::Stranger => ServerRole::Blocked,
    }
}

/// Looks at the port and, when it is free, starts ours on it.
pub fn launch(cfg: k0_server::Config) -> (ServerRole, Option<Handle>) {
    launch_with(cfg, server_runner())
}

pub fn launch_with(cfg: k0_server::Config, runner: ServerRunner) -> (ServerRole, Option<Handle>) {
    match decide(probe(cfg.port)) {
        // k0 Dev looks at k0's board and never runs one of its own on the same database.
        ServerRole::Serving if crate::dev() => (ServerRole::Failed("open k0 first: k0 Dev shows k0's board, it does not run it".into()), None),
        ServerRole::Serving => match start_ours_with(cfg, runner) {
            Ok(handle) => (ServerRole::Serving, Some(handle)),
            Err(why) => (ServerRole::Failed(why), None),
        },
        other => (other, None),
    }
}

/// The line in the board's top bar for a role: text, the action beside it, and its tooltip.
pub fn notice(role: &ServerRole, port: u16) -> Option<(String, Option<String>, String)> {
    match role {
        ServerRole::ClientOfOld => Some((
            "Running on the old k0".into(),
            Some("Switch".into()),
            "Stop the old k0 and run the board from this one. It asks first.".into(),
        )),
        ServerRole::Blocked => Some((format!("Port {port} is taken by something that is not k0"), None, String::new())),
        ServerRole::Failed(why) => Some((format!("k0's server did not start: {why}"), None, String::new())),
        _ => None,
    }
}

// ── The switch ───────────────────────────────────────────────────────────────

/// The old k0's launch agents: its server and its menu-bar app. Its Dictate agent is not here:
/// registering ours replaces it, because it has the same label.
pub const OLD_AGENTS: [&str; 2] = ["com.k0.server", "com.k0.menubar"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Run(Cmd),
    /// Until nobody listens on the port, or this many seconds.
    WaitFree { port: u16, seconds: u64 },
    StartOurs,
    /// Register k0 Dictate from inside k0.app, which replaces the old k0's agent.
    Dictate,
}

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Step::Run(cmd) => write!(f, "{cmd}"),
            Step::WaitFree { port, seconds } => write!(f, "wait up to {seconds}s for port {port} to be free"),
            Step::StartOurs => write!(f, "start this k0's own server"),
            Step::Dictate => write!(f, "register k0 Dictate from this k0"),
        }
    }
}

/// Everything the switch does, in order. `dictate`: running from the installed bundle with
/// dictation switched on.
pub fn switch_plan(uid: u32, port: u16, dictate: bool) -> Vec<Step> {
    let mut plan: Vec<Step> = OLD_AGENTS
        .iter()
        // Not loaded is not a failure: the wait below is what says whether the port came free.
        .map(|label| Step::Run(Cmd::new("/bin/launchctl", &["bootout", &format!("gui/{uid}/{label}")]).may_fail()))
        .collect();
    plan.push(Step::WaitFree { port, seconds: 15 });
    plan.push(Step::StartOurs);
    if dictate {
        plan.push(Step::Dictate);
    }
    plan
}

/// Whoever carries the plan out: the system, or a test.
pub trait Runner: Send {
    fn run(&mut self, cmd: &Cmd) -> Result<String, String>;
    fn port_free(&mut self, port: u16) -> bool;
    fn pause(&mut self, ms: u64);
    fn start_ours(&mut self) -> Result<Option<Handle>, String>;
    fn dictate(&mut self) -> Result<(), String>;
}

/// Runs the plan, stopping at the first step that fails. Dictate failing does not undo the
/// switch: the server is ours by then, and the reason comes back as `Ok(.., Some(why))`.
pub fn execute(plan: &[Step], runner: &mut dyn Runner) -> Result<(Option<Handle>, Option<String>), String> {
    let mut handle = None;
    let mut warning = None;
    for step in plan {
        match step {
            Step::Run(cmd) => match runner.run(cmd) {
                Ok(_) => {}
                Err(_) if cmd.may_fail => {}
                Err(e) => return Err(e),
            },
            Step::WaitFree { port, seconds } => {
                let mut free = runner.port_free(*port);
                let mut waited = 0;
                while !free && waited < seconds * 1000 {
                    runner.pause(100);
                    waited += 100;
                    free = runner.port_free(*port);
                }
                if !free {
                    return Err(format!(
                        "The old k0 still answers on port {port}. It was not started by its launch agent: quit it by hand, then switch again."
                    ));
                }
            }
            Step::StartOurs => handle = runner.start_ours()?,
            Step::Dictate => warning = runner.dictate().err().map(|why| format!("k0 Dictate: {why}")),
        }
    }
    Ok((handle, warning))
}

/// The real thing: launchctl, the port, our server, Dictate.
pub struct SystemRunner {
    pub cfg: k0_server::Config,
}

impl Runner for SystemRunner {
    fn run(&mut self, cmd: &Cmd) -> Result<String, String> {
        cmd.run()
    }

    fn port_free(&mut self, port: u16) -> bool {
        probe(port) == Listener::Nobody
    }

    fn pause(&mut self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    fn start_ours(&mut self) -> Result<Option<Handle>, String> {
        start_ours(self.cfg.clone()).map(Some)
    }

    fn dictate(&mut self) -> Result<(), String> {
        register_dictate(self.cfg.port, &self.cfg.k0_home, &self.cfg.home)
    }
}

// ── Dictate ──────────────────────────────────────────────────────────────────

/// Registering k0 Dictate is for the installed k0.app that serves the board itself, with
/// dictation on in k0's settings — never for `cargo run`, the tests, or a client of the old k0.
pub fn dictate_wanted(bundled: bool, role: &ServerRole, dictation_on: bool) -> bool {
    bundled && *role == ServerRole::Serving && dictation_on
}

/// `"dictation": true` in k0's `config.json` (only `true`, `"true"`, `"on"` count, as in k0).
pub fn dictation_on(config_json: &str) -> bool {
    let v: serde_json::Value = serde_json::from_str(config_json).unwrap_or_default();
    matches!(&v["dictation"], serde_json::Value::Bool(true)) || matches!(v["dictation"].as_str(), Some("true" | "on"))
}

/// The k0.app this program runs from, if it does.
pub fn bundle() -> Option<PathBuf> {
    k0_mac::dictate::desk_bundle(&std::env::current_exe().ok()?)
}

/// Writes and loads the Dictate launch agent from inside the bundle, when it is not already
/// exactly that. Blocks: call it off the main thread.
pub fn register_dictate(port: u16, k0_home: &std::path::Path, home: &std::path::Path) -> Result<(), String> {
    let desk = bundle().ok_or("k0 is not running from its app")?;
    let agent = k0_mac::dictate::Agent::new(&desk, port, k0_home);
    let on_disk = std::fs::read_to_string(k0_mac::dictate::plist_path(home)).ok();
    if agent.differs_from(on_disk.as_deref()) {
        k0_mac::dictate::register(&agent, home)?;
    }
    Ok(())
}

/// Ties a session to its story, saying what it was opened to do (`k0-plan`), the way k0's
/// buttons start it: `POST /api/backlog/story/:id/attach`. `repo` is the folder the session works
/// in: the story moves to that repository, its key unchanged, and the session it had is closed.
pub fn attach(story: i64, session_id: &str, command: &str, repo: &str) -> Result<(), String> {
    if k0_engine::board::only_looking() {
        return Err(k0_engine::board::ONLY_LOOKING.into());
    }
    let body = serde_json::json!({ "session_id": session_id, "command": command, "repo": repo });
    match request(port(), "POST", &format!("/api/backlog/story/{story}/attach"), Some(&body), Duration::from_secs(15)) {
        Ok(a) if (200..300).contains(&a.code) => Ok(()),
        Ok(a) => Err(a.json()["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("k0 answered {}", a.code))),
        Err(Trouble::Nobody) => Err("k0 is not running on this computer".into()),
        Err(Trouble::Broken(why)) => Err(why),
    }
}

// ── In the app ───────────────────────────────────────────────────────────────

/// Makes the runner for a switch. The tests put one of their own here.
pub type MakeRunner = Box<dyn Fn(k0_server::Config) -> Box<dyn Runner>>;

/// Where the app stands with the server, for the window to draw.
pub struct Serving {
    pub port: u16,
    pub role: ServerRole,
    pub handle: Option<Handle>,
    /// A switch under way, or what went wrong with the last one.
    pub switching: Option<String>,
    pub make_runner: MakeRunner,
}

impl Global for Serving {}

impl Serving {
    pub fn new(port: u16) -> Self {
        Serving {
            port,
            role: ServerRole::Looking,
            handle: None,
            switching: None,
            make_runner: Box::new(|cfg| Box::new(SystemRunner { cfg })),
        }
    }
}

pub fn role(cx: &App) -> ServerRole {
    cx.try_global::<Serving>().map_or(ServerRole::Looking, |s| s.role.clone())
}

/// Looks at the port off the main thread, starts ours when it is free, and tells the window.
/// `cfg` says where ours keeps its files; its port is the one looked at.
pub fn start(cfg: k0_server::Config, cx: &mut App) {
    if !cx.has_global::<Serving>() {
        cx.set_global(Serving::new(cfg.port));
        // However the app ends, ours stops cleanly with it.
        cx.on_app_quit(|cx| {
            stop(cx);
            async {}
        })
        .detach();
    }
    cx.global_mut::<Serving>().port = cfg.port;
    let (settings_file, port, k0_home, home) = (cfg.config.clone(), cfg.port, cfg.k0_home.clone(), cfg.home.clone());
    let looking = cx.background_executor().spawn(async move { launch(cfg) });
    cx.spawn(async move |cx| {
        let (role, handle) = looking.await;
        if matches!(role, ServerRole::Failed(_)) {
            k0_core::journal::note("k0's server did not start", "");
        }
        cx.update(|cx| {
            let s = cx.global_mut::<Serving>();
            s.role = role.clone();
            s.handle = handle;
            crate::desk::server_changed(cx);
        });
        // k0 Dictate, from the installed app that serves the board, with dictation on.
        let on = std::fs::read_to_string(&settings_file).is_ok_and(|t| dictation_on(&t));
        if !crate::dev() && dictate_wanted(bundle().is_some(), &role, on) {
            cx.background_executor()
                .spawn(async move {
                    if let Err(why) = register_dictate(port, &k0_home, &home) {
                        k0_core::journal::note("k0 Dictate did not start", "");
                        eprintln!("k0 Dictate: {why}");
                    }
                })
                .detach();
        }
    })
    .detach();
}

/// The switch, confirmed: off the main thread, then the window is told.
pub fn switch(cfg: k0_server::Config, dictate: bool, cx: &mut App) {
    let Some(s) = cx.try_global::<Serving>() else { return };
    if s.switching.as_deref() == Some(SWITCHING) {
        return;
    }
    let plan = switch_plan(k0_mac::cmd::uid(), cfg.port, dictate);
    let mut runner = (s.make_runner)(cfg);
    cx.global_mut::<Serving>().switching = Some(SWITCHING.into());
    crate::desk::server_changed(cx);
    let going = cx.background_executor().spawn(async move { execute(&plan, runner.as_mut()) });
    cx.spawn(async move |cx| {
        let done = going.await;
        cx.update(|cx| {
            let s = cx.global_mut::<Serving>();
            match done {
                Ok((handle, warning)) => {
                    s.role = ServerRole::Serving;
                    s.handle = handle;
                    s.switching = warning;
                }
                Err(why) => s.switching = Some(why),
            }
            crate::desk::server_changed(cx);
        });
    })
    .detach();
}

pub const SWITCHING: &str = "Switching…";

/// On quit: our server stops with the app.
pub fn stop(cx: &mut App) {
    if cx.has_global::<Serving>()
        && let Some(h) = cx.global_mut::<Serving>().handle.as_mut()
    {
        h.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn answer(code: u16, engine: Option<&str>, body: &str) -> Result<Answer, Trouble> {
        let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
        if let Some(s) = engine {
            headers.push(("X-K0-Engine".into(), s.into()));
        }
        Ok(Answer { code, headers, body: body.as_bytes().to_vec() })
    }

    #[::core::prelude::v1::test]
    fn who_is_on_the_port() {
        assert_eq!(classify(&Err(Trouble::Nobody)), Listener::Nobody);
        assert_eq!(classify(&answer(200, Some("rust"), r#"{"waiting":[]}"#)), Listener::Rust);
        assert_eq!(classify(&answer(503, Some("rust"), "")), Listener::Rust, "the header alone says it");
        assert_eq!(classify(&answer(200, None, r#"{"waiting":[],"engine":"rust"}"#)), Listener::Rust, "the status alone says it");
        assert_eq!(classify(&answer(200, None, r#"{"urgent":null,"waiting":[],"mode":null}"#)), Listener::OldK0);
        assert_eq!(classify(&answer(404, Some("node"), "<html>")), Listener::Stranger);
        // A tiny-http server that is not k0 is not taken for ours.
        let tiny = Ok(Answer { code: 404, headers: vec![("Server".into(), "tiny-http (Rust)".into())], body: vec![] });
        assert_eq!(classify(&tiny), Listener::Stranger);
        assert_eq!(classify(&Err(Trouble::Broken("reset".into()))), Listener::Stranger);
    }

    #[::core::prelude::v1::test]
    fn ours_starts_only_on_a_free_port() {
        assert_eq!(decide(Listener::Nobody), ServerRole::Serving);
        assert_eq!(decide(Listener::OldK0), ServerRole::ClientOfOld);
        assert_eq!(decide(Listener::Rust), ServerRole::ClientOfRust);
        assert_eq!(decide(Listener::Stranger), ServerRole::Blocked);
        assert_eq!(notice(&ServerRole::ClientOfOld, 4319).unwrap().1.as_deref(), Some("Switch"));
        assert!(notice(&ServerRole::Serving, 4319).is_none());
        assert!(notice(&ServerRole::ClientOfRust, 4319).is_none());
        assert!(notice(&ServerRole::Blocked, 4319).unwrap().0.contains("4319"));
    }

    #[::core::prelude::v1::test]
    fn parses_an_answer() {
        let a = parse(b"HTTP/1.1 501 Not Implemented\r\nServer: tiny-http (Rust)\r\ncontent-type: application/json\r\n\r\n{\"error\":\"not yet\"}").unwrap();
        assert_eq!(a.code, 501);
        assert_eq!(a.header("SERVER"), Some("tiny-http (Rust)"));
        assert_eq!(a.json()["error"], "not yet");
        assert!(parse(b"garbage").is_none());
    }

    #[::core::prelude::v1::test]
    fn the_switch_as_data() {
        let plan = switch_plan(501, 4319, false);
        let said: Vec<String> = plan.iter().map(|s| s.to_string()).collect();
        assert_eq!(
            said,
            [
                "/bin/launchctl bootout gui/501/com.k0.server",
                "/bin/launchctl bootout gui/501/com.k0.menubar",
                "wait up to 15s for port 4319 to be free",
                "start this k0's own server",
            ]
        );
        assert!(plan.iter().all(|s| !matches!(s, Step::Run(c) if !c.may_fail)), "bootout of an agent not loaded is fine");
        assert_eq!(switch_plan(501, 4319, true).last(), Some(&Step::Dictate));
    }

    #[derive(Default)]
    struct Fake {
        ran: Arc<Mutex<Vec<String>>>,
        busy_for: u32,
        fail_start: bool,
        fail_dictate: bool,
    }

    impl Runner for Fake {
        fn run(&mut self, cmd: &Cmd) -> Result<String, String> {
            self.ran.lock().unwrap().push(cmd.to_string());
            Err("Boot-out failed: 3: No such process".into())
        }
        fn port_free(&mut self, _: u16) -> bool {
            self.ran.lock().unwrap().push("look".into());
            if self.busy_for == 0 {
                return true;
            }
            self.busy_for -= 1;
            false
        }
        fn pause(&mut self, _: u64) {}
        fn start_ours(&mut self) -> Result<Option<Handle>, String> {
            self.ran.lock().unwrap().push("start".into());
            if self.fail_start { Err("port taken".into()) } else { Ok(None) }
        }
        fn dictate(&mut self) -> Result<(), String> {
            self.ran.lock().unwrap().push("dictate".into());
            if self.fail_dictate { Err("not in the app".into()) } else { Ok(()) }
        }
    }

    #[::core::prelude::v1::test]
    fn the_switch_carried_out() {
        let mut fake = Fake { busy_for: 3, ..Default::default() };
        let (_, warning) = execute(&switch_plan(7, 47001, true), &mut fake).unwrap();
        assert!(warning.is_none());
        let ran = fake.ran.lock().unwrap().clone();
        assert_eq!(ran[..2], ["/bin/launchctl bootout gui/7/com.k0.server", "/bin/launchctl bootout gui/7/com.k0.menubar"]);
        assert_eq!(ran.iter().filter(|r| *r == "look").count(), 4, "it waits for the port: {ran:?}");
        assert_eq!(ran[ran.len() - 2..], ["start", "dictate"]);

        // The old k0 never lets go: nothing of ours starts.
        let mut stuck = Fake { busy_for: u32::MAX, ..Default::default() };
        let why = execute(&switch_plan(7, 47001, false), &mut stuck).err().unwrap();
        assert!(why.contains("still answers"), "{why}");
        assert!(!stuck.ran.lock().unwrap().contains(&"start".to_string()));

        let mut refused = Fake { fail_start: true, ..Default::default() };
        assert_eq!(execute(&switch_plan(7, 47001, false), &mut refused).err().as_deref(), Some("port taken"));

        let mut no_dictate = Fake { fail_dictate: true, ..Default::default() };
        let (_, warning) = execute(&switch_plan(7, 47001, true), &mut no_dictate).unwrap();
        assert_eq!(warning.as_deref(), Some("k0 Dictate: not in the app"));
    }

    #[::core::prelude::v1::test]
    fn dictate_only_from_the_app_that_serves() {
        assert!(dictate_wanted(true, &ServerRole::Serving, true));
        assert!(!dictate_wanted(false, &ServerRole::Serving, true), "not from cargo run or the tests");
        assert!(!dictate_wanted(true, &ServerRole::ClientOfOld, true), "not while the old k0 serves");
        assert!(!dictate_wanted(true, &ServerRole::Serving, false));
        assert!(dictation_on(r#"{"dictation": true}"#));
        assert!(dictation_on(r#"{"dictation": "on"}"#));
        assert!(!dictation_on(r#"{"dictation": false}"#));
        assert!(!dictation_on("not json"));
    }

    fn free_port() -> u16 {
        // The system hands out ports from 49152 up: above the 47000 the tests keep to.
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    #[::core::prelude::v1::test]
    fn ours_answers_on_a_free_port_and_a_taken_one_is_left_alone() {
        let home = std::env::temp_dir().join(format!("k0-serving-{}", std::process::id()));
        let port = free_port();
        assert!(port >= 47000);
        let sandbox: ServerRunner = std::sync::Arc::new(k0_server::services::run::Sandbox);
        let (role, handle) = launch_with(scratch_config(port, &home), sandbox.clone());
        assert_eq!(role, ServerRole::Serving);
        let mut handle = handle.expect("a handle");
        assert!(handle.running());
        assert_eq!(probe(port), Listener::Rust);
        let status = get(port, "/api/status").unwrap();
        assert_eq!(status.code, 200);
        assert!(status.json()["waiting"].is_array());
        assert_eq!(status.header("x-k0-engine"), Some("rust"));
        assert_eq!(handle.port(), port);
        assert!(home.join("k0/config.json").is_file(), "its own settings, in the scratch home");
        // A second look finds ours already there, and starts nothing.
        let (again, none) = launch_with(scratch_config(port, &home), sandbox);
        assert_eq!(again, ServerRole::ClientOfRust);
        assert!(none.is_none());
        handle.stop();
        assert!(!handle.running());
        // A socket being closed can still take a connection and drop it for a moment — slower
        // machines (the release runner) see that as a stranger. Free means free within a while.
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = probe(port);
        while seen != Listener::Nobody && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
            seen = probe(port);
        }
        assert_eq!(seen, Listener::Nobody, "stopped: the port is free again");
        handle.stop();
        let _ = std::fs::remove_dir_all(home);
    }
}

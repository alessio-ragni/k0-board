//! The one seam between k0 and the machine: `platform/shared/run.js`, `child_process`,
//! `process.kill` and `fetch`, behind a single trait.
//!
//! Every external effect the server has — a process run or spawned (git, osascript, pmset, sudo,
//! caffeinate, claude, lsof, ps, Chrome…), a signal sent, an HTTP request — goes through the
//! [`Runner`] the [`App`](crate::App) was opened with. Three of them exist:
//!
//! - [`Real`]: the machine itself.
//! - [`Sandbox`]: what `scripts/contract/sandbox.mjs` does to old k0 — every process behaves like
//!   `/usr/bin/false`, every signal but 0 is dropped, every request is refused, and what was asked
//!   for is written to stderr. `K0_RUNNER=sandbox` selects it; the contract harness runs the Rust
//!   server that way so both programs see the same machine.
//! - [`Fake`]: for tests. Records every call and answers from a script.
//!
//! Reading files (`~/.claude`, a repository, `/proc`-like things) is not an effect and does not go
//! through here; neither does `which`, which only looks at the disk.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// `DEFAULT_TIMEOUT` of run.js.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(5000);

/// A program to run: `execFile(program, args, {cwd, env, timeout, input})`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Added to (or overriding) the server's own environment.
    pub env: Vec<(String, String)>,
    /// Removed from the inherited environment.
    pub env_remove: Vec<String>,
    /// Written to the child's stdin, which is then closed. `None`: stdin is `/dev/null`.
    pub stdin: Option<Vec<u8>>,
    /// `None` is [`DEFAULT_TIMEOUT`]; for `spawn` it is ignored.
    pub timeout: Option<Duration>,
}

impl Cmd {
    pub fn new(program: impl Into<String>) -> Cmd {
        Cmd { program: program.into(), ..Default::default() }
    }
    pub fn arg(mut self, a: impl Into<String>) -> Cmd {
        self.args.push(a.into());
        self
    }
    pub fn args<I, S>(mut self, it: I) -> Cmd
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(it.into_iter().map(Into::into));
        self
    }
    pub fn cwd(mut self, dir: impl AsRef<Path>) -> Cmd {
        self.cwd = Some(dir.as_ref().to_path_buf());
        self
    }
    pub fn env(mut self, k: impl Into<String>, v: impl Into<String>) -> Cmd {
        self.env.push((k.into(), v.into()));
        self
    }
    pub fn env_remove(mut self, k: impl Into<String>) -> Cmd {
        self.env_remove.push(k.into());
        self
    }
    pub fn stdin(mut self, input: impl Into<Vec<u8>>) -> Cmd {
        self.stdin = Some(input.into());
        self
    }
    pub fn timeout(mut self, t: Duration) -> Cmd {
        self.timeout = Some(t);
        self
    }
    /// `program arg arg…`, for logs and for matching in a [`Fake`].
    pub fn line(&self) -> String {
        std::iter::once(self.program.as_str()).chain(self.args.iter().map(String::as_str)).collect::<Vec<_>>().join(" ")
    }
}

/// What a finished run left.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    /// The exit code; `None` when it was killed by a signal, timed out, or never started.
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// Set when the program could not be started or was killed for running too long: the
    /// `err.message` `execFile` would have rejected with (`spawn x ENOENT`, `timed out`).
    pub error: Option<String>,
    /// The command line that ran (`file arg arg`), for `execFile`'s message on failure.
    pub line: String,
}

impl Output {
    /// Exit code 0 and no error: `run()` resolved.
    pub fn ok(&self) -> bool {
        self.error.is_none() && self.code == Some(0)
    }
    /// stdout as text.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
    /// `runQuiet`: stdout when the run succeeded, `""` otherwise.
    pub fn quiet(&self) -> String {
        if self.ok() { self.text() } else { String::new() }
    }
    /// `run`: stdout, or the message `execFile` rejects with.
    pub fn result(&self) -> Result<String, String> {
        if self.ok() {
            return Ok(self.text());
        }
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        if !self.line.is_empty() {
            // `execFile`'s own message: `Command failed: <file> <args>\n<stderr>`.
            return Err(format!("Command failed: {}\n{}", self.line, String::from_utf8_lossy(&self.stderr)));
        }
        let err = String::from_utf8_lossy(&self.stderr).trim().to_string();
        Err(if err.is_empty() {
            format!(
                "Command failed with exit code {}",
                self.code.map(|c| c.to_string()).unwrap_or_else(|| "null".into())
            )
        } else {
            err
        })
    }
    pub fn success(stdout: impl Into<Vec<u8>>) -> Output {
        Output { code: Some(0), stdout: stdout.into(), ..Default::default() }
    }
    pub fn failure(code: i32, stderr: impl Into<Vec<u8>>) -> Output {
        Output { code: Some(code), stderr: stderr.into(), ..Default::default() }
    }
}

/// How a spawned process is left to run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpawnOpts {
    /// Its own process group (`detached: true`): it outlives nobody's terminal and can be
    /// signalled as a group with a negative pid.
    pub detached: bool,
    /// stdout and stderr appended to this file; otherwise discarded unless `capture`.
    pub log: Option<PathBuf>,
    /// stdout and stderr kept, for [`Child::wait`].
    pub capture: bool,
}

/// A process that was spawned and may still be running.
pub trait ChildProc: Send + Sync {
    fn pid(&self) -> u32;
    /// `Some(output)` once it has ended (captured output when asked for); `None` while running.
    fn try_wait(&self) -> Option<Output>;
    /// Blocks until it ends, or until `timeout`: `None` when still running.
    fn wait_timeout(&self, timeout: Duration) -> Option<Output>;
    /// SIGKILL to this process alone.
    fn kill(&self);
}

pub type Child = Arc<dyn ChildProc>;

/// An HTTP request: `fetch(url, {method, headers, body})`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HttpReq {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout: Option<Duration>,
}

impl HttpReq {
    pub fn new(method: &str, url: impl Into<String>) -> HttpReq {
        HttpReq { method: method.into(), url: url.into(), ..Default::default() }
    }
    pub fn header(mut self, k: impl Into<String>, v: impl Into<String>) -> HttpReq {
        self.headers.push((k.into(), v.into()));
        self
    }
    pub fn json(mut self, v: &serde_json::Value) -> HttpReq {
        self.headers.push(("content-type".into(), "application/json".into()));
        self.body = Some(k0_core::js::stringify(v).into_bytes());
        self
    }
    pub fn body(mut self, b: impl Into<Vec<u8>>) -> HttpReq {
        self.body = Some(b.into());
        self
    }
    pub fn timeout(mut self, t: Duration) -> HttpReq {
        self.timeout = Some(t);
        self
    }
}

/// What came back. A 4xx or 5xx is a response like any other, as with `fetch`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HttpResp {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResp {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json(&self) -> Result<serde_json::Value, String> {
        serde_json::from_slice(&self.body).map_err(|e| e.to_string())
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// Signals by number, the way `process.kill` names them.
pub const SIGTERM: i32 = 15;
pub const SIGKILL: i32 = 9;
pub const SIGINT: i32 = 2;
pub const SIGHUP: i32 = 1;

/// The seam. Everything that leaves the process goes through one of these four.
pub trait Runner: Send + Sync {
    /// `execFile`: runs to the end (or the timeout) and hands back what it printed.
    fn run(&self, cmd: &Cmd) -> Output;
    /// `spawn`: starts it and lets it run. `cmd.stdin`, when given, is written and closed.
    fn spawn(&self, cmd: &Cmd, opts: &SpawnOpts) -> Result<Child, String>;
    /// `process.kill(pid, sig)`: `Ok` when delivered, `Err(errno)` otherwise (`ESRCH` = 3,
    /// `EPERM` = 1). A negative pid is a process group. Signal 0 only asks.
    fn signal(&self, pid: i32, sig: i32) -> Result<(), i32>;
    /// `fetch`. `Err` is a request that never got an answer (no network, refused, timed out).
    fn http(&self, req: &HttpReq) -> Result<HttpResp, String>;

    /// `alive(pid)` of run.js: signal 0, and `EPERM` counts as alive.
    fn alive(&self, pid: i64) -> bool {
        if pid <= 0 || pid > i32::MAX as i64 {
            return false;
        }
        match self.signal(pid as i32, 0) {
            Ok(()) => true,
            Err(e) => e == 1,
        }
    }
}

/// `which(name, candidates)`: the known absolute paths first, then `PATH`. Cached like run.js.
pub fn which(name: &str, candidates: &[&str]) -> Option<String> {
    static FOUND: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);
    if let Some(hit) = FOUND.lock().unwrap().get_or_insert_with(HashMap::new).get(name) {
        return hit.clone();
    }
    let mut tried: Vec<PathBuf> = candidates.iter().map(PathBuf::from).collect();
    for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).filter(|d| !d.as_os_str().is_empty()) {
        if cfg!(windows) {
            tried.extend(["exe", "cmd"].map(|ext| dir.join(format!("{name}.{ext}"))));
        } else {
            tried.push(dir.join(name));
        }
    }
    let hit = tried.into_iter().find(|p| is_executable(p)).map(|p| p.to_string_lossy().into_owned());
    // Only what was found is kept: what is missing may be installed while k0 is open.
    if hit.is_some() {
        FOUND.lock().unwrap().get_or_insert_with(HashMap::new).insert(name.to_string(), hit.clone());
    }
    hit
}

/// A file that can be run: with an execute bit on Unix; on Windows, any file (its extension decides).
pub fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        std::fs::metadata(p).map(|m| m.is_file()).unwrap_or(false)
    }
}

/// `need(name, candidates, hint)`.
pub fn need(name: &str, candidates: &[&str], hint: &str) -> Result<String, String> {
    which(name, candidates).ok_or_else(|| {
        format!(
            "k0 needs \"{name}\" but could not find it on this machine.{}",
            if hint.is_empty() { String::new() } else { format!(" {hint}") }
        )
    })
}

// ── Real ─────────────────────────────────────────────────────────────────────

/// The machine itself.
#[derive(Default)]
pub struct Real;

fn command(cmd: &Cmd) -> std::process::Command {
    let mut c = std::process::Command::new(&cmd.program);
    c.args(&cmd.args);
    if let Some(d) = &cmd.cwd {
        c.current_dir(d);
    }
    for k in &cmd.env_remove {
        c.env_remove(k);
    }
    for (k, v) in &cmd.env {
        c.env(k, v);
    }
    // k0 runs git and the rest every few seconds: on Windows each would flash a console.
    k0_engine::launch::quiet(&mut c);
    c
}

/// On a Mac without the developer tools `git` is there, and asks to install them every time it is
/// run. Said to be missing instead, once.
fn no_git(cmd: &Cmd) -> bool {
    Path::new(&cmd.program).file_name().is_some_and(|n| n == "git") && !k0_engine::launch::git_known()
}

fn spawn_error(cmd: &Cmd, e: &std::io::Error) -> String {
    let code = match e.kind() {
        std::io::ErrorKind::NotFound => "ENOENT",
        std::io::ErrorKind::PermissionDenied => "EACCES",
        _ => "EIO",
    };
    format!("spawn {} {code}", cmd.program)
}

struct RealChild {
    pid: u32,
    child: Mutex<Option<std::process::Child>>,
    done: Mutex<Option<Output>>,
    capture: bool,
}

impl RealChild {
    fn collect(&self, status: std::process::ExitStatus, child: &mut std::process::Child) -> Output {
        let mut out = Output { code: status.code(), ..Default::default() };
        if self.capture {
            if let Some(mut s) = child.stdout.take() {
                let _ = s.read_to_end(&mut out.stdout);
            }
            if let Some(mut s) = child.stderr.take() {
                let _ = s.read_to_end(&mut out.stderr);
            }
        }
        out
    }
}

impl ChildProc for RealChild {
    fn pid(&self) -> u32 {
        self.pid
    }
    fn try_wait(&self) -> Option<Output> {
        if let Some(o) = self.done.lock().unwrap().clone() {
            return Some(o);
        }
        let mut guard = self.child.lock().unwrap();
        let child = guard.as_mut()?;
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = self.collect(status, child);
                *self.done.lock().unwrap() = Some(out.clone());
                *guard = None;
                Some(out)
            }
            Ok(None) => None,
            Err(e) => Some(Output { error: Some(e.to_string()), ..Default::default() }),
        }
    }
    fn wait_timeout(&self, timeout: Duration) -> Option<Output> {
        let until = Instant::now() + timeout;
        loop {
            if let Some(o) = self.try_wait() {
                return Some(o);
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn kill(&self) {
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }
}

impl Drop for RealChild {
    /// Nobody is waiting any more: a thread of its own reaps it when it ends, so it never
    /// lingers as a zombie. It is not killed — a dev server outlives the request that started it.
    fn drop(&mut self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            std::thread::spawn(move || {
                let _ = c.wait();
            });
        }
    }
}

impl Runner for Real {
    fn run(&self, cmd: &Cmd) -> Output {
        use std::process::Stdio;
        if no_git(cmd) {
            return Output { error: Some(format!("spawn {} ENOENT", cmd.program)), line: cmd.line(), ..Output::default() };
        }
        let mut c = command(cmd);
        c.stdin(if cmd.stdin.is_some() { Stdio::piped() } else { Stdio::null() });
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = match c.spawn() {
            Ok(ch) => ch,
            Err(e) => return Output { error: Some(spawn_error(cmd, &e)), ..Default::default() },
        };
        if let (Some(input), Some(mut sin)) = (cmd.stdin.clone(), child.stdin.take()) {
            std::thread::spawn(move || {
                let _ = sin.write_all(&input);
            });
        }
        let mut so = child.stdout.take().unwrap();
        let mut se = child.stderr.take().unwrap();
        let t_out = std::thread::spawn(move || {
            let mut b = vec![];
            let _ = so.read_to_end(&mut b);
            b
        });
        let t_err = std::thread::spawn(move || {
            let mut b = vec![];
            let _ = se.read_to_end(&mut b);
            b
        });
        let until = Instant::now() + cmd.timeout.unwrap_or(DEFAULT_TIMEOUT);
        let mut timed_out = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break Some(s),
                Ok(None) if Instant::now() >= until => {
                    let _ = child.kill();
                    timed_out = true;
                    break child.wait().ok();
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => break None,
            }
        };
        let stdout = t_out.join().unwrap_or_default();
        let stderr = t_err.join().unwrap_or_default();
        Output {
            code: if timed_out { None } else { status.and_then(|s| s.code()) },
            stdout,
            stderr,
            error: if timed_out { Some(format!("Command timed out: {}", cmd.line())) } else { None },
            line: cmd.line(),
        }
    }

    fn spawn(&self, cmd: &Cmd, opts: &SpawnOpts) -> Result<Child, String> {
        use std::process::Stdio;
        if no_git(cmd) {
            return Err(format!("spawn {} ENOENT", cmd.program));
        }
        let mut c = command(cmd);
        if opts.detached {
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut c, 0);
            // CREATE_NEW_PROCESS_GROUP: Ctrl+C to k0 does not reach it. The flags are set all together,
            // so CREATE_NO_WINDOW is said again.
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0200);
        }
        c.stdin(if cmd.stdin.is_some() { Stdio::piped() } else { Stdio::null() });
        if let Some(log) = &opts.log {
            let f = std::fs::OpenOptions::new().create(true).append(true).open(log).map_err(|e| e.to_string())?;
            let f2 = f.try_clone().map_err(|e| e.to_string())?;
            c.stdout(f).stderr(f2);
        } else if opts.capture {
            c.stdout(Stdio::piped()).stderr(Stdio::piped());
        } else {
            c.stdout(Stdio::null()).stderr(Stdio::null());
        }
        let mut child = c.spawn().map_err(|e| spawn_error(cmd, &e))?;
        if let (Some(input), Some(mut sin)) = (cmd.stdin.clone(), child.stdin.take()) {
            std::thread::spawn(move || {
                let _ = sin.write_all(&input);
            });
        }
        // Captured pipes are drained as they fill, or a chatty child would block on a full pipe.
        let capture = opts.capture && opts.log.is_none();
        if capture {
            let so = child.stdout.take();
            let se = child.stderr.take();
            let rc = Arc::new(RealChild {
                pid: child.id(),
                child: Mutex::new(Some(child)),
                done: Mutex::new(None),
                capture: false,
            });
            let rc2 = rc.clone();
            std::thread::spawn(move || {
                let read = |p: Option<Box<dyn Read + Send>>| {
                    std::thread::spawn(move || {
                        let mut b = vec![];
                        if let Some(mut s) = p {
                            let _ = s.read_to_end(&mut b);
                        }
                        b
                    })
                };
                let a = read(so.map(|s| Box::new(s) as Box<dyn Read + Send>));
                let b = read(se.map(|s| Box::new(s) as Box<dyn Read + Send>));
                let stdout = a.join().unwrap_or_default();
                let stderr = b.join().unwrap_or_default();
                let code = loop {
                    let status = {
                        let mut g = rc2.child.lock().unwrap();
                        match g.as_mut().map(|c| c.try_wait()) {
                            Some(Ok(Some(s))) => {
                                *g = None;
                                Some(s.code())
                            }
                            Some(Ok(None)) => None,
                            _ => Some(None),
                        }
                    };
                    if let Some(c) = status {
                        break c;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                };
                *rc2.done.lock().unwrap() = Some(Output { code, stdout, stderr, ..Default::default() });
            });
            return Ok(Arc::new(CapturedChild(rc)));
        }
        let rc =
            Arc::new(RealChild { pid: child.id(), child: Mutex::new(None), done: Mutex::new(None), capture: false });
        *rc.child.lock().unwrap() = Some(child);
        Ok(rc)
    }

    fn signal(&self, pid: i32, sig: i32) -> Result<(), i32> {
        #[cfg(unix)]
        {
            // SAFETY: kill(2) with plain integers.
            let r = unsafe { libc::kill(pid, sig) };
            if r == 0 { Ok(()) } else { Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(0)) }
        }
        #[cfg(windows)]
        {
            windows_signal(pid, sig)
        }
    }

    fn http(&self, req: &HttpReq) -> Result<HttpResp, String> {
        let agent = ureq::AgentBuilder::new().timeout(req.timeout.unwrap_or(Duration::from_secs(15))).build();
        let mut r = agent.request(&req.method, &req.url);
        for (k, v) in &req.headers {
            r = r.set(k, v);
        }
        let res = match &req.body {
            Some(b) => r.send_bytes(b),
            None => r.call(),
        };
        let resp = match res {
            Ok(resp) => resp,
            Err(ureq::Error::Status(_, resp)) => resp,
            Err(e) => return Err(e.to_string()),
        };
        let status = resp.status();
        let headers = resp
            .headers_names()
            .into_iter()
            .filter_map(|n| resp.header(&n).map(|v| (n.clone(), v.to_string())))
            .collect();
        let mut body = vec![];
        resp.into_reader().take(64 << 20).read_to_end(&mut body).map_err(|e| e.to_string())?;
        Ok(HttpResp { status, headers, body })
    }
}

/// A spawned child whose output is being captured: it has ended only once the pipes are read.
struct CapturedChild(Arc<RealChild>);

impl ChildProc for CapturedChild {
    fn pid(&self) -> u32 {
        self.0.pid
    }
    fn try_wait(&self) -> Option<Output> {
        self.0.done.lock().unwrap().clone()
    }
    fn wait_timeout(&self, timeout: Duration) -> Option<Output> {
        let until = Instant::now() + timeout;
        loop {
            if let Some(o) = self.try_wait() {
                return Some(o);
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn kill(&self) {
        self.0.kill();
    }
}

// ── Sandbox ──────────────────────────────────────────────────────────────────

/// `scripts/contract/sandbox.mjs`, in Rust: nothing leaves the process.
#[derive(Default)]
pub struct Sandbox;

fn say(what: &str) {
    eprintln!("[sandbox] blocked {what}");
}

struct DeadChild(u32);

impl ChildProc for DeadChild {
    fn pid(&self) -> u32 {
        self.0
    }
    fn try_wait(&self) -> Option<Output> {
        Some(Output::failure(1, vec![]))
    }
    fn wait_timeout(&self, _: Duration) -> Option<Output> {
        self.try_wait()
    }
    fn kill(&self) {}
}

impl Runner for Sandbox {
    fn run(&self, cmd: &Cmd) -> Output {
        say(&format!("execFile {}", cmd.program));
        // What old k0 gets under sandbox.mjs: its program swapped for `/usr/bin/false`.
        Output { line: "/usr/bin/false".into(), ..Output::failure(1, vec![]) }
    }
    fn spawn(&self, cmd: &Cmd, opts: &SpawnOpts) -> Result<Child, String> {
        say(&format!("spawn {}", cmd.program));
        // As sandbox.mjs does: the program becomes `/usr/bin/false`, which starts, has a pid, and
        // ends at once with code 1. Nothing else runs.
        let f = Cmd { program: "/usr/bin/false".into(), args: vec![], cwd: cmd.cwd.clone().filter(|d| d.is_dir()), env: vec![], env_remove: vec![], stdin: None, timeout: None };
        Real.spawn(&f, opts).or_else(|_| Ok(Arc::new(DeadChild(0)) as Child))
    }
    fn signal(&self, pid: i32, sig: i32) -> Result<(), i32> {
        if sig == 0 {
            return Real.signal(pid, 0);
        }
        say(&format!("kill {pid} {sig}"));
        Ok(())
    }
    fn http(&self, req: &HttpReq) -> Result<HttpResp, String> {
        // A k0 Cloud on this same computer, named on purpose by a test: nothing goes out.
        let own = std::env::var("K0_CLOUD_URL").is_ok_and(|u| u.starts_with("http://127.0.0.1:") && req.url.starts_with(&format!("{u}/")));
        if own {
            return Real.http(req);
        }
        say(&format!("fetch {}", req.url));
        Err("network blocked by the contract sandbox".into())
    }
}

// ── Fake ─────────────────────────────────────────────────────────────────────

/// One thing a [`Fake`] was asked to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    Run(Cmd),
    Spawn(Cmd, SpawnOpts),
    Signal(i32, i32),
    Http(HttpReq),
}

impl Call {
    /// The command line of a run or spawn, `""` for the others.
    pub fn line(&self) -> String {
        match self {
            Call::Run(c) | Call::Spawn(c, _) => c.line(),
            _ => String::new(),
        }
    }
}

type RunScript = Box<dyn Fn(&Cmd) -> Option<Output> + Send + Sync>;
type HttpScript = Box<dyn Fn(&HttpReq) -> Option<Result<HttpResp, String>> + Send + Sync>;
type SignalScript = Box<dyn Fn(i32, i32) -> Option<Result<(), i32>> + Send + Sync>;

/// For tests: records every call, and answers from scripts tried newest first. With no script
/// that answers, a run fails like `/usr/bin/false`, a spawn starts a process that has already
/// ended with code 0, a signal finds no such process (`ESRCH`), and a request gets no answer.
#[derive(Default)]
pub struct Fake {
    pub calls: Mutex<Vec<Call>>,
    runs: Mutex<Vec<RunScript>>,
    https: Mutex<Vec<HttpScript>>,
    signals: Mutex<Vec<SignalScript>>,
    next_pid: Mutex<u32>,
}

/// A spawned process in a [`Fake`]: it ends when the test says so, or at once with `output`.
pub struct FakeChild {
    pub pid: u32,
    pub output: Mutex<Option<Output>>,
    pub killed: Mutex<bool>,
}

impl ChildProc for FakeChild {
    fn pid(&self) -> u32 {
        self.pid
    }
    fn try_wait(&self) -> Option<Output> {
        self.output.lock().unwrap().clone()
    }
    fn wait_timeout(&self, t: Duration) -> Option<Output> {
        let until = Instant::now() + t;
        loop {
            if let Some(o) = self.try_wait() {
                return Some(o);
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn kill(&self) {
        *self.killed.lock().unwrap() = true;
        let mut o = self.output.lock().unwrap();
        if o.is_none() {
            *o = Some(Output { code: None, ..Default::default() });
        }
    }
}

impl Fake {
    pub fn new() -> Arc<Fake> {
        Arc::new(Fake { next_pid: Mutex::new(90_000), ..Default::default() })
    }
    /// Answers runs (and spawns: their output is what the process ends with) for which `f`
    /// returns `Some`.
    pub fn on_run(&self, f: impl Fn(&Cmd) -> Option<Output> + Send + Sync + 'static) -> &Self {
        self.runs.lock().unwrap().push(Box::new(f));
        self
    }
    /// Answers every run whose line starts with `prefix` with `out`.
    pub fn answer(&self, prefix: &str, out: Output) -> &Self {
        let p = prefix.to_string();
        self.on_run(move |c| if c.line().starts_with(&p) { Some(out.clone()) } else { None })
    }
    pub fn on_http(&self, f: impl Fn(&HttpReq) -> Option<Result<HttpResp, String>> + Send + Sync + 'static) -> &Self {
        self.https.lock().unwrap().push(Box::new(f));
        self
    }
    pub fn on_signal(&self, f: impl Fn(i32, i32) -> Option<Result<(), i32>> + Send + Sync + 'static) -> &Self {
        self.signals.lock().unwrap().push(Box::new(f));
        self
    }
    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
    /// The command lines run or spawned, in order.
    pub fn lines(&self) -> Vec<String> {
        self.calls().iter().filter(|c| matches!(c, Call::Run(_) | Call::Spawn(..))).map(Call::line).collect()
    }
    pub fn clear(&self) {
        self.calls.lock().unwrap().clear();
    }
    fn scripted(&self, cmd: &Cmd) -> Option<Output> {
        self.runs.lock().unwrap().iter().rev().find_map(|f| f(cmd))
    }
}

impl Runner for Fake {
    fn run(&self, cmd: &Cmd) -> Output {
        self.calls.lock().unwrap().push(Call::Run(cmd.clone()));
        self.scripted(cmd).unwrap_or_else(|| Output::failure(1, vec![]))
    }
    fn spawn(&self, cmd: &Cmd, opts: &SpawnOpts) -> Result<Child, String> {
        self.calls.lock().unwrap().push(Call::Spawn(cmd.clone(), opts.clone()));
        let out = self.scripted(cmd);
        if let Some(Output { error: Some(e), code: None, .. }) = &out {
            if e.starts_with("spawn ") {
                return Err(e.clone());
            }
        }
        let pid = {
            let mut n = self.next_pid.lock().unwrap();
            *n += 1;
            *n
        };
        Ok(Arc::new(FakeChild {
            pid,
            output: Mutex::new(Some(out.unwrap_or_else(|| Output::success(vec![])))),
            killed: Mutex::new(false),
        }))
    }
    fn signal(&self, pid: i32, sig: i32) -> Result<(), i32> {
        self.calls.lock().unwrap().push(Call::Signal(pid, sig));
        self.signals.lock().unwrap().iter().rev().find_map(|f| f(pid, sig)).unwrap_or(Err(3))
    }
    fn http(&self, req: &HttpReq) -> Result<HttpResp, String> {
        self.calls.lock().unwrap().push(Call::Http(req.clone()));
        self.https.lock().unwrap().iter().rev().find_map(|f| f(req)).unwrap_or_else(|| Err("fetch failed".into()))
    }
}

/// The runner `K0_RUNNER` asks for: `sandbox`, or the machine.
pub fn from_env() -> Arc<dyn Runner> {
    match std::env::var("K0_RUNNER").as_deref() {
        Ok("sandbox") => Arc::new(Sandbox),
        _ => Arc::new(Real),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fake_records_and_answers() {
        let f = Fake::new();
        f.answer("git rev-parse", Output::success("abc\n"));
        let o = f.run(&Cmd::new("git").args(["rev-parse", "HEAD"]));
        assert_eq!(o.quiet(), "abc\n");
        assert!(!f.run(&Cmd::new("osascript")).ok());
        assert_eq!(f.lines(), vec!["git rev-parse HEAD", "osascript"]);
        assert!(!f.alive(123));
        assert!(f.http(&HttpReq::new("GET", "https://x")).is_err());
    }

    #[test]
    fn the_real_runner_runs_and_times_out() {
        let o = Real.run(&Cmd::new("/bin/echo").arg("hi"));
        assert_eq!(o.quiet(), "hi\n");
        let o = Real.run(&Cmd::new("/bin/cat").stdin("piped"));
        assert_eq!(o.text(), "piped");
        let o = Real.run(&Cmd::new("/bin/sleep").arg("5").timeout(Duration::from_millis(100)));
        assert!(o.error.is_some() && !o.ok());
        let o = Real.run(&Cmd::new("/no/such/program"));
        assert_eq!(o.error.as_deref(), Some("spawn /no/such/program ENOENT"));
        let c = Real
            .spawn(&Cmd::new("/bin/echo").arg("spawned"), &SpawnOpts { capture: true, ..Default::default() })
            .unwrap();
        let o = c.wait_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(o.text(), "spawned\n");
        assert_eq!(o.code, Some(0));
        assert!(Real.alive(std::process::id() as i64));
    }

    #[test]
    fn the_sandbox_lets_nothing_out() {
        assert!(!Sandbox.run(&Cmd::new("osascript")).ok());
        assert!(Sandbox.http(&HttpReq::new("GET", "https://example.com")).is_err());
        assert_eq!(Sandbox.signal(1, 15), Ok(()));
    }
}

/// `kill(pid, sig)` on Windows, where there are no signals: 0 asks whether the process is there,
/// anything else ends it with its children. `ESRCH` (3) when there is no such process, as on Unix.
#[cfg(windows)]
fn windows_signal(pid: i32, sig: i32) -> Result<(), i32> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let pid = pid.to_string();
    if sig == 0 {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|_| 3)?;
        let listed = String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""));
        return if listed { Ok(()) } else { Err(3) };
    }
    let ok = std::process::Command::new("taskkill")
        .args(["/PID", &pid, "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok { Ok(()) } else { Err(3) }
}

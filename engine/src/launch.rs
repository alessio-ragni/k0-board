//! Finding the `claude` on this machine, and the environment it is started in.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use crate::wire::Mode;

/// What marks a process as running inside a Claude Code session. Passed on, they would make the
/// child behave as a part of that session instead of as one of its own.
const SESSION_MARKS: [&str; 10] = [
    "AI_AGENT",
    "CLAUDECODE",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_SSE_PORT",
    "CLAUDE_EFFORT",
    "CLAUDE_PID",
];

pub fn home() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// Where Claude Code keeps its own files.
pub fn claude_home() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| home().join(".claude"))
}

/// The search path of the person's own shell.
///
/// An application opened from the Finder gets a path with nothing in it but the system, and the
/// tools Claude starts — node, gh, the MCP servers — live elsewhere. Only the path is taken from
/// the shell: anything else in there, an API key above all, could quietly move a session off the
/// subscription and onto paid tokens.
///
/// Asking takes as long as the shell takes to start, which can be seconds, so the last answer is
/// kept in a file and asked for again behind the scenes: a change counts from the next start.
pub fn search_path() -> &'static str {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(|| {
        if cfg!(windows) {
            return std::env::var("PATH").unwrap_or_default();
        }
        let Some(file) = KEPT_IN.get() else { return ask_shell() };
        let keep = move |path: &str| {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(file, path);
        };
        match std::fs::read_to_string(file) {
            Ok(known) if known.contains('/') => {
                std::thread::spawn(move || keep(&ask_shell()));
                known
            }
            _ => {
                let path = ask_shell();
                keep(&path);
                path
            }
        }
    })
}

static KEPT_IN: OnceLock<PathBuf> = OnceLock::new();

/// Where to keep the search path between one start and the next. Once, before anything else.
pub fn keep_search_path_in(file: PathBuf) {
    let _ = KEPT_IN.set(file);
}

fn ask_shell() -> String {
    let own = std::env::var("PATH").unwrap_or_default();
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let out = Command::new(shell)
        .args(["-lic", "printf '__K0__%s__K0__' \"$PATH\""])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    out.ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split("__K0__").nth(1).map(str::to_string))
        .filter(|p| p.contains('/'))
        .unwrap_or(own)
}

/// The installed `claude`, or nothing. `K0_DESK_CLAUDE` is how the tests put another in its place.
pub fn find_claude() -> Option<PathBuf> {
    if let Some(given) = std::env::var_os("K0_DESK_CLAUDE") {
        return Some(PathBuf::from(given));
    }
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let mut places = vec![home().join(".local").join("bin")];
    places.extend(std::env::split_paths(search_path()));
    places.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    places.iter().flat_map(|dir| names.iter().map(move |n| dir.join(n))).find(|p| p.is_file())
}

#[derive(Clone, Debug)]
pub struct Launch {
    pub cwd: PathBuf,
    pub session_id: String,
    pub name: String,
    /// The conversation exists already: reopen it rather than start one under this id.
    pub resume: bool,
    pub mode: Mode,
    /// The model the person picked here, for every start after the pick.
    pub model: Option<String>,
    /// The effort the person picked here, likewise.
    pub effort: Option<String>,
    /// Claude is told how a piece of work ends here (`closing::CLOSING`): the settings' switch.
    pub closing: bool,
}

impl Launch {
    pub fn new(cwd: PathBuf, session_id: String, name: String, resume: bool, mode: Mode) -> Self {
        Launch { cwd, session_id, name, resume, mode, model: None, effort: None, closing: true }
    }

    /// The same flags k0 opens a terminal with, behind the ones that replace the terminal.
    pub fn args(&self) -> Vec<String> {
        let mut args: Vec<&str> = vec![
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--include-partial-messages",
            "--verbose",
            "--permission-prompt-tool",
            "stdio",
            // Keeps "don't ask" within reach of the mode switch without starting there.
            "--allow-dangerously-skip-permissions",
            "--permission-mode",
            self.mode.flag(),
            "--chrome",
        ];
        args.push(if self.resume { "--resume" } else { "--session-id" });
        args.push(&self.session_id);
        if !self.name.is_empty() {
            args.extend(["-n", &self.name]);
        }
        if let Some(model) = &self.model {
            args.extend(["--model", model]);
        }
        if let Some(effort) = &self.effort {
            args.extend(["--effort", effort]);
        }
        if self.closing {
            args.extend(["--append-system-prompt", crate::closing::CLOSING]);
        }
        args.into_iter().map(str::to_string).collect()
    }

    pub fn command(&self, claude: &Path) -> Command {
        let mut cmd = Command::new(claude);
        cmd.args(self.args()).current_dir(&self.cwd);
        cmd.env("PATH", search_path()).env("CLAUDE_CODE_ENABLE_TODO_TOOLS", "1");
        for mark in SESSION_MARKS {
            cmd.env_remove(mark);
        }
        quiet(&mut cmd);
        cmd
    }
}

/// The process that has this conversation open already, if there is one and it is not `own`.
///
/// Two Claudes writing one conversation lose each other's messages, so this is asked before every
/// resume. The files are Claude Code's own list of what is running; one left behind by a crash is
/// told apart by asking whether its process still exists.
pub fn open_elsewhere(session_id: &str, own: Option<u32>) -> Option<u32> {
    std::fs::read_dir(claude_home().join("sessions")).ok()?.flatten().find_map(|file| {
        let text = std::fs::read(file.path()).ok()?;
        let session: serde_json::Value = serde_json::from_slice(&text).ok()?;
        let pid = u32::try_from(session["pid"].as_u64()?).ok()?;
        (session["sessionId"] == session_id && Some(pid) != own && is_alive(pid)).then_some(pid)
    })
}

fn is_alive(pid: u32) -> bool {
    if cfg!(windows) {
        let mut ask = Command::new("tasklist");
        ask.args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"]);
        quiet(&mut ask);
        return ask.output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")));
    }
    Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// On Windows a console program started from a window flashes a console of its own unless told not to.
pub fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

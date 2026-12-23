//! Finding the `claude` on this machine, and the environment it is started in.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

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
    // Mac only, and Linux.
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

/// Where Windows programs k0 needs are installed: looked in even when the `PATH` this program was
/// started with is older than they are.
fn windows_places() -> Vec<PathBuf> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let under = |var: &str, rest: &str| std::env::var_os(var).map(|d| PathBuf::from(d).join(rest));
    [
        Some(home().join(".local").join("bin")),
        under("APPDATA", "npm"),
        under("ProgramFiles", "Git\\cmd"),
        under("LOCALAPPDATA", "Programs\\Git\\cmd"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// On Windows, puts those folders at the end of this program's `PATH`, so that Claude Code or git
/// installed while k0 is open are found without starting it again. First thing in `main`.
pub fn widen_path() {
    if !cfg!(windows) {
        return;
    }
    let now = std::env::var_os("PATH").unwrap_or_default();
    let all: Vec<PathBuf> = std::env::split_paths(&now).chain(windows_places()).collect();
    if let Ok(path) = std::env::join_paths(all) {
        // SAFETY: called before any other thread is started.
        unsafe { std::env::set_var("PATH", path) };
    }
}

/// Whether git can be used. On a Mac `/usr/bin/git` is there even without the developer tools, and
/// only asks to install them; on Windows Claude Code needs the Bash that comes with git, which k0's
/// commands are written for.
pub fn git_here() -> bool {
    let along = |name: &str| std::env::split_paths(search_path()).map(|d| d.join(name)).filter(|p| p.is_file()).collect::<Vec<_>>();
    if cfg!(windows) {
        if std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").is_some_and(|p| Path::new(&p).is_file()) {
            return true;
        }
        let known = windows_places().into_iter().chain([home().join("scoop\\apps\\git\\current\\cmd")]);
        return known
            .chain(along("git.exe").iter().filter_map(|p| p.parent().map(Path::to_path_buf)))
            .filter_map(|cmd| cmd.parent().map(|git| git.join("bin").join("bash.exe")))
            .any(|bash| bash.is_file());
    }
    let found = along("git");
    if !cfg!(target_os = "macos") || found.iter().any(|p| p != Path::new("/usr/bin/git")) {
        return !found.is_empty();
    }
    // Mac only.
    Command::new("/usr/bin/xcode-select").arg("-p").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// [`git_here`], asked again at most every ten seconds while the answer is no. Elsewhere than on a
/// Mac running a git that is not there is harmless, and it is always yes.
pub fn git_known() -> bool {
    static ASKED: Mutex<Option<(std::time::Instant, bool)>> = Mutex::new(None);
    if !cfg!(target_os = "macos") {
        return true;
    }
    let mut asked = ASKED.lock().unwrap();
    match *asked {
        Some((at, here)) if here || at.elapsed().as_secs() < 10 => here,
        _ => {
            let here = git_here();
            *asked = Some((std::time::Instant::now(), here));
            here
        }
    }
}

/// How far the computer's clock is from UTC at `at`, in seconds. For Windows, which has no `date`
/// and no `tm_gmtoff`; elsewhere 0, and whoever asks has a way of its own.
pub fn windows_offset(at: i64) -> i64 {
    #[cfg(windows)]
    {
        unsafe extern "C" {
            fn _localtime64_s(out: *mut [i32; 9], at: *const i64) -> i32;
            fn _mkgmtime64(tm: *mut [i32; 9]) -> i64;
        }
        let mut tm = [0i32; 9];
        // SAFETY: a `struct tm` is nine ints on Windows; both only read and write this one.
        return unsafe { if _localtime64_s(&mut tm, &at) == 0 { _mkgmtime64(&mut tm) - at } else { 0 } };
    }
    #[cfg(not(windows))]
    {
        let _ = at;
        0
    }
}

/// The installed `claude`, or nothing. `K0_DESK_CLAUDE` is how the tests put another in its place.
pub fn find_claude() -> Option<PathBuf> {
    if let Some(given) = std::env::var_os("K0_DESK_CLAUDE") {
        return Some(PathBuf::from(given));
    }
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let mut places = vec![home().join(".local").join("bin")];
    places.extend(windows_places());
    places.extend(std::env::split_paths(search_path()));
    places.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    places.iter().flat_map(|dir| names.iter().map(move |n| dir.join(n))).find(|p| p.is_file()).map(behind_npm)
}

/// The program behind the `claude.cmd` npm puts on the `PATH` of Windows. That file only starts it,
/// and stands in the way: an argument on more than one line cannot be given to a `.cmd`, and ending
/// it leaves Claude running. Anything else is given back as it is, and so is a `.cmd` with no
/// program behind it: npm leaves a few words of text there when its install script did not run.
fn behind_npm(found: PathBuf) -> PathBuf {
    if !is_batch(&found) {
        return found;
    }
    let program = found.with_file_name("node_modules").join("@anthropic-ai").join("claude-code").join("bin").join("claude.exe");
    let mut start = [0u8; 2];
    let real = std::fs::File::open(&program).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut start)).is_ok() && &start == b"MZ";
    if real { program } else { found }
}

fn is_batch(program: &Path) -> bool {
    program.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

/// The same arguments for a `.cmd`, which takes none on more than one line: the text added to the
/// system prompt goes in `file`, and is named instead. Not written, it is left out: a session that
/// starts without it is better than one that does not start.
fn for_batch(args: Vec<String>, file: &Path) -> Vec<String> {
    const TEXT: &str = "--append-system-prompt";
    let mut out = Vec::with_capacity(args.len());
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg != TEXT {
            out.push(arg);
        } else if let Some(text) = args.next()
            && std::fs::write(file, text).is_ok()
        {
            out.extend([format!("{TEXT}-file"), file.to_string_lossy().into_owned()]);
        }
    }
    out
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
        let args = self.args();
        let args = if is_batch(claude) { for_batch(args, &std::env::temp_dir().join("k0-closing.txt")) } else { args };
        cmd.args(args).current_dir(&self.cwd);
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
    // Mac only, and Linux.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn npm(name: &str, program: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("k0-npm-{name}-{}", std::process::id()));
        let bin = dir.join("node_modules/@anthropic-ai/claude-code/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("claude.exe"), program).unwrap();
        std::fs::write(dir.join("claude.cmd"), "").unwrap();
        dir
    }

    #[test]
    fn the_program_is_looked_for_behind_npms_cmd() {
        let dir = npm("real", b"MZ and the rest");
        assert_eq!(behind_npm(dir.join("claude.cmd")), dir.join("node_modules/@anthropic-ai/claude-code/bin/claude.exe"));
        assert_eq!(behind_npm(dir.join("claude.exe")), dir.join("claude.exe"));
        std::fs::remove_dir_all(dir).unwrap();
        // What npm leaves there when its install script did not run is not a program.
        let dir = npm("stub", b"echo \"Error: claude native binary not installed.\" >&2");
        assert_eq!(behind_npm(dir.join("claude.cmd")), dir.join("claude.cmd"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_cmd_is_given_nothing_on_two_lines() {
        let launch = Launch::new("/tmp".into(), "s1".into(), "n".into(), false, Mode::Plan);
        assert!(launch.args().iter().any(|a| a.contains('\n')), "or there is nothing to try here");
        let file = std::env::temp_dir().join(format!("k0-closing-{}.txt", std::process::id()));
        let args = for_batch(launch.args(), &file);
        assert!(!args.iter().any(|a| a.contains('\n')), "{args:?}");
        assert!(args.windows(2).any(|w| w[0] == "--append-system-prompt-file" && Path::new(&w[1]) == file));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), crate::closing::CLOSING);
        assert_eq!(args.len(), launch.args().len(), "and everything else is still there");
        std::fs::remove_file(file).unwrap();
    }

    /// As on the computer of somebody who has Claude Code from npm.
    #[cfg(windows)]
    #[test]
    fn a_cmd_starts_with_the_closing_text() {
        let dir = std::env::temp_dir().join(format!("k0-cmd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cmd = dir.join("claude.cmd");
        std::fs::write(&cmd, "@echo off\r\necho started\r\n").unwrap();
        let launch = Launch::new(dir.clone(), "s1".into(), "n".into(), false, Mode::Plan);
        let out = launch.command(&cmd).output().expect("it starts");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "started");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

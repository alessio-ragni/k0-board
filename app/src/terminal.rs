//! The way back: the same conversation in an ordinary terminal, without k0's help.

use std::path::Path;
use std::process::Command;

pub fn resume(claude: &Path, cwd: &Path, session_id: &str) -> std::io::Result<()> {
    let claude = claude.to_string_lossy();
    let mut cmd;
    if cfg!(windows) {
        cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", "cmd", "/K", &claude, "--resume", session_id]).current_dir(cwd);
        k0_engine::launch::quiet(&mut cmd);
    } else if cfg!(target_os = "macos") {
        let line = format!("cd {} && {} --resume {session_id}", sh(&cwd.to_string_lossy()), sh(&claude));
        let script = format!("tell application \"Terminal\"\nactivate\ndo script {}\nend tell", apple(&line));
        cmd = Command::new("osascript");
        cmd.args(["-e", &script]);
    } else {
        cmd = Command::new("x-terminal-emulator");
        cmd.args(["-e", &claude, "--resume", session_id]).current_dir(cwd);
    }
    cmd.spawn().map(drop)
}

/// Runs `claude <args>` in a terminal window of its own, for what needs a person at a terminal.
pub fn run(claude: &Path, args: &[&str]) -> std::io::Result<()> {
    let program = claude.to_string_lossy();
    let mut cmd;
    if cfg!(windows) {
        cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", "cmd", "/K", &program]).args(args);
        k0_engine::launch::quiet(&mut cmd);
    } else if cfg!(target_os = "macos") {
        let line = std::iter::once(sh(&program)).chain(args.iter().map(|a| sh(a))).collect::<Vec<_>>().join(" ");
        let script = format!("tell application \"Terminal\"\nactivate\ndo script {}\nend tell", apple(&line));
        cmd = Command::new("osascript");
        cmd.args(["-e", &script]);
    } else {
        cmd = Command::new("x-terminal-emulator");
        cmd.arg("-e").arg(&*program).args(args);
    }
    cmd.spawn().map(drop)
}

/// Closes the Terminal window a process was running in, once it has stopped. Found by its tty,
/// the one thing a window and a process both know. Only Terminal, only on a Mac.
pub fn close_window_of(tty: &str) {
    if !cfg!(target_os = "macos") || tty.is_empty() || tty.contains('?') {
        return;
    }
    let tty = if tty.starts_with("/dev/") { tty.to_string() } else { format!("/dev/{tty}") };
    let script = format!(
        "tell application \"Terminal\"\nrepeat with w in windows\nrepeat with t in tabs of w\nif tty of t is {} then\ntry\nclose w saving no\nend try\nend if\nend repeat\nend repeat\nend tell",
        apple(&tty)
    );
    let _ = Command::new("osascript").args(["-e", &script]).output();
}

fn sh(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn apple(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_folder_with_a_quote_in_its_name() {
        assert_eq!(super::sh("/a/it's here"), r"'/a/it'\''s here'");
        assert_eq!(super::apple(r#"say "a\b""#), r#""say \"a\\b\"""#);
    }
}

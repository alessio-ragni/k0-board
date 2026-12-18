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

/// Runs commands from a block of code in a terminal window of its own, in `cwd`: Run, beside a
/// block of commands in a conversation.
pub fn command(cwd: &Path, code: &str) -> std::io::Result<()> {
    let code = script(code);
    let mut cmd;
    if cfg!(windows) {
        cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", "cmd", "/K", &code.replace('\n', " && ")]).current_dir(cwd);
        k0_engine::launch::quiet(&mut cmd);
    } else if cfg!(target_os = "macos") {
        let line = format!("cd {} && {code}", sh(&cwd.to_string_lossy()));
        let script = format!("tell application \"Terminal\"\nactivate\ndo script {}\nend tell", apple(&line));
        cmd = Command::new("osascript");
        cmd.args(["-e", &script]);
    } else {
        cmd = Command::new("x-terminal-emulator");
        cmd.args(["-e", "sh", "-c", &format!("{code}; exec \"${{SHELL:-sh}}\"")]).current_dir(cwd);
    }
    cmd.spawn().map(drop)
}

/// The commands of a block as they are typed: the `$ ` of a console's prompt taken off, empty
/// lines and the block's last newline dropped.
pub fn script(code: &str) -> String {
    code.lines()
        .map(|l| l.strip_prefix("$ ").unwrap_or(l))
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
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

    #[test]
    fn a_block_of_commands_as_typed() {
        assert_eq!(super::script("$ cd app\n$ cargo test\n"), "cd app\ncargo test");
        assert_eq!(super::script("echo ok\n\npwd"), "echo ok\npwd");
        assert_eq!(super::script("echo '$ stays'"), "echo '$ stays'");
    }
}

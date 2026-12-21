//! A command line as data: built and tested anywhere, run only by the app.

use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
    /// A failure here is normal (e.g. `bootout` of a service that is not loaded).
    pub may_fail: bool,
}

impl Cmd {
    pub fn new(program: &str, args: &[&str]) -> Cmd {
        Cmd { program: program.to_owned(), args: args.iter().map(|a| (*a).to_owned()).collect(), may_fail: false }
    }

    pub fn may_fail(mut self) -> Cmd {
        self.may_fail = true;
        self
    }

    /// Runs it and waits. `Ok(stdout)` on exit 0; otherwise the error output.
    pub fn run(&self) -> Result<String, String> {
        let out = Command::new(&self.program)
            .args(&self.args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("{}: {e}", self.program))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(format!("{} {}: {}", self.program, self.args.join(" "), String::from_utf8_lossy(&out.stderr).trim()))
        }
    }
}

impl std::fmt::Display for Cmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.program)?;
        for a in &self.args {
            write!(f, " {a}")?;
        }
        Ok(())
    }
}

/// Runs a list in order: stops at the first failure that is not allowed to fail.
pub fn run_all(cmds: &[Cmd]) -> Result<(), String> {
    for c in cmds {
        match c.run() {
            Ok(_) => {}
            Err(_) if c.may_fail => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The kernel's major version (`uname -r`): 25 is macOS 26. Cheapest honest way to know.
pub fn darwin_major() -> u32 {
    Cmd::new("/usr/bin/uname", &["-r"]).run().ok().and_then(|s| s.trim().split('.').next()?.parse().ok()).unwrap_or(0)
}

/// The macOS major version (`sw_vers -productVersion`).
pub fn macos_major() -> u32 {
    Cmd::new("/usr/bin/sw_vers", &["-productVersion"])
        .run()
        .ok()
        .and_then(|s| s.trim().split('.').next()?.parse().ok())
        .unwrap_or(0)
}

/// The user's id, for launchd's `gui/<uid>` domain.
pub fn uid() -> u32 {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn getuid() -> u32;
        }
        // SAFETY: getuid has no preconditions and cannot fail.
        unsafe { getuid() }
    }
    // No launchd and no Unix user id on Windows.
    #[cfg(not(unix))]
    {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_as_a_command_line() {
        assert_eq!(Cmd::new("/bin/launchctl", &["print", "gui/501/x"]).to_string(), "/bin/launchctl print gui/501/x");
    }

    #[test]
    fn runs_harmless_commands() {
        assert_eq!(Cmd::new("/bin/echo", &["hi"]).run().unwrap(), "hi\n");
        assert!(Cmd::new("/usr/bin/false", &[]).run().is_err());
        assert!(run_all(&[Cmd::new("/usr/bin/false", &[]).may_fail(), Cmd::new("/usr/bin/true", &[])]).is_ok());
        assert!(run_all(&[Cmd::new("/usr/bin/false", &[])]).is_err());
    }
}

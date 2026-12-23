//! One running `claude`, as a pair of pipes.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::launch::Launch;

/// What comes out of a running session.
#[derive(Debug)]
pub enum Incoming {
    Line(Value),
    /// It ended. The text is what it said on the way out, for when it ended badly.
    Closed {
        code: Option<i32>,
        complaint: String,
    },
}

/// How long a session told to finish may take before it is made to.
const GRACE: Duration = Duration::from_secs(6);

pub struct Claude {
    pid: u32,
    lines: Option<Sender<String>>,
    child: Arc<Mutex<Child>>,
}

impl Claude {
    /// Starts it. `on` is called from a thread of its own, once for every line.
    pub fn start(claude: &Path, launch: &Launch, on: impl Fn(Incoming) + Send + 'static) -> std::io::Result<Claude> {
        let mut child =
            launch.command(claude).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let pid = child.id();
        let mut stdin = child.stdin.take().expect("stdin was piped");
        let stdout = child.stdout.take().expect("stdout was piped");
        let mut stderr = child.stderr.take().expect("stderr was piped");
        let child = Arc::new(Mutex::new(child));

        // Writing has a thread of its own so that a full pipe can never hold the window still.
        let (lines, queue) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for line in queue {
                if stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()).is_err() {
                    break;
                }
            }
            // Dropping stdin here is how Claude Code is told there is nothing more to come.
        });

        let complaints = std::thread::spawn(move || {
            let mut last = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(n @ 1..) = stderr.read(&mut chunk) {
                last.extend_from_slice(&chunk[..n]);
                let extra = last.len().saturating_sub(4096);
                last.drain(..extra);
            }
            String::from_utf8_lossy(&last).trim().to_string()
        });

        let ended = child.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::with_capacity(1 << 16, stdout);
            let mut line = Vec::new();
            loop {
                line.clear();
                match reader.read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                // Anything that is not JSON is noise from a hook or a wrapper, never a message.
                if let Ok(value) = serde_json::from_slice::<Value>(&line) {
                    on(Incoming::Line(value));
                }
            }
            let code = loop {
                match ended.lock().unwrap().try_wait() {
                    Ok(Some(status)) => break exit_code(status),
                    Ok(None) => {}
                    Err(_) => break None,
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            on(Incoming::Closed { code, complaint: complaints.join().unwrap_or_default() });
        });

        Ok(Claude { pid, lines: Some(lines), child })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn send(&self, message: &Value) {
        if let Some(lines) = &self.lines {
            let _ = lines.send(format!("{message}\n"));
        }
    }

    /// Lets it finish what it is writing, then go. Closing its input is the polite way and the
    /// one that leaves the conversation whole; the axe is for one that does not answer.
    pub fn finish(&mut self) {
        if self.lines.take().is_none() {
            return;
        }
        let child = self.child.clone();
        std::thread::spawn(move || {
            let deadline = Instant::now() + GRACE;
            while Instant::now() < deadline {
                if !matches!(child.lock().unwrap().try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let mut child = child.lock().unwrap();
            // On Windows ending a program leaves what it started: its servers, or Claude itself when
            // a `.cmd` started it.
            #[cfg(windows)]
            {
                let mut tree = std::process::Command::new("taskkill");
                tree.args(["/PID", &child.id().to_string(), "/T", "/F"]).stdout(Stdio::null()).stderr(Stdio::null());
                let _ = crate::launch::quiet(&mut tree).status();
            }
            let _ = child.kill();
        });
    }
}

/// How it ended. Killed by a signal it has no code of its own: 128 and the signal's number, as a
/// shell says it, so that a kill from outside can be told from an end without a reason.
fn exit_code(status: std::process::ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        status.code().or(status.signal().map(|s| 128 + s))
    }
    #[cfg(not(unix))]
    status.code()
}

impl Drop for Claude {
    fn drop(&mut self) {
        self.finish();
    }
}

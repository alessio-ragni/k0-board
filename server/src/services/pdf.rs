//! `server/pdf.js`: a document printed to PDF by a headless browser.
//!
//! The PDF is made by the browser so the page comes out as it is seen: same layout engine, same
//! print CSS. A headless Chrome is opened on the viewer's page and asked to print it to a file,
//! with `--no-pdf-header-footer` and the margins of the CSS `@page`.
//!
//! Two things learned by trying, which shape the code: Chrome writes the PDF and THEN stays up, so
//! it is stopped as soon as its error channel says `bytes written to file`; and two Chromes on the
//! same profile wait for each other forever, so prints are served one at a time.
//!
//! Chrome is spawned through `app.run` with its output going to a log file next to the PDF, which
//! is read while it runs: that is the error channel Node listened to.
use crate::App;
use crate::services::platform::shell;
use crate::services::run::{Cmd, SpawnOpts};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Past this, something went wrong and nobody is waiting any more.
const TIMEOUT: Duration = Duration::from_millis(30_000);
/// After Chrome exits without having said it was done, how long its last words are waited for.
const GRACE: Duration = Duration::from_millis(200);

/// The queue: one print at a time, so two Chromes never fight over the same profile. A print that
/// goes wrong never breaks it (a poisoned lock is taken anyway).
static QUEUE: Mutex<()> = Mutex::new(());

/// What printing keeps between calls.
#[derive(Default)]
pub struct State {
    /// The browser to print with instead of the one found on the machine: a name the fake runner
    /// answers to, in tests.
    pub browser: Mutex<Option<String>>,
}

/// `browser()`: the browser that prints, or nothing.
pub fn browser(app: &App) -> Option<String> {
    app.svc.pdf.browser.lock().unwrap().clone().or_else(|| shell::find_chrome(app))
}

/// `PROFILE`: a profile of its own under `<k0_home>/cache/chrome`, kept between runs.
pub fn profile(app: &App) -> PathBuf {
    app.cfg.k0_home.join("cache").join("chrome")
}

/// `render(url)`: the page at `url`, printed, as the bytes of a PDF.
pub fn render(app: &App, url: &str) -> Result<Vec<u8>, String> {
    let bin = browser(app).ok_or_else(|| "Install Google Chrome or Chromium to download PDFs".to_string())?;
    render_with(app, &bin, url)
}

/// `render` with the browser given (tests hand it a name the fake runner answers to).
pub fn render_with(app: &App, bin: &str, url: &str) -> Result<Vec<u8>, String> {
    let _turn = QUEUE.lock().unwrap_or_else(|p| p.into_inner());
    once(app, bin, url)
}

/// `--done` the way `DONE` (`/bytes written to file/i`) reads the error channel.
fn done(log: &str) -> bool {
    log.to_lowercase().contains("bytes written to file")
}

/// Where the PDF of one print goes: `<tmp>/k0-<pid>-<now>.pdf`.
fn out_path() -> PathBuf {
    std::env::temp_dir().join(format!("k0-{}-{}.pdf", std::process::id(), k0_core::js::now()))
}

/// The log Chrome's output is written to while it prints.
pub fn log_path(out: &Path) -> PathBuf {
    PathBuf::from(format!("{}.log", out.to_string_lossy()))
}

fn tail(log: &Path) -> String {
    let b = std::fs::read(log).unwrap_or_default();
    let from = b.len().saturating_sub(4000);
    String::from_utf8_lossy(&b[from..]).into_owned()
}

fn once(app: &App, bin: &str, url: &str) -> Result<Vec<u8>, String> {
    let out = out_path();
    let log = log_path(&out);
    let _ = std::fs::create_dir_all(profile(app));
    let cmd = Cmd::new(bin).args([
        "--headless".to_string(),
        "--disable-gpu".into(),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-background-networking".into(),
        "--disable-sync".into(),
        "--disable-extensions".into(),
        // On a Mac Chrome clones itself (~2 GB) at every start, and the clone stays when it is killed,
        // which is how a print ends: without this every PDF left one behind.
        "--disable-features=MacAppCodeSignClone".into(),
        "--no-pdf-header-footer".into(),
        // The document arrives after the page has loaded: without this Chrome prints the blank
        // sheet from before. Chrome runs this clock itself and stops when nothing more is coming.
        "--virtual-time-budget=8000".into(),
        format!("--user-data-dir={}", profile(app).to_string_lossy()),
        format!("--print-to-pdf={}", out.to_string_lossy()),
        url.to_string(),
    ]);
    let cleanup = |child: Option<&crate::services::run::Child>| {
        if let Some(c) = child {
            c.kill();
        }
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&log);
    };
    let child = match app.run.spawn(&cmd, &SpawnOpts { log: Some(log.clone()), ..Default::default() }) {
        Ok(c) => c,
        Err(e) => {
            cleanup(None);
            return Err(format!("The browser did not start: {e}"));
        }
    };
    let started = Instant::now();
    let mut exited: Option<Instant> = None;
    loop {
        if done(&tail(&log)) {
            let read = std::fs::read(&out).map_err(|e| e.to_string());
            cleanup(Some(&child));
            return read;
        }
        if exited.is_none() && child.try_wait().is_some() {
            exited = Some(Instant::now());
        }
        if exited.is_some_and(|t| t.elapsed() >= GRACE) {
            cleanup(Some(&child));
            return Err("The PDF did not come out".into());
        }
        if started.elapsed() >= TIMEOUT {
            cleanup(Some(&child));
            return Err("The PDF took too long".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::run::Output;
    use crate::testing::scratch;

    fn arg<'a>(c: &'a Cmd, prefix: &str) -> Option<&'a str> {
        c.args.iter().find_map(|a| a.strip_prefix(prefix))
    }

    #[test]
    fn a_print_that_says_it_is_done_hands_back_the_pdf() {
        let s = scratch("pdf-ok");
        s.fake.on_run(|c| {
            if c.program != "fake-chrome" {
                return None;
            }
            let out = arg(c, "--print-to-pdf=").unwrap();
            std::fs::write(out, b"%PDF-1.4 fake").unwrap();
            std::fs::write(format!("{out}.log"), "[1:2] 13 bytes written to file /x.pdf\n").unwrap();
            Some(Output::success(""))
        });
        let pdf = render_with(&s.app, "fake-chrome", "http://127.0.0.1:1/files.html?pdf=1").unwrap();
        assert_eq!(pdf, b"%PDF-1.4 fake");
        let calls = s.fake.calls();
        let crate::services::run::Call::Spawn(cmd, opts) = &calls[0] else { panic!("{calls:?}") };
        assert!(cmd.args.contains(&"--headless".to_string()));
        assert!(cmd.args.contains(&"--no-pdf-header-footer".to_string()));
        assert!(cmd.args.contains(&"--disable-features=MacAppCodeSignClone".to_string()));
        assert_eq!(cmd.args.last().unwrap(), "http://127.0.0.1:1/files.html?pdf=1");
        assert_eq!(
            arg(cmd, "--user-data-dir=").unwrap(),
            s.dir.join("k0/cache/chrome").to_string_lossy()
        );
        assert!(opts.log.is_some());
        let out = arg(cmd, "--print-to-pdf=").unwrap();
        assert!(!Path::new(out).exists(), "the PDF left behind is removed");
        assert!(!log_path(Path::new(out)).exists());
    }

    #[test]
    fn a_browser_that_exits_without_a_pdf_says_so() {
        let s = scratch("pdf-exit");
        let e = render_with(&s.app, "fake-chrome", "http://x/").unwrap_err();
        assert_eq!(e, "The PDF did not come out");
    }

    #[test]
    fn a_browser_that_will_not_start_says_so() {
        let s = scratch("pdf-nostart");
        s.fake.answer("fake-chrome", Output { error: Some("spawn fake-chrome ENOENT".into()), ..Default::default() });
        let e = render_with(&s.app, "fake-chrome", "http://x/").unwrap_err();
        assert_eq!(e, "The browser did not start: spawn fake-chrome ENOENT");
    }
}

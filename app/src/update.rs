//! k0 updating itself.
//!
//! Once at start and every hour after, the latest release of the repository the code lives in is
//! asked for (GitHub's API, no sign-in: the repository is public). A version newer than this one
//! is downloaded into `<k0's folder>/updates/`, unpacked, and checked: it has to be a bundle
//! whose signature verifies. Then the bar says *Update ready* with **Restart** and **Force
//! restart**.
//!
//! Restart writes down the open tabs, waits until no session is working, puts the running bundle
//! aside in `updates/previous/`, moves the new one to where the running one was — under the
//! running one's name, `~/Applications/k0.app` when installed by `scripts/mac-app.sh` — starts it,
//! and quits. The new one reopens every tab, each conversation resumed. Force restart does not wait.
//!
//! On Windows a release is its installer, `k0-<version>-windows-setup.exe`, and what is checked is
//! that it is the very file GitHub published, by the SHA-256 GitHub gives with it. Restart starts it
//! with nothing to see (`/UPDATE`, `scripts/windows/k0.iss`) and quits: the installer waits for this
//! k0 to be gone, puts the new one in its place and starts it — or the old one, when it could not.
//!
//! Everything that touches the network, a process or the signature goes through [`Effects`], so
//! the tests run it against a release server on the loopback address and a scratch app path.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::*;
use serde_json::Value;

use crate::memory::{self, Remembered};

/// Where releases are looked for: `owner/repo`, the public repository that has the downloads and no
/// code. The code is in a private one, `alessio-ragni/k0-board`, where k0 up to 1.4.0 looks.
pub const UPDATE_REPO: &str = "alessio-ragni/k0-releases";
/// How often, after the first look at start.
pub const EVERY: Duration = Duration::from_secs(60 * 60);
/// This build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The repository to look in: `K0_UPDATE_REPO`, or [`UPDATE_REPO`].
pub fn repo() -> String {
    std::env::var("K0_UPDATE_REPO").ok().filter(|r| r.contains('/')).unwrap_or_else(|| UPDATE_REPO.into())
}

/// GitHub's API, or a stand-in for it (`K0_UPDATE_API`, for the tests).
pub fn api() -> String {
    std::env::var("K0_UPDATE_API").ok().filter(|a| !a.is_empty()).unwrap_or_else(|| "https://api.github.com".into())
}

/// Which of a release's files is this computer's, and how it is put in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
}

impl Platform {
    pub const HERE: Platform = if cfg!(windows) { Platform::Windows } else { Platform::Mac };
}

/// A release that can be installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// Where its file is: the Mac app's zip, or the installer for Windows.
    pub url: String,
    /// What GitHub says the file's SHA-256 is.
    pub sha256: Option<String>,
}

/// What an answer from the network was.
#[derive(Debug, PartialEq, Eq)]
pub enum Fetched {
    Body(Vec<u8>),
    /// Asked too often: said nothing about, tried again at the next hour.
    RateLimited,
    Failed(String),
}

/// The effects on the machine, in one place the tests can stand in for.
pub trait Effects: Send + Sync {
    fn get(&self, url: &str) -> Fetched;
    /// Unpacks a zip into a folder.
    fn unzip(&self, zip: &Path, into: &Path) -> Result<(), String>;
    /// The bundle's signature, checked deeply and strictly.
    fn verify(&self, bundle: &Path) -> Result<(), String>;
    /// Starts the app at `bundle`, as a new instance, with these arguments.
    fn launch(&self, bundle: &Path, args: &[&str]) -> Result<(), String>;
    /// Signs the bundle with this Mac's own certificate, when there is one: true when it did.
    fn sign_locally(&self, _bundle: &Path) -> Result<bool, String> {
        Ok(false)
    }
    /// The computer the release is for.
    fn platform(&self) -> Platform {
        Platform::HERE
    }
    /// Starts the installer for Windows, which goes on by itself once this k0 is gone.
    fn install(&self, _setup: &Path) -> Result<(), String> {
        Err("there is no installer here".into())
    }
    /// Whether the bundle carries the Developer ID signature k0's releases have.
    fn signed_for_everybody(&self, _bundle: &Path) -> bool {
        false
    }
    /// Has macOS ask again for k0 Dictate's permissions, when the bundle about to take the running
    /// one's place is signed by somebody else: it would show them on and refuse them.
    fn permissions_follow(&self, _running: &Path, _fresh: &Path) {}
}

/// What a bundle goes through before it takes the running one's place: it has to verify as it
/// came. Signed with the Developer ID certificate, as releases are, it stays as it is. Otherwise —
/// a release from before, a build of this Mac — it is signed with this Mac's certificate, or k0
/// Dictate would lose its Microphone and Accessibility grants, and has to verify again. A
/// signature that cannot be made leaves the release as it came: k0 updates all the same, and the
/// answer says Dictate needs a rebuild.
pub fn prepare(fx: &dyn Effects, bundle: &Path) -> Result<Option<String>, String> {
    fx.verify(bundle)?;
    if fx.signed_for_everybody(bundle) {
        return Ok(None);
    }
    match fx.sign_locally(bundle) {
        Ok(_) => {
            fx.verify(bundle)?;
            Ok(None)
        }
        Err(why) => Ok(Some(format!("k0 Dictate keeps its permissions only after `scripts/mac-app.sh --install`: {why}"))),
    }
}

/// The machine itself.
pub struct Machine;

impl Effects for Machine {
    fn get(&self, url: &str) -> Fetched {
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(120)).build();
        let asked = agent
            .get(url)
            .set("User-Agent", &format!("k0/{VERSION}"))
            .set("Accept", "application/vnd.github+json, application/octet-stream")
            .call();
        match asked {
            Ok(answer) => {
                let mut body = Vec::new();
                match answer.into_reader().take(400 * 1024 * 1024).read_to_end(&mut body) {
                    Ok(_) => Fetched::Body(body),
                    Err(e) => Fetched::Failed(e.to_string()),
                }
            }
            Err(ureq::Error::Status(code, answer)) => {
                let out = answer.header("x-ratelimit-remaining") == Some("0");
                if code == 429 || (code == 403 && out) { Fetched::RateLimited } else { Fetched::Failed(format!("HTTP {code}")) }
            }
            Err(e) => Fetched::Failed(e.to_string()),
        }
    }

    fn unzip(&self, zip: &Path, into: &Path) -> Result<(), String> {
        run("/usr/bin/ditto", &["-x".as_ref(), "-k".as_ref(), zip.as_os_str(), into.as_os_str()])
    }

    fn verify(&self, bundle: &Path) -> Result<(), String> {
        run("/usr/bin/codesign", &["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), bundle.as_os_str()])
    }

    fn sign_locally(&self, bundle: &Path) -> Result<bool, String> {
        let home = k0_engine::launch::home();
        let k0_home = k0_mac::dictate::k0_home(std::env::var("K0_HOME").ok().as_deref(), &home);
        k0_mac::dictate::sign_locally(bundle, &k0_home)
    }

    fn signed_for_everybody(&self, bundle: &Path) -> bool {
        k0_mac::dictate::check_release_signature(bundle).run().is_ok()
    }

    fn permissions_follow(&self, running: &Path, fresh: &Path) {
        use k0_mac::dictate::{forget_permissions, grants_are_lost, helper_requirement};
        if grants_are_lost(helper_requirement(running).as_deref(), helper_requirement(fresh).as_deref()) {
            forget_permissions();
        }
    }

    fn launch(&self, bundle: &Path, args: &[&str]) -> Result<(), String> {
        let mut all: Vec<&std::ffi::OsStr> = vec!["-n".as_ref(), bundle.as_os_str(), "--args".as_ref()];
        all.extend(args.iter().map(|a| std::ffi::OsStr::new(*a)));
        run("/usr/bin/open", &all)
    }

    fn install(&self, setup: &Path) -> Result<(), String> {
        let mut log = std::ffi::OsString::from("/LOG=");
        log.push(folder().join("install.log"));
        let mut cmd = std::process::Command::new(setup);
        k0_engine::launch::quiet(&mut cmd).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE"]).arg(log);
        cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

fn run(program: &str, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    // Mac only.
    let out = std::process::Command::new(program).args(args).output().map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// The latest release in GitHub's answer, if it carries the file for this computer. On Windows the
/// SHA-256 has to be there too: it is all there is to check the installer by.
pub fn read_release(answer: &Value, on: Platform) -> Option<Release> {
    if answer["draft"] == true || answer["prerelease"] == true {
        return None;
    }
    let version = answer["tag_name"].as_str()?.trim_start_matches('v').to_string();
    answer["assets"].as_array()?.iter().find_map(|a| {
        let name = a["name"].as_str()?;
        let ours = match on {
            Platform::Mac => mac_zip(name),
            Platform::Windows => name == windows_setup(&version),
        };
        let url = a["browser_download_url"].as_str().filter(|_| ours)?.to_string();
        let sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(str::to_lowercase);
        (on == Platform::Mac || sha256.is_some()).then(|| Release { version: version.clone(), url, sha256 })
    })
}

/// The name of the installer for Windows in a release.
pub fn windows_setup(version: &str) -> String {
    format!("k0-{version}-windows-setup.exe")
}

/// The name of the Mac app's zip in a release: `k0-<version>-macos.zip`, or
/// `K0-Desk-<version>-macos.zip` from when the app was called K0 Desk.
pub fn mac_zip(name: &str) -> bool {
    (name.starts_with("k0-") || name.starts_with("K0-Desk-")) && name.ends_with("-macos.zip")
}

/// `a` is a later version than `b`.
pub fn newer(a: &str, b: &str) -> bool {
    k0_server::services::update::compare_versions(a, b) > 0
}

/// Where updates are kept: `<k0's folder>/updates`.
pub fn folder() -> PathBuf {
    memory::folder().join("updates")
}

/// Where `scripts/mac-app.sh --install` leaves a build while k0 runs: `local/k0.app`, with a
/// `stamp` beside it that changes with every build.
pub fn local() -> PathBuf {
    folder().join("local")
}

/// A build left in `dir` whose stamp is not `seen`: the bundle and its stamp.
pub fn staged(dir: &Path, seen: Option<&str>) -> Option<(PathBuf, String)> {
    let stamp = std::fs::read_to_string(dir.join("stamp")).ok()?.trim().to_string();
    if stamp.is_empty() || seen == Some(stamp.as_str()) {
        return None;
    }
    Some((bundle_in(dir)?, stamp))
}

/// The version a bundle says it is, from its `Info.plist`.
pub fn version_of(bundle: &Path) -> Option<String> {
    let plist = std::fs::read_to_string(bundle.join("Contents/Info.plist")).ok()?;
    let (_, after) = plist.split_once("<key>CFBundleShortVersionString</key>")?;
    let (_, value) = after.split_once("<string>")?;
    let (version, _) = value.split_once("</string>")?;
    Some(version.trim().to_string()).filter(|v| !v.is_empty())
}

/// How often a build left by hand is looked for.
pub const LOCAL_EVERY: Duration = Duration::from_secs(10);

/// Where the version before the last update is kept.
pub fn previous() -> PathBuf {
    folder().join("previous")
}

/// The bundle the running program is in, if it is in one. On Windows, the program itself when the
/// installer put it there: its uninstaller is beside it.
pub fn running_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if cfg!(windows) {
        return exe.with_file_name("unins000.exe").is_file().then_some(exe);
    }
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

/// What the updater knows.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Not asked yet, or nothing newer than this one.
    Current,
    /// A newer one is on its way down.
    Fetching(String),
    /// Downloaded and checked: a restart away.
    Ready { version: String, bundle: PathBuf },
    /// Restart pressed: waiting for this many sessions to finish their turn.
    Waiting { version: String, bundle: PathBuf, busy: usize },
    /// Something went wrong; tried again at the next hour.
    Failed(String),
    /// Something to say once, after a restart: shown until put away.
    /// Update pressed with sessions at work: wait for them, or go now.
    Asking { version: String, bundle: PathBuf, busy: usize },
    Note(String),
}

/// Looks once: the latest release, and — when it is newer than `current` — the bundle,
/// downloaded into `updates`, unpacked and checked.
pub fn look(fx: &dyn Effects, api: &str, repo: &str, current: &str, updates: &Path) -> State {
    let url = format!("{}/repos/{repo}/releases/latest", api.trim_end_matches('/'));
    let body = match fx.get(&url) {
        Fetched::Body(body) => body,
        Fetched::RateLimited => return State::Current,
        Fetched::Failed(why) => return State::Failed(why),
    };
    let Some(release) = serde_json::from_slice::<Value>(&body).ok().as_ref().and_then(|a| read_release(a, fx.platform())) else {
        return State::Current;
    };
    if !newer(&release.version, current) {
        return State::Current;
    }
    match fetch(fx, &release, updates) {
        Ok(bundle) => State::Ready { version: release.version, bundle },
        Err(why) => State::Failed(why),
    }
}

/// The release's bundle, in `updates/<version>/`: downloaded once, checked every time.
pub fn fetch(fx: &dyn Effects, release: &Release, updates: &Path) -> Result<PathBuf, String> {
    if fx.platform() == Platform::Windows {
        return fetch_setup(fx, release, updates);
    }
    let home = updates.join(&release.version);
    if let Some(bundle) = bundle_in(&home)
        && fx.verify(&bundle).is_ok()
    {
        return Ok(bundle);
    }
    let body = download(fx, release)?;
    let unpacking = updates.join(format!("{}.unpacking", release.version));
    let _ = std::fs::remove_dir_all(&unpacking);
    std::fs::create_dir_all(&unpacking).map_err(|e| e.to_string())?;
    let zip = updates.join(format!("k0-{}-macos.zip", release.version));
    std::fs::write(&zip, &body).map_err(|e| e.to_string())?;
    let unpacked = fx.unzip(&zip, &unpacking);
    let _ = std::fs::remove_file(&zip);
    unpacked?;
    let bundle = bundle_in(&unpacking).ok_or("the download holds no app")?;
    if let Err(why) = fx.verify(&bundle) {
        let _ = std::fs::remove_dir_all(&unpacking);
        return Err(format!("the download does not verify: {why}"));
    }
    let _ = std::fs::remove_dir_all(&home);
    std::fs::rename(&unpacking, &home).map_err(|e| e.to_string())?;
    bundle_in(&home).ok_or_else(|| "the app went missing".into())
}

fn download(fx: &dyn Effects, release: &Release) -> Result<Vec<u8>, String> {
    match fx.get(&release.url) {
        Fetched::Body(body) => Ok(body),
        Fetched::RateLimited => Err("GitHub asks to wait before downloading again".into()),
        Fetched::Failed(why) => Err(why),
    }
}

// ── The installer for Windows ───────────────────────────────────────────────

/// The release's installer, in `updates/<version>/` with its SHA-256 beside it: downloaded once,
/// checked every time.
fn fetch_setup(fx: &dyn Effects, release: &Release, updates: &Path) -> Result<PathBuf, String> {
    let wanted = release.sha256.as_deref().ok_or("GitHub does not say what the download should be")?;
    let home = updates.join(&release.version);
    let setup = home.join(windows_setup(&release.version));
    if std::fs::read(&setup).is_ok_and(|b| sha256(&b) == wanted) && check_setup(&setup).is_ok() {
        return Ok(setup);
    }
    let body = download(fx, release)?;
    let _ = std::fs::remove_dir_all(&home);
    if sha256(&body) != wanted {
        return Err("the download does not verify: it is not the file that was published".into());
    }
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    std::fs::write(&setup, &body).map_err(|e| e.to_string())?;
    std::fs::write(setup.with_extension("sha256"), wanted).map_err(|e| e.to_string())?;
    Ok(setup)
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The installer is still the one that was downloaded.
fn check_setup(setup: &Path) -> Result<(), String> {
    let wanted = std::fs::read_to_string(setup.with_extension("sha256")).map_err(|e| e.to_string())?;
    let found = std::fs::read(setup).map_err(|e| e.to_string())?;
    if sha256(&found) == wanted.trim() { Ok(()) } else { Err("it changed after the download".into()) }
}

/// Where the version being installed is written, for the k0 that starts next to compare with its own.
fn expected(updates: &Path) -> PathBuf {
    updates.join("expected")
}

/// Hands over to the installer: checked once more, the running program kept in `previous/`, the
/// version written down. After this k0 has to quit. When it fails nothing has changed.
fn hand_over(fx: &dyn Effects, app: &Path, setup: &Path, version: &str, updates: &Path) -> Result<(), String> {
    check_setup(setup).map_err(|why| format!("the update does not verify: {why}"))?;
    let previous = updates.join("previous");
    std::fs::create_dir_all(&previous).map_err(|e| e.to_string())?;
    std::fs::copy(app, previous.join(app.file_name().ok_or("the app has no name")?)).map_err(|e| e.to_string())?;
    std::fs::write(expected(updates), version).map_err(|e| e.to_string())?;
    fx.install(setup).inspect_err(|_| {
        let _ = std::fs::remove_file(expected(updates));
    })
}

/// What to say, once, when the installer started this k0 again without having brought the new one.
fn not_installed(updates: &Path, current: &str) -> Option<String> {
    let wanted = std::fs::read_to_string(expected(updates)).ok()?;
    let _ = std::fs::remove_file(expected(updates));
    let wanted = wanted.trim();
    newer(wanted, current).then(|| format!("k0 {wanted} could not be installed: this is still k0 {current}."))
}

/// The installers of versions this k0 already is, or is past, go.
fn tidy(updates: &Path, current: &str) {
    for dir in std::fs::read_dir(updates).into_iter().flatten().flatten().map(|e| e.path()) {
        let version = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        if dir.join(windows_setup(&version)).is_file() && !newer(&version, current) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn bundle_in(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "app") && p.is_dir())
}

/// The swap: the running bundle goes to `previous/`, the new one to where it was. Put back as it
/// was if the second half fails.
pub fn swap(running: &Path, fresh: &Path, previous: &Path) -> Result<(), String> {
    let name = running.file_name().ok_or("the app has no name")?;
    let kept = previous.join(name);
    let _ = std::fs::remove_dir_all(&kept);
    std::fs::create_dir_all(previous).map_err(|e| e.to_string())?;
    move_dir(running, &kept)?;
    if let Err(why) = move_dir(fresh, running) {
        let _ = move_dir(&kept, running);
        return Err(why);
    }
    Ok(())
}

/// A rename, or — between two disks — a copy and a removal.
fn move_dir(from: &Path, to: &Path) -> Result<(), String> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    run("/usr/bin/ditto", &[from.as_os_str(), to.as_os_str()])?;
    std::fs::remove_dir_all(from).map_err(|e| e.to_string())
}

// ── The tabs across a restart ───────────────────────────────────────────────

fn tabs_file() -> PathBuf {
    folder().join("tabs.json")
}

/// The open tabs, written down before a restart.
pub fn keep_tabs(tabs: &[Remembered]) -> std::io::Result<()> {
    let rows: Vec<Value> = tabs.iter().map(Remembered::written).collect();
    std::fs::create_dir_all(folder())?;
    std::fs::write(tabs_file(), Value::Array(rows).to_string())
}

/// The tabs written down before the restart, read once: the file goes.
pub fn take_tabs() -> Vec<Remembered> {
    let file = tabs_file();
    let read = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let _ = std::fs::remove_file(&file);
    read.iter()
        .flat_map(|v| v.as_array().into_iter().flatten())
        .map(Remembered::read)
        .filter(|r| !r.session_id.is_empty())
        .collect()
}

/// The argument a restarted k0 is started with: it reopens the tabs written down.
pub const RESTORE: &str = "--restore-tabs";

// ── In the app ──────────────────────────────────────────────────────────────

/// The updater in the app: what it knows, what it works with.
pub struct Updating {
    pub state: State,
    pub fx: Arc<dyn Effects>,
    /// The bundle to replace: the running one, or a scratch one in the tests.
    pub app: Option<PathBuf>,
    /// What quitting is: the app's own quit, or a stand-in in the tests.
    pub quit: fn(&mut App),
    /// The restarts asked for, the forced ones counted apart: for the tests.
    pub restarted: usize,
}

impl Global for Updating {}

fn ensure(cx: &mut App) {
    if !cx.has_global::<Updating>() {
        cx.set_global(Updating { state: State::Current, fx: Arc::new(Machine), app: running_bundle(), quit: quit_for_good, restarted: 0 });
    }
}

fn quit_for_good(cx: &mut App) {
    crate::serving::stop(cx);
    cx.quit();
}

/// What the updater knows now.
pub fn state(cx: &App) -> State {
    cx.try_global::<Updating>().map_or(State::Current, |u| u.state.clone())
}

/// Says what the updater knows, to the bar and to the server.
pub fn set(state: State, cx: &mut App) {
    ensure(cx);
    if let State::Failed(_) = &state {
        k0_core::journal::note("The update did not go through", "");
    }
    let (latest, ready) = match &state {
        State::Ready { version, .. } | State::Waiting { version, .. } | State::Asking { version, .. } => (Some(version.clone()), true),
        State::Fetching(version) => (Some(version.clone()), false),
        _ => (None, false),
    };
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    k0_server::services::update::tell(latest.as_deref(), ready, at);
    let menu_changes = matches!(state, State::Ready { .. }) != matches!(cx.global::<Updating>().state, State::Ready { .. });
    cx.global_mut::<Updating>().state = state;
    if menu_changes {
        crate::desk::set_menus(cx);
    }
    cx.refresh_windows();
}

/// For the tests: another machine, another app path, another quit.
pub fn stand_in(fx: Arc<dyn Effects>, app: Option<PathBuf>, quit: fn(&mut App), cx: &mut App) {
    ensure(cx);
    let u = cx.global_mut::<Updating>();
    u.fx = fx;
    u.app = app;
    u.quit = quit;
}

/// Looks now, and every hour after, for as long as the app runs.
pub fn start(cx: &mut App) {
    ensure(cx);
    // Off on request, and for a k0 not running from a bundle (`cargo run`): it has nothing
    // to replace.
    // k0 Dev is updated by hand, with `scripts/mac-app.sh --dev`.
    if crate::dev() || std::env::var_os("K0_UPDATE_OFF").is_some() || cx.global::<Updating>().app.is_none() {
        return;
    }
    // What the restart before this one had to say, said once.
    let note = std::fs::read_to_string(folder().join("warning")).ok();
    let _ = std::fs::remove_file(folder().join("warning"));
    if let Some(note) = note.filter(|n| !n.trim().is_empty()) {
        set(State::Note(note), cx);
    }
    if let Some(note) = not_installed(&folder(), VERSION) {
        set(State::Note(note), cx);
    }
    // For the trial of the installer (`scripts/windows/installer.ps1`), where nobody can press.
    let press = std::env::var_os("K0_UPDATE_NOW").is_some();
    cx.spawn(async move |cx| {
        loop {
            let busy = cx.update(|cx| matches!(state(cx), State::Ready { .. } | State::Waiting { .. } | State::Asking { .. } | State::Note(_)));
            if !busy {
                let fx = cx.update(|cx| cx.global::<Updating>().fx.clone());
                let looked = cx
                    .background_executor()
                    .spawn(async move {
                        if fx.platform() == Platform::Windows {
                            tidy(&folder(), VERSION);
                        }
                        look(fx.as_ref(), &api(), &repo(), VERSION, &folder())
                    })
                    .await;
                cx.update(|cx| {
                    set(looked, cx);
                    if press {
                        update_pressed(cx);
                    }
                });
            }
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
    if cfg!(windows) {
        return;
    }
    // A build of this Mac's own, left by `scripts/mac-app.sh --install`: the same Restart.
    cx.spawn(async move |cx| {
        let mut seen: Option<String> = None;
        loop {
            cx.background_executor().timer(LOCAL_EVERY).await;
            let waiting = cx.update(|cx| matches!(state(cx), State::Waiting { .. } | State::Asking { .. }));
            if waiting {
                continue;
            }
            let Some((bundle, stamp)) = staged(&local(), seen.as_deref()) else { continue };
            let fx = cx.update(|cx| cx.global::<Updating>().fx.clone());
            let checked = {
                let bundle = bundle.clone();
                cx.background_executor().spawn(async move { fx.verify(&bundle) }).await
            };
            seen = Some(stamp);
            cx.update(|cx| match checked {
                Ok(()) => set(State::Ready { version: version_of(&bundle).unwrap_or_else(|| "local build".into()), bundle }, cx),
                Err(why) => set(State::Failed(format!("The local build does not verify: {why}")), cx),
            });
        }
    })
    .detach();
}

/// Restart pressed. Forced, it goes now; otherwise it waits for every session to finish its turn.
pub fn restart(force: bool, cx: &mut App) {
    let (version, bundle) = match state(cx) {
        State::Ready { version, bundle } | State::Waiting { version, bundle, .. } | State::Asking { version, bundle, .. } => (version, bundle),
        _ => return,
    };
    let working = busy(cx);
    if force || working == 0 {
        return restart_now(&version, &bundle, cx);
    }
    set(State::Waiting { version: version.clone(), bundle: bundle.clone(), busy: working }, cx);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let gone = cx.update(|cx| {
                let State::Waiting { version, bundle, .. } = state(cx) else { return true };
                match busy(cx) {
                    0 => {
                        restart_now(&version, &bundle, cx);
                        true
                    }
                    n => {
                        if !matches!(state(cx), State::Waiting { busy, .. } if busy == n) {
                            set(State::Waiting { version, bundle, busy: n }, cx);
                        }
                        false
                    }
                }
            });
            if gone {
                break;
            }
        }
    })
    .detach();
}

/// The menu's "Check for Updates…": an update ready is the same as pressing Update k0; otherwise
/// k0 looks now, and says what it found beside Settings.
pub fn check_now(cx: &mut App) {
    ensure(cx);
    match state(cx) {
        State::Ready { .. } => return update_pressed(cx),
        State::Waiting { .. } | State::Asking { .. } | State::Fetching(_) => return,
        _ => {}
    }
    if cx.global::<Updating>().app.is_none() {
        return set(State::Note("Only the installed k0 can update itself.".into()), cx);
    }
    set(State::Note("Looking for a newer k0…".into()), cx);
    let fx = cx.global::<Updating>().fx.clone();
    cx.spawn(async move |cx| {
        let looked = cx.background_executor().spawn(async move { look(fx.as_ref(), &api(), &repo(), VERSION, &folder()) }).await;
        cx.update(|cx| match looked {
            State::Current => set(State::Note(format!("k0 {VERSION} is the latest.")), cx),
            State::Failed(why) => set(State::Note(format!("Could not look for an update: {why}")), cx),
            other => set(other, cx),
        });
    })
    .detach();
}

/// "Update k0": now, when nothing is at work; otherwise the person is asked.
pub fn update_pressed(cx: &mut App) {
    let State::Ready { version, bundle } = state(cx) else { return };
    match busy(cx) {
        0 => restart(true, cx),
        n => set(State::Asking { version, bundle, busy: n }, cx),
    }
}

/// The note put away.
pub fn dismiss(cx: &mut App) {
    if matches!(state(cx), State::Note(_)) {
        set(State::Current, cx);
    }
}

/// Waiting called off: the update stays ready.
pub fn cancel(cx: &mut App) {
    if let State::Waiting { version, bundle, .. } | State::Asking { version, bundle, .. } = state(cx) {
        set(State::Ready { version, bundle }, cx);
    }
}

fn busy(cx: &App) -> usize {
    crate::desk::windows(cx).iter().filter(|(_, v)| v.read(cx).is_busy()).count()
}

/// The tabs written down, the bundles swapped, the new one started, this one gone.
fn restart_now(version: &str, bundle: &Path, cx: &mut App) {
    let tabs: Vec<Remembered> = crate::desk::windows(cx)
        .iter()
        .map(|(_, v)| v.read(cx).remembered())
        .filter(|r| !r.session_id.is_empty())
        .collect();
    if let Err(e) = keep_tabs(&tabs) {
        return set(State::Failed(format!("The tabs could not be written down: {e}")), cx);
    }
    let (fx, app) = {
        let u = cx.global::<Updating>();
        (u.fx.clone(), u.app.clone())
    };
    let Some(app) = app else {
        return set(State::Failed("Only the installed k0 can update itself".into()), cx);
    };
    if fx.platform() == Platform::Windows {
        if let Err(why) = hand_over(fx.as_ref(), &app, bundle, version, &folder()) {
            return set(State::Note(format!("k0 {version} could not be installed: {why}")), cx);
        }
        // The installer is waiting for this k0 to be gone, and starts the new one.
        crate::serving::stop(cx);
        return leave(cx);
    }
    let warning = match prepare(fx.as_ref(), bundle) {
        Ok(warning) => warning,
        Err(why) => return set(State::Failed(format!("The update does not verify: {why}")), cx),
    };
    if let Err(why) = swap(&app, bundle, &previous()) {
        return set(State::Failed(format!("The update could not be put in place: {why}")), cx);
    }
    // Once it is in place: an update that failed leaves the permissions alone.
    if let Some(name) = app.file_name() {
        fx.permissions_follow(&previous().join(name), &app);
    }
    if let Some(warning) = warning {
        // Said by the new k0 on its first look: kept where it reads it.
        let _ = std::fs::write(folder().join("warning"), warning);
    }
    // Our server goes first, so the new one finds the port free.
    crate::serving::stop(cx);
    if let Err(why) = fx.launch(&app, &[RESTORE]) {
        return set(State::Failed(format!("The new version did not start: {why}")), cx);
    }
    leave(cx);
}

fn leave(cx: &mut App) {
    let quit = {
        let u = cx.global_mut::<Updating>();
        u.restarted += 1;
        u.quit
    };
    quit(cx);
}

/// At start, after a restart: every tab that was open, reopened on its conversation.
pub fn reopen_tabs(cx: &mut App) -> usize {
    let tabs = take_tabs();
    for one in &tabs {
        crate::desk::open(crate::desk::Wanted::remembered(one), cx);
    }
    tabs.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[::core::prelude::v1::test]
    fn a_local_build_is_seen_once_per_stamp() {
        let dir = std::env::temp_dir().join(format!("k0-local-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("k0.app")).unwrap();
        assert_eq!(staged(&dir, None), None, "no stamp, nothing");
        std::fs::write(dir.join("stamp"), "100\n").unwrap();
        assert_eq!(staged(&dir, None), Some((dir.join("k0.app"), "100".into())));
        assert_eq!(staged(&dir, Some("100")), None, "already offered");
        assert_eq!(version_of(&dir.join("k0.app")), None, "no Info.plist, no version");
        std::fs::create_dir_all(dir.join("k0.app/Contents")).unwrap();
        let plist = "<dict>\n  <key>CFBundleName</key><string>k0</string>\n  <key>CFBundleShortVersionString</key><string>1.2.0</string>\n</dict>";
        std::fs::write(dir.join("k0.app/Contents/Info.plist"), plist).unwrap();
        assert_eq!(version_of(&dir.join("k0.app")).as_deref(), Some("1.2.0"), "the button says which one it brings");
        std::fs::remove_dir_all(dir.join("k0.app")).unwrap();
        std::fs::write(dir.join("stamp"), "200").unwrap();
        assert_eq!(staged(&dir, Some("100")), None, "gone into place: nothing more");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[cfg(target_os = "macos")]
    use std::io::{BufRead as _, BufReader, Write as _};
    #[cfg(target_os = "macos")]
    use std::net::TcpListener;
    use std::sync::Mutex;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("k0-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A release server on the loopback address, on a port of its own above 47000: the latest
    /// release says `version`, and its zip is `zip`.
    #[cfg(target_os = "macos")]
    fn release_server(version: &str, zip: Vec<u8>, limited: bool) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = (47000..48000).find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok()).expect("a free port");
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (seen, version, base2) = (asked.clone(), version.to_string(), base.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut first = String::new();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let _ = reader.read_line(&mut first);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                }
                let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
                seen.lock().unwrap().push(path.clone());
                let (status, extra, body) = if limited {
                    ("403 Forbidden", "x-ratelimit-remaining: 0\r\n", b"{}".to_vec())
                } else if path.ends_with("/releases/latest") {
                    let answer = json!({
                        "tag_name": format!("v{version}"), "draft": false, "prerelease": false,
                        "assets": [
                            { "name": "notes.txt", "browser_download_url": format!("{base2}/notes.txt") },
                            { "name": format!("k0-{version}-macos.zip"), "browser_download_url": format!("{base2}/download/app.zip") },
                        ]
                    });
                    ("200 OK", "", answer.to_string().into_bytes())
                } else if path == "/download/app.zip" {
                    ("200 OK", "", zip.clone())
                } else {
                    ("404 Not Found", "", b"{}".to_vec())
                };
                let _ = write!(stream, "HTTP/1.0 {status}\r\n{extra}Content-Length: {}\r\n\r\n", body.len());
                let _ = stream.write_all(&body);
            }
        });
        (base, asked)
    }

    /// A tiny app bundle, signed ad hoc, as the release workflow makes them; and its zip.
    #[cfg(target_os = "macos")]
    fn signed_bundle(dir: &Path, marker: &str) -> (PathBuf, Vec<u8>) {
        signed_bundle_named(dir, "k0.app", marker)
    }

    #[cfg(target_os = "macos")]
    fn signed_bundle_named(dir: &Path, name: &str, marker: &str) -> (PathBuf, Vec<u8>) {
        let app = dir.join(name);
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/k0-desk")).unwrap();
        std::fs::create_dir_all(app.join("Contents/Resources")).unwrap();
        std::fs::write(app.join("Contents/Resources/marker"), marker).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>k0-desk</string><key>CFBundleIdentifier</key><string>com.k0-board.desk.test</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>"#,
        )
        .unwrap();
        run("/usr/bin/codesign", &["--force".as_ref(), "--sign".as_ref(), "-".as_ref(), app.as_os_str()]).unwrap();
        let zip = dir.join("app.zip");
        run("/usr/bin/ditto", &["-c".as_ref(), "-k".as_ref(), "--keepParent".as_ref(), app.as_os_str(), zip.as_os_str()]).unwrap();
        (app, std::fs::read(zip).unwrap())
    }

    /// Writes down what was done to a bundle, in order.
    struct Diary(Mutex<Vec<&'static str>>, Result<bool, String>, bool);
    impl Effects for Diary {
        fn get(&self, _: &str) -> Fetched {
            Fetched::Failed("offline".into())
        }
        fn unzip(&self, _: &Path, _: &Path) -> Result<(), String> {
            Ok(())
        }
        fn verify(&self, _: &Path) -> Result<(), String> {
            self.0.lock().unwrap().push("verify");
            Ok(())
        }
        fn launch(&self, _: &Path, _: &[&str]) -> Result<(), String> {
            Ok(())
        }
        fn sign_locally(&self, _: &Path) -> Result<bool, String> {
            self.0.lock().unwrap().push("sign");
            self.1.clone()
        }
        fn signed_for_everybody(&self, _: &Path) -> bool {
            self.2
        }
    }

    #[::core::prelude::v1::test]
    fn a_build_with_no_developer_id_is_signed_with_this_macs_certificate_between_two_checks() {
        let fx = Diary(Mutex::new(Vec::new()), Ok(true), false);
        assert_eq!(prepare(&fx, Path::new("/x/k0.app")), Ok(None));
        assert_eq!(*fx.0.lock().unwrap(), ["verify", "sign", "verify"]);
        // No certificate: nothing signed, nothing said.
        assert_eq!(prepare(&Diary(Mutex::new(Vec::new()), Ok(false), false), Path::new("/x")), Ok(None));
        // A signature that fails: k0 updates all the same, and says what Dictate needs.
        let failed = Diary(Mutex::new(Vec::new()), Err("locked".into()), false);
        assert!(prepare(&failed, Path::new("/x")).unwrap().is_some_and(|w| w.contains("mac-app.sh")));
        assert_eq!(*failed.0.lock().unwrap(), ["verify", "sign"]);
    }

    #[::core::prelude::v1::test]
    fn a_release_keeps_the_signature_it_came_with() {
        let fx = Diary(Mutex::new(Vec::new()), Ok(true), true);
        assert_eq!(prepare(&fx, Path::new("/x/k0.app")), Ok(None));
        assert_eq!(*fx.0.lock().unwrap(), ["verify"], "checked, and never signed over");
    }

    // An ad hoc bundle is nobody's release: the machine itself says so.
    #[cfg(target_os = "macos")]
    #[::core::prelude::v1::test]
    fn an_ad_hoc_bundle_is_not_a_release() {
        let dir = scratch("adhoc");
        let (app, _) = signed_bundle(&dir, "ad hoc");
        assert!(Machine.verify(&app).is_ok() && !Machine.signed_for_everybody(&app));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The machine, except that starting an app is only written down.
    #[cfg(target_os = "macos")]
    struct NoLaunch(Mutex<Vec<(PathBuf, Vec<String>)>>);
    #[cfg(target_os = "macos")]
    impl Effects for NoLaunch {
        fn get(&self, url: &str) -> Fetched {
            Machine.get(url)
        }
        fn unzip(&self, zip: &Path, into: &Path) -> Result<(), String> {
            Machine.unzip(zip, into)
        }
        fn verify(&self, bundle: &Path) -> Result<(), String> {
            Machine.verify(bundle)
        }
        fn launch(&self, bundle: &Path, args: &[&str]) -> Result<(), String> {
            self.0.lock().unwrap().push((bundle.to_path_buf(), args.iter().map(|a| a.to_string()).collect()));
            Ok(())
        }
    }

    #[::core::prelude::v1::test]
    fn a_release_is_read_from_githubs_answer() {
        let answer = json!({"tag_name": "v1.1.0", "assets": [{"name": "k0-1.1.0-macos.zip", "browser_download_url": "https://x/z.zip"}]});
        assert_eq!(read_release(&answer, Platform::Mac), Some(Release { version: "1.1.0".into(), url: "https://x/z.zip".into(), sha256: None }));
        let old = json!({"tag_name": "v0.16.0", "assets": [{"name": "K0-Desk-0.16.0-macos.zip", "browser_download_url": "https://x/old.zip"}]});
        assert_eq!(read_release(&old, Platform::Mac), Some(Release { version: "0.16.0".into(), url: "https://x/old.zip".into(), sha256: None }), "the name from when it was K0 Desk");
        let others = json!({"tag_name": "v1.1.0", "assets": [
            {"name": "k0-1.1.0-windows.zip", "browser_download_url": "https://x/w.zip"},
            {"name": "notes-macos.zip", "browser_download_url": "https://x/n.zip"},
            {"name": "k0-1.1.0-macos.zip", "browser_download_url": "https://x/m.zip"},
        ]});
        assert_eq!(read_release(&others, Platform::Mac).map(|r| r.url), Some("https://x/m.zip".into()), "the Mac app's zip, not another");
        assert_eq!(read_release(&json!({"tag_name": "v1.0.0", "assets": []}), Platform::Mac), None, "no app in it");
        let mut early = answer.clone();
        early["prerelease"] = Value::Bool(true);
        assert_eq!(read_release(&early, Platform::Mac), None, "a pre-release is not offered");
        assert!(newer("0.16.0", "0.15.0") && !newer("0.15.0", "0.15.0") && !newer("0.14.9", "0.15.0"));
        assert_eq!(UPDATE_REPO, "alessio-ragni/k0-releases");
    }

    // A signed app bundle and its zip are a Mac's: the update they prove is the Mac's.
    #[cfg(target_os = "macos")]
    #[::core::prelude::v1::test]
    fn a_newer_release_is_downloaded_checked_and_swapped_in() {
        let dir = scratch("swap");
        let (_, zip) = signed_bundle(&dir.join("made"), "new");
        let (base, asked) = release_server("99.0.0", zip, false);
        let fx = NoLaunch(Mutex::new(Vec::new()));
        let updates = dir.join("updates");
        let state = look(&fx, &base, "someone/k0-board", "0.15.0", &updates);
        let State::Ready { version, bundle } = state else { panic!("{state:?}") };
        assert_eq!(version, "99.0.0");
        assert!(bundle.starts_with(&updates) && Machine.verify(&bundle).is_ok(), "{bundle:?}");
        assert_eq!(asked.lock().unwrap().first().map(String::as_str), Some("/repos/someone/k0-board/releases/latest"));
        // Asked again, the bundle already down is checked and kept, not downloaded twice.
        let again = look(&fx, &base, "someone/k0-board", "0.15.0", &updates);
        assert_eq!(again, State::Ready { version: "99.0.0".into(), bundle: bundle.clone() });
        assert_eq!(asked.lock().unwrap().iter().filter(|p| p.ends_with(".zip")).count(), 1);
        // The swap, on a scratch app path: the old one kept aside, the new one in its place.
        let (installed, _) = signed_bundle(&dir.join("Applications"), "old");
        let previous = dir.join("updates/previous");
        swap(&installed, &bundle, &previous).unwrap();
        assert_eq!(std::fs::read_to_string(installed.join("Contents/Resources/marker")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(previous.join("k0.app/Contents/Resources/marker")).unwrap(), "old");
        assert!(Machine.verify(&installed).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }

    // A signed app bundle and its zip are a Mac's: the update they prove is the Mac's.
    #[cfg(target_os = "macos")]
    #[::core::prelude::v1::test]
    fn the_app_installed_as_k0_is_updated_where_it_is() {
        // `scripts/mac-app.sh --install` puts it at `~/Applications/k0.app`: a scratch home stands in.
        let dir = scratch("installed");
        let installed = dir.join("home/Applications/k0.app");
        let (made, _) = signed_bundle(&dir.join("home/Applications"), "1.0.0");
        assert_eq!(made, installed);
        // The release workflow zips `k0.app`; one zipped when the app was called K0 Desk holds
        // `K0 Desk.app`. Either way the new one lands at the installed path, under its name.
        for (version, inside) in [("99.0.0", "k0.app"), ("99.1.0", "K0 Desk.app")] {
            let (_, zip) = signed_bundle_named(&dir.join(format!("made-{version}")), inside, version);
            let (base, _) = release_server(version, zip, false);
            let fx = NoLaunch(Mutex::new(Vec::new()));
            let State::Ready { bundle, .. } = look(&fx, &base, "someone/k0-board", "1.0.0", &dir.join("updates")) else {
                panic!("{version} not ready")
            };
            assert_eq!(bundle.file_name().unwrap(), inside);
            let previous = dir.join("updates/previous");
            swap(&installed, &bundle, &previous).unwrap();
            assert_eq!(std::fs::read_to_string(installed.join("Contents/Resources/marker")).unwrap(), version, "{inside}");
            assert!(Machine.verify(&installed).is_ok(), "{inside}");
            assert!(previous.join("k0.app/Contents/Resources/marker").is_file(), "the one before kept as k0.app");
            assert!(!dir.join("home/Applications/K0 Desk.app").exists(), "nothing comes back under the old name");
            let apps = std::fs::read_dir(dir.join("home/Applications"))
                .unwrap()
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "app"))
                .count();
            assert_eq!(apps, 1, "one app installed");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    // A signed app bundle and its zip are a Mac's: the update they prove is the Mac's.
    #[cfg(target_os = "macos")]
    #[::core::prelude::v1::test]
    fn nothing_newer_nothing_broken_and_no_noise_when_github_says_wait() {
        let dir = scratch("quiet");
        let (_, zip) = signed_bundle(&dir.join("made"), "same");
        let fx = NoLaunch(Mutex::new(Vec::new()));
        let (base, asked) = release_server("0.15.0", zip.clone(), false);
        assert_eq!(look(&fx, &base, "a/b", "0.15.0", &dir.join("updates")), State::Current, "the same version is no update");
        assert_eq!(asked.lock().unwrap().len(), 1, "and nothing is downloaded");
        let (base, _) = release_server("99.0.0", zip, true);
        assert_eq!(look(&fx, &base, "a/b", "0.15.0", &dir.join("updates")), State::Current, "rate limited: quiet");
        // A zip whose app does not verify is refused, and nothing is left behind.
        let mut broken = std::fs::read(dir.join("made/app.zip")).unwrap();
        let tampered = dir.join("tampered");
        std::fs::create_dir_all(&tampered).unwrap();
        Machine.unzip(&dir.join("made/app.zip"), &tampered).unwrap();
        std::fs::write(tampered.join("k0.app/Contents/Resources/marker"), "changed after signing").unwrap();
        let bad = tampered.join("bad.zip");
        run("/usr/bin/ditto", &["-c".as_ref(), "-k".as_ref(), "--keepParent".as_ref(), tampered.join("k0.app").as_os_str(), bad.as_os_str()]).unwrap();
        broken = std::fs::read(bad).unwrap_or(broken);
        let (base, _) = release_server("99.0.0", broken, false);
        let state = look(&fx, &base, "a/b", "0.15.0", &dir.join("bad-updates"));
        assert!(matches!(&state, State::Failed(why) if why.contains("does not verify")), "{state:?}");
        assert!(!dir.join("bad-updates/99.0.0").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A Windows with a release on GitHub: `file` is what comes down, `digest` what GitHub says it is.
    struct OnWindows {
        file: Vec<u8>,
        digest: Option<String>,
        starts: bool,
        asked: Mutex<Vec<String>>,
        started: Mutex<Vec<PathBuf>>,
    }
    impl OnWindows {
        fn new(digest: Option<String>) -> Self {
            OnWindows { file: b"the installer".to_vec(), digest, starts: true, asked: Mutex::default(), started: Mutex::default() }
        }
        fn look(&self, updates: &Path) -> State {
            look(self, "https://api", "a/b", "1.0.0", updates)
        }
        fn downloads(&self) -> usize {
            self.asked.lock().unwrap().iter().filter(|u| u.ends_with(".exe")).count()
        }
    }
    impl Effects for OnWindows {
        fn get(&self, url: &str) -> Fetched {
            self.asked.lock().unwrap().push(url.into());
            if url.ends_with(".exe") {
                return Fetched::Body(self.file.clone());
            }
            let mut setup = json!({"name": "k0-1.1.0-windows-setup.exe", "browser_download_url": "https://x/setup.exe"});
            if let Some(d) = &self.digest {
                setup["digest"] = json!(format!("sha256:{d}"));
            }
            let mac = json!({"name": "k0-1.1.0-macos.zip", "browser_download_url": "https://x/z.zip", "digest": "sha256:00"});
            Fetched::Body(json!({"tag_name": "v1.1.0", "assets": [mac, setup]}).to_string().into_bytes())
        }
        fn unzip(&self, _: &Path, _: &Path) -> Result<(), String> {
            panic!("the Mac's way")
        }
        fn verify(&self, _: &Path) -> Result<(), String> {
            panic!("the Mac's way")
        }
        fn launch(&self, _: &Path, _: &[&str]) -> Result<(), String> {
            panic!("the installer starts it")
        }
        fn platform(&self) -> Platform {
            Platform::Windows
        }
        fn install(&self, setup: &Path) -> Result<(), String> {
            self.started.lock().unwrap().push(setup.into());
            if self.starts { Ok(()) } else { Err("blocked".into()) }
        }
    }

    #[::core::prelude::v1::test]
    fn windows_gets_its_installer_only_when_it_is_the_one_published() {
        let dir = scratch("windows-look");
        let fx = OnWindows::new(Some(sha256(b"the installer").to_uppercase()));
        let State::Ready { version, bundle } = fx.look(&dir) else { panic!("not ready") };
        assert_eq!((version.as_str(), &bundle), ("1.1.0", &dir.join("1.1.0/k0-1.1.0-windows-setup.exe")));
        assert!(matches!(fx.look(&dir), State::Ready { .. }));
        assert_eq!(fx.downloads(), 1, "already down: checked, not downloaded again");
        std::fs::write(&bundle, "cut short").unwrap();
        assert!(matches!(fx.look(&dir), State::Ready { .. }));
        assert_eq!(fx.downloads(), 2, "spoiled on the disk: downloaded again");

        let other = scratch("windows-other");
        let state = OnWindows::new(Some(sha256(b"another file"))).look(&other);
        assert!(matches!(&state, State::Failed(why) if why.contains("does not verify")), "{state:?}");
        assert!(!other.join("1.1.0").exists(), "nothing is left of it");
        assert_eq!(OnWindows::new(None).look(&other), State::Current, "no SHA-256, nothing to check it by");
        let mac_only = json!({"tag_name": "v1.1.0", "assets": [{"name": "k0-1.1.0-macos.zip", "browser_download_url": "https://x/z.zip", "digest": "sha256:00"}]});
        assert_eq!(read_release(&mac_only, Platform::Windows), None, "not there for Windows yet");
        for d in [dir, other] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[::core::prelude::v1::test]
    fn windows_hands_over_to_the_installer_and_says_when_it_did_not_work() {
        let dir = scratch("windows-install");
        let app = dir.join("Programs/k0-desk.exe");
        std::fs::create_dir_all(app.parent().unwrap()).unwrap();
        std::fs::write(&app, "old").unwrap();
        let updates = dir.join("updates");
        let mut fx = OnWindows::new(Some(sha256(b"the installer")));
        let State::Ready { bundle, .. } = fx.look(&updates) else { panic!("not ready") };

        hand_over(&fx, &app, &bundle, "1.1.0", &updates).unwrap();
        assert_eq!(*fx.started.lock().unwrap(), std::slice::from_ref(&bundle));
        assert_eq!(std::fs::read_to_string(updates.join("previous/k0-desk.exe")).unwrap(), "old");
        // The new one starts: nothing to say, and its installer goes.
        assert_eq!(not_installed(&updates, "1.1.0"), None);
        tidy(&updates, "1.0.0");
        assert!(bundle.is_file(), "still to be installed");
        tidy(&updates, "1.1.0");
        assert!(!bundle.exists() && updates.join("previous/k0-desk.exe").is_file());

        // The old one starts again: it says so, once.
        let State::Ready { bundle, .. } = fx.look(&updates) else { panic!("not ready") };
        hand_over(&fx, &app, &bundle, "1.1.0", &updates).unwrap();
        assert!(not_installed(&updates, "1.0.0").is_some_and(|n| n.contains("1.1.0") && n.contains("1.0.0")));
        assert_eq!(not_installed(&updates, "1.0.0"), None);

        // An installer that does not start leaves nothing to say later.
        fx.starts = false;
        assert_eq!(hand_over(&fx, &app, &bundle, "1.1.0", &updates), Err("blocked".into()));
        assert_eq!(not_installed(&updates, "1.0.0"), None);
        // One changed after the download is not started at all.
        fx.started.lock().unwrap().clear();
        std::fs::write(&bundle, "another").unwrap();
        assert!(hand_over(&fx, &app, &bundle, "1.1.0", &updates).is_err());
        assert!(fx.started.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[::core::prelude::v1::test]
    fn the_tabs_go_through_a_restart() {
        let home = scratch("tabs");
        // Only this test reads k0's folder in this binary.
        unsafe { std::env::set_var("K0_DESK_HOME", &home) };
        let tabs = vec![
            Remembered { session_id: "s-1".into(), cwd: "/tmp/one".into(), name: "K1-One".into(), mode: "plan".into(), story: Some(1), model: Some("opus".into()), effort: Some("xhigh".into()), stopped: true },
            Remembered { session_id: "s-2".into(), cwd: "/tmp/two".into(), name: "two".into(), mode: "acceptEdits".into(), story: None, model: None, effort: None, stopped: false },
        ];
        keep_tabs(&tabs).unwrap();
        assert!(home.join("updates/tabs.json").is_file());
        assert_eq!(take_tabs(), tabs, "written down, read back");
        assert_eq!(take_tabs(), Vec::new(), "read once: a later start opens nothing again");
        let _ = std::fs::remove_dir_all(home);
    }
}

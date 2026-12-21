//! k0 Dictate inside k0: the Swift helper app embedded in the bundle, started at login by a
//! launch agent whose program is INSIDE `k0.app` — delete k0 and Dictate has nothing left to
//! start.
//!
//! Everything here builds data (paths, the plist, launchctl command lines) and is tested; only
//! the `register`/`unregister`/`start`/`stop`/`restart` functions run anything, and only the app
//! calls them. Ported from `platform/darwin/service.js` and `platform/darwin/dictate.js`.
//!
//! Bundle layout (written by scripts/mac-app.sh):
//!
//! ```text
//! k0.app/Contents/Library/LoginItems/k0 Dictate.app/Contents/MacOS/k0-dictate
//! ```
//!
//! The helper keeps the bundle identifier and launchd label `com.k0.dictate` of the old k0, on
//! purpose: macOS ties the Microphone and Accessibility grants to it (and to the signature), the
//! helper refuses to start beside another `com.k0.dictate`, and registering here replaces the
//! old k0's agent instead of running two copies that would both paste.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::cmd::{self, Cmd};

pub const LABEL: &str = "com.k0.dictate";
pub const BUNDLE_ID: &str = "com.k0.dictate";
pub const HELPER_APP: &str = "k0 Dictate.app";
pub const HELPER_EXE: &str = "k0-dictate";
/// Where in k0.app the helper lives.
pub const HELPER_DIR: &str = "Contents/Library/LoginItems";
const LAUNCHCTL: &str = "/bin/launchctl";

/// Dictation needs macOS 26 (Darwin 25): Apple's on-device speech engine arrived there.
pub fn supported(darwin_major: u32) -> Result<(), &'static str> {
    if darwin_major >= 25 {
        Ok(())
    } else {
        Err("Dictation needs macOS 26 or later: the speech engine it relies on is built into macOS \
             from that version, and this Mac is older.")
    }
}

/// The `k0.app` a running executable belongs to: `…/k0.app/Contents/MacOS/k0-desk`, whatever the
/// bundle is called. `None` when k0 is not running from a bundle (e.g. `cargo run`) — then there
/// is no helper.
pub fn desk_bundle(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let ok = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension().is_some_and(|e| e == "app");
    ok.then(|| app.to_path_buf())
}

/// `k0.app/Contents/Library/LoginItems/k0 Dictate.app`.
pub fn helper_app(desk_app: &Path) -> PathBuf {
    desk_app.join(HELPER_DIR).join(HELPER_APP)
}

/// The executable the launch agent starts.
pub fn helper_binary(desk_app: &Path) -> PathBuf {
    helper_app(desk_app).join("Contents/MacOS").join(HELPER_EXE)
}

/// Where k0 keeps what outlives a reinstall: `$K0_HOME`, else `~/.k0` (server/paths.js).
pub fn k0_home(env_k0_home: Option<&str>, home: &Path) -> PathBuf {
    match env_k0_home {
        Some(custom) if !custom.is_empty() => PathBuf::from(custom),
        _ => home.join(".k0"),
    }
}

/// `~/Library/LaunchAgents/com.k0.dictate.plist`.
pub fn plist_path(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents").join(format!("{LABEL}.plist"))
}

fn domain(uid: u32) -> String {
    format!("gui/{uid}")
}

fn service(uid: u32) -> String {
    format!("gui/{uid}/{LABEL}")
}

fn xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\'' => out.push_str("&apos;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// The launch agent, as the old k0 wrote it (`plist()` in service.js, `keepAlive: false`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    /// [`helper_binary`] of the running K0 Desk.app.
    pub binary: PathBuf,
    /// The board's port, handed to the helper as `K0_PORT` (it posts to /api/dictate/*).
    pub port: u16,
    /// `<k0 home>/logs`: `com.k0.dictate.out.log` / `.err.log` go there.
    pub log_dir: PathBuf,
}

impl Agent {
    pub fn new(desk_app: &Path, port: u16, k0_home: &Path) -> Agent {
        Agent { binary: helper_binary(desk_app), port, log_dir: k0_home.join("logs") }
    }

    /// Starts at load and at every login; restarted after a crash but NOT after a clean exit,
    /// which is what the helper does when another copy is already running — an agent that
    /// relaunched it would loop.
    pub fn plist(&self) -> String {
        let log = |kind: &str| xml(&self.log_dir.join(format!("{LABEL}.{kind}.log")).to_string_lossy());
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{binary}</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>K0_PORT</key>
    <string>{port}</string>
  </dict>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>StandardOutPath</key>
  <string>{out}</string>
  <key>StandardErrorPath</key>
  <string>{err}</string>
</dict>
</plist>
"#,
            label = xml(LABEL),
            binary = xml(&self.binary.to_string_lossy()),
            port = self.port,
            out = log("out"),
            err = log("err"),
        )
    }

    /// True when what is on disk is not exactly this agent — missing, the old k0's copy in
    /// `~/.k0/dictate`, another k0.app (or the K0 Desk.app it was called before), another port:
    /// register again.
    pub fn differs_from(&self, on_disk: Option<&str>) -> bool {
        on_disk != Some(self.plist().as_str())
    }
}

/// `launchctl bootout gui/<uid>/com.k0.dictate` — fails when not loaded, which is normal here.
pub fn bootout(uid: u32) -> Cmd {
    Cmd::new(LAUNCHCTL, &["bootout", &service(uid)]).may_fail()
}

/// `launchctl print gui/<uid>/com.k0.dictate` — succeeds only while loaded.
pub fn print(uid: u32) -> Cmd {
    Cmd::new(LAUNCHCTL, &["print", &service(uid)]).may_fail()
}

/// `launchctl bootstrap gui/<uid> <plist>` — loads it, and RunAtLoad starts it.
pub fn bootstrap(uid: u32, plist: &Path) -> Cmd {
    Cmd::new(LAUNCHCTL, &["bootstrap", &domain(uid), &plist.to_string_lossy()])
}

/// `launchctl kickstart [-k] gui/<uid>/com.k0.dictate` — starts it if loaded; `-k` restarts.
pub fn kickstart(uid: u32, restart: bool) -> Cmd {
    let s = service(uid);
    if restart { Cmd::new(LAUNCHCTL, &["kickstart", "-k", &s]) } else { Cmd::new(LAUNCHCTL, &["kickstart", &s]) }
}

/// A copy not started by launchd (opened by hand or by the trial page) would outlive both a
/// switch-off and a rebuild, pasting with old code: it goes too.
pub fn quit_strays() -> Cmd {
    Cmd::new("/usr/bin/pkill", &["-x", HELPER_EXE]).may_fail()
}

/// Run only when the helper's signature changed since the last build (`codesign -d -r-`
/// differs, or is a bare cdhash): macOS keeps showing the old grants switched on while refusing
/// the new app, and never asks. Cleared, it asks again, once.
pub fn reset_permissions() -> Vec<Cmd> {
    ["Microphone", "Accessibility"]
        .iter()
        .map(|what| Cmd::new("/usr/bin/tccutil", &["reset", what, BUNDLE_ID]).may_fail())
        .collect()
}

/// `codesign -d -r- <app>`: its `designated => …` line is what the grants are tied to.
pub fn designated_requirement(app: &Path) -> Cmd {
    Cmd::new("/usr/bin/codesign", &["-d", "-r-", &app.to_string_lossy()])
}

/// The `designated => …` line of what [`designated_requirement`] answered.
pub fn read_requirement(out: &str) -> Option<String> {
    out.lines().find_map(|l| l.trim().trim_start_matches("# ").strip_prefix("designated => ")).map(|r| r.trim().to_string())
}

/// Whether the grants given to the helper signed `before` are lost to the one signed `after`: another
/// signature, or one that names nothing but the build itself (ad hoc). With no helper before there
/// were none, and with none after there is nobody to give them to.
pub fn grants_are_lost(before: Option<&str>, after: Option<&str>) -> bool {
    matches!((before, after), (Some(before), Some(after)) if before != after)
}

/// The sequences, as data: what each function below runs, in order.
pub fn register_commands(uid: u32, plist: &Path) -> Vec<Cmd> {
    vec![quit_strays(), bootout(uid), bootstrap(uid, plist)]
}

pub fn unregister_commands(uid: u32) -> Vec<Cmd> {
    vec![bootout(uid), quit_strays()]
}

// ── A release signed by k0's own developer ───────────────────────────────────

/// The Apple team a release is signed by, the same `scripts/mac-app.sh` looks for.
pub const TEAM: &str = "9LWY4G2YYT";

/// Asks codesign whether a bundle is whole and signed with that team's Developer ID certificate:
/// Apple's root, the mark of a Developer ID leaf, the team.
pub fn check_release_signature(bundle: &Path) -> Cmd {
    let wanted = format!(
        "-R=anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"{TEAM}\""
    );
    Cmd::new("/usr/bin/codesign", &["--verify", "--deep", "--strict", &wanted, &bundle.to_string_lossy()])
}

// ── Signing with this Mac's own certificate ──────────────────────────────────

/// The certificate k0 made on this Mac, the same `scripts/mac-app.sh` signs with. Signed with it,
/// k0 Dictate keeps its Microphone and Accessibility grants from one build to the next; signed ad
/// hoc, as a release from GitHub is, macOS stops it as soon as it starts.
pub const SIGNER: &str = "k0 local signing";
pub const DESK_ID: &str = "com.k0-board.desk";

pub fn keychain(k0_home: &Path) -> PathBuf {
    k0_home.join("dictate/signing.keychain-db")
}

pub fn keychain_pass(k0_home: &Path) -> PathBuf {
    k0_home.join("dictate/signing.pass")
}

pub fn unlock_keychain(keychain: &Path, pass: &str) -> Cmd {
    Cmd::new("/usr/bin/security", &["unlock-keychain", "-p", pass, &keychain.to_string_lossy()])
}

pub fn list_keychains() -> Cmd {
    Cmd::new("/usr/bin/security", &["list-keychains", "-d", "user"])
}

/// `security list-keychains` says them quoted, one a line.
pub fn read_keychains(out: &str) -> Vec<String> {
    out.lines().map(|l| l.trim().trim_matches('"').to_string()).filter(|l| !l.is_empty()).collect()
}

pub fn set_keychains(list: &[String]) -> Cmd {
    let mut args = vec!["list-keychains", "-d", "user", "-s"];
    args.extend(list.iter().map(String::as_str));
    Cmd::new("/usr/bin/security", &args)
}

pub fn sign_with_certificate(keychain: &Path, bundle: &Path, identifier: &str) -> Cmd {
    Cmd::new(
        "/usr/bin/codesign",
        &[
            "--force",
            "--timestamp=none",
            "--keychain",
            &keychain.to_string_lossy(),
            "--sign",
            SIGNER,
            "--identifier",
            identifier,
            &bundle.to_string_lossy(),
        ],
    )
}

/// What signing a k0.app runs, inside out: the helper first, so k0's signature seals a signed
/// helper, then k0 itself.
pub fn sign_commands(keychain: &Path, desk_app: &Path, with_helper: bool) -> Vec<Cmd> {
    let mut out = Vec::new();
    if with_helper {
        out.push(sign_with_certificate(keychain, &helper_app(desk_app), BUNDLE_ID));
    }
    out.push(sign_with_certificate(keychain, desk_app, DESK_ID));
    out
}

// ── Run by the app, never by tests ───────────────────────────────────────────

/// What the grants of the helper inside a k0.app are tied to. `None` with no helper there.
pub fn helper_requirement(desk_app: &Path) -> Option<String> {
    let helper = helper_app(desk_app);
    if !helper.exists() {
        return None;
    }
    read_requirement(&designated_requirement(&helper).run().ok()?)
}

/// Clears the old grants, so macOS asks for them again.
pub fn forget_permissions() {
    let _ = cmd::run_all(&reset_permissions());
}

/// Signs a k0.app with this Mac's certificate, when there is one: `Ok(false)` without it, and
/// nothing touched. The certificate's keychain is on the user's list only while signing.
pub fn sign_locally(desk_app: &Path, k0_home: &Path) -> Result<bool, String> {
    let (keychain, pass) = (keychain(k0_home), keychain_pass(k0_home));
    let Ok(pass) = std::fs::read_to_string(&pass) else { return Ok(false) };
    if !keychain.exists() {
        return Ok(false);
    }
    unlock_keychain(&keychain, pass.trim()).run()?;
    let before = read_keychains(&list_keychains().run()?);
    let mut with = before.clone();
    with.push(keychain.to_string_lossy().into_owned());
    set_keychains(&with).run()?;
    let signed = cmd::run_all(&sign_commands(&keychain, desk_app, helper_app(desk_app).exists()));
    let put_back = set_keychains(&before).run();
    signed?;
    put_back?;
    Ok(true)
}

/// Dictation switched on: writes the agent, replaces whatever held the label, and starts it now
/// and at every login.
pub fn register(agent: &Agent, home: &Path) -> Result<(), String> {
    supported(cmd::darwin_major())?;
    if !agent.binary.exists() {
        return Err(format!("k0 Dictate is not inside this k0 ({})", agent.binary.display()));
    }
    let plist = plist_path(home);
    std::fs::create_dir_all(plist.parent().expect("has a parent")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&agent.log_dir).map_err(|e| e.to_string())?;
    std::fs::write(&plist, agent.plist()).map_err(|e| e.to_string())?;
    let uid = cmd::uid();
    let _ = quit_strays().run();
    unload(uid);
    load(uid, &plist)
}

/// Dictation switched off: the agent goes, and with it the copy it started.
pub fn unregister(home: &Path) -> Result<(), String> {
    let uid = cmd::uid();
    unload(uid);
    let _ = quit_strays().run();
    match std::fs::remove_file(plist_path(home)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Start now (registered but stopped). Does nothing if already running.
pub fn start(home: &Path) -> Result<(), String> {
    let uid = cmd::uid();
    if print(uid).run().is_ok() { kickstart(uid, false).run().map(drop) } else { load(uid, &plist_path(home)) }
}

/// Stop until the next login (or [`start`]): unloaded, the plist stays.
pub fn stop() {
    unload(cmd::uid());
}

pub fn restart() -> Result<(), String> {
    kickstart(cmd::uid(), true).run().map(drop)
}

/// `bootout` returns before the service has really left; a `bootstrap` into that gap fails with
/// "5: Input/output error". Wait until `print` no longer finds it (measured: a tenth of a second).
fn unload(uid: u32) {
    let _ = bootout(uid).run();
    for _ in 0..50 {
        if print(uid).run().is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// And launchd can still be half-way through: retry a few times, then let the last one speak.
fn load(uid: u32, plist: &Path) -> Result<(), String> {
    let c = bootstrap(uid, plist);
    for _ in 0..4 {
        if c.run().is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    c.run().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESK: &str = "/Applications/k0.app";

    #[test]
    fn a_k0_is_signed_inside_out_with_the_certificate() {
        let kc = Path::new("/h/.k0/dictate/signing.keychain-db");
        let app = Path::new("/A/k0.app");
        let cmds = sign_commands(kc, app, true);
        assert_eq!(cmds.len(), 2);
        assert!(cmds[0].args.iter().any(|a| a.ends_with("LoginItems/k0 Dictate.app")), "{}", cmds[0]);
        assert!(cmds[0].args.windows(2).any(|w| w == ["--identifier", BUNDLE_ID]));
        assert!(cmds[1].args.windows(2).any(|w| w == ["--identifier", DESK_ID]));
        assert!(cmds.iter().all(|c| c.args.windows(2).any(|w| w == ["--sign", SIGNER])));
        assert_eq!(sign_commands(kc, app, false).len(), 1, "no helper, only k0");
        assert_eq!(
            read_keychains("    \"/Users/a/Library/Keychains/login.keychain-db\"\n    \"/x.keychain-db\"\n"),
            ["/Users/a/Library/Keychains/login.keychain-db", "/x.keychain-db"]
        );
    }

    #[test]
    fn needs_macos_26() {
        assert!(supported(25).is_ok());
        assert!(supported(26).is_ok());
        assert!(supported(24).unwrap_err().contains("macOS 26"));
    }

    #[test]
    fn finds_the_bundle_from_the_executable() {
        let exe = Path::new("/Applications/k0.app/Contents/MacOS/k0-desk");
        assert_eq!(desk_bundle(exe), Some(PathBuf::from(DESK)));
        let old = Path::new("/Applications/K0 Desk.app/Contents/MacOS/k0-desk");
        assert_eq!(desk_bundle(old), Some(PathBuf::from("/Applications/K0 Desk.app")), "the name it had before");
        assert_eq!(desk_bundle(Path::new("/x/target/debug/k0-desk")), None);
        assert_eq!(desk_bundle(Path::new("/x/Foo/Contents/MacOS/k0-desk")), None);
    }

    #[test]
    fn the_helper_lives_inside_k0_desk() {
        assert_eq!(
            helper_binary(Path::new(DESK)),
            PathBuf::from(
                "/Applications/k0.app/Contents/Library/LoginItems/k0 Dictate.app/Contents/MacOS/k0-dictate"
            )
        );
    }

    #[test]
    fn k0_home_follows_the_environment() {
        let home = Path::new("/Users/me");
        assert_eq!(k0_home(None, home), PathBuf::from("/Users/me/.k0"));
        assert_eq!(k0_home(Some(""), home), PathBuf::from("/Users/me/.k0"));
        assert_eq!(k0_home(Some("/tmp/k"), home), PathBuf::from("/tmp/k"));
        assert_eq!(plist_path(home), PathBuf::from("/Users/me/Library/LaunchAgents/com.k0.dictate.plist"));
    }

    #[test]
    fn the_plist_points_inside_the_bundle() {
        let agent = Agent::new(Path::new(DESK), 4319, Path::new("/Users/me/.k0"));
        let p = agent.plist();
        assert!(p.contains("<string>com.k0.dictate</string>"));
        assert!(p.contains(
            "<string>/Applications/k0.app/Contents/Library/LoginItems/k0 Dictate.app/Contents/MacOS/k0-dictate</string>"
        ));
        assert!(p.contains("<key>K0_PORT</key>\n    <string>4319</string>"));
        assert!(p.contains("<key>RunAtLoad</key>\n  <true/>"));
        assert!(p.contains("<key>SuccessfulExit</key>\n    <false/>"));
        assert!(p.contains("<string>/Users/me/.k0/logs/com.k0.dictate.err.log</string>"));
        assert!(p.contains("<string>/Users/me/.k0/logs/com.k0.dictate.out.log</string>"));
    }

    #[test]
    fn the_plist_is_valid_xml_for_plutil() {
        let agent = Agent::new(Path::new("/A & <B>/my k0.app"), 4319, Path::new("/h/.k0"));
        let dir = std::env::temp_dir().join(format!("k0-mac-plist-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("agent.plist");
        std::fs::write(&file, agent.plist()).unwrap();
        let lint = Cmd::new("/usr/bin/plutil", &["-lint", &file.to_string_lossy()]).run();
        let binary =
            Cmd::new("/usr/bin/plutil", &["-extract", "ProgramArguments.0", "raw", "-o", "-", &file.to_string_lossy()])
                .run();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(lint.is_ok(), "{lint:?}");
        assert_eq!(binary.unwrap().trim(), agent.binary.to_string_lossy());
    }

    #[test]
    fn escapes_xml() {
        assert_eq!(xml(r#"a<b>&'""#), "a&lt;b&gt;&amp;&apos;&quot;");
    }

    #[test]
    fn registers_again_only_when_it_changed() {
        let agent = Agent::new(Path::new(DESK), 4319, Path::new("/h/.k0"));
        assert!(agent.differs_from(None));
        assert!(!agent.differs_from(Some(&agent.plist())));
        let old = Agent { binary: "/h/.k0/dictate/k0 Dictate.app/Contents/MacOS/k0-dictate".into(), ..agent.clone() };
        assert!(agent.differs_from(Some(&old.plist())));
        let other_port = Agent { port: 4320, ..agent.clone() };
        assert!(agent.differs_from(Some(&other_port.plist())));
    }

    #[test]
    fn launchctl_command_lines() {
        let plist = plist_path(Path::new("/Users/me"));
        let lines: Vec<String> = register_commands(501, &plist).iter().map(Cmd::to_string).collect();
        assert_eq!(
            lines,
            [
                "/usr/bin/pkill -x k0-dictate",
                "/bin/launchctl bootout gui/501/com.k0.dictate",
                "/bin/launchctl bootstrap gui/501 /Users/me/Library/LaunchAgents/com.k0.dictate.plist",
            ]
        );
        let lines: Vec<String> = unregister_commands(501).iter().map(Cmd::to_string).collect();
        assert_eq!(lines, ["/bin/launchctl bootout gui/501/com.k0.dictate", "/usr/bin/pkill -x k0-dictate"]);
        assert_eq!(kickstart(501, false).to_string(), "/bin/launchctl kickstart gui/501/com.k0.dictate");
        assert_eq!(kickstart(501, true).to_string(), "/bin/launchctl kickstart -k gui/501/com.k0.dictate");
        assert_eq!(print(501).to_string(), "/bin/launchctl print gui/501/com.k0.dictate");
        assert!(bootout(501).may_fail && !bootstrap(501, &plist).may_fail);
    }

    #[test]
    fn permission_reset_names_the_helper() {
        let lines: Vec<String> = reset_permissions().iter().map(Cmd::to_string).collect();
        assert_eq!(
            lines,
            ["/usr/bin/tccutil reset Microphone com.k0.dictate", "/usr/bin/tccutil reset Accessibility com.k0.dictate"]
        );
        assert_eq!(
            designated_requirement(&helper_app(Path::new(DESK))).args[..2],
            ["-d".to_string(), "-r-".to_string()]
        );
    }

    #[test]
    fn a_new_signature_loses_the_grants_and_the_same_one_keeps_them() {
        let out = "# designated => identifier \"com.k0.dictate\" and anchor apple generic\n";
        assert_eq!(read_requirement(out).as_deref(), Some("identifier \"com.k0.dictate\" and anchor apple generic"));
        assert_eq!(read_requirement("designated => cdhash H\"ab\"\n").as_deref(), Some("cdhash H\"ab\""));
        assert_eq!(read_requirement("nothing"), None);
        assert!(!grants_are_lost(Some("a"), Some("a")), "a release after a release");
        assert!(grants_are_lost(Some("a"), Some("b")));
        assert!(!grants_are_lost(None, Some("b")), "no dictation before");
        assert!(!grants_are_lost(Some("a"), None), "none after");
    }

    #[test]
    fn a_release_is_known_by_its_team() {
        let asked = check_release_signature(Path::new(DESK)).to_string();
        assert!(asked.contains("anchor apple generic") && asked.contains("1.2.840.113635.100.6.1.13"), "{asked}");
        assert!(asked.contains("subject.OU] = \"9LWY4G2YYT\""), "{asked}");
        let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/mac-app.sh")).unwrap();
        assert!(script.contains(&format!("\nteam={TEAM}\n")), "the script signs with the team the updater looks for");
    }

    // Nothing of Apple's own is k0's, and codesign understands what it is asked: a requirement it
    // could not read would fail on every bundle, a release's too.
    #[cfg(target_os = "macos")]
    #[test]
    fn somebody_elses_app_is_not_a_release_of_k0() {
        let why = check_release_signature(Path::new("/System/Applications/Calculator.app")).run().unwrap_err();
        assert!(why.contains("failed to satisfy specified code requirement"), "{why}");
    }
}

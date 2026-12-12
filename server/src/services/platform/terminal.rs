//! `platform/darwin/terminal.js` and `platform/shared/command.js`: Terminal.app driven by
//! AppleScript — windows by id, titles, the clipboard paste, the font size, the screen read back —
//! and the one shell line a terminal is handed.
//!
//! Every `osascript`, `pbcopy` and `pbpaste` goes through `app.run`: nothing here starts a process
//! of its own. Off macOS each function answers the way the `unsupported` adapter of
//! `platform/index.js` does.

use crate::App;
use crate::services::run::{self, Cmd, SIGTERM};
use k0_core::js;
use serde_json::{Value, json};
use std::time::Duration;

const MAC: bool = cfg!(target_os = "macos");

/// `capabilities` of terminal.js (everything, on macOS), or `NO_CAPABILITIES.terminal`.
pub fn capabilities(_app: &App) -> Value {
    let on = MAC;
    json!({"windows": on, "font": on, "readScreen": on, "pasteWithoutSending": on, "title": on, "commands": on})
}

fn osascript() -> String {
    run::which("osascript", &["/usr/bin/osascript"]).unwrap_or_else(|| "osascript".into())
}
fn pbcopy() -> String {
    run::which("pbcopy", &["/usr/bin/pbcopy"]).unwrap_or_else(|| "pbcopy".into())
}
fn pbpaste() -> String {
    run::which("pbpaste", &["/usr/bin/pbpaste"]).unwrap_or_else(|| "pbpaste".into())
}

/// `osascript -e <script>`, through the runner.
fn script(app: &App, text: &str, timeout: Option<Duration>) -> Result<String, String> {
    let mut c = Cmd::new(osascript()).arg("-e").arg(text);
    if let Some(t) = timeout {
        c = c.timeout(t);
    }
    app.run.run(&c).result()
}

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// `asq(s)`: escape for an AppleScript string literal.
pub fn asq(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// `COVERAGE`: how much of the free screen a window takes; the rest is margin to click past it.
pub const COVERAGE: f64 = 0.9;

/// `PASS_TIMEOUT`: Terminal answers a pass over its windows in its own time.
pub const PASS_TIMEOUT: Duration = Duration::from_millis(20_000);

/// `Number(x)` of a handle as JavaScript reads it: a window id, or 0 for anything that is not one.
fn number(handle: Option<&str>) -> f64 {
    match handle {
        None => 0.0,
        Some(h) => {
            let n = js::str_to_number(h);
            if n.is_nan() { 0.0 } else { n }
        }
    }
}

/// `defaultFontSize()`: the profile's font size, asked once and then remembered.
pub fn default_font_size(app: &App) -> f64 {
    if !MAC {
        return 12.0;
    }
    if let Some(f) = *app.svc.launcher.default_font.lock().unwrap() {
        return f;
    }
    let out = app
        .run
        .run(&Cmd::new(osascript()).arg("-e").arg("tell application \"Terminal\" to get font size of default settings"))
        .quiet();
    let n = js::str_to_number(js::trim(&out));
    let f = if n.is_nan() || n == 0.0 { 12.0 } else { n };
    *app.svc.launcher.default_font.lock().unwrap() = Some(f);
    f
}

/// `geometry(coverage)`: where a window goes and how big it is, leaving `x1, y1, w, h` behind.
pub fn geometry(coverage: Option<f64>) -> String {
    let c = js::number_text(coverage.unwrap_or(COVERAGE));
    format!(
        r#"
use framework "AppKit"
use scripting additions

-- visibleFrame is already net of the menu bar and the Dock, so the margin computed
-- below never ends up underneath either of them.
set scr to current application's NSScreen's mainScreen()
set frameH to item 2 of item 2 of (scr's frame() as list)
set {{{{vx, vy}}, {{vw, vh}}}} to (scr's visibleFrame() as list)
set w to round (vw * {c})
set h to round (vh * {c})
set x1 to round (vx + (vw - w) / 2)
-- NSScreen counts from the bottom, Terminal from the top: this converts between them.
set y1 to round (frameH - (vy + vh) + (vh - h) / 2)
"#
    )
}

/// The script `open` sends: screen read before `activate`, font before bounds, bounds before the
/// command runs. Kept apart so a test can read it.
pub fn open_script(command: &str, title: &str, font: f64, coverage: Option<f64>) -> String {
    format!(
        r#"{}
tell application "Terminal"
  activate
  do script ""
  set win to front window
  set font size of tab 1 of win to {}
  set bounds of win to {{x1, y1, x1 + w, y1 + h}}
  do script "{}" in tab 1 of win
  -- The story's name in the title bar, not the command line with the session id in it.
  set custom title of tab 1 of win to "{}"
  set winId to id of win
end tell
return winId as string"#,
        geometry(coverage),
        js::number_text(font),
        asq(command),
        asq(title)
    )
}

/// `open({command, title, fontSize, coverage})`: a new Terminal.app window, centred, sized, and
/// only then the command run in it. Answers the window id.
pub fn open(app: &App, command: &str, title: &str, font_size: Option<f64>, coverage: Option<f64>) -> Result<String, String> {
    if !MAC {
        return Err(format!("k0 cannot open terminals on {} yet.", std::env::consts::OS));
    }
    let font = font_size.unwrap_or_else(|| default_font_size(app));
    let out = script(app, &open_script(command, title, font, coverage), Some(Duration::from_millis(30_000)))?;
    Ok(js::trim(&out).to_string())
}

/// `ids(handles)`: the distinct window ids among the handles, in order; anything else dropped.
pub fn ids(handles: &[Option<String>]) -> Vec<f64> {
    let mut out: Vec<f64> = vec![];
    for h in handles {
        let n = number(h.as_deref());
        if n != 0.0 && !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// `windowPass(preamble, body, list)`: one walk over Terminal's own windows, touching those whose
/// id is in the list, counting as it goes.
pub fn window_pass(preamble: &str, body: impl Fn(&str) -> String, list: &[f64]) -> String {
    let wanted = list.iter().map(|n| js::number_text(*n)).collect::<Vec<_>>().join(", ");
    format!(
        "{preamble}\nset wanted to {{{wanted}}}\nset touched to 0\ntell application \"Terminal\"\n  repeat with win in windows\n    if (id of win) is in wanted then{}\n      set touched to touched + 1\n    end if\n  end repeat\nend tell\nreturn touched as string",
        body("win")
    )
}

/// `eachWindow(preamble, body, list)`: `{touched}`, or `{touched: 0, error}` with the first line
/// of what went wrong.
fn each_window(app: &App, preamble: &str, body: impl Fn(&str) -> String, list: &[f64]) -> Value {
    match script(app, &window_pass(preamble, body, list), Some(PASS_TIMEOUT)) {
        Ok(out) => {
            let n = js::str_to_number(js::trim(&out));
            json!({"touched": if n.is_nan() { js::num(0.0) } else { js::num(n) }})
        }
        Err(e) => json!({"touched": 0, "error": js::trim(e.split('\n').next().unwrap_or("")).to_string()}),
    }
}

/// `applyMode(handles, {fontSize, coverage})`: the text and the window size in one pass.
pub fn apply_mode(app: &App, handles: &[Option<String>], font_size: Option<f64>, coverage: Option<f64>) -> Value {
    if !MAC {
        return json!({"touched": 0});
    }
    let list = ids(handles);
    if list.is_empty() {
        return json!({"touched": 0});
    }
    let font = js::number_text(font_size.unwrap_or_else(|| default_font_size(app)));
    each_window(
        app,
        &geometry(coverage),
        |win| format!("\n      set font size of tab 1 of {win} to {font}\n      set bounds of {win} to {{x1, y1, x1 + w, y1 + h}}"),
        &list,
    )
}

/// `relayout(handles, {coverage})`: every window back in the middle of the screen there is now.
pub fn relayout(app: &App, handles: &[Option<String>], coverage: Option<f64>) -> Value {
    if !MAC {
        return json!({"touched": 0});
    }
    let list = ids(handles);
    if list.is_empty() {
        return json!({"touched": 0});
    }
    each_window(app, &geometry(coverage), |win| format!("\n      set bounds of {win} to {{x1, y1, x1 + w, y1 + h}}"), &list)
}

/// `setTitle(handle, title)`: the name in the window's title bar.
pub fn set_title(app: &App, handle: Option<&str>, title: &str) -> bool {
    if !MAC {
        return false;
    }
    let id = number(handle);
    if id == 0.0 {
        return false;
    }
    script(
        app,
        &format!(
            "tell application \"Terminal\" to set custom title of tab 1 of window id {} to \"{}\"",
            js::number_text(id),
            asq(title)
        ),
        None,
    )
    .is_ok()
}

fn raise(id: f64) -> String {
    format!(
        "\ntell application \"Terminal\"\n  activate\n  set w to window id {}\n  set miniaturized of w to false\n  set index of w to 1\nend tell",
        js::number_text(id)
    )
}

/// `byTitle(title)`: the window whose tab carries this custom title, as an id.
fn by_title(app: &App, title: &str) -> Option<String> {
    if title.is_empty() {
        return None;
    }
    let s = format!(
        "\ntell application \"Terminal\"\n  repeat with w in windows\n    try\n      if custom title of tab 1 of w is \"{}\" then return id of w as string\n    end try\n  end repeat\nend tell\nreturn \"\"",
        asq(title)
    );
    script(app, &s, None).ok().map(|o| js::trim(&o).to_string()).filter(|o| !o.is_empty())
}

/// `focus(handle, title)`: the window brought up, found again by its title when the id is stale.
/// `{ok: true}`, `{ok: true, handle}` when found by name, or `{ok: false, error}`.
pub fn focus(app: &App, handle: Option<&str>, title: &str) -> Value {
    if !MAC {
        return json!({"ok": false, "error": format!("Not supported on {}", std::env::consts::OS)});
    }
    let id = number(handle);
    if id != 0.0 && script(app, &raise(id), None).is_ok() {
        return json!({"ok": true});
    }
    let Some(found) = by_title(app, title) else {
        return json!({"ok": false, "error": if id != 0.0 { "That window is gone" } else { "This story has no terminal window of its own" }});
    };
    let n = js::str_to_number(&found);
    match script(app, &raise(if n.is_nan() { 0.0 } else { n }), None) {
        Ok(_) => json!({"ok": true, "handle": found}),
        Err(_) => json!({"ok": false, "error": "That window is gone"}),
    }
}

/// `close({handle, pid})`: the session stopped first (SIGTERM, up to two seconds to go), then the
/// window closed without saving.
pub fn close(app: &App, handle: Option<&str>, pid: Option<i64>) -> Value {
    if !MAC {
        return json!({"closed": false});
    }
    stop_pid(app, pid);
    let id = number(handle);
    if id == 0.0 {
        return json!({"closed": false});
    }
    let ok = script(
        app,
        &format!("tell application \"Terminal\" to close (every window whose id is {}) saving no", js::number_text(id)),
        None,
    )
    .is_ok();
    json!({"closed": ok})
}

/// The first half of `close`: `process.kill(pid, 'SIGTERM')`, then a moment for it to go.
pub fn stop_pid(app: &App, pid: Option<i64>) {
    let Some(pid) = pid.filter(|p| *p > 0 && *p <= i32::MAX as i64) else { return };
    if app.run.signal(pid as i32, SIGTERM).is_err() {
        return;
    }
    for _ in 0..20 {
        sleep_ms(100);
        if app.run.signal(pid as i32, 0).is_err() {
            break;
        }
    }
}

/// `readScreen(handle)`: what is printed in the window right now, or `None` when it is gone.
pub fn read_screen(app: &App, handle: Option<&str>) -> Option<String> {
    if !MAC {
        return None;
    }
    let id = number(handle);
    if id == 0.0 {
        return None;
    }
    script(app, &format!("tell application \"Terminal\" to get contents of tab 1 of window id {}", js::number_text(id)), None)
        .ok()
}

/// `paste(text, handle)`: the prompt left unsent, through the clipboard and ⌘V; the clipboard
/// given back. `Err` only where Node's `execFileSync(pbcopy)` would throw.
pub fn paste(app: &App, text: &str, handle: Option<&str>) -> Result<Value, String> {
    if !MAC {
        return Ok(json!({"pasted": false}));
    }
    let previous = app.run.run(&Cmd::new(pbpaste())).quiet();
    app.run.run(&Cmd::new(pbcopy()).stdin(text.as_bytes().to_vec())).result()?;
    let id = number(handle);
    let s = format!(
        "\ntell application \"Terminal\"\n  activate\n  try\n    set index of window id {} to 1\n  end try\nend tell\ndelay 0.2\ntell application \"System Events\" to keystroke \"v\" using command down",
        js::number_text(if id == 0.0 { 1.0 } else { id })
    );
    match script(app, &s, None) {
        Ok(_) => {
            sleep_ms(300);
            let now = app.run.run(&Cmd::new(pbpaste()));
            if now.ok() && now.text() == text {
                app.run.run(&Cmd::new(pbcopy()).stdin(previous.into_bytes()));
            }
            Ok(json!({"pasted": true}))
        }
        Err(err) => {
            app.run.run(&Cmd::new(pbcopy()).stdin(previous.into_bytes()));
            Ok(json!({"pasted": false, "error": js::trim(&err).to_string()}))
        }
    }
}

/// `type(text, handle)`: `do script` into the window, which always sends it.
pub fn type_text(app: &App, text: &str, handle: Option<&str>) -> Value {
    if !MAC {
        return json!({"written": false});
    }
    let id = number(handle);
    if id == 0.0 {
        return json!({"written": false});
    }
    match script(
        app,
        &format!("tell application \"Terminal\" to do script \"{}\" in tab 1 of window id {}", asq(text), js::number_text(id)),
        None,
    ) {
        Ok(_) => json!({"written": true}),
        Err(err) => json!({"written": false, "error": js::trim(&err).to_string()}),
    }
}

/// `keyboard()`: the frontmost process, and Terminal's front window when it is Terminal.
fn keyboard(app: &App) -> (String, Option<f64>) {
    let front = script(
        app,
        "tell application \"System Events\" to get name of first application process whose frontmost is true",
        None,
    )
    .map(|o| js::trim(&o).to_string())
    .unwrap_or_default();
    let mut window = None;
    if front == "Terminal" {
        if let Ok(o) = script(app, "tell application \"Terminal\" to get id of front window", None) {
            let n = js::str_to_number(js::trim(&o));
            if !n.is_nan() && n != 0.0 {
                window = Some(n);
            }
        }
    }
    (front, window)
}

/// `command(text, handle, {ready, verify})`: a slash command typed key by key into the session —
/// only when its window already has the keyboard, verified before Enter, cleared when it did not
/// land clean. `{sent: true}` or `{sent: false, why}`.
pub fn command(
    app: &App,
    text: &str,
    handle: Option<&str>,
    ready: &dyn Fn(Option<&str>) -> bool,
    verify: &dyn Fn(Option<&str>) -> bool,
) -> Value {
    if !MAC {
        return json!({"sent": false, "why": format!("Not supported on {}", std::env::consts::OS)});
    }
    let id = number(handle);
    if id == 0.0 {
        return json!({"sent": false, "why": "This story has no terminal window of its own"});
    }
    let (front, window) = keyboard(app);
    if front != "Terminal" || window != Some(id) {
        return json!({"sent": false, "why": "The window is not in front"});
    }
    let h = js::number_text(id);
    if !ready(read_screen(app, Some(&h)).as_deref()) {
        return json!({"sent": false, "why": "The input box is not free"});
    }
    let clear = || {
        script(
            app,
            &format!(
                "tell application \"System Events\"\n  repeat {} times\n    key code 51\n  end repeat\nend tell",
                text.encode_utf16().count() + 16
            ),
            None,
        )
    };
    let attempt = || -> Result<Value, String> {
        let mut why = "The keys did not land clean";
        for _ in 0..2 {
            script(app, &format!("tell application \"System Events\" to keystroke \"{}\"", asq(text)), None)?;
            sleep_ms(400);
            if verify(read_screen(app, Some(&h)).as_deref()) {
                for _ in 0..2 {
                    script(app, "tell application \"System Events\" to key code 36", None)?;
                    sleep_ms(400);
                    if !verify(read_screen(app, Some(&h)).as_deref()) {
                        return Ok(json!({"sent": true}));
                    }
                }
                why = "Enter did not go in";
            }
            clear()?;
        }
        Ok(json!({"sent": false, "why": why}))
    };
    attempt().unwrap_or_else(|e| json!({"sent": false, "why": js::trim(&e).to_string()}))
}

// ── platform/shared/command.js ───────────────────────────────────────────────

/// `envPairs(env)`: a name that is not plainly a name is refused before it reaches a shell.
fn env_pairs<'a>(env: &'a [(&'a str, &'a str)]) -> Result<&'a [(&'a str, &'a str)], String> {
    for (name, _) in env {
        let mut cs = name.chars();
        let ok = matches!(cs.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
            && cs.all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !ok {
            return Err(format!("not an environment variable name: {}", js::stringify(&Value::from(*name))));
        }
    }
    Ok(env)
}

/// `posixQuote(s)`: POSIX single quotes.
pub fn posix_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// `posixCommand({cwd, bin, args, env})`: `cd '<cwd>' && env NAME='v' '<bin>' '<arg>'…`.
pub fn posix_command(cwd: &str, bin: &str, args: &[String], env: &[(&str, &str)]) -> Result<String, String> {
    let pairs: Vec<String> = env_pairs(env)?.iter().map(|(n, v)| format!("{n}={}", posix_quote(v))).collect();
    let mut parts = vec!["cd".to_string(), posix_quote(cwd), "&&".to_string()];
    if !pairs.is_empty() {
        parts.push("env".into());
        parts.extend(pairs);
    }
    parts.push(posix_quote(bin));
    parts.extend(args.iter().map(|a| posix_quote(a)));
    Ok(parts.join(" "))
}

/// `powershellQuote(s)`.
pub fn powershell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// `powershellCommand({cwd, bin, args, env})`.
pub fn powershell_command(cwd: &str, bin: &str, args: &[String], env: &[(&str, &str)]) -> Result<String, String> {
    let mut parts = vec![format!("Set-Location {};", powershell_quote(cwd))];
    for (n, v) in env_pairs(env)? {
        parts.push(format!("$env:{n}={};", powershell_quote(v)));
    }
    parts.push("&".into());
    parts.push(powershell_quote(bin));
    parts.extend(args.iter().map(|a| powershell_quote(a)));
    Ok(parts.join(" "))
}

/// `buildCommand`: the POSIX line on macOS.
pub fn build_command(cwd: &str, bin: &str, args: &[String], env: &[(&str, &str)]) -> Result<String, String> {
    posix_command(cwd, bin, args, env)
}

#[cfg(test)]
mod tests {
    use super::*;

    // windows.test.mjs — the pass over the windows.
    fn body(win: &str) -> String {
        format!("\n      set font size of tab 1 of {win} to 22")
    }
    fn pass(ids: &[f64]) -> String {
        window_pass("GEOMETRY", body, ids)
    }

    #[test]
    fn the_pass_over_the_windows() {
        let many: Vec<f64> = (1..=300).map(|i| i as f64).collect();
        assert_eq!(pass(&many).matches("repeat with win in windows").count(), 1, "the script walks the open windows once");
        assert!(!pass(&many).contains("window id"), "and never asks for a window by id");
        assert_eq!(pass(&many).matches("set font size").count(), 1, "so the body is written once, not once per handle");
        assert!(pass(&[1.0, 2.0, 3.0]).contains("set wanted to {1, 2, 3}"), "every handle is named in the list to match");
        assert!(pass(&[1.0]).starts_with("GEOMETRY\n"), "the geometry comes first");
        assert!(pass(&[1.0]).ends_with("return touched as string"), "the script hands back what it really touched");
        assert!(pass(&[1.0]).contains("set touched to touched + 1"), "counting as it goes");
    }

    #[test]
    fn handles_become_window_ids() {
        let h = |s: &str| Some(s.to_string());
        assert_eq!(ids(&[h("12"), None, h("desk:abc"), h("12"), h("7"), h("")]), vec![12.0, 7.0]);
        assert!(geometry(None).contains("round (vw * 0.9)"));
        assert!(geometry(None).contains("set {{vx, vy}, {vw, vh}} to"));
        assert_eq!(asq(r#"a "b" \c"#), r#"a \"b\" \\c"#);
    }

    // command.test.mjs — the one line a terminal is handed.
    #[test]
    fn posix() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            posix_command("/My Projects/k0", "/bin/claude", &a(&["-n", "Fix-Now"]), &[]).unwrap(),
            "cd '/My Projects/k0' && '/bin/claude' '-n' 'Fix-Now'",
            "with no variables the line is the one it always was"
        );
        assert_eq!(posix_command("/p", "claude", &[], &[]).unwrap(), "cd '/p' && 'claude'", "an empty set of variables changes nothing");
        assert_eq!(
            posix_command("/p", "claude", &a(&["-n", "x"]), &[("CLAUDE_CODE_ENABLE_TODO_TOOLS", "1")]).unwrap(),
            "cd '/p' && env CLAUDE_CODE_ENABLE_TODO_TOOLS='1' 'claude' '-n' 'x'",
            "a variable goes in front of the program, through env"
        );
        assert_eq!(
            posix_command("/p", "claude", &[], &[("NOTE", "it's")]).unwrap(),
            "cd '/p' && env NOTE='it'\\''s' 'claude'",
            "a value with a quote in it survives"
        );
        assert!(posix_command("/p", "claude", &[], &[("X; rm -rf ~", "1")]).is_err(), "a name that is not a name is refused");
    }

    #[test]
    fn powershell() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            powershell_command("C:\\k0", "claude.exe", &a(&["-n", "x"]), &[]).unwrap(),
            "Set-Location 'C:\\k0'; & 'claude.exe' '-n' 'x'",
            "with no variables the line is the one it always was"
        );
        assert_eq!(
            powershell_command("C:\\k0", "claude.exe", &[], &[("CLAUDE_CODE_ENABLE_TODO_TOOLS", "1")]).unwrap(),
            "Set-Location 'C:\\k0'; $env:CLAUDE_CODE_ENABLE_TODO_TOOLS='1'; & 'claude.exe'",
            "a variable is set before the program runs"
        );
        assert_eq!(
            powershell_command("C:\\k0", "claude.exe", &[], &[("NOTE", "it's")]).unwrap(),
            "Set-Location 'C:\\k0'; $env:NOTE='it''s'; & 'claude.exe'",
            "a value with a quote in it survives"
        );
        assert!(powershell_command("C:\\k0", "claude.exe", &[], &[("X=1; calc", "1")]).is_err(), "a name that is not a name is refused");
    }
}

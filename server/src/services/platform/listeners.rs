//! `platform/darwin/servers.js`, `platform/shared/servers.js` and `platform/shared/listeners.js`:
//! who listens on which port (lsof), where a process is working from, the login shell a dev
//! server starts in, and how one is stopped with everything it started.
//!
//! Nothing here opens a socket. It asks the operating system who is already holding one — see
//! the rule about network requests in CLAUDE.md. Every question goes through `app.run`.

use super::metrics::PidMap;
use crate::App;
use crate::services::run::{Cmd, which};
use k0_core::js;
use serde_json::{Map, Value, json};
use std::time::Duration;

/// `LSOF()`.
pub fn lsof() -> Option<String> {
    which("lsof", &["/usr/sbin/lsof", "/usr/bin/lsof"])
}

fn ps() -> Option<String> {
    which("ps", &["/bin/ps", "/usr/bin/ps"])
}

/// Asking the whole machine who is listening is not free, so the caller does it rarely.
const TIMEOUT: Duration = Duration::from_millis(8000);

/// `servers.capabilities()` of darwin/servers.js: probed rather than declared, because a Mac with
/// a locked-down /usr/sbin has to say so instead of showing every server as off.
pub fn capabilities(_app: &App) -> Value {
    let has = lsof().is_some();
    json!({"run": true, "ports": has, "adopt": has})
}

/// The `servers.ports` note of darwin/index.js, when lsof is missing.
pub fn notes(app: &App) -> Map<String, Value> {
    let mut n = Map::new();
    if capabilities(app)["ports"] != Value::Bool(true) {
        n.insert(
            "servers.ports".into(),
            "lsof was not found on this Mac. It ships with macOS, so something has removed or blocked it — without it k0 cannot see which port a dev server is listening on, or recognise one you started yourself.".into(),
        );
    }
    n
}

// ── The parsers ──────────────────────────────────────────────────────────────

/// lsof's field format: `p<pid>` opens a process and every line after it belongs to it until the
/// next `p`. Anything that is not the field being read is stepped over.
fn each_field(out: &str, field: char, mut take: impl FnMut(i64, &str)) {
    let mut pid: Option<i64> = None;
    for line in out.split('\n') {
        let Some(first) = line.chars().next() else { continue };
        if first == 'p' {
            let n = js::str_to_number(&line[1..]);
            pid = if js::is_integer(n) && n > 0.0 { Some(n as i64) } else { None };
        } else if first == field {
            if let Some(p) = pid {
                take(p, &line[first.len_utf8()..]);
            }
        }
    }
}

/// `portOf(address)`: `*:4321`, `127.0.0.1:4321`, `[::1]:4321`. The last colon is the separator
/// in all three.
pub fn port_of(address: &str) -> Option<i64> {
    let at = address.rfind(':')?;
    let tail = &address[at + 1..];
    if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port = js::str_to_number(tail);
    if port > 0.0 && port < 65536.0 { Some(port as i64) } else { None }
}

fn add(ports: &mut PidMap<Vec<i64>>, pid: i64, port: i64) {
    if !ports.contains(pid) {
        ports.insert(pid, vec![]);
    }
    let set = ports.get_mut(pid).unwrap();
    if !set.contains(&port) {
        set.push(port);
    }
}

/// `parseListeners(out)`: `lsof -nP -iTCP -sTCP:LISTEN -F pn` as pid → the ports it holds open
/// (a set: IPv4 and IPv6 fold together).
pub fn parse_listeners(out: &str) -> PidMap<Vec<i64>> {
    let mut ports = PidMap::new();
    each_field(out, 'n', |pid, address| {
        if let Some(port) = port_of(address) {
            add(&mut ports, pid, port);
        }
    });
    ports
}

/// `parseCwds(out)`: `lsof -a -d cwd -p 1,2,3 -F n` as pid → the directory it works from.
pub fn parse_cwds(out: &str) -> PidMap<String> {
    let mut cwds = PidMap::new();
    each_field(out, 'n', |pid, dir| {
        if !cwds.contains(pid) && !dir.is_empty() {
            cwds.insert(pid, dir.to_string());
        }
    });
    cwds
}

/// `parseSs(out)`: `ss -H -ltnp`, the answer on a Linux with no lsof.
pub fn parse_ss(out: &str) -> PidMap<Vec<i64>> {
    let mut ports = PidMap::new();
    for line in out.split('\n') {
        let cols: Vec<&str> = js::trim(line).split(js::is_js_space_pub).filter(|c| !c.is_empty()).collect();
        if cols.len() < 4 {
            continue;
        }
        let Some(port) = port_of(cols[3]) else { continue };
        let mut rest = line;
        while let Some(at) = rest.find("pid=") {
            rest = &rest[at + 4..];
            let d: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if d.is_empty() {
                continue;
            }
            let pid = js::str_to_number(&d) as i64;
            if pid != 0 {
                add(&mut ports, pid, port);
            }
        }
    }
    ports
}

/// `parseNetTcp(out)`: `Get-NetTCPConnection -State Listen | ConvertTo-Csv`, on Windows.
pub fn parse_net_tcp(out: &str) -> PidMap<Vec<i64>> {
    let mut ports = PidMap::new();
    for line in out.split('\n') {
        let t = js::trim(line);
        let Some((a, b)) = t.split_once(',') else { continue };
        let cell = |s: &str| -> Option<f64> {
            let s = js::trim(s);
            let s = s.strip_prefix('"').unwrap_or(s);
            let s = s.strip_suffix('"').unwrap_or(s);
            if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) { None } else { Some(js::str_to_number(s)) }
        };
        // `^"?(\d+)"?\s*,\s*"?(\d+)"?\s*$` on the trimmed line.
        let (Some(port), Some(pid)) = (cell(a), cell(b)) else { continue };
        if pid == 0.0 || port <= 0.0 || port >= 65536.0 {
            continue;
        }
        add(&mut ports, pid as i64, port as i64);
    }
    ports
}

// ── The askings ──────────────────────────────────────────────────────────────

fn quiet(app: &App, bin: &str, args: Vec<String>, timeout: Option<Duration>) -> String {
    let mut c = Cmd::new(bin).args(args);
    if let Some(t) = timeout {
        c = c.timeout(t);
    }
    app.run.run(&c).quiet()
}

/// `lsofListeners()`: everything holding a TCP port open.
pub fn listeners(app: &App) -> PidMap<Vec<i64>> {
    let Some(bin) = lsof() else { return PidMap::new() };
    parse_listeners(&quiet(
        app,
        &bin,
        ["-nP", "-iTCP", "-sTCP:LISTEN", "-F", "pn"].map(String::from).to_vec(),
        Some(TIMEOUT),
    ))
}

/// `lsofCwds(pids)`: where each of these processes is working from.
pub fn cwds(app: &App, pids: &[i64]) -> PidMap<String> {
    let Some(bin) = lsof() else { return PidMap::new() };
    if pids.is_empty() {
        return PidMap::new();
    }
    let list = pids.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
    parse_cwds(&quiet(
        app,
        &bin,
        vec!["-a".into(), "-d".into(), "cwd".into(), "-p".into(), list, "-F".into(), "n".into()],
        Some(TIMEOUT),
    ))
}

/// `pgidOf(pid)`: the process group a pid belongs to, or None when it is gone.
pub fn pgid_of(app: &App, pid: i64) -> Option<i64> {
    let bin = ps()?;
    if pid == 0 {
        return None;
    }
    let out = quiet(app, &bin, vec!["-o".into(), "pgid=".into(), "-p".into(), pid.to_string()], None);
    let n = js::str_to_number(js::trim(&out));
    if js::is_integer(n) && n > 1.0 { Some(n as i64) } else { None }
}

/// `shell(command)`: a LOGIN shell, so a version manager's PATH and the project's `.nvmrc` are in
/// force — under a launch agent the inherited PATH is barely more than /usr/bin:/bin.
pub fn shell(command: &str) -> (String, Vec<String>) {
    let file = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into());
    (file, vec!["-lc".into(), command.to_string()])
}

/// `stop(root, pids, signal)`: the whole group when `root` leads it — a server k0 started is
/// detached and always does — and otherwise the pids one by one, youngest first, so a server
/// typed into a shell without job control never takes the user's terminal down with it.
pub fn stop(app: &App, root: i64, pids: &[i64], sig: i32) -> bool {
    if root == 0 {
        return false;
    }
    if let Some(pgid) = pgid_of(app, root) {
        if pgid == root && app.run.signal(-(pgid as i32), sig).is_ok() {
            return true;
        }
    }
    let mut all: Vec<i64> = vec![];
    for p in pids.iter().copied().chain(std::iter::once(root)) {
        if !all.contains(&p) {
            all.push(p);
        }
    }
    all.sort_by(|a, b| b.cmp(a));
    let mut touched = false;
    for pid in all {
        if !app.run.alive(pid) {
            continue;
        }
        if app.run.signal(pid as i32, sig).is_ok() {
            touched = true;
        }
    }
    touched
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ports_of(m: &PidMap<Vec<i64>>, pid: i64) -> String {
        let mut v = m.get(pid).cloned().unwrap_or_default();
        v.sort();
        v.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",")
    }

    // ── Reading the sockets, from lsof ──
    #[test]
    fn reading_the_sockets_from_lsof() {
        let lsof = ["p635", "f10", "n*:49168", "f11", "n*:49168", "p5864", "f17", "n127.0.0.1:4319", "p8859", "f80", "n[::1]:3000", "f95", "n*:57621"].join("\n");
        let ports = parse_listeners(&lsof);
        assert_eq!(ports.len(), 3, "three processes are listening");
        assert_eq!(ports_of(&ports, 635), "49168", "a port held twice is still one port");
        assert_eq!(ports_of(&ports, 5864), "4319", "the port is read off the address");
        assert_eq!(ports_of(&ports, 8859), "3000,57621", "an IPv6 address is not two ports");
        assert_eq!(parse_listeners("").len(), 0, "nothing listening parses to nothing");
        assert_eq!(parse_listeners("n*:4321").len(), 0, "an orphan address is not attributed");

        assert_eq!(port_of("127.0.0.1:4321"), Some(4321), "a plain address");
        assert_eq!(port_of("*:4321"), Some(4321), "a wildcard address");
        assert_eq!(port_of("[::1]:4321"), Some(4321), "an IPv6 address");
        assert_eq!(port_of("/tmp/some.sock"), None, "an address with no port");
        assert_eq!(port_of("*:*"), None, "a port that is not a number");
        assert_eq!(port_of("*:70000"), None, "a port past the end of the range");
    }

    // ── Where a process is working from ──
    #[test]
    fn where_a_process_is_working_from() {
        let cwds = parse_cwds(&["p5864", "fcwd", "n/Users/you/k0", "p900", "fcwd", "n/Users/you/site"].join("\n"));
        assert_eq!(cwds.len(), 2, "one directory each");
        assert_eq!(cwds.get(900).map(String::as_str), Some("/Users/you/site"), "and it is the directory");
        assert_eq!(parse_cwds("").len(), 0, "an empty answer is an empty map");
    }

    // ── Reading the sockets, from ss ──
    #[test]
    fn reading_the_sockets_from_ss() {
        let ss = [
            "LISTEN 0 511  *:4321  *:*  users:((\"node\",pid=1234,fd=20))",
            "LISTEN 0 511  [::]:3000  [::]:*  users:((\"node\",pid=5678,fd=21),(\"node\",pid=5679,fd=21))",
            "LISTEN 0 128  127.0.0.1:631  0.0.0.0:*",
        ]
        .join("\n");
        let ports = parse_ss(&ss);
        assert_eq!(ports_of(&ports, 1234), "4321", "the port comes off the fourth column");
        assert_eq!(
            format!("{}/{}", ports_of(&ports, 5678), ports_of(&ports, 5679)),
            "3000/3000",
            "a shared socket belongs to both holders"
        );
        assert!(!ports.contains(631), "a listener with no process named is skipped");
        assert_eq!(ports.len(), 3, "so only the two are known");
        assert_eq!(parse_ss("").len(), 0, "an empty answer is an empty map");
    }

    // ── Reading the sockets, on Windows ──
    #[test]
    fn reading_the_sockets_on_windows() {
        let netstat = ["\"LocalPort\",\"OwningProcess\"", "\"4321\",\"1234\"", "\"3000\",\"5678\"", "\"70000\",\"9\""].join("\n");
        let ports = parse_net_tcp(&netstat);
        assert_eq!(ports.len(), 2, "the header is not a row");
        assert_eq!(ports_of(&ports, 1234), "4321", "the port belongs to its owner");
        assert!(!ports.contains(9), "a port past the end of the range is dropped");
        assert_eq!(parse_net_tcp("").len(), 0, "an empty answer is an empty map");
    }

    #[test]
    fn the_shell_is_a_login_shell() {
        let (_, args) = shell("npm run dev");
        assert_eq!(args, vec!["-lc", "npm run dev"]);
    }
}

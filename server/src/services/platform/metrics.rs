//! `platform/darwin/metrics.js` and `platform/shared/ps.js`: the process table, memory, swap,
//! pressure. Every reading is a process run through `app.run` (`ps`, `vm_stat`, `sysctl`); the
//! parsers are apart from the asking so they can be proved on captured output.
//!
//! Elsewhere than macOS every reading is the empty one of `unsupported` in platform/index.js.

use crate::App;
use crate::services::run::{Cmd, which};
use k0_core::js;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::time::Duration;

/// `capabilities` of darwin/metrics.js.
pub fn capabilities(_app: &App) -> Value {
    json!({"pressure": true, "swap": true})
}

// ── A map keyed by pid that remembers its order ──────────────────────────────

/// A JavaScript `Map<number, V>`: lookups by pid, iteration in the order things were put in (the
/// order `ps` printed them), which decides who comes first among equals in the lists the board
/// shows.
#[derive(Clone, Debug)]
pub struct PidMap<V> {
    keys: Vec<i64>,
    map: HashMap<i64, V>,
}

impl<V> Default for PidMap<V> {
    fn default() -> Self {
        PidMap { keys: vec![], map: HashMap::new() }
    }
}

impl<V> PidMap<V> {
    pub fn new() -> Self {
        Self::default()
    }
    /// `map.set(k, v)`: a key already there keeps its place.
    pub fn insert(&mut self, k: i64, v: V) {
        if self.map.insert(k, v).is_none() {
            self.keys.push(k);
        }
    }
    pub fn get(&self, k: i64) -> Option<&V> {
        self.map.get(&k)
    }
    pub fn get_mut(&mut self, k: i64) -> Option<&mut V> {
        self.map.get_mut(&k)
    }
    pub fn contains(&self, k: i64) -> bool {
        self.map.contains_key(&k)
    }
    pub fn len(&self) -> usize {
        self.keys.len()
    }
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
    pub fn keys(&self) -> impl Iterator<Item = i64> + '_ {
        self.keys.iter().copied()
    }
    pub fn iter(&self) -> impl Iterator<Item = (i64, &V)> + '_ {
        self.keys.iter().map(move |k| (*k, &self.map[k]))
    }
}

// ── ps ───────────────────────────────────────────────────────────────────────

/// One process, as `ps -axo pid=,ppid=,rss=,time=,command=` describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Proc {
    pub ppid: i64,
    /// Resident memory in bytes.
    pub rss: f64,
    /// CPU seconds since it was born.
    pub cpu: f64,
    pub cmd: String,
}

fn is_space(c: char) -> bool {
    js::is_js_space_pub(c)
}

/// `parsePs(out)`: one line per process — pid, parent, resident memory in KB, CPU time, and the
/// command, which contains spaces and so takes everything that is left.
pub fn parse_ps(out: &str) -> PidMap<Proc> {
    let mut procs = PidMap::new();
    for line in out.split('\n') {
        if let Some((pid, p)) = ps_line(line) {
            procs.insert(pid, p);
        }
    }
    procs
}

/// `/^\s*(\d+)\s+(\d+)\s+(\d+)\s+(\S+)\s+(.*)$/` by hand.
fn ps_line(line: &str) -> Option<(i64, Proc)> {
    // `.` stops at a carriage return, so a line carrying one never reaches `$`.
    if line.contains(['\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    let mut rest = line.trim_start_matches(is_space);
    let digits = |rest: &mut &str| -> Option<String> {
        let n: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if n.is_empty() {
            return None;
        }
        *rest = &rest[n.len()..];
        let after = rest.trim_start_matches(is_space);
        if after.len() == rest.len() {
            return None;
        }
        *rest = after;
        Some(n)
    };
    let pid = digits(&mut rest)?;
    let ppid = digits(&mut rest)?;
    let rss = digits(&mut rest)?;
    let time: String = rest.chars().take_while(|c| !is_space(*c)).collect();
    if time.is_empty() {
        return None;
    }
    rest = &rest[time.len()..];
    let after = rest.trim_start_matches(is_space);
    if after.len() == rest.len() {
        return None;
    }
    Some((
        js::str_to_number(&pid) as i64,
        Proc {
            ppid: js::str_to_number(&ppid) as i64,
            rss: js::str_to_number(&rss) * 1024.0,
            cpu: cpu_seconds(&time),
            cmd: after.to_string(),
        },
    ))
}

/// `cpuSeconds(s)`: `MM:SS.ss` usually, `HH:MM:SS` when it adds up, with a leading `DD-` for
/// processes that have been up for days. Anything else is zero.
pub fn cpu_seconds(s: &str) -> f64 {
    let t = js::trim(s);
    let num = |d: &str| -> Option<f64> {
        if d.is_empty() || !d.bytes().all(|b| b.is_ascii_digit()) { None } else { Some(js::str_to_number(d)) }
    };
    let (days, rest) = match t.split_once('-') {
        Some((d, r)) => match num(d) {
            Some(n) => (n, r),
            None => return 0.0,
        },
        None => (0.0, t),
    };
    let (clock, frac) = match rest.split_once('.') {
        Some((c, f)) => match num(f) {
            Some(_) => (c, f),
            None => return 0.0,
        },
        None => (rest, ""),
    };
    let parts: Vec<&str> = clock.split(':').collect();
    let mut n = vec![];
    for p in &parts {
        match num(p) {
            Some(v) => n.push(v),
            None => return 0.0,
        }
    }
    let base = match n.len() {
        2 => n[0] * 60.0 + n[1],
        3 => n[0] * 3600.0 + n[1] * 60.0 + n[2],
        _ => return 0.0,
    };
    let fraction = if frac.is_empty() { 0.0 } else { js::str_to_number(&format!("0.{frac}")) };
    days * 86400.0 + base + fraction
}

// ── vm_stat and sysctl ───────────────────────────────────────────────────────

/// `parseVmStat(out)`, in bytes: the memory Activity Monitor calls used (anonymous minus
/// purgeable, plus wired, plus compressed), and the file cache apart.
pub fn parse_vm_stat(out: &str) -> Map<String, Value> {
    let page = out
        .find("page size of ")
        .map(|at| &out[at + 13..])
        .map(|r| r.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
        .filter(|d| !d.is_empty())
        .map(|d| js::str_to_number(&d))
        .filter(|n| *n != 0.0)
        .unwrap_or(4096.0);
    let of = |label: &str| -> f64 {
        for line in out.split(['\n', '\r', '\u{2028}', '\u{2029}']) {
            if let Some(r) = line.strip_prefix(label).and_then(|r| r.strip_prefix(':')) {
                let after = r.trim_start_matches(is_space);
                if after.len() == r.len() {
                    continue;
                }
                let d: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !d.is_empty() {
                    return js::str_to_number(&d) * page;
                }
            }
        }
        0.0
    };
    let wired = of("Pages wired down");
    let compressed = of("Pages occupied by compressor");
    let app = (of("Anonymous pages") - of("Pages purgeable")).max(0.0);
    let mut m = Map::new();
    m.insert("used".into(), js::num(app + wired + compressed));
    m.insert("app".into(), js::num(app));
    m.insert("wired".into(), js::num(wired));
    m.insert("compressed".into(), js::num(compressed));
    m.insert("cached".into(), js::num(of("File-backed pages")));
    m
}

/// `parseSwap(out)`: `vm.swapusage: total = 13312.00M  used = 12660.19M  free = 651.81M`, in
/// bytes.
pub fn parse_swap(out: &str) -> (f64, f64) {
    let grab = |k: &str| -> f64 {
        let key = format!("{k} = ");
        let mut from = 0;
        while let Some(at) = out[from..].find(&key) {
            let r = &out[from + at + key.len()..];
            let n: String = r.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            let unit = r[n.len()..].chars().next();
            if !n.is_empty() {
                let mult = match unit {
                    Some('K') => 1024f64,
                    Some('M') => 1024f64.powi(2),
                    Some('G') => 1024f64.powi(3),
                    _ => 0.0,
                };
                if mult > 0.0 {
                    return js::str_to_number(&n) * mult;
                }
            }
            from += at + 1;
        }
        0.0
    };
    (grab("total"), grab("used"))
}

// ── The readings ─────────────────────────────────────────────────────────────

const BIG: Duration = Duration::from_millis(5000);

fn quiet(app: &App, bin: Option<String>, args: &[&str]) -> String {
    match bin {
        Some(b) => app.run.run(&Cmd::new(b).args(args.iter().copied()).timeout(BIG)).quiet(),
        None => String::new(),
    }
}

fn ps_bin() -> Option<String> {
    which("ps", &["/bin/ps"])
}

/// `processes()`.
pub fn processes(app: &App) -> PidMap<Proc> {
    if !cfg!(target_os = "macos") {
        return PidMap::new();
    }
    parse_ps(&quiet(app, ps_bin(), &["-axo", "pid=,ppid=,rss=,time=,command="]))
}

/// `os.totalmem()`: a question to the kernel, not a process.
pub fn total_memory() -> f64 {
    #[cfg(target_os = "macos")]
    {
        let mut size: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        // SAFETY: sysctlbyname with a NUL-terminated name and a buffer of the size it says.
        let r = unsafe {
            libc::sysctlbyname(
                c"hw.memsize".as_ptr(),
                &mut size as *mut u64 as *mut libc::c_void,
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if r == 0 {
            return size as f64;
        }
    }
    0.0
}

/// `memory()`: `{total, used, app, wired, compressed, cached}`.
pub fn memory(app: &App) -> Map<String, Value> {
    let mut m = Map::new();
    if !cfg!(target_os = "macos") {
        for k in ["total", "used", "app", "wired", "compressed", "cached"] {
            m.insert(k.into(), 0.into());
        }
        return m;
    }
    m.insert("total".into(), js::num(total_memory()));
    m.extend(parse_vm_stat(&quiet(app, which("vm_stat", &["/usr/bin/vm_stat"]), &[])));
    m
}

/// `swap()`: `{total, used}`.
pub fn swap(app: &App) -> Value {
    if !cfg!(target_os = "macos") {
        return json!({"total": 0, "used": 0});
    }
    let (total, used) = parse_swap(&quiet(app, which("sysctl", &["/usr/sbin/sysctl"]), &["vm.swapusage"]));
    json!({"total": js::num(total), "used": js::num(used)})
}

/// `pressureLevel()`: the kernel's own judgement — 1 normal, 2 warning, 4 critical.
pub fn pressure_level(app: &App) -> f64 {
    if !cfg!(target_os = "macos") {
        return 1.0;
    }
    let out = quiet(app, which("sysctl", &["/usr/sbin/sysctl"]), &["-n", "kern.memorystatus_vm_pressure_level"]);
    let n = js::str_to_number(js::trim(&out));
    if n.is_nan() || n == 0.0 { 1.0 } else { n }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── CPU time ──
    #[test]
    fn cpu_time() {
        assert_eq!(cpu_seconds("9:40.82"), 580.82, "minutes and seconds, as ps usually writes them");
        assert_eq!(cpu_seconds("136:21.14"), 8181.14, "even when the minutes add up");
        assert_eq!(cpu_seconds("0:00.01"), 0.01, "a process just born");
        assert_eq!(cpu_seconds("2:03:04"), 7384.0, "hours, minutes and seconds");
        assert_eq!(cpu_seconds("1-00:00:10"), 86410.0, "and the days in front");
        assert_eq!(cpu_seconds("anything"), 0.0, "something unintelligible is worth zero");
        assert_eq!(cpu_seconds(""), 0.0, "and so is nothing at all");
    }

    pub const PS: &str = "    1     0   5680 136:21.14 /sbin/launchd
 45913 45020 285840   8:20.34 /home/you/.local/bin/claude
 45945 45913   9216   0:01.00 npm exec chrome-devtools-mcp@latest --user-data-dir=/home/you/.cache/x
 45996 45945 320000   0:30.00 /Applications/Google Chrome.app/Contents/MacOS/Google Chrome --type=renderer
 11972 45913   1024   0:00.10 caffeinate -i -t 300";

    // ── The lines of ps ──
    #[test]
    fn the_lines_of_ps() {
        let procs = parse_ps(PS);
        assert_eq!(procs.len(), 5, "one row per process");
        assert_eq!(procs.get(45913).unwrap().rss, 285840.0 * 1024.0, "memory arrives in bytes, not KB");
        assert_eq!(procs.get(45945).unwrap().ppid, 45913, "the parent is read");
        assert_eq!(procs.get(45913).unwrap().cpu, 500.34, "and so is the CPU time");
        assert!(procs.get(45996).unwrap().cmd.contains("Google Chrome.app"), "the command keeps the spaces it has");
        assert_eq!(parse_ps("rubbish\n\n").len(), 0, "a broken line is skipped");
        assert_eq!(procs.keys().collect::<Vec<_>>(), vec![1, 45913, 45945, 45996, 11972], "in the order ps gave");
    }

    const VM: &str = "Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                                    52643.
Pages active:                                 509014.
Pages inactive:                               477200.
Pages speculative:                             31425.
Pages wired down:                             289230.
Pages purgeable:                               11332.
File-backed pages:                            216167.
Anonymous pages:                              801472.
Pages occupied by compressor:                 168646.";

    // ── Memory, macOS ──
    #[test]
    fn memory_macos() {
        let m = parse_vm_stat(VM);
        let p = 16384.0;
        let n = |k: &str| m[k].as_f64().unwrap();
        assert_eq!(n("app"), (801472.0 - 11332.0) * p, "the applications' memory is anonymous minus purgeable");
        assert_eq!(n("wired"), 289230.0 * p, "the wired");
        assert_eq!(n("compressed"), 168646.0 * p, "the compressed");
        assert_eq!(n("used"), (801472.0 - 11332.0 + 289230.0 + 168646.0) * p, "and the sum is the memory in use");
        assert_eq!(n("cached"), 216167.0 * p, "the file cache is not memory anybody is short of");
        assert_eq!(parse_vm_stat("anything")["used"].as_f64(), Some(0.0), "unintelligible output breaks nothing");
        let keys: Vec<&String> = m.keys().collect();
        assert_eq!(keys, ["used", "app", "wired", "compressed", "cached"]);

        assert_eq!(
            parse_swap("vm.swapusage: total = 13312.00M  used = 12660.19M  free = 651.81M  (encrypted)").1,
            12660.19 * 1024f64.powi(2),
            "the swap in use"
        );
        assert_eq!(
            parse_swap("vm.swapusage: total = 13312.00M  used = 12660.19M  free = 651.81M").0,
            13312.0 * 1024f64.powi(2),
            "and the total"
        );
        assert_eq!(parse_swap("").0, 0.0, "with no swap, zero");
    }
}

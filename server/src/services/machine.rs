//! `server/machine.js`: the weight of each session and the pressure on the machine.
//!
//! The honest number for "what does this session cost" is its whole subtree, not the `claude`
//! process. Reading the process table costs little on a calm machine and a lot on a struggling
//! one, so it is sampled every few seconds only while somebody is looking at the board, and the
//! board answers out of the last sample.

use crate::App;
use crate::services::platform::metrics::{self, PidMap, Proc};
use k0_core::js;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How often the sample is retaken, while somebody is watching.
const TTL: Duration = Duration::from_millis(3000);
/// How long a glance counts for before it goes quiet again.
pub const ATTENTION: i64 = 15_000;

/// Who descends from whom: parent pid → children, in the order of the process table.
pub type Kids = HashMap<i64, Vec<i64>>;

/// One sample: `{ at, procs, kids, share, cpu, mem, swap, pressure }`.
pub struct Snap {
    pub at: i64,
    pub procs: PidMap<Proc>,
    pub kids: Kids,
    pub share: HashMap<i64, f64>,
    pub cpu: Option<f64>,
    pub mem: Map<String, Value>,
    pub swap: Value,
    pub pressure: &'static str,
}

#[derive(Default)]
pub struct State {
    /// `watching`: when the board was last looked at.
    watching: AtomicI64,
    snap: Mutex<Option<Arc<Snap>>>,
    /// `prev`: the previous sample's clock and CPU seconds per pid, for the differences.
    prev: Mutex<Option<(i64, HashMap<i64, f64>)>>,
    /// `running`: a round in flight.
    running: AtomicBool,
    /// The `setInterval(cycle, TTL)`: a thread that exists only while somebody is looking.
    pumping: AtomicBool,
}

fn cores() -> f64 {
    std::thread::available_parallelism().map(|n| n.get() as f64).unwrap_or(1.0)
}

/// `touch()`: the board is being looked at, so sampling is worth it. On the first glance there
/// is nothing to say yet, so the first round is read straight away.
pub fn touch(app: &App) {
    app.svc.machine.watching.store(js::now(), Ordering::SeqCst);
    let first = app.svc.machine.snap.lock().unwrap().is_none();
    pump(app, |a| &a.svc.machine.pumping, looked_at, cycle, TTL, first);
}

fn looked_at(app: &App) -> bool {
    js::now() - app.svc.machine.watching.load(Ordering::SeqCst) <= ATTENTION
}

/// A `setInterval(job, every).unref()` whose job returns at once when nobody is looking — as a
/// thread that runs only while somebody is, so nothing is left spinning behind a closed tab. It
/// ends when the app stops or goes, and at most one runs per latch.
pub(crate) fn pump(
    app: &App,
    latch: fn(&App) -> &AtomicBool,
    looked_at: fn(&App) -> bool,
    job: fn(&App),
    every: Duration,
    now_first: bool,
) {
    if latch(app).swap(true, Ordering::SeqCst) {
        return;
    }
    let me = app.weak();
    std::thread::spawn(move || {
        let mut first = now_first;
        loop {
            if !first {
                let until = std::time::Instant::now() + every;
                while std::time::Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(50));
                    match me.upgrade() {
                        Some(a) if !a.stopping.load(Ordering::SeqCst) => {}
                        Some(a) => {
                            latch(&a).store(false, Ordering::SeqCst);
                            return;
                        }
                        None => return,
                    }
                }
            }
            first = false;
            let Some(a) = me.upgrade() else { return };
            if a.stopping.load(Ordering::SeqCst) {
                latch(&a).store(false, Ordering::SeqCst);
                return;
            }
            if !looked_at(&a) {
                latch(&a).store(false, Ordering::SeqCst);
                // Looked at again between the question and the latch: keep going after all.
                if looked_at(&a) && !latch(&a).swap(true, Ordering::SeqCst) {
                    continue;
                }
                return;
            }
            job(&a);
        }
    });
}

/// `childrenOf(procs)`.
pub fn children_of(procs: &PidMap<Proc>) -> Kids {
    let mut kids: Kids = HashMap::new();
    for (pid, p) in procs.iter() {
        if p.ppid == pid {
            continue; // does not happen, but a loop here would spin forever
        }
        kids.entry(p.ppid).or_default().push(pid);
    }
    kids
}

/// `subtree(kids, root)`: every pid from `root` down, itself included, in the order a walk finds
/// them. With the guard against cycles.
pub fn subtree(kids: &Kids, root: i64) -> Vec<i64> {
    let mut seen = HashSet::new();
    let mut order = vec![];
    walk(kids, root, &mut seen, &mut order);
    order
}

fn walk(kids: &Kids, root: i64, seen: &mut HashSet<i64>, order: &mut Vec<i64>) {
    if !seen.insert(root) {
        return;
    }
    order.push(root);
    if let Some(k) = kids.get(&root) {
        for c in k {
            walk(kids, *c, seen, order);
        }
    }
}

/// `verdict(level, mem)`: the kernel's own judgement, plus one rule — memory nearly gone.
pub fn verdict(level: f64, total: f64, used: f64) -> &'static str {
    if level >= 4.0 {
        return "bad";
    }
    if level >= 2.0 || (total > 0.0 && used / total >= 0.9) {
        return "warn";
    }
    "ok"
}

/// `cycle()`: one round, unless one is already running or nobody is looking.
fn cycle(app: &App) {
    let st = &app.svc.machine;
    if !looked_at(app) || st.running.swap(true, Ordering::SeqCst) {
        return;
    }
    let (procs, mem, sw, level) = std::thread::scope(|s| {
        let p = s.spawn(|| metrics::processes(app));
        let m = s.spawn(|| metrics::memory(app));
        let w = s.spawn(|| metrics::swap(app));
        let l = s.spawn(|| metrics::pressure_level(app));
        (p.join().unwrap_or_default(), m.join().unwrap_or_default(), w.join().unwrap_or(Value::Null), l.join().unwrap_or(1.0))
    });
    let at = js::now();
    let mut prev = st.prev.lock().unwrap();
    let seconds = prev.as_ref().map(|(was, _)| (at - was) as f64 / 1000.0).unwrap_or(0.0);
    let mut share = HashMap::new();
    let mut busy = 0.0;
    if seconds > 0.2 {
        let (_, before) = prev.as_ref().unwrap();
        for (pid, p) in procs.iter() {
            let Some(was) = before.get(&pid) else { continue };
            let used = (p.cpu - was).max(0.0) / seconds;
            share.insert(pid, used);
            busy += used;
        }
    }
    *prev = Some((at, procs.iter().map(|(pid, p)| (pid, p.cpu)).collect()));
    drop(prev);
    let total = mem.get("total").and_then(Value::as_f64).unwrap_or(0.0);
    let used = mem.get("used").and_then(Value::as_f64).unwrap_or(0.0);
    let snap = Snap {
        at,
        kids: children_of(&procs),
        procs,
        share,
        cpu: if seconds > 0.2 { Some((busy / cores()).min(1.0)) } else { None },
        pressure: verdict(level, total, used),
        mem,
        swap: sw,
    };
    *st.snap.lock().unwrap() = Some(Arc::new(snap));
    st.running.store(false, Ordering::SeqCst);
}

/// `tree()`: the process table as last sampled, for whoever needs to walk it. None until the
/// first round has run.
pub fn tree(app: &App) -> Option<Arc<Snap>> {
    app.svc.machine.snap.lock().unwrap().clone()
}

/// `loadOf(pid)`: what one process tree weighs — `{rss, cpu, procs, top}` — or None.
pub fn load_of(app: &App, pid: Option<i64>) -> Option<Value> {
    let snap = tree(app)?;
    let pid = pid.filter(|p| *p != 0)?;
    if !snap.procs.contains(pid) {
        return None;
    }
    let pids = subtree(&snap.kids, pid);
    let mut rss = 0.0;
    let mut cpu = 0.0;
    let mut by_name = Named::default();
    for p in &pids {
        let Some(proc_) = snap.procs.get(*p) else { continue };
        rss += proc_.rss;
        cpu += snap.share.get(p).copied().unwrap_or(0.0);
        by_name.add(short_name(&proc_.cmd), proc_.rss);
    }
    Some(json!({
        "rss": js::num(rss),
        "cpu": match snap.cpu { None => Value::Null, Some(_) => js::num(cpu / cores()) },
        "procs": pids.len(),
        "top": by_name.heaviest(),
    }))
}

/// `self()`: what k0 itself weighs, measured the same way as everything else.
pub fn own(app: &App) -> Map<String, Value> {
    match load_of(app, Some(std::process::id() as i64)) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

/// `overview(sessionPids)`: how the machine is doing and what is taking it up that is not a
/// session — `{cpu, mem, swap, pressure, others, at}`, or nothing before the first round.
pub fn overview(app: &App, pids: &[i64]) -> Map<String, Value> {
    let Some(snap) = tree(app) else { return Map::new() };
    let mut mine = HashSet::new();
    for pid in pids {
        if snap.procs.contains(*pid) {
            mine.extend(subtree(&snap.kids, *pid));
        }
    }
    let mut by_name = Named::default();
    for (pid, p) in snap.procs.iter() {
        if mine.contains(&pid) {
            continue;
        }
        by_name.add(short_name(&p.cmd), p.rss);
    }
    let mut m = Map::new();
    m.insert("cpu".into(), snap.cpu.map(js::num).unwrap_or(Value::Null));
    m.insert("mem".into(), Value::Object(snap.mem.clone()));
    m.insert("swap".into(), snap.swap.clone());
    m.insert("pressure".into(), snap.pressure.into());
    m.insert("others".into(), by_name.heaviest());
    m.insert("at".into(), snap.at.into());
    m
}

/// pid → parent pid for every process, read fresh (`metrics.processes()` in the done-by-pid
/// branch of index.js). Empty when it cannot be read.
pub fn parents(app: &App) -> HashMap<i64, i64> {
    metrics::processes(app).iter().map(|(pid, p)| (pid, p.ppid)).collect()
}

/// The memory per name, in the order the names were first met.
#[derive(Default)]
struct Named {
    order: Vec<(String, f64)>,
    at: HashMap<String, usize>,
}

impl Named {
    fn add(&mut self, name: String, rss: f64) {
        match self.at.get(&name) {
            Some(i) => self.order[*i].1 += rss,
            None => {
                self.at.insert(name.clone(), self.order.len());
                self.order.push((name, rss));
            }
        }
    }
    /// `heaviest(byName)`: the three heaviest names, biggest first.
    fn heaviest(&self) -> Value {
        let mut v = self.order.clone();
        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        Value::Array(v.into_iter().take(3).map(|(name, rss)| json!({"name": name, "rss": js::num(rss)})).collect())
    }
}

const RUNNERS: [&str; 14] =
    ["node", "npm", "npx", "python", "python3", "ruby", "sh", "bash", "zsh", "deno", "bun", "powershell", "pwsh", "cmd"];
const VERBS: [&str; 6] = ["exec", "run", "run-script", "-c", "start", "test"];

/// `shortName(cmd)`: a name worth showing. A macOS application by its bundle, an interpreter by
/// the script it runs, anything else by its file name.
pub fn short_name(cmd: &str) -> String {
    // `/\/([^/]+)\.app\//`: the first path segment ending in `.app` that is followed by more path.
    let mut from = 0;
    while let Some(slash) = cmd[from..].find('/') {
        let start = from + slash + 1;
        let seg_end = cmd[start..].find('/').map(|e| start + e);
        if let Some(end) = seg_end {
            if let Some(name) = cmd[start..end].strip_suffix(".app") {
                if !name.is_empty() {
                    return name.to_string();
                }
            }
        }
        from = start;
    }
    let trimmed = js::trim(cmd);
    let argv: Vec<&str> = trimmed.split(js::is_js_space_pub).filter(|s| !s.is_empty()).collect();
    let argv = if argv.is_empty() { vec![""] } else { argv };
    let base = |s: &str| -> String { s.rsplit(['/', '\\']).next().unwrap_or("").to_string() };
    let mut first = base(argv[0]);
    if first.to_ascii_lowercase().ends_with(".exe") {
        first.truncate(first.len() - 4);
    }
    if !RUNNERS.contains(&first.as_str()) {
        return if first.is_empty() { "unknown".into() } else { first };
    }
    for arg in &argv[1..] {
        if arg.starts_with('-') || VERBS.contains(arg) {
            continue;
        }
        let mut name = base(arg);
        if let Some(at) = name.rfind('@') {
            name.truncate(at);
        }
        let ok = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.@-".contains(c));
        return if ok { name } else { first };
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::platform::metrics::parse_ps;

    const PS: &str = "    1     0   5680 136:21.14 /sbin/launchd
 45913 45020 285840   8:20.34 /home/you/.local/bin/claude
 45945 45913   9216   0:01.00 npm exec chrome-devtools-mcp@latest --user-data-dir=/home/you/.cache/x
 45996 45945 320000   0:30.00 /Applications/Google Chrome.app/Contents/MacOS/Google Chrome --type=renderer
 11972 45913   1024   0:00.10 caffeinate -i -t 300";

    // ── The lines of ps ──
    #[test]
    fn the_subtree() {
        let procs = parse_ps(PS);
        let kids = children_of(&procs);
        let pids = subtree(&kids, 45913);
        assert_eq!(pids.len(), 4, "the subtree takes children and grandchildren");
        assert!(!pids.contains(&1), "and it does not take what has nothing to do with it");
        let rss: f64 = pids.iter().map(|p| procs.get(*p).unwrap().rss).sum();
        assert_eq!((rss / 1048576.0).round(), 602.0, "the sum is that of the whole tree");

        let procs = parse_ps("  7 8 100 0:01.00 one\n  8 7 100 0:01.00 two");
        assert_eq!(subtree(&children_of(&procs), 7).len(), 2, "a loop does not spin forever");
    }

    // ── The verdict ──
    #[test]
    fn the_verdict() {
        let mem = |f: f64| (100.0, f * 100.0);
        let v = |l: f64, (t, u): (f64, f64)| verdict(l, t, u);
        assert_eq!(v(1.0, mem(0.5)), "ok", "the kernel says all is well");
        assert_eq!(v(2.0, mem(0.5)), "warn", "the kernel warns");
        assert_eq!(v(4.0, mem(0.5)), "bad", "the kernel says it is critical");
        assert_eq!(v(1.0, mem(0.93)), "warn", "memory nearly gone: a warning even when the kernel is silent");
        assert_eq!(v(1.0, mem(0.89)), "ok", "below the threshold we stay calm");
    }

    // ── The name to show ──
    #[test]
    fn the_name_to_show() {
        assert_eq!(short_name("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"), "Google Chrome");
        assert_eq!(
            short_name("/Applications/Claude.app/Contents/Frameworks/Claude Helper.app/Contents/MacOS/Claude Helper"),
            "Claude",
            "helpers count towards the application that opens them"
        );
        assert_eq!(short_name("/home/you/.local/bin/claude"), "claude", "an ordinary binary");
        assert_eq!(short_name("npm exec chrome-devtools-mcp@latest --user-data-dir=/x"), "chrome-devtools-mcp");
        assert_eq!(short_name("/usr/local/bin/node /home/you/p/node_modules/.bin/tsc -b --noEmit"), "tsc");
        assert_eq!(short_name("sh -e /home/you/p/.husky/pre-commit"), "pre-commit", "a commit hook");
        assert_eq!(short_name("C:\\nodejs\\node.exe C:\\p\\server.js"), "server.js", "an executable on Windows");
        assert_eq!(short_name("node -e import('./x.js').then(f)"), "node", "behind node -e there is no program");
        assert_eq!(short_name(""), "unknown", "and when there is nothing at all");
    }

    /// The round, on a fake machine: two samples a moment apart give the CPU of this minute, the
    /// weight of a session's subtree, and the heaviest names outside it.
    #[test]
    fn a_round_on_a_fake_machine() {
        use crate::services::run::Output;
        let s = crate::testing::scratch("machine-round");
        let ps = std::sync::Arc::new(Mutex::new(PS.to_string()));
        let ps2 = ps.clone();
        s.fake.on_run(move |c| {
            if c.args.first().map(String::as_str) == Some("-axo") { Some(Output::success(ps2.lock().unwrap().clone())) } else { None }
        });
        s.fake.answer("/usr/bin/vm_stat", Output::success("Mach Virtual Memory Statistics: (page size of 4096 bytes)\nPages wired down: 10.\nAnonymous pages: 20.\n"));
        s.fake.on_run(|c| {
            if c.args == ["-n", "kern.memorystatus_vm_pressure_level"] { Some(Output::success("2\n")) } else { None }
        });
        assert!(load_of(&s.app, Some(45913)).is_none(), "nothing is known before the first round");
        assert!(overview(&s.app, &[]).is_empty());
        app_watch(&s.app);
        cycle(&s.app);
        let l = load_of(&s.app, Some(45913)).unwrap();
        assert_eq!(l["procs"], 4);
        assert_eq!(l["cpu"], Value::Null, "no CPU without a sample before");
        assert_eq!(l["top"][0]["name"], "Google Chrome");
        let o = overview(&s.app, &[45913]);
        assert_eq!(o.keys().collect::<Vec<_>>(), ["cpu", "mem", "swap", "pressure", "others", "at"]);
        assert_eq!(o["pressure"], "warn");
        assert_eq!(o["others"][0]["name"], "launchd");
        assert_eq!(o["mem"]["used"], 30 * 4096);
        *ps.lock().unwrap() = PS.replace("8:20.34", "8:21.34");
        std::thread::sleep(Duration::from_millis(250));
        cycle(&s.app);
        let l = load_of(&s.app, Some(45913)).unwrap();
        assert!(l["cpu"].as_f64().unwrap() > 0.0, "a second round knows how hard it worked since");
        assert!(load_of(&s.app, Some(4)).is_none(), "a pid that is not there weighs nothing");
        let p = parents(&s.app);
        assert_eq!(p.get(&45945), Some(&45913));
    }

    fn app_watch(app: &App) {
        app.svc.machine.watching.store(js::now(), Ordering::SeqCst);
    }

    #[test]
    fn nobody_looking_nothing_read() {
        let s = crate::testing::scratch("machine-quiet");
        cycle(&s.app);
        assert!(s.fake.lines().is_empty(), "a round with nobody looking asks nothing");
    }
}

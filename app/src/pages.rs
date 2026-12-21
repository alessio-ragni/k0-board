//! k0's other pages, inside the window: what you have been doing (Changelog), what your sessions
//! consumed (Usage), what changed in k0 (What's New), and the files of a repository. The first
//! three read one route of k0's API each; while the server does not have it yet (`501`), the page
//! says so calmly instead of failing. The files are read here, from the folder and from git.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::serving::{self, Answer, Trouble};
use crate::viewer::Viewer;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Changelog,
    Usage,
    WhatsNew,
    /// A problem with k0, to be sent to whoever makes it.
    Report,
    /// The files of a repository, the changed ones first.
    Files { project: PathBuf },
}

impl Kind {
    /// The board's names for its pages: `changelog`, `usage`, `whatsnew`.
    pub fn parse(page: &str) -> Option<Kind> {
        match page {
            "changelog" => Some(Kind::Changelog),
            "usage" => Some(Kind::Usage),
            "whatsnew" => Some(Kind::WhatsNew),
            "report" => Some(Kind::Report),
            _ => None,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Kind::Changelog => "Changelog".into(),
            Kind::Usage => "Usage".into(),
            Kind::WhatsNew => format!("What's New · k0 {}", crate::update::VERSION),
            Kind::Report => "Report a Problem".into(),
            Kind::Files { project } => format!("Files · {}", name_of(project)),
        }
    }

    /// What the page is about, under its title.
    pub fn about(&self) -> &'static str {
        match self {
            Kind::Changelog => "What you have been doing: commits, uncommitted work and stories, repository by repository.",
            Kind::Usage => "What your sessions consumed: tokens and their price, by day, model, repository and session.",
            Kind::WhatsNew => "What changed in k0 since you last looked.",
            Kind::Report => "Something in k0 does not work as it should. Tell whoever makes it.",
            Kind::Files { .. } => "Every file of the repository, the changed ones first. Click one to read it.",
        }
    }

    /// The choices along the top of the page, and the one it opens on.
    pub fn choices(&self) -> &'static [(&'static str, &'static str)] {
        match self {
            Kind::Changelog => &[("last", "Last active day"), ("today", "Today"), ("yesterday", "Yesterday"), ("week", "7 days"), ("month", "30 days")],
            Kind::Usage => &[("7", "7 days"), ("30", "30 days"), ("90", "90 days")],
            _ => &[],
        }
    }

    /// The address it reads, for a choice. None for the files, which are read from the folder.
    pub fn route(&self, choice: &str, now_ms: i64) -> Option<String> {
        Some(match self {
            Kind::Changelog => format!("/api/changelog?period={choice}"),
            Kind::Usage => {
                let days: i64 = choice.parse().unwrap_or(7);
                format!("/api/usage?from={}&to={now_ms}", now_ms - days * 86_400_000)
            }
            Kind::WhatsNew => "/api/whatsnew".into(),
            Kind::Report | Kind::Files { .. } => return None,
        })
    }

    /// Where its write-up is asked for and read, when it has one.
    pub fn writer(&self, choice: &str) -> Option<String> {
        match self {
            Kind::Changelog => Some(format!("/api/changelog/write?period={choice}")),
            Kind::WhatsNew => Some("/api/whatsnew/write?lang=en&level=normal".into()),
            _ => None,
        }
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

/// Where a page stands with its data.
#[derive(Clone, Debug, PartialEq)]
pub enum Loaded {
    Loading,
    /// The server answers `501`: this part of k0 is not in the Rust server yet.
    NotYet,
    Failed(String),
    Data(Value),
    Files(Arc<Vec<Listed>>),
}

/// A file in the list of a repository's files.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub path: String,
    pub state: FileState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileState {
    Same,
    Changed,
    New,
    Deleted,
}

pub fn loaded(answer: Result<Answer, Trouble>) -> Loaded {
    match answer {
        Err(Trouble::Nobody) => Loaded::Failed("k0 is not running on this computer.".into()),
        Err(Trouble::Broken(why)) => Loaded::Failed(format!("k0 did not answer: {why}")),
        Ok(a) if a.code == 501 => Loaded::NotYet,
        Ok(a) if (200..300).contains(&a.code) => Loaded::Data(a.json()),
        Ok(a) => Loaded::Failed(a.json()["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("k0 answered {}", a.code))),
    }
}

// ── What each page says, worked out from the answers (tested with fixtures) ───────────────

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_default()
}

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `12.3k`, `4.5M`: tokens.
pub fn tokens(n: f64) -> String {
    let short = |v: f64, unit: &str| {
        let s = format!("{v:.1}");
        format!("{}{unit}", s.strip_suffix(".0").unwrap_or(&s))
    };
    if n >= 1e9 {
        short(n / 1e9, "B")
    } else if n >= 1e6 {
        short(n / 1e6, "M")
    } else if n >= 1e3 {
        short(n / 1e3, "k")
    } else {
        format!("{n:.0}")
    }
}

pub fn dollars(n: f64) -> String {
    if n >= 100.0 { format!("${n:.0}") } else { format!("${n:.2}") }
}

/// A day and a time, local: `12 Dec 14:05`.
pub fn when(ms: i64) -> String {
    let secs = ms / 1000 + offset();
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    let (_, m, d) = civil(days);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{d} {} {:02}:{:02}", MONTHS[(m - 1) as usize], rest / 3600, rest % 3600 / 60)
}

/// A moment as k0 gives it: in milliseconds, or written as git writes it (`2026-12-17T10:26:05+01:00`).
fn moment(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_str().and_then(k0_core::js::parse_date)).unwrap_or_default()
}

/// The day alone: `12 Dec`.
pub fn day(ms: i64) -> String {
    when(ms).split(' ').take(2).collect::<Vec<_>>().join(" ")
}

fn offset() -> i64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    offset_at(now)
}

/// The clock's offset from UTC at a moment (seconds since 1970): summer time has its own.
pub(crate) fn offset_at(at: i64) -> i64 {
    // The page is read on this machine; its clock's offset is what `date +%z` would say. Tests
    // and screenshots pin it with K0_DESK_TZ_OFFSET (seconds) so the pictures do not move.
    std::env::var("K0_DESK_TZ_OFFSET").ok().and_then(|s| s.parse().ok()).unwrap_or_else(|| local_offset(at))
}

#[cfg(unix)]
fn local_offset(at: i64) -> i64 {
    #[repr(C)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        mday: i32,
        mon: i32,
        year: i32,
        wday: i32,
        yday: i32,
        isdst: i32,
        gmtoff: std::ffi::c_long,
        zone: *const std::ffi::c_char,
    }
    unsafe extern "C" {
        fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    }
    let mut tm = std::mem::MaybeUninit::<Tm>::zeroed();
    // SAFETY: localtime_r writes one struct tm into the buffer given, which is large enough.
    let ok = unsafe { !localtime_r(&at, tm.as_mut_ptr()).is_null() };
    if ok { unsafe { tm.assume_init() }.gmtoff as i64 } else { 0 }
}

#[cfg(not(unix))]
fn local_offset(at: i64) -> i64 {
    k0_engine::launch::windows_offset(at)
}

fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub at: String,
    pub subject: String,
    /// Pushed, local, or not known.
    pub online: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RepoWork {
    pub name: String,
    pub line: String,
    pub commits: Vec<Commit>,
    pub dirty: Vec<String>,
    pub stories: Vec<(String, bool)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChangelogView {
    pub span: String,
    pub headline: String,
    pub repos: Vec<RepoWork>,
}

pub fn changelog(v: &Value) -> ChangelogView {
    let t = &v["totals"];
    let n = |k: &str| t[k].as_i64().unwrap_or_default();
    let mut parts = vec![plural(n("repositories"), "repository", "repositories"), plural(n("commits"), "commit", "commits")];
    if n("local") > 0 {
        parts.push(format!("{} not pushed", n("local")));
    }
    if n("dirty") > 0 {
        parts.push(plural(n("dirty"), "uncommitted file", "uncommitted files"));
    }
    if n("storiesDone") + n("storiesOpen") > 0 {
        parts.push(format!("{} done, {} open", plural(n("storiesDone"), "story", "stories"), n("storiesOpen")));
    }
    let (from, to) = (v["from"].as_i64().unwrap_or_default(), v["to"].as_i64().unwrap_or_default());
    let span = if to - from <= 86_400_000 { day(from) } else { format!("{} – {}", day(from), day(to - 1)) };
    let repos = v["repos"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let commits: Vec<Commit> = r["commits"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| Commit { at: when(moment(&c["at"])), subject: text(&c["subject"]), online: c["online"].as_bool() })
                .collect();
            let dirty: Vec<String> = r["dirty"].as_array().into_iter().flatten().map(|f| text(&f["path"])).filter(|p| !p.is_empty()).collect();
            let unpushed = r["unpushedTotal"].as_i64().unwrap_or_default();
            let mut line = vec![plural(commits.len() as i64, "commit", "commits")];
            if unpushed > 0 {
                line.push(format!("{unpushed} not pushed"));
            }
            if !dirty.is_empty() {
                line.push(plural(r["dirtyTotal"].as_i64().unwrap_or(dirty.len() as i64), "file uncommitted", "files uncommitted"));
            }
            RepoWork {
                name: text(&r["name"]),
                line: line.join(" · "),
                commits,
                dirty,
                stories: r["stories"].as_array().into_iter().flatten().map(|s| (text(&s["title"]), s["done"].as_bool().unwrap_or(false))).collect(),
            }
        })
        .collect();
    ChangelogView { span, headline: parts.join(" · "), repos }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub cost: f64,
    pub tokens: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsageView {
    /// Label and value, the four big numbers.
    pub totals: Vec<(String, String)>,
    /// A day: its label, its price, its tokens.
    pub days: Vec<Row>,
    pub models: Vec<Row>,
    pub repos: Vec<Row>,
    pub sessions: Vec<Row>,
    /// What k0 itself adds.
    pub k0: Option<K0Weight>,
    /// Tokens with no price known.
    pub unpriced: Option<String>,
}

/// What k0 itself adds to what Claude uses: the last seven days, what they are made of, and each day.
#[derive(Clone, Debug, PartialEq)]
pub struct K0Weight {
    pub share: String,
    pub target: f64,
    /// What it is, its share, and whether it was measured or worked out; the heaviest first.
    pub parts: Vec<(&'static str, String, bool)>,
    /// The day, its share, and the k0 that came with it when it was another than the day before.
    pub days: Vec<(String, f64, Option<String>)>,
}

/// How many days of k0's own weight the page lists.
const K0_DAYS: usize = 14;

/// 0.0458 as "4.6%".
fn small_share(v: f64) -> String {
    let p = v * 100.0;
    if p > 0.0 && p < 0.1 { "under 0.1%".to_string() } else { format!("{p:.1}%") }
}

/// What k0 itself adds; nothing before it was measured.
fn weight_said(k0: &Value) -> Option<K0Weight> {
    let what = |id: &str| match id {
        "always" => "Always there: the skills' descriptions and the closing rule",
        "opened" => "Opened: the text of a skill, the board's answers",
        "skill" => "Rounds that opened a skill",
        "read" => "Rounds that read the board",
        "write" => "Rounds that wrote decisions, plans and checks",
        "log" => "The Log, written by the small model or by a round",
        "worktree" => "Rounds for the worktree",
        "close" => "Rounds that closed a story",
        _ => "Something else",
    };
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    k0["share"].is_number().then(|| {
        let all = list(&k0["by_day"]);
        let mut running: Option<String> = None;
        let mut days: Vec<(String, f64, Option<String>)> = Vec::new();
        for d in &all {
            let version = d["version"].as_str().map(str::to_string);
            let other = version.is_some() && running.is_some() && version != running;
            days.push((day(d["at"].as_i64().unwrap_or_default()), num(&d["share"]), version.clone().filter(|_| other)));
            running = version.or(running);
        }
        K0Weight {
            share: small_share(num(&k0["share"])),
            target: num(&k0["target"]),
            parts: list(&k0["parts"])
                .iter()
                .filter(|p| num(&p["share"]) > 0.0)
                .map(|p| (what(p["id"].as_str().unwrap_or_default()), small_share(num(&p["share"])), p["measured"] == true))
                .collect(),
            days: days.split_off(days.len().saturating_sub(K0_DAYS)),
        }
    })
}

pub fn usage(v: &Value) -> UsageView {
    let t = &v["totals"];
    let hours = num(&t["work_ms"]) / 3_600_000.0;
    let totals = vec![
        ("Price at API rates".to_string(), dollars(num(&t["cost"]))),
        ("Tokens".to_string(), tokens(num(&t["tokens"]))),
        ("Sessions".to_string(), format!("{}", num(&t["sessions"]) as i64)),
        ("Claude at work".to_string(), if hours >= 1.0 { format!("{hours:.1} h") } else { format!("{:.0} min", hours * 60.0) }),
    ];
    let rows = |list: &Value, name: &dyn Fn(&Value) -> String| -> Vec<Row> {
        list.as_array().into_iter().flatten().map(|r| Row { name: name(r), cost: num(&r["cost"]), tokens: num(&r["tokens"]) }).collect()
    };
    let unpriced = num(&t["unpriced"]);
    UsageView {
        totals,
        days: rows(&v["days"], &|d| day(d["at"].as_i64().unwrap_or_default())),
        models: rows(&v["models"], &|m| {
            let mut name = text(&m["model"]);
            if let Some(e) = m["effort"].as_str().filter(|e| !e.is_empty()) {
                name.push_str(&format!(" · {e}"));
            }
            if m["speed"] == "fast" {
                name.push_str(" · fast");
            }
            name
        }),
        repos: rows(&v["repos"], &|r| r["project"].as_str().filter(|p| !p.is_empty()).unwrap_or("outside any repository").to_string()),
        sessions: rows(&v["sessions"], &|s| {
            let title = s["title"].as_str().map(str::to_string).unwrap_or_else(|| text(&s["session_id"]).chars().take(8).collect());
            match s["story"]["key"].as_str() {
                Some(key) => format!("{key} {title}"),
                None => title,
            }
        })
        .into_iter()
        .take(12)
        .collect(),
        k0: weight_said(&v["k0"]),
        unpriced: (unpriced > 0.0).then(|| format!("{} tokens have no known price and are not in the total.", tokens(unpriced))),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub date: String,
    pub intro: Vec<String>,
    pub sections: Vec<(String, Vec<String>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WhatsNewView {
    pub span: String,
    pub latest: Option<String>,
    pub releases: Vec<Release>,
}

pub fn whats_new(v: &Value) -> WhatsNewView {
    let (from, to) = (v["from"].as_str(), v["to"].as_str());
    let span = match (from, to) {
        (Some(f), Some(t)) if f != t => format!("From {f} to {t}"),
        (_, Some(t)) => format!("Version {t}"),
        _ => String::new(),
    };
    let releases = v["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| Release {
            version: text(&e["version"]),
            date: text(&e["date"]),
            intro: e["intro"].as_array().into_iter().flatten().map(text).filter(|s| !s.is_empty()).collect(),
            sections: e["sections"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(h, items)| (h.clone(), items.as_array().into_iter().flatten().map(text).collect()))
                .collect(),
        })
        .collect();
    // A newer release than this one, said only when it is one: a build of this Mac's own is not.
    let latest = v["latest"]
        .as_str()
        .filter(|l| Some(*l) != to && l.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(|l| format!("k0 {l} is out: Update k0 brings it."));
    WhatsNewView { span, latest, releases }
}

/// A changelog line as it reads, without the marks it is written with: `**bold**`, `*this*`, `code`.
pub fn plain(text: &str) -> String {
    let mut out = text.replace("**", "").replace('`', "");
    // A lone `*` around words is emphasis; one between spaces (`a * b`) stays.
    let chars: Vec<char> = out.chars().collect();
    let mut kept = String::with_capacity(out.len());
    for (i, c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).map(|j| chars[j]);
        let next = chars.get(i + 1).copied();
        let emphasis = *c == '*' && (prev.is_none_or(|p| !p.is_whitespace()) != next.is_none_or(|n| !n.is_whitespace()));
        if !emphasis {
            kept.push(*c);
        }
    }
    out = kept;
    out
}

/// `git status --porcelain -z`, read into paths: `XY path`, each ended by a NUL, and for a rename
/// the old name after it.
pub fn porcelain(out: &str) -> Vec<Listed> {
    let mut parts = out.split('\0').filter(|p| !p.is_empty());
    let mut found = Vec::new();
    while let Some(entry) = parts.next() {
        let (Some(marks), Some(path)) = (entry.get(..2), entry.get(3..)) else { continue };
        if marks.contains(['R', 'C']) {
            parts.next();
        }
        let state = match marks {
            "??" => FileState::New,
            m if m.contains('D') => FileState::Deleted,
            m if m.starts_with('A') => FileState::New,
            _ => FileState::Changed,
        };
        found.push(Listed { path: path.to_string(), state });
    }
    found
}

/// What changed, as git tells it; nothing where there is no git.
fn git_changed(project: &Path) -> Vec<Listed> {
    let mut git = std::process::Command::new("git");
    git.arg("-C").arg(project).args(["--no-optional-locks", "status", "--porcelain", "-z", "--untracked-files=all"]);
    git.stdin(std::process::Stdio::null());
    k0_engine::launch::quiet(&mut git);
    match git.output() {
        Ok(out) if out.status.success() => porcelain(&String::from_utf8_lossy(&out.stdout)),
        _ => Vec::new(),
    }
}

/// Every file of a folder, the changed ones first.
pub fn files_of(project: &Path) -> Vec<Listed> {
    let mut list = git_changed(project);
    // git counts from the top of the repository, whatever folder it is asked in: only a
    // repository's own folder is ever opened here.
    let known: std::collections::HashSet<String> = list.iter().map(|f| f.path.clone()).collect();
    let rest = k0_engine::commands::files(project);
    list.extend(rest.into_iter().filter(|p| !known.contains(p)).map(|path| Listed { path, state: FileState::Same }));
    list
}

// ── The page ─────────────────────────────────────────────────────────────────

/// What the write-up is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum Writing {
    Idle,
    Running,
    Done(String),
    Failed(String),
}

pub enum PageEvent {
    Close,
}

impl EventEmitter<PageEvent> for PageView {}

pub struct PageView {
    pub kind: Kind,
    port: u16,
    choice: String,
    loaded: Loaded,
    writing: Writing,
    written: Option<Entity<TextViewState>>,
    /// Files: what is looked for, and whether only the changed ones are listed. The box is made
    /// when it is first drawn, which takes a window.
    query: Option<Entity<InputState>>,
    only_modified: bool,
    /// What's New: the versions before the latest shown too.
    earlier: bool,
    file: Option<Entity<Viewer>>,
    /// Report a Problem: made when it is first drawn, as the search of Files.
    report: Option<Entity<crate::report::ReportView>>,
    _poll: Option<Task<()>>,
}

impl PageView {
    pub fn new(kind: Kind, port: u16, cx: &mut Context<Self>) -> Self {
        let choice = kind.choices().first().map(|(k, _)| k.to_string()).unwrap_or_default();
        let mut this =
            PageView { kind, port, choice, loaded: Loaded::Loading, writing: Writing::Idle, written: None, query: None, only_modified: false, earlier: false, file: None, report: None, _poll: None };
        // This one asks for what it needs by itself.
        if this.kind != Kind::Report {
            this.load(cx);
        }
        this
    }

    pub fn loaded(&self) -> &Loaded {
        &self.loaded
    }

    pub fn file(&self) -> Option<&Entity<Viewer>> {
        self.file.as_ref()
    }

    pub fn report(&self) -> Option<&Entity<crate::report::ReportView>> {
        self.report.as_ref()
    }

    /// Shows this answer as if the server had given it: the tests, and the pictures.
    pub fn show(&mut self, loaded: Loaded, cx: &mut Context<Self>) {
        self.loaded = loaded;
        cx.notify();
    }

    pub fn choose(&mut self, choice: &str, cx: &mut Context<Self>) {
        self.choice = choice.to_string();
        self.writing = Writing::Idle;
        self.written = None;
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        // Asked again while it is not there yet: the calm line stays until something comes.
        if self.loaded != Loaded::NotYet {
            self.loaded = Loaded::Loading;
        }
        let (port, kind) = (self.port, self.kind.clone());
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let route = kind.route(&self.choice, now);
        let reading = cx.background_executor().spawn(async move {
            let route = match (&kind, route) {
                (Kind::Files { project }, _) => return Loaded::Files(Arc::new(files_of(project))),
                (_, route) => route.unwrap_or_default(),
            };
            let answer = loaded(serving::get(port, &route));
            if let (Kind::WhatsNew, Loaded::Data(_)) = (&kind, &answer) {
                // Opened is read: the mark on the board goes out.
                let _ = serving::request(port, "POST", "/api/whatsnew/seen", Some(&json!({})), Duration::from_secs(5));
            }
            answer
        });
        cx.spawn(async move |this, cx| {
            let answer = reading.await;
            let not_yet = answer == Loaded::NotYet;
            let _ = this.update(cx, |this, cx| {
                this.loaded = answer;
                cx.notify();
            });
            // Not in the server yet: asked again now and then, so it appears by itself.
            if not_yet {
                cx.background_executor().timer(Duration::from_secs(20)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.loaded == Loaded::NotYet {
                        this.load(cx);
                    }
                });
            }
        })
        .detach();
    }

    fn can_write(&self) -> Option<String> {
        let Loaded::Data(v) = &self.loaded else { return None };
        if v["writer"]["can"].as_bool() != Some(true) {
            return None;
        }
        self.kind.writer(&self.choice)
    }

    /// Asks k0 for the write-up, then asks every second whether it is done.
    fn write(&mut self, cx: &mut Context<Self>) {
        let Some(route) = self.can_write() else { return };
        self.writing = Writing::Running;
        let port = self.port;
        self._poll = Some(cx.spawn(async move |this, cx| {
            let started = {
                let route = route.clone();
                cx.background_executor()
                    .spawn(async move { serving::request(port, "POST", &route, Some(&json!({})), Duration::from_secs(10)) })
                    .await
            };
            if let Err(Trouble::Nobody) = started {
                let _ = this.update(cx, |this, cx| {
                    this.writing = Writing::Failed("k0 is not running.".into());
                    cx.notify();
                });
                return;
            }
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let route = route.clone();
                let state = cx.background_executor().spawn(async move { serving::get(port, &route) }).await;
                let Ok(state) = state else { continue };
                let v = state.json();
                if v["running"].as_bool() == Some(true) {
                    continue;
                }
                let _ = this.update(cx, |this, cx| {
                    match (v["text"].as_str(), v["error"].as_str()) {
                        (Some(text), _) => {
                            this.written = Some(cx.new(|cx| TextViewState::markdown(text, cx)));
                            this.writing = Writing::Done(text.to_string());
                        }
                        (_, Some(e)) => this.writing = Writing::Failed(e.to_string()),
                        _ => this.writing = Writing::Failed("Nothing was written.".into()),
                    }
                    cx.notify();
                });
                return;
            }
        }));
        cx.notify();
    }

    fn open_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Kind::Files { project } = &self.kind else { return };
        let full = project.join(&path);
        let cwd = project.clone();
        self.file = Some(cx.new(|cx| Viewer::new(full, cwd, cx)));
        cx.notify();
    }

    fn calm(&self, title: &str, said: String, cx: &App) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        div()
            .id("page-empty")
            .test_support()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .py(px(80.))
            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
            .child(div().text_sm().text_color(muted).text_center().child(said))
            .into_any_element()
    }

    fn body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match self.loaded.clone() {
            Loaded::Loading => self.calm("Reading…", String::new(), cx),
            Loaded::NotYet => self.calm(
                "Not available yet",
                format!("This k0 does not keep {} yet. It will appear here by itself once it does.", self.what()),
                cx,
            ),
            Loaded::Failed(why) => self.calm("This page could not be read", why, cx),
            Loaded::Data(v) => match &self.kind {
                Kind::Changelog => self.changelog_body(&changelog(&v), cx),
                Kind::Usage => self.usage_body(&usage(&v), cx),
                Kind::WhatsNew => self.whats_new_body(&whats_new(&v), cx),
                Kind::Report | Kind::Files { .. } => div().into_any_element(),
            },
            Loaded::Files(list) => self.files_body(&list, cx),
        }
    }

    fn what(&self) -> &'static str {
        match self.kind {
            Kind::Changelog => "the history of your repositories",
            Kind::Usage => "what your sessions consume",
            Kind::WhatsNew => "the list of its releases",
            Kind::Report => "the problems reported",
            Kind::Files { .. } => "the files of the repository",
        }
    }

    fn section(title: impl Into<SharedString>, cx: &App) -> Div {
        div()
            .mt_6()
            .mb_2()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().muted_foreground)
            .child(title.into().to_uppercase())
    }

    fn writer_box(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.can_write()?;
        let muted = cx.theme().muted_foreground;
        let card = div().mt_4().p_4().rounded_lg().border_1().border_color(cx.theme().border).bg(cx.theme().muted);
        Some(match self.writing.clone() {
            Writing::Idle => card
                .flex()
                .items_center()
                .gap_3()
                .child(div().flex_1().text_sm().text_color(muted).child(if self.kind == Kind::WhatsNew {
                    "Claude can read what changed between your version and the latest, and tell you in a few lines what is different for you."
                } else {
                    "Claude can write this up in a few paragraphs. It takes about half a minute."
                }))
                .child(
                    Button::new("page-write")
                        .label(if self.kind == Kind::WhatsNew { "Explain the differences" } else { "Write it up" })
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.write(cx))),
                )
                .into_any_element(),
            Writing::Running => card
                .text_sm()
                .text_color(muted)
                .child(if self.kind == Kind::WhatsNew {
                    "Claude is comparing your version with the latest…"
                } else {
                    "Claude is writing it up…"
                })
                .into_any_element(),
            Writing::Failed(why) => card.text_sm().text_color(muted).child(format!("It could not be written: {why}")).into_any_element(),
            Writing::Done(_) => match &self.written {
                Some(text) => card.child(TextView::new(text).selectable(true)).into_any_element(),
                None => card.into_any_element(),
            },
        })
    }

    fn changelog_body(&mut self, view: &ChangelogView, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        if view.repos.is_empty() {
            return self.calm("Nothing in this window", "No commits, no uncommitted work and no stories touched.".into(), cx);
        }
        div()
            .flex()
            .flex_col()
            .child(div().text_sm().text_color(muted).child(format!("{} · {}", view.span, view.headline)))
            .children(self.writer_box(cx))
            .children(view.repos.iter().enumerate().map(|(i, r)| {
                div()
                    .id(("changelog-repo", i))
                    .mt_4()
                    .p_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap_3()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(r.name.clone()))
                            .child(div().text_sm().text_color(muted).child(r.line.clone())),
                    )
                    .children(r.commits.iter().map(|c| {
                        div()
                            .flex()
                            .gap_3()
                            .mt_1()
                            .text_sm()
                            .child(div().flex_none().w(px(96.)).text_color(muted).child(c.at.clone()))
                            .child(div().flex_1().min_w_0().truncate().child(c.subject.clone()))
                            .when(c.online == Some(false), |d| d.child(div().flex_none().text_xs().text_color(muted).child("not pushed")))
                    }))
                    .when(!r.dirty.is_empty(), |d| {
                        d.child(div().mt_2().text_sm().text_color(muted).child(format!("Uncommitted: {}", r.dirty.join(", "))))
                    })
                    .when(!r.stories.is_empty(), |d| {
                        d.child(div().mt_2().flex().flex_wrap().gap_2().children(r.stories.iter().map(|(t, done)| {
                            div()
                                .px_2()
                                .py(px(2.))
                                .rounded_md()
                                .text_xs()
                                .border_1()
                                .border_color(border)
                                .when(*done, |d| d.text_color(muted).line_through())
                                .child(t.clone())
                        })))
                    })
            }))
            .into_any_element()
    }

    /// What k0 itself adds: the week, what it is made of, and a line for each day with the mark it
    /// wants to stay under.
    fn weight(k0: K0Weight, bar: Hsla, cx: &App) -> AnyElement {
        let (muted, over) = (cx.theme().muted_foreground, cx.theme().warning);
        let wanted = small_share(k0.target);
        let top = k0.days.iter().map(|d| d.1).fold(k0.target * 1.25, f64::max).max(0.0001);
        let target = k0.target;
        let mark = move || div().absolute().top(px(-3.)).bottom(px(-3.)).left(relative((target / top) as f32)).w(px(1.)).bg(muted);
        div()
            .id("usage-k0")
            .role(Role::Group)
            .aria_label(format!("k0 itself: {} of what Claude used, {wanted} wanted", k0.share))
            .test_support()
            .flex()
            .flex_col()
            .gap_1()
            .text_sm()
            .child(
                div().flex().items_baseline().gap_2().child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(k0.share)).child(
                    div().text_color(muted).child(format!("of what Claude used in the last 7 days. k0 wants to stay under {wanted}: the line across the days.")),
                ),
            )
            .child(div().id("usage-k0-days").test_support().my_2().flex().flex_col().gap_1().children(k0.days.into_iter().map(|(name, share, version)| {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().w(px(90.)).flex_none().text_right().text_color(muted).child(name))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .h(px(8.))
                            .child(div().h_full().rounded_full().bg(if share > target { over } else { bar }).w(relative((share / top) as f32)))
                            .child(mark()),
                    )
                    .child(div().w(px(80.)).flex_none().text_right().child(small_share(share)))
                    .child(div().w(px(90.)).flex_none().text_color(muted).child(version.map(|v| format!("k0 {v}")).unwrap_or_default()))
            })))
            .children(k0.parts.into_iter().map(|(what, share, measured)| {
                let what = if measured { what.to_string() } else { format!("{what} (worked out from the length of the text)") };
                div().flex().gap_3().text_color(muted).child(div().w(px(90.)).flex_none().text_right().child(share)).child(what)
            }))
            .into_any_element()
    }

    fn usage_body(&mut self, view: &UsageView, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let bar = crate::look::state(k0_engine::conversation::Phase::Working, cx);
        let table = |rows: &[Row], id: &'static str| {
            let top = rows.iter().map(|r| r.cost).fold(0.0, f64::max).max(0.0001);
            div().id(id).flex().flex_col().gap_1().children(rows.iter().map(move |r| {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_sm()
                    .child(div().w(px(260.)).flex_none().truncate().child(r.name.clone()))
                    .child(div().flex_1().h(px(8.)).rounded_full().bg(gpui_kit::transparent_black()).child(
                        div().h_full().rounded_full().bg(bar).w(relative((r.cost / top) as f32)),
                    ))
                    .child(div().w(px(70.)).flex_none().text_right().child(dollars(r.cost)))
                    .child(div().w(px(70.)).flex_none().text_right().text_color(muted).child(tokens(r.tokens)))
            }))
        };
        if view.days.iter().all(|d| d.tokens == 0.0) && view.sessions.is_empty() {
            return self.calm("Nothing used in this span", "No session spent a token in these days.".into(), cx);
        }
        div()
            .flex()
            .flex_col()
            .child(div().flex().gap_3().children(view.totals.iter().map(|(label, value)| {
                div()
                    .flex_1()
                    .p_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .child(div().text_xs().text_color(muted).child(label.clone()))
                    .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(value.clone()))
            })))
            .when_some(view.unpriced.clone(), |d, said| d.child(div().mt_2().text_xs().text_color(muted).child(said)))
            .when_some(view.k0.clone(), |d, k0| d.child(Self::section("k0 itself", cx)).child(Self::weight(k0, bar, cx)))
            .child(Self::section("By day", cx))
            .child(table(&view.days, "usage-days"))
            .child(Self::section("By model", cx))
            .child(table(&view.models, "usage-models"))
            .child(Self::section("By repository", cx))
            .child(table(&view.repos, "usage-repos"))
            .child(Self::section("The sessions that cost most", cx))
            .child(table(&view.sessions, "usage-sessions"))
            .into_any_element()
    }

    fn whats_new_body(&mut self, view: &WhatsNewView, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        if view.releases.is_empty() {
            return self.calm("Nothing new", "There is no release to tell you about.".into(), cx);
        }
        div()
            .flex()
            .flex_col()
            .child(div().text_sm().text_color(muted).child(view.span.clone()))
            .when_some(view.latest.clone(), |d, l| d.child(div().text_sm().text_color(muted).child(l)))
            .children(self.writer_box(cx))
            .children(view.releases.iter().enumerate().take(if self.earlier { usize::MAX } else { 1 }).map(|(i, r)| {
                div()
                    .id(("release", i))
                    .mt_6()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap_3()
                            .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(r.version.clone()))
                            .child(div().text_sm().text_color(muted).child(r.date.clone())),
                    )
                    .children(r.intro.iter().map(|p| div().mt_2().child(plain(p))))
                    .children(r.sections.iter().map(|(h, items)| {
                        div()
                            .mt_3()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(h.clone()))
                            .children(items.iter().map(|it| div().mt_1().pl_4().text_sm().child(format!("• {}", plain(it)))))
                    }))
            }))
            .when(view.releases.len() > 1, |d| {
                let label = if self.earlier { "Hide earlier versions".to_string() } else { format!("Show the {} earlier versions", view.releases.len() - 1) };
                d.child(
                    div().mt_6().child(
                        Button::new("page-earlier").label(label).small().ghost().on_click(cx.listener(|this, _, _, cx| {
                            this.earlier = !this.earlier;
                            cx.notify();
                        })),
                    ),
                )
            })
            .into_any_element()
    }

    fn files_body(&mut self, list: &[Listed], cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let query = self.query.as_ref().map(|q| q.read(cx).value().trim().to_string()).unwrap_or_default();
        let open = self.file.as_ref().map(|f| f.read(cx).path.clone());
        let project = match &self.kind {
            Kind::Files { project } => project.clone(),
            _ => PathBuf::new(),
        };
        let only = self.only_modified;
        let listed: Vec<&Listed> = list.iter().filter(|f| !only || f.state != FileState::Same).collect();
        let picked: Vec<&Listed> = if query.is_empty() {
            listed
        } else {
            let names: Vec<String> = listed.iter().map(|f| f.path.clone()).collect();
            let by_path: std::collections::HashMap<&str, &Listed> = listed.iter().map(|f| (f.path.as_str(), *f)).collect();
            k0_engine::commands::matching_files(&names, &query).into_iter().filter_map(|p| by_path.get(p.as_str()).copied()).collect()
        };
        let more = picked.len().saturating_sub(FILES_DRAWN);
        let rows: Vec<AnyElement> = picked
            .iter()
            .take(FILES_DRAWN)
            .enumerate()
            .map(|(i, f)| {
                let on = open.as_ref().is_some_and(|o| *o == project.join(&f.path));
                let p = PathBuf::from(&f.path);
                let (said, colour) = match f.state {
                    FileState::Same => ("", muted),
                    FileState::Changed => ("changed", cx.theme().warning),
                    FileState::New => ("new", cx.theme().success),
                    FileState::Deleted => ("deleted", cx.theme().danger),
                };
                let gone = f.state == FileState::Deleted;
                div()
                    .id(("page-file", i))
                    .test_support()
                    .flex()
                    .gap_3()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .text_sm()
                    .when(on, |d| d.bg(cx.theme().accent))
                    .child(div().min_w_0().when(gone, |d| d.text_color(muted).line_through()).child(f.path.clone()))
                    .when(!said.is_empty(), |d| d.child(div().flex_none().text_color(colour).child(said)))
                    .when(!gone, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(cx.theme().accent))
                            .on_click(cx.listener(move |this, _, _, cx| this.open_file(p.clone(), cx)))
                    })
                    .into_any_element()
            })
            .collect();
        let empty = match (rows.is_empty(), only && query.is_empty()) {
            (false, _) => None,
            (true, true) => Some("Nothing changed"),
            (true, false) => Some("No files"),
        };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .mb_2()
                    .children(self.query.as_ref().map(|q| div().w(px(320.)).child(Input::new(q).small())))
                    .child(crate::look::switch("page-only-modified", "Only modified", only).on_click(cx.listener(|this, _, _, cx| {
                        this.only_modified = !this.only_modified;
                        cx.notify();
                    }))),
            )
            .when_some(empty, |d, said| d.child(self.calm(said, String::new(), cx)))
            .children(rows)
            .when(more > 0, |d| d.child(div().px_3().py_1().text_sm().text_color(muted).child(format!("And {more} more: search to find them."))))
            .into_any_element()
    }
}

/// How many files are drawn at once.
const FILES_DRAWN: usize = 300;

impl Render for PageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(self.kind, Kind::Files { .. }) && self.query.is_none() {
            let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search files"));
            cx.subscribe(&query, |_, _, _: &InputEvent, cx| cx.notify()).detach();
            self.query = Some(query);
        }
        if self.kind == Kind::Report && self.report.is_none() {
            let port = self.port;
            self.report = Some(cx.new(|cx| crate::report::ReportView::new(port, window, cx)));
        }
        let muted = cx.theme().muted_foreground;
        let choices = self.kind.choices();
        let chosen = self.choice.clone();
        let body = match &self.report {
            Some(report) => report.clone().into_any_element(),
            None => self.body(cx),
        };
        let head = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(self.kind.title()))
                    .child(div().text_sm().text_color(muted).child(self.kind.about())),
            );
        // No button to leave a page: its tab's × closes it, as every page.
        let picks = div().flex().gap_2().mt_4().children(choices.iter().map(|(key, label)| {
            let on = *key == chosen;
            let b = Button::new(SharedString::from(format!("page-choice-{key}"))).label(*label).small();
            let b = if on { b.primary() } else { b.outline() };
            let key = key.to_string();
            b.on_click(cx.listener(move |this, _, _, cx| this.choose(&key, cx)))
        }));
        let column = div()
            .id("page-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .child(div().px_8().py_8().flex().flex_col().child(head).when(!choices.is_empty(), |d| d.child(picks)).child(div().mt_4().child(body)));
        div()
            .id("page")
            .test_support()
            .size_full()
            .flex()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(column)
            .when_some(self.file.clone(), |d, file| {
                d.child(
                    div()
                        .w(relative(0.5))
                        .h_full()
                        .flex()
                        .flex_col()
                        .border_l_1()
                        .border_color(cx.theme().border)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_6()
                                .py_2()
                                .border_b_1()
                                .border_color(cx.theme().border)
                                .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(file.read(cx).name()))
                                .children(crate::viewer::export_button(&file, "page-file-export", cx))
                                .child(Button::new("page-file-close").label("Close").small().ghost().on_click(cx.listener(|this, _, _, cx| {
                                    this.file = None;
                                    cx.notify();
                                }))),
                        )
                        .child(div().flex_1().min_h_0().child(file)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn a_commit_has_the_time_git_gives_it() {
        assert_eq!(moment(&serde_json::json!("2026-12-17T10:26:05+01:00")), 1_797_499_565_000);
        assert_eq!(moment(&serde_json::json!(1_797_499_565_000i64)), 1_797_499_565_000);
        assert_eq!(moment(&Value::Null), 0);
    }

    const DAY: i64 = 86_400_000;

    fn pin() {
        // SAFETY: the tests that read the clock's offset all want the same one.
        unsafe { std::env::set_var("K0_DESK_TZ_OFFSET", "0") };
    }

    #[::core::prelude::v1::test]
    fn a_501_is_not_yet_and_says_so_calmly() {
        let a = |code: u16, body: &str| Ok(Answer { code, headers: vec![], body: body.as_bytes().to_vec() });
        assert_eq!(loaded(a(501, r#"{"error":"not yet"}"#)), Loaded::NotYet);
        assert_eq!(loaded(a(200, r#"{"x":1}"#)), Loaded::Data(json!({"x":1})));
        assert_eq!(loaded(a(400, r#"{"error":"A span of up to a year, please."}"#)), Loaded::Failed("A span of up to a year, please.".into()));
        assert!(matches!(loaded(Err(Trouble::Nobody)), Loaded::Failed(w) if w.contains("not running")));
        assert_eq!(Kind::parse("whatsnew"), Some(Kind::WhatsNew));
        assert_eq!(Kind::parse("nope"), None);
    }

    #[::core::prelude::v1::test]
    fn the_routes() {
        assert_eq!(Kind::Changelog.route("week", 0).unwrap(), "/api/changelog?period=week");
        assert_eq!(Kind::Usage.route("7", 10 * DAY).unwrap(), format!("/api/usage?from={}&to={}", 3 * DAY, 10 * DAY));
        assert_eq!(Kind::WhatsNew.route("", 0).unwrap(), "/api/whatsnew");
        assert_eq!(Kind::Files { project: "/tmp/my repo".into() }.route("", 0), None, "read from the folder");
        assert_eq!(Kind::Usage.writer("7"), None);
    }

    #[::core::prelude::v1::test]
    fn changelog_from_a_fixture() {
        pin();
        let v: Value = serde_json::from_str(include_str!("../tests/fixtures/changelog.json")).unwrap();
        let view = changelog(&v);
        assert_eq!(view.headline, "2 repositories · 3 commits · 1 not pushed · 2 uncommitted files · 1 story done, 1 open");
        assert_eq!(view.span, "11 Dec");
        assert_eq!(view.repos[0].name, "k0-desk");
        assert_eq!(view.repos[0].commits[0].subject, "feat: the board drawn natively");
        assert_eq!(view.repos[0].commits[0].at, "11 Dec 09:30");
        assert_eq!(view.repos[0].line, "2 commits · 1 not pushed · 2 files uncommitted");
        assert_eq!(view.repos[0].stories, [("Board In Rust".to_string(), true)]);
        assert_eq!(view.repos[1].dirty, Vec::<String>::new());
    }

    #[::core::prelude::v1::test]
    fn usage_from_a_fixture() {
        pin();
        let v: Value = serde_json::from_str(include_str!("../tests/fixtures/usage.json")).unwrap();
        let view = usage(&v);
        assert_eq!(view.totals[0], ("Price at API rates".into(), "$41.27".into()));
        assert_eq!(view.totals[1].1, "12.4M");
        let k0 = view.k0.expect("it was measured");
        assert_eq!((k0.share.as_str(), k0.target, k0.parts.len()), ("1.8%", 0.01, 3), "what weighs nothing is left out");
        assert_eq!(k0.parts[0], ("Opened: the text of a skill, the board's answers", "0.9%".into(), false));
        assert_eq!(k0.parts[2], ("The Log, written by the small model or by a round", "under 0.1%".into(), true));
        assert_eq!(k0.days.iter().map(|d| d.2.as_deref()).collect::<Vec<_>>(), [None, None, Some("1.3.0")], "only where it changed");
        assert_eq!(view.totals[3].1, "2.5 h");
        assert_eq!(view.days.len(), 7);
        assert_eq!(view.models[0].name, "claude-opus-5-5 · high");
        assert_eq!(view.sessions[0].name, "K42 Board In Rust");
        assert_eq!(view.repos[1].name, "outside any repository");
        assert!(view.unpriced.unwrap().starts_with("1.2k tokens"));
    }

    #[::core::prelude::v1::test]
    fn whats_new_from_a_fixture() {
        let v: Value = serde_json::from_str(include_str!("../tests/fixtures/whatsnew.json")).unwrap();
        let view = whats_new(&v);
        assert_eq!(view.span, "From 0.13.0 to 0.14.0");
        assert_eq!(view.latest, None);
        assert_eq!(view.releases[0].version, "0.14.0");
        assert_eq!(view.releases[0].sections[0].0, "Added");
        assert_eq!(view.releases[0].sections[0].1.len(), 2);
    }

    #[::core::prelude::v1::test]
    fn changed_files() {
        let f = |path: &str, state| Listed { path: path.into(), state };
        assert_eq!(
            porcelain(" M app/src/desk.rs\0?? caffè nero.txt\0R  new.rs\0old.rs\0 D gone.rs\0A  added.rs\0"),
            [
                f("app/src/desk.rs", FileState::Changed),
                f("caffè nero.txt", FileState::New),
                f("new.rs", FileState::Changed),
                f("gone.rs", FileState::Deleted),
                f("added.rs", FileState::New),
            ]
        );
    }

    #[::core::prelude::v1::test]
    fn numbers_read_well() {
        assert_eq!(tokens(950.0), "950");
        assert_eq!(tokens(12_400.0), "12.4k");
        assert_eq!(tokens(900_000.0), "900k");
        assert_eq!(dollars(3.5), "$3.50");
        assert_eq!(dollars(250.2), "$250");
        pin();
        assert_eq!(when(0), "1 Jan 00:00");
    }
}

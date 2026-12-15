//! k0's other pages, inside the window: what you have been doing (Changelog), what your sessions
//! consumed (Usage), what changed in k0 (What's New), and the changed files of a repository or a
//! story. Each reads one route of k0's API; while the server does not have it yet (`501`), the
//! page says so calmly instead of failing.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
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
    /// The changed files of a repository, from a story's session when there is one.
    Files { project: PathBuf, story: Option<i64> },
}

impl Kind {
    /// The board's names for its pages: `changelog`, `usage`, `whatsnew`.
    pub fn parse(page: &str) -> Option<Kind> {
        match page {
            "changelog" => Some(Kind::Changelog),
            "usage" => Some(Kind::Usage),
            "whatsnew" => Some(Kind::WhatsNew),
            _ => None,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Kind::Changelog => "Changelog".into(),
            Kind::Usage => "Usage".into(),
            Kind::WhatsNew => format!("What's New · k0 {}", crate::update::VERSION),
            Kind::Files { project, .. } => format!("Files · {}", name_of(project)),
        }
    }

    /// What the page is about, under its title.
    pub fn about(&self) -> &'static str {
        match self {
            Kind::Changelog => "What you have been doing: commits, uncommitted work and stories, repository by repository.",
            Kind::Usage => "What your sessions consumed: tokens and their price, by day, model, repository and session.",
            Kind::WhatsNew => "What changed in k0 since you last looked.",
            Kind::Files { .. } => "The files changed in this repository. Click one to read it beside the list.",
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

    /// The address it reads, for a choice.
    pub fn route(&self, choice: &str, now_ms: i64) -> String {
        match self {
            Kind::Changelog => format!("/api/changelog?period={choice}"),
            Kind::Usage => {
                let days: i64 = choice.parse().unwrap_or(7);
                format!("/api/usage?from={}&to={now_ms}", now_ms - days * 86_400_000)
            }
            Kind::WhatsNew => "/api/whatsnew".into(),
            Kind::Files { project, story } => {
                let mut route = format!("/api/files?repo={}&only=changed", k0_board_view::api::encode(&project.to_string_lossy()));
                if let Some(id) = story {
                    route.push_str(&format!("&story={id}"));
                }
                route
            }
        }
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
fn local_offset(_: i64) -> i64 {
    0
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
                .map(|c| Commit { at: when(c["at"].as_i64().unwrap_or_default()), subject: text(&c["subject"]), online: c["online"].as_bool() })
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
    /// Tokens with no price known.
    pub unpriced: Option<String>,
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

/// The changed files: k0's answer, `changed: [path]`.
pub fn changed(v: &Value) -> Vec<String> {
    v["changed"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_string)).collect()
}

/// `git status --porcelain` read into paths, for when k0 cannot list them yet.
pub fn porcelain(out: &str) -> Vec<String> {
    out.lines()
        .filter(|l| l.len() > 3)
        .map(|l| {
            let path = &l[3..];
            // A rename says `old -> new`: the new name is the file there is.
            path.rsplit(" -> ").next().unwrap_or(path).trim_matches('"').to_string()
        })
        .collect()
}

fn git_changed(project: &Path) -> Result<Vec<String>, String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(project)
        .args(["status", "--porcelain", "--untracked-files=all"])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("It is not a git repository.".into());
    }
    Ok(porcelain(&String::from_utf8_lossy(&out.stdout)))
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
    /// Files: the list is git's own, because k0 cannot list them yet.
    from_git: bool,
    /// What's New: the versions before the latest shown too.
    earlier: bool,
    file: Option<Entity<Viewer>>,
    _poll: Option<Task<()>>,
}

impl PageView {
    pub fn new(kind: Kind, port: u16, cx: &mut Context<Self>) -> Self {
        let choice = kind.choices().first().map(|(k, _)| k.to_string()).unwrap_or_default();
        let mut this =
            PageView { kind, port, choice, loaded: Loaded::Loading, writing: Writing::Idle, written: None, from_git: false, earlier: false, file: None, _poll: None };
        this.load(cx);
        this
    }

    pub fn loaded(&self) -> &Loaded {
        &self.loaded
    }

    pub fn file(&self) -> Option<&Entity<Viewer>> {
        self.file.as_ref()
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
            let answer = loaded(serving::get(port, &route));
            match (&kind, &answer) {
                // k0 cannot list a repository's files yet: git can.
                (Kind::Files { project, .. }, Loaded::NotYet | Loaded::Failed(_)) => match git_changed(project) {
                    Ok(list) => (Loaded::Data(json!({ "changed": list })), true),
                    Err(why) => (Loaded::Failed(why), false),
                },
                (Kind::WhatsNew, Loaded::Data(_)) => {
                    // Opened is read: the mark on the board goes out.
                    let _ = serving::request(port, "POST", "/api/whatsnew/seen", Some(&json!({})), Duration::from_secs(5));
                    (answer, false)
                }
                _ => (answer, false),
            }
        });
        cx.spawn(async move |this, cx| {
            let (answer, from_git) = reading.await;
            let not_yet = answer == Loaded::NotYet;
            let _ = this.update(cx, |this, cx| {
                this.loaded = answer;
                this.from_git = from_git;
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
        let Kind::Files { project, .. } = &self.kind else { return };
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
                Kind::Files { .. } => self.files_body(changed(&v), cx),
            },
        }
    }

    fn what(&self) -> &'static str {
        match self.kind {
            Kind::Changelog => "the history of your repositories",
            Kind::Usage => "what your sessions consume",
            Kind::WhatsNew => "the list of its releases",
            Kind::Files { .. } => "the list of changed files",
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

    fn usage_body(&mut self, view: &UsageView, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let bar = crate::look::state(k0_engine::conversation::Phase::Working);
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

    fn files_body(&mut self, list: Vec<String>, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        if list.is_empty() {
            return self.calm("Nothing changed", "There are no uncommitted changes in this repository.".into(), cx);
        }
        let open = self.file.as_ref().map(|f| f.read(cx).path.clone());
        let project = match &self.kind {
            Kind::Files { project, .. } => project.clone(),
            _ => PathBuf::new(),
        };
        div()
            .flex()
            .flex_col()
            .when(self.from_git, |d| d.child(div().mb_2().text_xs().text_color(muted).child("Listed by git: the uncommitted changes.")))
            .children(list.into_iter().enumerate().map(|(i, path)| {
                let on = open.as_ref().is_some_and(|o| *o == project.join(&path));
                let p = PathBuf::from(&path);
                div()
                    .id(("page-file", i))
                    .test_support()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .text_sm()
                    .cursor_pointer()
                    .when(on, |d| d.bg(cx.theme().accent))
                    .hover(|d| d.bg(cx.theme().accent))
                    .child(path)
                    .on_click(cx.listener(move |this, _, _, cx| this.open_file(p.clone(), cx)))
            }))
            .into_any_element()
    }
}

impl Render for PageView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let choices = self.kind.choices();
        let chosen = self.choice.clone();
        let body = self.body(cx);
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
        assert_eq!(Kind::Changelog.route("week", 0), "/api/changelog?period=week");
        assert_eq!(Kind::Usage.route("7", 10 * DAY), format!("/api/usage?from={}&to={}", 3 * DAY, 10 * DAY));
        assert_eq!(Kind::WhatsNew.route("", 0), "/api/whatsnew");
        let files = Kind::Files { project: "/tmp/my repo".into(), story: Some(4) };
        assert_eq!(files.route("", 0), "/api/files?repo=%2Ftmp%2Fmy%20repo&only=changed&story=4");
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
        assert_eq!(changed(&json!({"changed": ["a.rs", "b/c.md"]})), ["a.rs", "b/c.md"]);
        assert_eq!(porcelain(" M app/src/desk.rs\n?? new file.txt\nR  old.rs -> new.rs\n"), ["app/src/desk.rs", "new file.txt", "new.rs"]);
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

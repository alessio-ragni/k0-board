//! What `/api/board` answers, read into plain Rust. Lenient on purpose: a field the server does not
//! send is its empty value, and `session_alive` may arrive as `1` or as `true`.

use std::collections::HashMap;

use serde_json::Value;

pub(crate) fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

pub(crate) fn opt_text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

pub(crate) fn yes(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0),
        Value::String(s) => !s.is_empty() && s != "0",
        _ => false,
    }
}

pub(crate) fn num(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).unwrap_or_default()
}

pub(crate) fn opt_num(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))
}

pub(crate) fn float(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn list<T>(v: &Value, f: impl Fn(&Value) -> T) -> Vec<T> {
    v.as_array().map(|a| a.iter().map(f).collect()).unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Git {
    pub dirty: i64,
    pub unpushed: i64,
    pub own: bool,
    pub mine: Option<i64>,
    pub branch: String,
    pub r#where: String,
    pub remote: bool,
}

impl Git {
    pub fn read(v: &Value) -> Option<Git> {
        if !v.is_object() {
            return None;
        }
        Some(Git {
            dirty: num(&v["dirty"]),
            unpushed: num(&v["unpushed"]),
            own: yes(&v["own"]),
            mine: opt_num(&v["mine"]),
            branch: text(&v["branch"]),
            r#where: text(&v["where"]),
            remote: yes(&v["remote"]),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    /// `off`, `starting`, `up` or `failed`.
    pub state: String,
    pub port: Option<i64>,
    pub adopted: bool,
    pub url: String,
    pub command: String,
    pub error: String,
    pub log: String,
    pub can_run: bool,
}

impl Server {
    pub fn read(v: &Value) -> Option<Server> {
        if !v.is_object() {
            return None;
        }
        Some(Server {
            state: text(&v["state"]),
            port: opt_num(&v["port"]),
            adopted: yes(&v["adopted"]),
            url: text(&v["url"]),
            command: text(&v["command"]),
            error: text(&v["error"]),
            log: text(&v["log"]),
            can_run: v["can"]["run"].as_bool().unwrap_or(true),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dep {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub state: String,
}

impl Dep {
    fn read(v: &Value) -> Dep {
        Dep { id: num(&v["id"]), key: text(&v["key"]), title: text(&v["title"]), state: text(&v["state"]) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NextStep {
    pub command: Option<String>,
    pub label: String,
    pub action: Option<String>,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Load {
    pub rss: f64,
    pub cpu: Option<f64>,
    pub procs: i64,
    pub top: Vec<(String, f64)>,
}

impl Load {
    fn read(v: &Value) -> Load {
        Load {
            rss: float(&v["rss"]).unwrap_or_default(),
            cpu: float(&v["cpu"]),
            procs: num(&v["procs"]),
            top: list(&v["top"], |t| (text(&t["name"]), float(&t["rss"]).unwrap_or_default())),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Story {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub description: String,
    pub prompt: String,
    /// What the session is doing: `ASK`, `PLANNED`, `IDLE`, `WORKING`, `PLANNING`, `BACKLOG`, `COMPLETED`.
    pub status: String,
    /// Where the story stands: `Backlog`, `Discussed`, `Planned`, `Working`, `Review`, `Done`.
    pub state: String,
    pub starred: bool,
    pub keep_alive: bool,
    /// What kind of work it is (`Bug`, `Feature`, …); empty when nobody said.
    pub kind: String,
    /// The part of its project's application it is about; empty when nobody said.
    pub module: String,
    pub sort_hint: i64,
    pub parent_story_id: Option<i64>,
    pub project_path: String,
    pub project_name: String,
    pub work_path: String,
    pub session_id: Option<String>,
    pub session_alive: bool,
    pub auto_closed: bool,
    pub close_asked: bool,
    pub close_asked_by: Option<String>,
    pub opened_with: Option<String>,
    pub completed_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub status_since: Option<i64>,
    pub git: Option<Git>,
    pub epic_key: Option<String>,
    pub epic_title: Option<String>,
    pub deps: Vec<Dep>,
    pub blocked: bool,
    pub next_step: Option<NextStep>,
    pub load: Option<Load>,
    /// Its session stopped halfway: said by the window that ran it, never by k0's server.
    pub stopped: bool,
}

impl Story {
    pub fn read(v: &Value) -> Story {
        let step = &v["next_step"];
        Story {
            id: num(&v["id"]),
            key: text(&v["key"]),
            title: text(&v["title"]),
            description: text(&v["description"]),
            prompt: text(&v["prompt"]),
            status: text(&v["status"]),
            state: text(&v["state"]),
            starred: yes(&v["starred"]),
            keep_alive: yes(&v["keep_alive"]),
            kind: text(&v["type"]),
            module: text(&v["module"]),
            sort_hint: num(&v["sort_hint"]),
            parent_story_id: opt_num(&v["parent_story_id"]),
            project_path: text(&v["project_path"]),
            project_name: text(&v["project_name"]),
            work_path: text(&v["work_path"]),
            session_id: opt_text(&v["session_id"]),
            session_alive: yes(&v["session_alive"]),
            auto_closed: yes(&v["auto_closed"]),
            close_asked: yes(&v["close_asked"]),
            close_asked_by: opt_text(&v["close_asked_by"]),
            opened_with: opt_text(&v["opened_with"]),
            completed_at: opt_num(&v["completed_at"]).filter(|t| *t != 0),
            created_at: num(&v["created_at"]),
            updated_at: num(&v["updated_at"]),
            status_since: opt_num(&v["status_since"]),
            git: Git::read(&v["git"]),
            epic_key: opt_text(&v["epic_key"]),
            epic_title: opt_text(&v["epic_title"]),
            deps: list(&v["deps"], Dep::read),
            blocked: yes(&v["blocked"]),
            next_step: step.is_object().then(|| NextStep {
                command: opt_text(&step["command"]),
                label: text(&step["label"]),
                action: opt_text(&step["action"]),
                why: text(&step["why"]),
            }),
            load: None,
            stopped: false,
        }
        .put_away()
    }

    /// A postponed or discarded story with no session at work is out of the way, like a
    /// finished one: its own status, hidden until the filter is switched on.
    fn put_away(mut self) -> Story {
        if matches!(self.state.as_str(), "Postponed" | "Discarded") && !self.alive() && !self.done() {
            self.status = "OUT".into();
        }
        self
    }

    pub fn done(&self) -> bool {
        self.completed_at.is_some()
    }

    /// What the colour of its note says, which is its colour everywhere a story is named: the status,
    /// with the two ways of being out of the way told apart, and the session that stopped halfway.
    pub fn shown(&self) -> &'static str {
        if self.done() {
            return "COMPLETED";
        }
        if self.stopped {
            return "STOPPED";
        }
        match self.status.as_str() {
            "ASK" => "ASK",
            "PLANNED" => "PLANNED",
            "IDLE" => "IDLE",
            "WORKING" => "WORKING",
            "PLANNING" => "PLANNING",
            "COMPLETED" => "COMPLETED",
            "OUT" if self.state == "Discarded" => "DISCARDED",
            "OUT" => "POSTPONED",
            _ => "BACKLOG",
        }
    }

    /// A session that is open, on a story that is not finished.
    pub fn alive(&self) -> bool {
        self.session_id.is_some() && self.session_alive && !self.done()
    }

    /// A session that was opened and has ended.
    pub fn dead(&self) -> bool {
        self.session_id.is_some() && !self.session_alive && !self.done()
    }

    pub fn named(&self) -> String {
        format!("{} {}", self.key, self.title).trim().to_string()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    pub path: String,
    pub name: String,
    pub git: Option<Git>,
    pub server: Option<Server>,
    /// The modules of the project this repository is in; empty when it is in none.
    pub modules: Vec<String>,
    /// The types a story here may have: everybody's, then its project's own.
    pub types: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Project {
    pub path: String,
    pub name: String,
    pub last_used: i64,
    pub git: Option<Git>,
    pub modules: Vec<String>,
    pub types: Vec<String>,
}

impl Project {
    pub fn read(v: &Value) -> Project {
        Project {
            path: text(&v["path"]),
            name: text(&v["name"]),
            last_used: num(&v["last_used"]),
            git: Git::read(&v["git"]),
            modules: list(&v["modules"], text),
            types: list(&v["types"], text),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Round {
    pub n: i64,
    pub estimated_total: Option<i64>,
}

impl Round {
    pub fn read(v: &Value) -> Option<Round> {
        v.is_object().then(|| Round { n: num(&v["n"]), estimated_total: opt_num(&v["estimated_total"]) })
    }

    pub fn said(&self) -> String {
        match self.estimated_total {
            Some(t) if t > 0 => format!("round {} of about {t}", self.n),
            _ => format!("round {}", self.n),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Epic {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub state: String,
    pub project_path: String,
    pub project_name: String,
    pub round: Option<Round>,
    /// `None` for an epic written from a story that only names it.
    pub progress: Option<(i64, i64)>,
    pub body: String,
}

impl Epic {
    pub fn read(v: &Value) -> Epic {
        Epic {
            id: num(&v["id"]),
            key: text(&v["key"]),
            title: text(&v["title"]),
            state: text(&v["state"]),
            project_path: text(&v["project_path"]),
            project_name: text(&v["project_name"]),
            round: Round::read(&v["round"]),
            progress: v["progress"].is_object().then(|| (num(&v["progress"]["done"]), num(&v["progress"]["total"]))),
            body: text(&v["body"]),
        }
    }

    pub fn done_total(&self) -> (i64, i64) {
        self.progress.unwrap_or_default()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    pub cpu: Option<f64>,
    pub mem_used: f64,
    pub mem_total: f64,
    pub swap_used: f64,
    /// `ok`, `warn` or `bad`.
    pub pressure: String,
    pub others: Vec<(String, f64)>,
    pub alive: i64,
    pub outside: i64,
}

impl Machine {
    fn read(v: &Value) -> Option<Machine> {
        let mem = &v["mem"];
        if !mem.is_object() {
            return None;
        }
        Some(Machine {
            cpu: float(&v["cpu"]),
            mem_used: float(&mem["used"]).unwrap_or_default(),
            mem_total: float(&mem["total"]).unwrap_or(1.0),
            swap_used: float(&v["swap"]["used"]).unwrap_or_default(),
            pressure: v["pressure"].as_str().unwrap_or("ok").to_string(),
            others: list(&v["others"], |t| (text(&t["name"]), float(&t["rss"]).unwrap_or_default())),
            alive: num(&v["alive"]),
            outside: num(&v["outside"]),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Itself {
    pub rss: f64,
    pub cpu: Option<f64>,
    pub git: i64,
    pub kept: i64,
    pub pace: f64,
}

/// The half of the answer that changes only when somebody changes something.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settled {
    pub columns: Vec<Column>,
    pub stories: Vec<Story>,
    pub projects: Vec<Project>,
    pub epics: Vec<Epic>,
    pub backlog: bool,
    pub close_idle_after_hours: i64,
    /// What the dot beside the name says, when it has something to say.
    pub whats_new: Option<String>,
    /// The types a story can have, in the order they are offered.
    pub types: Vec<String>,
}

/// One answer of `/api/board`, the settled half and the living half put together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    pub settled: Settled,
    pub loads: HashMap<i64, Load>,
    pub machine: Option<Machine>,
    pub itself: Option<Itself>,
    pub mode: String,
    pub reason: String,
    pub now: i64,
    pub urgent: Option<String>,
}

/// What a round brought back: the stamp to send next time, and whether the board is the same.
pub struct Answer {
    pub stamp: String,
    pub same: bool,
    pub board: Board,
}

impl Settled {
    pub fn read(v: &Value) -> Settled {
        let update = &v["update"];
        let jumped = update["jump"].is_object().then(|| {
            format!("k0 went from {} to {} — see what changed", text(&update["jump"]["from"]), text(&update["jump"]["to"]))
        });
        let newer = yes(&update["latest"]["newer"]).then(|| {
            format!("npm has k0 {}; this one is {}", text(&update["latest"]["version"]), text(&update["version"]))
        });
        Settled {
            columns: list(&v["columns"], |c| Column {
                path: text(&c["path"]),
                name: text(&c["name"]),
                git: Git::read(&c["git"]),
                server: Server::read(&c["server"]),
                modules: list(&c["modules"], text),
                types: list(&c["types"], text),
            }),
            stories: list(&v["stories"], Story::read),
            projects: list(&v["projects"], Project::read),
            epics: list(&v["epics"], Epic::read),
            backlog: yes(&v["backlog"]),
            close_idle_after_hours: num(&v["closeIdleAfterHours"]),
            whats_new: jumped.or(newer),
            types: {
                let t = list(&v["types"], text);
                if t.is_empty() { STORY_TYPES.iter().map(|x| x.to_string()).collect() } else { t }
            },
        }
    }

    /// The modules a story in this repository can have: its project's, or none.
    pub fn modules_for(&self, path: &str) -> Vec<String> {
        self.columns
            .iter()
            .find(|c| c.path == path && !c.modules.is_empty())
            .map(|c| c.modules.clone())
            .or_else(|| self.projects.iter().find(|p| p.path == path).map(|p| p.modules.clone()))
            .unwrap_or_default()
    }

    /// The types a story in this repository can have.
    pub fn types_for(&self, path: &str) -> Vec<String> {
        let column = self.columns.iter().find(|c| c.path == path).map(|c| &c.types);
        let own = column.filter(|t| !t.is_empty()).or_else(|| self.projects.iter().find(|p| p.path == path).map(|p| &p.types));
        own.filter(|t| !t.is_empty()).cloned().unwrap_or_else(|| STORY_TYPES.iter().map(|x| x.to_string()).collect())
    }

    /// Every module of every repository on the board, once each, in the order first met.
    pub fn all_modules(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for m in self.columns.iter().flat_map(|c| c.modules.iter()).chain(self.projects.iter().flat_map(|p| p.modules.iter())) {
            if !out.contains(m) {
                out.push(m.clone());
            }
        }
        out
    }
}

/// What a server that does not send its list of types offers: the same five it would.
pub const STORY_TYPES: [&str; 5] = ["Bug", "Feature", "Change", "Question", "Chore"];

impl Board {
    /// Reads an answer. `before` is the last whole board, used when the server says `same`.
    pub fn read(v: &Value, before: Option<&Settled>) -> Answer {
        let same = yes(&v["same"]);
        let settled = if same { before.cloned().unwrap_or_default() } else { Settled::read(v) };
        let mut loads = HashMap::new();
        if let Some(map) = v["loads"].as_object() {
            for (id, l) in map {
                if let Ok(id) = id.parse() {
                    loads.insert(id, Load::read(l));
                }
            }
        }
        let k = &v["k0"];
        let itself = float(&k["rss"]).map(|rss| Itself {
            rss,
            cpu: float(&k["cpu"]),
            git: num(&k["git"]),
            kept: num(&k["sql"]["kept"]),
            pace: float(&k["pace"]).unwrap_or_default(),
        });
        let mut board = Board {
            settled,
            loads,
            machine: Machine::read(&v["machine"]),
            itself,
            mode: v["mode"].as_str().unwrap_or("sleep").to_string(),
            reason: text(&v["reason"]),
            now: num(&v["now"]),
            urgent: opt_text(&v["urgent"]),
        };
        for s in &mut board.settled.stories {
            s.load = board.loads.get(&s.id).cloned();
        }
        Answer { stamp: text(&v["stamp"]), same: same && before.is_some(), board }
    }

    pub fn stories(&self) -> &[Story] {
        &self.settled.stories
    }

    pub fn story(&self, id: i64) -> Option<&Story> {
        self.settled.stories.iter().find(|s| s.id == id)
    }

    /// The story eating the most, so only that one is tinted while the machine struggles.
    pub fn heaviest(&self) -> Option<i64> {
        self.loads.iter().max_by(|a, b| a.1.rss.total_cmp(&b.1.rss)).map(|(id, _)| *id)
    }

    pub fn name_of(&self, path: &str) -> String {
        self.settled
            .columns
            .iter()
            .find(|c| c.path == path)
            .map(|c| c.name.clone())
            .or_else(|| self.settled.projects.iter().find(|p| p.path == path).map(|p| p.name.clone()))
            .unwrap_or_else(|| path.rsplit(|c: char| c == '/' || cfg!(windows) && c == '\\').next().unwrap_or(path).to_string())
    }
}

// ── The panel: one story, or one epic, whole ────────────────────────────────

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub n: i64,
    pub estimated_total: Option<i64>,
    pub question: String,
    pub answer: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decision {
    pub id: i64,
    pub label: String,
    pub owner: String,
    pub text: String,
    pub source: String,
    pub superseded: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Check {
    pub id: i64,
    pub text: String,
    pub state: String,
    pub evidence: String,
    pub by: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub run: i64,
    pub at: i64,
    pub kept: i64,
    pub violated: i64,
    pub na: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Violation {
    pub decision_id: i64,
    pub label: String,
    pub text: String,
    pub evidence: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub status: String,
    pub alive: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counts {
    pub decisions_total: i64,
    pub decisions_open: i64,
    pub checks_total: i64,
    pub checks_passed: i64,
    pub violations_open: i64,
}

impl Counts {
    pub fn read(v: &Value) -> Counts {
        Counts {
            decisions_total: num(&v["decisions_total"]),
            decisions_open: num(&v["decisions_open"]),
            checks_total: num(&v["checks_total"]),
            checks_passed: num(&v["checks_passed"]),
            violations_open: num(&v["violations_open"]),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoryView {
    pub story: Story,
    pub body: String,
    pub parent_key: Option<String>,
    pub counts: Counts,
    pub session: Option<Session>,
    pub epic: Option<Epic>,
    pub rounds: Vec<Said>,
    pub epic_rounds: Vec<Said>,
    pub decisions: Vec<Decision>,
    pub checks: Vec<Check>,
    pub runs: Vec<Run>,
    pub violations: Vec<Violation>,
    pub blocks: Vec<Dep>,
    pub plan: String,
    pub log: Vec<(i64, Option<String>, String)>,
    pub sessions: Vec<(Option<String>, i64, Option<i64>)>,
    /// What clients asked for that this story does.
    pub tickets: Vec<crate::tickets::Ticket>,
    /// How its UAT is going, in words; empty when it has none.
    pub uat: String,
}

/// "12 of 40 · 1 failed · 2 for you".
pub fn uat_progress(counts: &Value) -> String {
    if !counts.is_object() {
        return String::new();
    }
    let n = |k: &str| num(&counts[k]);
    let mut said = format!("{} of {}", n("passed") + n("skipped"), n("total"));
    if n("failed") > 0 {
        said.push_str(&format!(" · {} failed", n("failed")));
    }
    if n("blocked") > 0 {
        said.push_str(&format!(" · {} for you", n("blocked")));
    }
    said
}

fn said(v: &Value) -> Said {
    Said {
        n: num(&v["n"]),
        estimated_total: opt_num(&v["estimated_total"]),
        question: text(&v["question"]),
        answer: text(&v["answer"]),
        at: num(&v["at"]),
    }
}

fn decision(v: &Value) -> Decision {
    Decision {
        id: num(&v["id"]),
        label: text(&v["label"]),
        owner: text(&v["owner"]),
        text: text(&v["text"]),
        source: text(&v["source"]),
        superseded: !v["superseded_by"].is_null(),
    }
}

fn session(v: &Value) -> Option<Session> {
    v.is_object().then(|| Session { status: text(&v["status"]), alive: yes(&v["alive"]) })
}

impl StoryView {
    pub fn read(v: &Value) -> Option<StoryView> {
        let s = &v["story"];
        if !s.is_object() {
            return None;
        }
        Some(StoryView {
            story: Story::read(s),
            body: text(&s["body"]),
            parent_key: opt_text(&s["parent_key"]),
            counts: Counts::read(s),
            session: session(&v["session"]).or_else(|| session(&s["session"])),
            epic: v["epic"].is_object().then(|| Epic::read(&v["epic"])),
            tickets: list(&v["tickets"], crate::tickets::Ticket::read),
            uat: uat_progress(&v["uat"]),
            rounds: list(&v["rounds"], said),
            epic_rounds: list(&v["epic_rounds"], said),
            decisions: list(&v["decisions"], decision),
            checks: list(&v["checks"], |c| Check {
                id: num(&c["id"]),
                text: text(&c["text"]),
                state: c["state"].as_str().unwrap_or("todo").to_string(),
                evidence: text(&c["evidence"]),
                by: text(&c["by"]),
            }),
            runs: list(&v["runs"], |r| Run {
                run: num(&r["run"]),
                at: num(&r["at"]),
                kept: num(&r["kept"]),
                violated: num(&r["violated"]),
                na: num(&r["na"]),
            }),
            violations: list(&v["violations"], |x| Violation {
                decision_id: num(&x["decision_id"]),
                label: text(&x["label"]),
                text: text(&x["text"]),
                evidence: text(&x["evidence"]),
            }),
            blocks: list(&v["blocks"], Dep::read),
            plan: text(&v["plan"]),
            log: list(&v["log"], |l| (num(&l["at"]), opt_text(&l["session_id"]), text(&l["text"]))),
            sessions: list(&v["sessions"], |s| (opt_text(&s["session_id"]), num(&s["started_at"]), opt_num(&s["ended_at"]))),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EpicView {
    pub epic: Epic,
    pub rounds: Vec<Said>,
    pub decisions: Vec<Decision>,
    /// `(id, key, title, state, top level)`.
    pub stories: Vec<(i64, String, String, String, bool)>,
}

impl EpicView {
    pub fn read(v: &Value) -> Option<EpicView> {
        if !v["epic"].is_object() {
            return None;
        }
        Some(EpicView {
            epic: Epic::read(&v["epic"]),
            rounds: list(&v["rounds"], said),
            decisions: list(&v["decisions"], decision),
            stories: list(&v["stories"], |s| {
                (num(&s["id"]), text(&s["key"]), text(&s["title"]), text(&s["state"]), s["parent_key"].is_null())
            }),
        })
    }
}

/// The cheap once-a-second line under the panel's title.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    pub state: String,
    pub round: Option<Round>,
    pub session: Option<Session>,
    pub decisions: i64,
    pub checks_passed: i64,
}

impl Live {
    pub fn read(v: &Value) -> Option<Live> {
        v["state"].is_string().then(|| Live {
            state: text(&v["state"]),
            round: Round::read(&v["round"]),
            session: session(&v["session"]),
            decisions: num(&v["decisions"]),
            checks_passed: num(&v["checks_passed"]),
        })
    }
}

/// How many open stories have a session alive that is not one of `open`: running in a terminal,
/// or in the old k0, with no tab in this window.
pub fn live_elsewhere(stories: &[Story], open: &[String]) -> usize {
    stories
        .iter()
        .filter(|s| s.session_alive && s.completed_at.is_none())
        .filter(|s| s.session_id.as_ref().is_some_and(|id| !open.contains(id)))
        .count()
}

#[cfg(test)]
mod elsewhere_tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn only_live_sessions_without_a_tab_are_counted() {
        let story = |id: &str, alive: bool, done: bool| Story {
            session_id: (!id.is_empty()).then(|| id.to_string()),
            session_alive: alive,
            completed_at: done.then_some(1),
            ..Story::default()
        };
        let all = [story("a", true, false), story("b", true, false), story("c", false, false), story("d", true, true), story("", true, false)];
        assert_eq!(live_elsewhere(&all, &["a".to_string()]), 1, "b only: a has a tab, c is asleep, d is done, the last has no session");
    }
}

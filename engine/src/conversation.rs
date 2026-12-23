//! A conversation, built up one line at a time.
//!
//! `apply` takes whatever Claude Code prints and says what changed on screen. It never fails: a
//! line it does not know is a line it ignores, because a newer Claude Code will always have some.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::between::{self, Read};
use crate::wire::{self, Mode};

/// What Resume sends: the conversation is whole, but the last step may be half done.
pub const RESUME: &str = "You were interrupted halfway: Claude Code was closed from outside. Before repeating anything, \
check what the last step left half done. Ask again any question that got no answer, and start again any agent or \
command that was running in the background and is still needed. Then carry on from where you were.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// No process: never started, or parked.
    Off,
    Starting,
    Idle,
    Working,
    /// Claude asked something and cannot go on without an answer.
    Waiting,
}

/// A folder Claude wrote in, or went to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Went {
    pub dir: PathBuf,
    pub how: How,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// It changed a file there.
    Wrote,
    /// A command began with `cd` to it, or it is where a conversation was opened.
    Entered,
    /// Claude Code says it works there now, and no longer in the folder named here.
    Moved(PathBuf),
}

/// The folder a command goes to before anything else: `cd <folder> && …`.
fn entered(command: &str, cwd: &str) -> Option<PathBuf> {
    let rest = command.trim_start().strip_prefix("cd ")?.trim_start();
    let word = match rest.chars().next()? {
        quote @ ('"' | '\'') => rest[1..].split(quote).next()?,
        _ => rest.split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|')).next()?,
    };
    if word.is_empty() || word.starts_with(['-', '$']) {
        return None;
    }
    if word == "~" || word.starts_with("~/") {
        return Some(crate::launch::home().join(word[1..].trim_start_matches('/')));
    }
    let dir = PathBuf::from(if cfg!(windows) { from_bash(word) } else { word.into() });
    match dir.is_absolute() {
        true => Some(dir),
        false => (!cwd.is_empty()).then(|| Path::new(cwd).join(dir)),
    }
}

/// `/c/Users` as Windows writes it, `C:/Users`: Claude's commands there are written for the Bash of
/// Git for Windows, which has the drives as folders.
fn from_bash(path: &str) -> String {
    let mut chars = path.chars();
    match (chars.next(), chars.next(), chars.next()) {
        (Some('/'), Some(drive), None | Some('/')) if drive.is_ascii_alphabetic() => {
            format!("{}:/{}", drive.to_ascii_uppercase(), path.get(3..).unwrap_or_default())
        }
        _ => path.into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolState {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub label: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub text: String,
    pub header: String,
    pub many: bool,
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AskKind {
    Questions(Vec<Question>),
    Plan(String),
    Permission { tool: String, about: String, detail: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub request_id: String,
    pub kind: AskKind,
    pub input: Value,
    /// The rule Claude Code offers to remember, when there is one.
    pub remember: Option<Value>,
    /// What was answered, in a few words. Empty while it is still open.
    pub answered: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    You { text: String, pictures: usize },
    /// What another session wrote to this one, by its name.
    Session { name: String, text: String },
    Claude { text: String, live: bool },
    Tool { id: String, name: String, about: String, output: String, state: ToolState, steps: usize },
    Ask(Ask),
    Notice { text: String, bad: bool },
}

/// What a line did to the screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Added,
    Changed(usize),
    /// Text that grew at its end: the one change frequent enough to deserve not redoing the rest.
    Grew(usize, String),
    /// The state around the messages: phase, mode, files.
    Around,
}

/// What Claude is doing at this moment, while it works.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Activity {
    #[default]
    Thinking,
    Writing,
    /// A tool, and what it was pointed at: `Read`, `src/main.rs`.
    Tool { name: String, about: String },
}

impl Activity {
    /// In words, as the window says it: "Thinking", "Writing", "Reading session_view.rs".
    pub fn said(&self) -> String {
        match self {
            Activity::Thinking => "Thinking".into(),
            Activity::Writing => "Writing".into(),
            Activity::Tool { name, about } => {
                let short = |about: &str| {
                    let first = about.lines().next().unwrap_or_default();
                    // A path is said by its name: the folder is in the header already.
                    let cut = |c: char| c == '/' || cfg!(windows) && c == '\\';
                    if first.contains(cut) && !first.contains(' ') {
                        first.rsplit(cut).next().unwrap_or(first).to_string()
                    } else {
                        first.to_string()
                    }
                };
                let verb = match name.as_str() {
                    "Read" => "Reading",
                    "Write" => "Writing",
                    "Edit" | "MultiEdit" | "NotebookEdit" => "Editing",
                    "Bash" | "PowerShell" => "Running",
                    "Grep" | "Glob" => "Searching",
                    "WebFetch" => "Reading",
                    "WebSearch" => "Searching the web for",
                    "Agent" | "Task" => "Delegating",
                    "Skill" => "Using the skill",
                    "TodoWrite" | "TaskCreate" | "TaskUpdate" => return "Updating the to-do list".into(),
                    _ => return if about.is_empty() { format!("Using {name}") } else { format!("{name}: {}", short(about)) },
                };
                if about.is_empty() { verb.to_string() } else { format!("{verb} {}", short(about)) }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Touched {
    /// A path, or the address of something published.
    pub target: String,
    pub is_link: bool,
    pub created: bool,
}

/// Where one of the things Claude set itself to do stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Todo,
    Doing,
    Done,
}

/// One line of the list Claude keeps of what it is doing.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskItem {
    pub id: String,
    pub subject: String,
    /// How it is said while it is being done: "Running the tests". Empty when Claude gave none.
    pub doing: String,
    pub state: TaskState,
}

/// What Claude Code says of the plan's limits, as the last answer from the service had them.
#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    /// The weekly allowance gone, from 0 to 1, and when it starts again (seconds since 1970).
    pub week: (f64, i64),
    /// The same for the five hours.
    pub five_hours: Option<(f64, i64)>,
}

/// How Claude decides when to summarise the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compacts {
    /// The size Claude Code picks for the model.
    Auto,
    /// The one set with `/autocompact`.
    Chosen,
    Never,
}

#[derive(Debug)]
pub struct Conversation {
    pub items: Vec<Item>,
    pub phase: Phase,
    pub mode: Mode,
    pub model: String,
    pub files: Vec<Touched>,
    /// Commands and agents still running after the turn that started them.
    pub background: usize,
    /// Something in here is due to wake the session up by itself.
    pub has_timers: bool,
    /// Claude Code went away in the middle of something, and nobody has gone back to it yet. Said
    /// beside `phase`, which is `Off` as for a session put to sleep.
    pub stopped: bool,
    /// The plan's limits, when Claude Code says, and how many times it has said them.
    pub limits: Option<Limits>,
    pub limits_heard: usize,
    /// The list Claude keeps of what it is doing, in its order.
    pub tasks: Vec<TaskItem>,
    /// What can be typed after `/` here, as the last process said.
    pub commands: Vec<crate::commands::Command>,
    pub models: Vec<(String, String)>,
    /// Where Claude is working: the folder it was started in, or the worktree it went into.
    pub cwd: String,
    /// The folders Claude wrote in or went to, the latest last: `cwd` stays where it was when it
    /// works on a copy of the repository from outside of it.
    pub went: Vec<Went>,
    /// The last turn failed because Claude is not signed in, or no longer is.
    pub needs_login: bool,
    /// The conversation Claude says it is in. `/clear` starts another without a new process.
    pub session_id: String,
    /// The effort Claude Code says is in force: `low` … `max`. Empty until it says.
    pub effort: String,
    /// What it is doing now, while it works.
    pub activity: Activity,
    /// Claude is thinking before it answers or acts: nothing to show yet but that.
    pub thinking: bool,
    /// How many tokens the conversation fills now: what the last answer was given to read.
    pub context_used: Option<u64>,
    /// How many it can hold before Claude summarises it, once Claude Code has said.
    pub context_window: Option<u64>,
    /// Where it is summarised, as Claude Code says; nothing until it has been asked.
    pub compacts: Option<Compacts>,
    streaming: Option<usize>,
    /// Changes to the list asked for and not yet answered: one that fails changes nothing.
    asked_tasks: std::collections::HashMap<String, (String, Value)>,
}

const TIMERS: [&str; 3] = ["CronCreate", "ScheduleWakeup", "Monitor"];
/// How many of the folders Claude went to are kept.
const WENT: usize = 12;
const WRITERS: [&str; 4] = ["Write", "Edit", "MultiEdit", "NotebookEdit"];
const OUTPUT_LIMIT: usize = 6000;

impl Conversation {
    pub fn new(mode: Mode) -> Self {
        Conversation {
            items: Vec::new(),
            phase: Phase::Off,
            mode,
            model: String::new(),
            files: Vec::new(),
            background: 0,
            has_timers: false,
            stopped: false,
            limits: None,
            limits_heard: 0,
            tasks: Vec::new(),
            commands: Vec::new(),
            models: Vec::new(),
            cwd: String::new(),
            went: Vec::new(),
            needs_login: false,
            session_id: String::new(),
            effort: String::new(),
            activity: Activity::Thinking,
            thinking: false,
            context_used: None,
            context_window: None,
            compacts: None,
            streaming: None,
            asked_tasks: Default::default(),
        }
    }

    /// How full the conversation is, from 0 to 1. Nothing while its size is not known:
    /// a size k0 made up would change under the reader's eyes.
    pub fn context_share(&self) -> Option<f64> {
        let used = self.context_used?;
        Some(used as f64 / self.context_window? as f64)
    }

    /// The size belonged to another model: nothing is known until Claude Code says again.
    pub fn forget_window(&mut self) {
        self.context_window = None;
        self.compacts = None;
    }

    /// An answer's `usage`: what it was given to read is how full the conversation is.
    pub fn read_usage(&mut self, usage: &Value) -> bool {
        let n = |k: &str| usage[k].as_u64().unwrap_or(0);
        let total = n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens");
        if total == 0 || self.context_used == Some(total) {
            return false;
        }
        self.context_used = Some(total);
        true
    }

    pub fn open_ask(&self) -> Option<usize> {
        self.items.iter().rposition(|i| matches!(i, Item::Ask(a) if a.answered.is_none()))
    }

    /// A message to Claude, whoever wrote it: the person, or another session through k0. What k0
    /// adds for Claude alone is not shown.
    pub fn say(&mut self, text: &str, pictures: usize) -> Change {
        self.items.push(match between::read(text) {
            Read::Yours(text) => Item::You { text: text.to_string(), pictures },
            Read::From { name, text } => Item::Session { name: name.to_string(), text: text.to_string() },
        });
        self.phase = Phase::Working;
        self.stopped = false;
        self.activity = Activity::Thinking;
        Change::Added
    }

    pub fn note(&mut self, text: impl Into<String>, bad: bool) -> Change {
        self.items.push(Item::Notice { text: text.into(), bad });
        Change::Added
    }

    /// The process is gone, whoever ended it. What was half done stays half done and says so.
    pub fn closed(&mut self, code: Option<i32>, complaint: &str, expected: bool) -> Vec<Change> {
        let mut out = vec![Change::Around];
        self.stop_streaming(&mut out);
        for (ix, item) in self.items.iter_mut().enumerate() {
            match item {
                Item::Tool { state: state @ ToolState::Running, .. } => {
                    *state = ToolState::Failed;
                    out.push(Change::Changed(ix));
                }
                Item::Ask(ask) if ask.answered.is_none() => {
                    ask.answered = Some("Never answered: the session ended first".into());
                    out.push(Change::Changed(ix));
                }
                _ => {}
            }
        }
        // Quiet on the surface but with a command, an agent or a timer still out: it was in the
        // middle of something too.
        let was_busy = matches!(self.phase, Phase::Working | Phase::Waiting | Phase::Starting)
            || self.background > 0
            || self.has_timers;
        self.phase = Phase::Off;
        self.thinking = false;
        self.background = 0;
        self.has_timers = false;
        // Ended while idle and with nothing to complain about: k0 tidying up, or a kill from outside.
        let killed = matches!(code, Some(129..=159));
        let failed = !killed && matches!(code, Some(c) if c != 0);
        if !expected && (was_busy || failed) {
            let why = match complaint {
                "" if killed => "Something outside k0 closed it.",
                "" => "It did not say why.",
                said => said,
            };
            out.push(self.interrupted(why));
        }
        out
    }

    /// Stopped halfway, and why: it stays so until somebody writes.
    pub fn interrupted(&mut self, why: &str) -> Change {
        self.stopped = true;
        self.note(format!("Claude Code stopped. {why} Press Resume, or write, to pick the conversation up."), true)
    }

    pub fn apply(&mut self, line: &Value) -> Vec<Change> {
        let mut out = Vec::new();
        let inside = line["parent_tool_use_id"].as_str();
        match line["type"].as_str().unwrap_or_default() {
            "stream_event" if inside.is_none() => self.stream(&line["event"], &mut out),
            "assistant" => self.assistant(line, inside, &mut out),
            "user" if inside.is_none() => self.results(line, &mut out),
            "result" => self.turn_over(line, &mut out),
            "control_request" => self.asked(line, &mut out),
            "control_cancel_request" => {
                let id = line["request_id"].as_str().unwrap_or_default();
                self.settle(id, "No longer needed", &mut out);
            }
            "rate_limit_event" => {
                let info = &line["rate_limit_info"];
                let window = |name: &str| {
                    let w = &info["unifiedWindows"][name];
                    Some((w["utilization"].as_f64()?, w["resetsAt"].as_f64()? as i64))
                };
                if let Some(week) = window("seven_day") {
                    self.limits = Some(Limits { week, five_hours: window("five_hour") });
                    self.limits_heard += 1;
                }
                if info["status"] == "rejected" {
                    out.push(self.note("Your Claude plan has reached its limit for now.", true));
                }
                out.push(Change::Around);
            }
            "system" => self.system(line, &mut out),
            "control_response" => {
                let answer = &line["response"]["response"];
                if answer["commands"].is_array() {
                    self.commands = crate::commands::from_initialize(answer);
                    self.models = crate::commands::models(answer);
                    out.push(Change::Around);
                }
                // The answer to `get_settings`: the model and the effort really in use.
                let applied = &answer["applied"];
                if let Some(effort) = applied["effort"].as_str() {
                    self.effort = effort.to_string();
                    out.push(Change::Around);
                }
                // The answer to `get_context_usage`.
                if let Some(window) = answer["maxTokens"].as_u64().filter(|w| *w > 0) {
                    self.context_window = Some(window);
                    self.compacts = Some(if answer["isAutoCompactEnabled"] == false {
                        Compacts::Never
                    } else if answer["autocompactSource"] == "settings" {
                        Compacts::Chosen
                    } else {
                        Compacts::Auto
                    });
                    out.push(Change::Around);
                }
                if let Some(model) = applied["model"].as_str().or(answer["model"].as_str()) {
                    self.model = model.to_string();
                    out.push(Change::Around);
                }
            }
            _ => {}
        }
        out
    }

    fn system(&mut self, line: &Value, out: &mut Vec<Change>) {
        if let Some(mode) = line["permissionMode"].as_str().and_then(Mode::parse) {
            self.mode = mode;
            out.push(Change::Around);
        }
        match line["subtype"].as_str().unwrap_or_default() {
            "init" => {
                self.model = line["model"].as_str().unwrap_or_default().to_string();
                if let Some(cwd) = line["cwd"].as_str() {
                    if self.cwd != cwd {
                        let from = std::mem::replace(&mut self.cwd, cwd.to_string());
                        // The first time it is only told where it is.
                        self.go(cwd.into(), if from.is_empty() { How::Entered } else { How::Moved(from.into()) });
                    }
                }
                if let Some(id) = line["session_id"].as_str() {
                    if !self.session_id.is_empty() && self.session_id != id {
                        self.context_used = None;
                        self.tasks.clear();
                        out.push(self.note("A new conversation starts here.", false));
                    }
                    self.session_id = id.to_string();
                }
                // A turn can begin with nobody having written: a background command that finished.
                if self.phase != Phase::Waiting {
                    self.phase = Phase::Working;
                }
                out.push(Change::Around);
            }
            "background_tasks_changed" => {
                self.background = line["tasks"].as_array().map_or(0, Vec::len);
                out.push(Change::Around);
            }
            "compact_boundary" => out.push(self.note("Claude summarised the conversation so far to make room.", false)),
            _ => {}
        }
    }

    fn stream(&mut self, event: &Value, out: &mut Vec<Change>) {
        fn thinking_block(event: &Value) -> bool {
            matches!(event["content_block"]["type"].as_str(), Some("thinking" | "redacted_thinking"))
        }
        let kind = event["type"].as_str().unwrap_or_default();
        if kind == "content_block_start" {
            let thinking = thinking_block(event);
            if thinking != self.thinking {
                self.thinking = thinking;
                out.push(Change::Around);
            }
        }
        match kind {
            "content_block_start" if thinking_block(event) => {
                self.activity = Activity::Thinking;
                out.push(Change::Around);
            }
            "content_block_start" if event["content_block"]["type"] == "tool_use" => {
                let name = event["content_block"]["name"].as_str().unwrap_or_default().to_string();
                self.activity = Activity::Tool { name, about: String::new() };
                out.push(Change::Around);
            }
            "content_block_start" if event["content_block"]["type"] == "text" => {
                self.activity = Activity::Writing;
                self.stop_streaming(out);
                self.items.push(Item::Claude { text: String::new(), live: true });
                self.streaming = Some(self.items.len() - 1);
                out.push(Change::Added);
            }
            "content_block_delta" => {
                let Some(more) = event["delta"]["text"].as_str().filter(|t| !t.is_empty()) else { return };
                let Some(ix) = self.streaming else { return };
                if let Item::Claude { text, .. } = &mut self.items[ix] {
                    text.push_str(more);
                    out.push(Change::Grew(ix, more.to_string()));
                }
            }
            _ => {}
        }
    }

    fn stop_streaming(&mut self, out: &mut Vec<Change>) {
        let Some(ix) = self.streaming.take() else { return };
        if let Item::Claude { live, .. } = &mut self.items[ix] {
            *live = false;
            out.push(Change::Changed(ix));
        }
    }

    fn assistant(&mut self, line: &Value, inside: Option<&str>, out: &mut Vec<Change>) {
        if let Some(parent) = inside {
            // A subagent at work: its own conversation is not shown, only that it is getting on.
            if let Some(ix) = self.tool(parent)
                && let Item::Tool { steps, .. } = &mut self.items[ix]
            {
                *steps += 1;
                out.push(Change::Changed(ix));
            }
            return;
        }
        if self.read_usage(&line["message"]["usage"]) {
            out.push(Change::Around);
        }
        for block in line["message"]["content"].as_array().into_iter().flatten() {
            match block["type"].as_str().unwrap_or_default() {
                "text" => {
                    let full = block["text"].as_str().unwrap_or_default();
                    match self.streaming {
                        // The whole block, after its pieces. They agree unless one was lost.
                        Some(ix) => {
                            if let Item::Claude { text, .. } = &mut self.items[ix]
                                && text != full
                            {
                                *text = full.to_string();
                            }
                            self.stop_streaming(out);
                        }
                        None if !full.trim().is_empty() => {
                            self.items.push(Item::Claude { text: full.to_string(), live: false });
                            out.push(Change::Added);
                        }
                        None => {}
                    }
                }
                "tool_use" => self.tool_used(block, out),
                _ => {}
            }
        }
    }

    fn tool_used(&mut self, block: &Value, out: &mut Vec<Change>) {
        let name = block["name"].as_str().unwrap_or_default();
        let input = &block["input"];
        if TIMERS.contains(&name) {
            self.has_timers = true;
        }
        if !matches!(name, "AskUserQuestion" | "ExitPlanMode") {
            self.activity = Activity::Tool { name: name.to_string(), about: about(name, input) };
        }
        if matches!(name, "TaskCreate" | "TaskUpdate" | "TodoWrite") {
            let id = block["id"].as_str().unwrap_or_default().to_string();
            self.asked_tasks.insert(id, (name.to_string(), input.clone()));
        }
        // These two are shown as the question and the plan they are, when the request arrives.
        if matches!(name, "AskUserQuestion" | "ExitPlanMode") {
            return;
        }
        self.items.push(Item::Tool {
            id: block["id"].as_str().unwrap_or_default().to_string(),
            name: name.to_string(),
            about: about(name, input),
            output: String::new(),
            state: ToolState::Running,
            steps: 0,
        });
        out.push(Change::Added);
        if WRITERS.contains(&name)
            && let Some(path) = input["file_path"].as_str().or(input["notebook_path"].as_str())
        {
            self.touch(path, false, name == "Write");
            if let Some(dir) = Path::new(path).parent().filter(|d| d.is_absolute()) {
                self.go(dir.to_path_buf(), How::Wrote);
            }
            out.push(Change::Around);
        }
        if name == "Bash"
            && let Some(dir) = input["command"].as_str().and_then(|c| entered(c, &self.cwd))
        {
            self.go(dir, How::Entered);
        }
    }

    fn go(&mut self, dir: PathBuf, how: How) {
        let went = Went { dir, how };
        self.went.retain(|w| *w != went);
        self.went.push(went);
        if self.went.len() > WENT {
            self.went.remove(0);
        }
    }

    fn touch(&mut self, target: &str, is_link: bool, created: bool) {
        match self.files.iter().position(|f| f.target == target) {
            // Touched again: it goes back on top, and stays new if it was born here.
            Some(ix) => {
                let file = self.files.remove(ix);
                self.files.push(file);
            }
            None => self.files.push(Touched { target: target.to_string(), is_link, created }),
        }
    }

    fn tool(&self, wanted: &str) -> Option<usize> {
        self.items.iter().rposition(|i| matches!(i, Item::Tool { id, .. } if id == wanted))
    }

    fn results(&mut self, line: &Value, out: &mut Vec<Change>) {
        for block in line["message"]["content"].as_array().into_iter().flatten() {
            if block["type"] != "tool_result" {
                continue;
            }
            let tool = block["tool_use_id"].as_str().unwrap_or_default();
            let Some(ix) = self.tool(tool) else { continue };
            let said = plain(&block["content"]);
            if let Some((name, input)) = self.asked_tasks.remove(tool)
                && block["is_error"] != true
            {
                self.task_changed(&name, &input, &said);
                out.push(Change::Around);
            }
            for link in published(&said) {
                self.touch(&link, true, true);
                out.push(Change::Around);
            }
            self.activity = Activity::Thinking;
            if let Item::Tool { output, state, .. } = &mut self.items[ix] {
                *output = shorten(&said, OUTPUT_LIMIT);
                *state = if block["is_error"] == true { ToolState::Failed } else { ToolState::Done };
                out.push(Change::Changed(ix));
            }
        }
    }

    /// One change to Claude's list, once Claude Code has made it. A task never heard of — its
    /// beginning is in a part of the conversation too old to be read — is left alone.
    fn task_changed(&mut self, name: &str, input: &Value, said: &str) {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        match name {
            "TaskCreate" => {
                // "Task #3 created successfully: …": the number is only in the answer.
                let id: String = said.split_once('#').map(|(_, r)| r.chars().take_while(char::is_ascii_digit).collect()).unwrap_or_default();
                if id.is_empty() {
                    return;
                }
                // A number used again: Claude Code has started a new list.
                if self.tasks.iter().any(|t| t.id == id) {
                    self.tasks.clear();
                }
                self.tasks.push(TaskItem { id, subject: text(&input["subject"]), doing: text(&input["activeForm"]), state: TaskState::Todo });
            }
            "TaskUpdate" => {
                let id = input["taskId"].as_str().map(str::to_string).unwrap_or_else(|| input["taskId"].to_string());
                if input["status"] == "deleted" {
                    return self.tasks.retain(|t| t.id != id);
                }
                let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) else { return };
                if let Some(state) = task_state(&input["status"]) {
                    task.state = state;
                }
                if let Some(subject) = input["subject"].as_str() {
                    task.subject = subject.to_string();
                }
                if let Some(doing) = input["activeForm"].as_str() {
                    task.doing = doing.to_string();
                }
            }
            // The older tool gives the whole list every time.
            _ => {
                self.tasks = input["todos"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .map(|(n, t)| TaskItem {
                        id: (n + 1).to_string(),
                        subject: text(&t["content"]),
                        doing: text(&t["activeForm"]),
                        state: task_state(&t["status"]).unwrap_or(TaskState::Todo),
                    })
                    .collect();
            }
        }
    }

    fn turn_over(&mut self, line: &Value, out: &mut Vec<Change>) {
        self.stop_streaming(out);
        self.thinking = false;
        self.stopped = false;
        self.phase = Phase::Idle;
        let said = line["result"].as_str().unwrap_or_default();
        self.needs_login = (line["is_error"] == true || line["subtype"] != "success") && signed_out(said);
        // The window of the model that answered: the largest one named, the others being helpers.
        // Only for a Claude Code that did not say where it compacts, which may be well before.
        if self.compacts.is_none()
            && let Some(window) = line["modelUsage"].as_object().and_then(|m| m.values().filter_map(|u| u["contextWindow"].as_u64().or(u["contextWindowSize"].as_u64())).max()) {
            self.context_window = Some(window);
        }
        if said.ends_with("isn't available in this environment.") {
            out.push(self.note("That one only works in a terminal: `/terminal` takes this conversation there.", false));
        }
        if line["subtype"] != "success" {
            let stopped = line["subtype"] == "error_during_execution";
            let why = line["result"].as_str().unwrap_or("The turn ended early.");
            out.push(self.note(if stopped { "Stopped." } else { why }, !stopped));
        } else if line["is_error"] == true {
            out.push(self.note(line["result"].as_str().unwrap_or("Something went wrong."), true));
        }
        out.push(Change::Around);
    }

    fn asked(&mut self, line: &Value, out: &mut Vec<Change>) {
        let request = &line["request"];
        if request["subtype"] != "can_use_tool" {
            return;
        }
        let tool = request["tool_name"].as_str().unwrap_or_default();
        let input = request["input"].clone();
        let kind = match tool {
            "AskUserQuestion" => AskKind::Questions(questions(&input)),
            "ExitPlanMode" => AskKind::Plan(input["plan"].as_str().unwrap_or_default().to_string()),
            _ => AskKind::Permission {
                tool: tool.to_string(),
                about: request["description"].as_str().map(str::to_string).unwrap_or_else(|| about(tool, &input)),
                detail: detail(tool, &input),
            },
        };
        self.items.push(Item::Ask(Ask {
            request_id: line["request_id"].as_str().unwrap_or_default().to_string(),
            kind,
            input,
            remember: request["permission_suggestions"].as_array().filter(|s| !s.is_empty()).map(|s| json!(s)),
            answered: None,
        }));
        self.phase = Phase::Waiting;
        self.thinking = false;
        out.extend([Change::Added, Change::Around]);
    }

    fn settle(&mut self, request_id: &str, how: &str, out: &mut Vec<Change>) -> Option<Ask> {
        let ix = self
            .items
            .iter()
            .rposition(|i| matches!(i, Item::Ask(a) if a.request_id == request_id && a.answered.is_none()))?;
        let Item::Ask(ask) = &mut self.items[ix] else { return None };
        ask.answered = Some(how.to_string());
        let ask = ask.clone();
        // Two things can be asked at once; only the last answer sets Claude going again.
        self.phase = if self.open_ask().is_some() { Phase::Waiting } else { Phase::Working };
        out.extend([Change::Changed(ix), Change::Around]);
        Some(ask)
    }

    /// Answers with what was picked, and with what was typed where something was typed.
    pub fn answer(&mut self, request_id: &str, answers: &[(String, String)]) -> Option<(Value, Vec<Change>)> {
        let mut out = Vec::new();
        let shown: Vec<String> = answers.iter().map(|(_, a)| as_read(a)).collect();
        let said = shown.join(" · ");
        let ask = self.settle(request_id, &said, &mut out)?;
        let mut input = ask.input;
        input["answers"] = Value::Object(answers.iter().map(|(q, a)| (q.clone(), json!(a))).collect::<Map<_, _>>());
        // The card keeps its answers, one for each question, to show them once it is settled.
        if let Some(Item::Ask(kept)) = self.items.iter_mut().rev().find(|i| matches!(i, Item::Ask(a) if a.request_id == request_id)) {
            kept.input["answers"] = Value::Object(answers.iter().zip(shown).map(|((q, _), a)| (q.clone(), json!(a))).collect::<Map<_, _>>());
        }
        Some((wire::allow(request_id, &input, None), out))
    }

    pub fn approve(&mut self, request_id: &str, remember: bool) -> Option<(Value, Vec<Change>)> {
        let mut out = Vec::new();
        let ask = self.settle(request_id, if remember { "Allowed, from now on" } else { "Allowed" }, &mut out)?;
        Some((wire::allow(request_id, &ask.input, ask.remember.as_ref().filter(|_| remember)), out))
    }

    pub fn reject(&mut self, request_id: &str, why: &str) -> Option<(Value, Vec<Change>)> {
        let mut out = Vec::new();
        let said = if why.trim().is_empty() { "No".to_string() } else { format!("No: {}", as_read(why)) };
        self.settle(request_id, &said, &mut out)?;
        Some((wire::deny(request_id, why), out))
    }
}

/// What a person answered, without what k0 put in it for Claude.
fn as_read(answer: &str) -> String {
    wire::without_picture_files(between::said(answer)).trim().to_string()
}

fn task_state(status: &Value) -> Option<TaskState> {
    match status.as_str()? {
        "pending" => Some(TaskState::Todo),
        "in_progress" => Some(TaskState::Doing),
        "completed" => Some(TaskState::Done),
        _ => None,
    }
}

/// What Claude Code says when the turn failed for want of a sign-in.
pub fn signed_out(said: &str) -> bool {
    let said = said.to_lowercase();
    ["/login", "not logged in", "oauth token has expired", "invalid api key", "authentication_error", "please log in"]
        .iter()
        .any(|w| said.contains(w))
}

fn questions(input: &Value) -> Vec<Question> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    input["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|q| Question {
            text: text(&q["question"]),
            header: text(&q["header"]),
            many: q["multiSelect"] == true,
            choices: q["options"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|o| Choice { label: text(&o["label"]), description: text(&o["description"]) })
                .collect(),
        })
        .collect()
}

/// One line saying what a tool was asked to do.
pub fn about(tool: &str, input: &Value) -> String {
    let keys: &[&str] = match tool {
        "Bash" | "PowerShell" => &["description", "command"],
        "Read" | "Write" | "Edit" | "MultiEdit" => &["file_path"],
        "Agent" | "Task" => &["description"],
        "Skill" => &["skill"],
        _ => &["file_path", "path", "pattern", "query", "url", "description", "title", "name", "subject"],
    };
    let found = keys.iter().find_map(|k| input[*k].as_str()).unwrap_or_default();
    shorten(found.lines().next().unwrap_or_default(), 160)
}

/// What there is to read before saying yes.
fn detail(tool: &str, input: &Value) -> String {
    let field = |k: &str| input[k].as_str().unwrap_or_default();
    let text = match tool {
        "Bash" | "PowerShell" => field("command").to_string(),
        "Write" => format!("{}\n\n{}", field("file_path"), field("content")),
        "Edit" => {
            let side = |mark: &str, text: &str| text.lines().map(|l| format!("{mark} {l}\n")).collect::<String>();
            format!("{}\n\n{}{}", field("file_path"), side("-", field("old_string")), side("+", field("new_string")))
        }
        _ => serde_json::to_string_pretty(input).unwrap_or_default(),
    };
    shorten(&text, OUTPUT_LIMIT)
}

/// The words in a tool's answer, whichever of the two shapes it came in.
pub fn plain(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// The pages a tool says it put online.
fn published(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (at, _) in text.match_indices("https://claude.ai/") {
        let link: String = text[at..]
            .chars()
            .take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | ')' | '>' | '<' | '\\' | ',' | '`' | ']'))
            .collect();
        let link = link.trim_end_matches('.').to_string();
        if link.contains("/artifact") && !found.contains(&link) {
            found.push(link);
        }
    }
    found
}

fn shorten(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_claude_went_to() {
        // Windows calls a path whole only when it names the drive.
        let root = if cfg!(windows) { "C:/work" } else { "/work" };
        let shop = format!("{root}/shop");
        let at = |c: String| entered(&c, &shop);
        let to = |rest: &str| Some(PathBuf::from(format!("{root}/{rest}")));
        assert_eq!(at(format!("cd {root}/copy && git status")), to("copy"));
        assert_eq!(at(format!("cd \"{root}/a copy\"; ls")), to("a copy"));
        assert_eq!(at("cd ../copy\nls".into()), to("shop/../copy"));
        for none in ["ls /work/copy", "cd - && ls", "cd $WORK && ls", "cdx /work"] {
            assert_eq!(at(none.into()), None, "{none}");
        }
        assert_eq!(entered("cd copy", ""), None, "from a folder nobody knows");

        let mut talk = Conversation::new(Mode::Ask);
        let used = |name: &str, file: &str, parent: Value| {
            json!({"type": "assistant", "parent_tool_use_id": parent,
                "message": {"content": [{"type": "tool_use", "id": "t", "name": name, "input": {"file_path": format!("{root}/{file}")}}]}})
        };
        let init = |dir: &str| json!({"type": "system", "subtype": "init", "cwd": format!("{root}/{dir}")});
        talk.apply(&init("shop"));
        talk.apply(&used("Edit", "copy/src/a.rs", Value::Null));
        talk.apply(&used("Read", "other/a.rs", Value::Null));
        talk.apply(&used("Write", "agent/a.rs", "t".into()));
        talk.apply(&init("shop"));
        let went = |dir: &str, how| Went { dir: to(dir).unwrap(), how };
        assert_eq!(talk.went, [went("shop", How::Entered), went("copy/src", How::Wrote)]);
        talk.apply(&init("copy"));
        assert_eq!(talk.went.last(), Some(&went("copy", How::Moved(to("shop").unwrap()))));
    }

    #[test]
    fn a_folder_as_git_bash_writes_it() {
        assert_eq!(from_bash("/c/Users/somebody"), "C:/Users/somebody");
        assert_eq!(from_bash("/d"), "D:/");
        for same in ["/tmp/x", "C:/work", "../copy", "/", "copy"] {
            assert_eq!(from_bash(same), same);
        }
    }
}

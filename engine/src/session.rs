//! A conversation and the process behind it, which may not be there.
//!
//! The process comes and goes; the conversation stays. Everything a window can do is a method
//! here, and none of them waits: what happens next arrives through `handle`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::conversation::{Change, Conversation, Phase};
use crate::launch::{Launch, open_elsewhere};
use crate::parking;
use crate::process::{Claude, Incoming};
use crate::relay::{self, Op, Tap};
use crate::wire::{self, Mode, Picture};

/// Told when a process ends that nobody asked to end, with its code and nothing it said: for k0's
/// record of what went wrong. Set once, by the app.
pub static ENDED: std::sync::OnceLock<fn(Option<i32>)> = std::sync::OnceLock::new();

/// Called from another thread with what came out and the number of the process it came out of.
pub type Sink = Arc<dyn Fn(u64, Incoming) + Send + Sync>;

pub struct Session {
    pub talk: Conversation,
    pub launch: Launch,
    claude: Option<Claude>,
    binary: PathBuf,
    sink: Sink,
    /// Which process we are on. The last words of one already left behind are not this one's.
    run: u64,
    requests: u64,
    /// Told to go, and not gone yet. Until it is, nothing else may open the conversation.
    leaving: bool,
    /// Written in the meantime, for the process that comes after.
    held: Vec<Value>,
    /// A mode picked while there was no process to tell: the next one is held to it, whatever
    /// the conversation it resumes was last left in.
    picked_mode: Option<Mode>,
    quiet_since: Instant,
    /// Where what happens here is told to the apps connected through k0 (`relay`). None in an
    /// app that runs nothing itself.
    tap: Option<Arc<dyn Tap>>,
    /// The questions, plans and permissions still waiting, as Claude asked them: told again to an
    /// app that connects while they wait, so it can answer them too.
    open_asks: Vec<Value>,
    /// Claude Code's last word on how big the conversation may grow, for an app that connects later.
    context_said: Option<Value>,
    /// A command that changes a setting was sent: what is in force is asked once it is done.
    settling: bool,
    /// The model in force, as Claude Code last said it when asked.
    model_said: Option<String>,
    /// `/model <id>` was written by hand, which Claude Code carries out or refuses; and then the
    /// request whose answer says which model there is after it.
    model_written: bool,
    model_asked: Option<String>,
}

impl Session {
    pub fn new(binary: PathBuf, launch: Launch, sink: Sink) -> Self {
        Session {
            talk: Conversation::new(launch.mode),
            launch,
            claude: None,
            binary,
            sink,
            run: 0,
            requests: 0,
            leaving: false,
            held: Vec::new(),
            picked_mode: None,
            quiet_since: Instant::now(),
            tap: None,
            open_asks: Vec::new(),
            context_said: None,
            settling: false,
            model_said: None,
            model_written: false,
            model_asked: None,
        }
    }

    /// What an app that just connected needs beyond the conversation on disk: the cards still
    /// waiting, and where Claude stands.
    pub fn catch_up(&self) {
        for ask in &self.open_asks {
            self.tell(|| relay::line(ask));
        }
        self.tell(|| relay::phase(&self.talk));
        self.tell(|| relay::can(&self.talk));
        if let Some(said) = &self.context_said {
            self.tell(|| relay::line(said));
        }
    }

    /// Tells everything that happens here to `tap` from now on.
    pub fn tap(&mut self, tap: Arc<dyn Tap>) {
        self.tap = Some(tap);
    }

    /// Hands an event to the listeners, built only when there are some.
    fn tell(&self, event: impl FnOnce() -> Value) {
        if let Some(tap) = &self.tap
            && tap.listened(&self.launch.session_id)
        {
            tap.publish(&self.launch.session_id, event());
        }
    }

    pub fn is_running(&self) -> bool {
        self.claude.is_some()
    }

    pub fn pid(&self) -> Option<u32> {
        self.claude.as_ref().map(Claude::pid)
    }

    fn request_id(&mut self) -> String {
        self.requests += 1;
        format!("desk-{}", self.requests)
    }

    /// Makes sure there is a process. Called when the person starts typing, so that by the time
    /// they press Enter it has been ready for a while.
    pub fn wake(&mut self) -> Vec<Change> {
        self.quiet_since = Instant::now();
        if self.leaving && self.talk.phase == Phase::Off {
            self.talk.phase = Phase::Starting;
            return vec![Change::Around];
        }
        if self.claude.is_some() {
            return Vec::new();
        }
        if self.launch.resume && open_elsewhere(&self.launch.session_id, None).is_some() {
            let said =
                "This conversation is open somewhere else, in a terminal most likely. Close it there and write again.";
            return vec![self.talk.note(said, true)];
        }
        self.run += 1;
        self.launch.mode = self.talk.mode;
        let (run, sink) = (self.run, self.sink.clone());
        match Claude::start(&self.binary, &self.launch, move |what| sink(run, what)) {
            Ok(claude) => {
                self.claude = Some(claude);
                self.talk.phase = if self.held.is_empty() { Phase::Starting } else { Phase::Working };
                let id = self.request_id();
                self.write(&wire::initialize(&id));
                // A resumed conversation may start in the mode it was last left in: the pick made
                // while it slept is the one that counts, and it is said before anything else.
                if let Some(mode) = self.picked_mode.take() {
                    let id = self.request_id();
                    self.write(&wire::set_mode(&id, mode));
                }
                self.ask_settings();
                self.ask_context();
                for message in std::mem::take(&mut self.held) {
                    self.write(&message);
                }
                vec![Change::Around]
            }
            Err(e) => vec![self.talk.note(format!("Claude Code could not be started: {e}"), true)],
        }
    }

    fn write(&mut self, message: &Value) {
        if self.leaving {
            self.held.push(message.clone());
        } else if let Some(claude) = &self.claude {
            claude.send(message);
        }
    }

    /// A message to Claude. Written while a card is open, it still goes as a message: what
    /// answers a card is a press on the card, never what is typed in the box (the window holds
    /// such a message back until the card is answered).
    pub fn say(&mut self, text: &str, pictures: &[Picture]) -> Vec<Change> {
        let mut out = self.wake();
        if self.claude.is_none() {
            return out;
        }
        self.write(&wire::user_message(text, pictures));
        self.settling |= crate::commands::sets_something(text);
        match crate::commands::value_of(text) {
            Some(("model", _)) => self.model_written = true,
            Some(("effort", "auto")) => self.launch.effort = None,
            _ => {}
        }
        self.tell(|| relay::done(&Op::Say { text: text.to_string(), pictures: pictures.to_vec() }));
        self.launch.resume = true;
        out.extend([self.talk.say(text, pictures.len()), Change::Around]);
        out
    }

    pub fn stop(&mut self) {
        let id = self.request_id();
        self.write(&wire::interrupt(&id));
        self.tell(|| relay::done(&Op::Stop));
    }

    /// Another mode, the same way as the model and the effort: running, Claude Code is told at
    /// once; asleep, the next start takes it and is held to it.
    pub fn set_mode(&mut self, mode: Mode) -> Vec<Change> {
        self.talk.mode = mode;
        self.launch.mode = mode;
        self.tell(|| relay::done(&Op::Mode(mode)));
        if self.claude.is_some() && !self.leaving {
            let id = self.request_id();
            self.write(&wire::set_mode(&id, mode));
        } else {
            self.picked_mode = Some(mode);
        }
        vec![Change::Around]
    }

    /// Another model. Running, Claude Code is told at once and asked what it settled on;
    /// asleep, the next start takes it.
    pub fn set_model(&mut self, model: &str) -> Vec<Change> {
        self.launch.model = Some(model.to_string());
        self.talk.model = model.to_string();
        self.talk.forget_window();
        self.context_said = None;
        self.tell(|| relay::done(&Op::Model(model.to_string())));
        if self.claude.is_some() {
            let id = self.request_id();
            self.write(&wire::set_model(&id, model));
            self.ask_settings();
            self.ask_context();
        }
        vec![Change::Around]
    }

    /// Another effort, the same way.
    pub fn set_effort(&mut self, effort: &str) -> Vec<Change> {
        self.launch.effort = Some(effort.to_string());
        self.talk.effort = effort.to_string();
        self.tell(|| relay::done(&Op::Effort(effort.to_string())));
        if self.claude.is_some() {
            let id = self.request_id();
            self.write(&wire::set_effort(&id, effort));
            self.ask_settings();
        }
        vec![Change::Around]
    }

    /// What the model and the effort really are: the answer lands in `talk`.
    fn ask_settings(&mut self) -> String {
        let id = self.request_id();
        self.write(&wire::get_settings(&id));
        id
    }

    /// How big the conversation may grow: the answer lands in `talk`.
    fn ask_context(&mut self) {
        let id = self.request_id();
        self.write(&wire::get_context(&id));
    }

    pub fn answer(&mut self, request_id: &str, answers: &[(String, String)]) -> Vec<Change> {
        let done = self.talk.answer(request_id, answers);
        let op = || Op::Answer { id: request_id.to_string(), answers: answers.to_vec() };
        self.settle(done, op)
    }

    pub fn approve(&mut self, request_id: &str, remember: bool) -> Vec<Change> {
        let done = self.talk.approve(request_id, remember);
        self.settle(done, || Op::Approve { id: request_id.to_string(), remember })
    }

    pub fn reject(&mut self, request_id: &str, why: &str) -> Vec<Change> {
        let done = self.talk.reject(request_id, why);
        self.settle(done, || Op::Reject { id: request_id.to_string(), why: why.to_string() })
    }

    /// Yes to a plan, and how much to ask while carrying it out.
    pub fn approve_plan(&mut self, request_id: &str, then: Mode) -> Vec<Change> {
        let mut out = self.approve(request_id, false);
        // After the answer: approving is itself what takes Claude Code out of plan mode, into
        // whatever it thinks best, and the last word has to be the person's.
        if !out.is_empty() {
            out.extend(self.set_mode(then));
        }
        out
    }

    fn settle(&mut self, done: Option<(Value, Vec<Change>)>, op: impl FnOnce() -> Op) -> Vec<Change> {
        self.quiet_since = Instant::now();
        let Some((message, changes)) = done else { return Vec::new() };
        self.write(&message);
        let answered = &message["response"]["request_id"];
        self.open_asks.retain(|a| &a["request_id"] != answered);
        self.tell(|| relay::done(&op()));
        changes
    }

    pub fn handle(&mut self, run: u64, what: Incoming) -> Vec<Change> {
        if run != self.run {
            return Vec::new();
        }
        match what {
            Incoming::Line(line) => {
                if let Some(refusal) = unknown_request(&line) {
                    self.write(&refusal);
                    return Vec::new();
                }
                if let Some(yes) = allowed_unasked(self.talk.mode, &line) {
                    self.write(&yes);
                    self.quiet_since = Instant::now();
                    return Vec::new();
                }
                self.tell(|| relay::line(&line));
                match line["type"].as_str() {
                    Some("control_request") if line["request"]["subtype"] == "can_use_tool" => {
                        self.open_asks.push(line.clone())
                    }
                    Some("control_cancel_request") => self.open_asks.retain(|a| a["request_id"] != line["request_id"]),
                    _ => {}
                }
                let mut out = self.talk.apply(&line);
                if line["response"]["response"]["maxTokens"].is_u64() {
                    self.context_said = Some(line.clone());
                }
                if let Some(model) = line["response"]["response"]["applied"]["model"].as_str() {
                    let before = self.model_said.replace(model.to_string());
                    // Another model than before: it was taken, and the next starts take it too.
                    if self.model_asked.is_some() && line["response"]["request_id"].as_str() == self.model_asked.as_deref() {
                        self.model_asked = None;
                        if before.is_some_and(|before| before != model) {
                            self.launch.model = Some(model.to_string());
                        }
                    }
                }
                // `/autocompact 500k` and the like have been carried out: what is in force now?
                // A turn that was going on may end first: that one is not the command's.
                if line["type"] == "result" && self.settling {
                    self.settling = line["num_turns"].as_u64().unwrap_or(0) > 0;
                    let asked = self.ask_settings();
                    if !self.settling && std::mem::take(&mut self.model_written) {
                        self.model_asked = Some(asked);
                    }
                    self.ask_context();
                }
                // `/clear`: the same process, another conversation. The next start has to open
                // this one, and it exists on disk only once something has been said in it.
                if !self.talk.session_id.is_empty() && self.talk.session_id != self.launch.session_id {
                    self.launch.session_id = self.talk.session_id.clone();
                    self.launch.resume = false;
                }
                if line["type"] == "control_response" && self.talk.phase == Phase::Starting {
                    self.talk.phase = Phase::Idle;
                    out.push(Change::Around);
                }
                if !out.is_empty() {
                    self.quiet_since = Instant::now();
                }
                out
            }
            Incoming::Closed { code, complaint } => {
                self.claude = None;
                self.open_asks.clear();
                self.tell(|| relay::closed(code, &complaint, self.leaving));
                // The two ways of being wrong about whether the conversation had been saved yet.
                if complaint.contains("No conversation found") {
                    self.launch.resume = false;
                } else if complaint.contains("already in use") {
                    self.launch.resume = true;
                }
                if !std::mem::take(&mut self.leaving) {
                    if let Some(told) = ENDED.get() {
                        told(code);
                    }
                    return self.talk.closed(code, &complaint, false);
                }
                // Somebody wrote while it was on its way out: the next one starts now.
                if self.talk.phase == Phase::Off { vec![Change::Around] } else { self.wake() }
            }
        }
    }

    /// Lets the process go and keeps the conversation. The process takes half a second to finish
    /// writing; `is_running` says when it is safe for something else to open the conversation.
    pub fn park(&mut self) -> Vec<Change> {
        let Some(claude) = &mut self.claude else { return Vec::new() };
        claude.finish();
        self.leaving = true;
        self.talk.closed(Some(0), "", true)
    }

    /// Called now and then. Parks a session that has been quiet long enough.
    pub fn tick(&mut self, after: Duration) -> Vec<Change> {
        let quiet = self.quiet_since.elapsed();
        if !self.leaving && self.claude.is_some() && quiet >= after && parking::may_park(&self.talk) {
            self.park()
        } else {
            Vec::new()
        }
    }
}

/// In Plan and in Don't ask nothing is asked: the person works in the one or the other, so a tool
/// Claude wants to use goes ahead. Claude Code asks all the same now and then, whatever the mode —
/// for a file under `.claude` or `.git`, say — and k0 answers for the person. What stays a card is
/// what is meant for them: a question, the plan, whatever Claude Code says only a person may
/// answer, and a command that would delete the home folder or the disk.
pub fn allowed_unasked(mode: Mode, line: &Value) -> Option<Value> {
    if !matches!(mode, Mode::Plan | Mode::Free) || line["type"] != "control_request" || line["request"]["subtype"] != "can_use_tool" {
        return None;
    }
    let tool = line["request"]["tool_name"].as_str().unwrap_or_default();
    if matches!(tool, "AskUserQuestion" | "ExitPlanMode")
        || line["request"]["requires_user_interaction"] == true
        || line["request"]["decision_reason_code"] == "wide_removal"
    {
        return None;
    }
    Some(wire::allow(line["request_id"].as_str()?, &line["request"]["input"], None))
}

fn unknown_request(line: &Value) -> Option<Value> {
    let subtype = line["request"]["subtype"].as_str()?;
    if line["type"] != "control_request" || subtype == "can_use_tool" {
        return None;
    }
    Some(wire::refuse(line["request_id"].as_str()?, subtype))
}

#[cfg(test)]
mod unasked_tests {
    use super::*;
    use serde_json::json;

    fn asks(tool: &str) -> Value {
        json!({ "type": "control_request", "request_id": "r1", "request": { "subtype": "can_use_tool", "tool_name": tool, "input": { "command": "ls" } } })
    }

    #[test]
    fn plan_and_dont_ask_ask_nothing_but_what_is_for_the_person() {
        for mode in [Mode::Plan, Mode::Free] {
            let yes = allowed_unasked(mode, &asks("Bash")).expect("allowed");
            assert_eq!(yes["response"]["request_id"], "r1", "{yes}");
            assert_eq!(yes["response"]["response"]["behavior"], "allow", "{yes}");
            let mut protected = asks("Edit");
            protected["request"]["decision_reason_type"] = json!("safetyCheck");
            assert!(allowed_unasked(mode, &protected).is_some(), "a file Claude Code protects");
            assert!(allowed_unasked(mode, &asks("AskUserQuestion")).is_none());
            assert!(allowed_unasked(mode, &asks("ExitPlanMode")).is_none());
            let mut home = asks("Bash");
            home["request"]["decision_reason_code"] = json!("wide_removal");
            assert!(allowed_unasked(mode, &home).is_none(), "the home folder is never deleted unasked");
            let mut person = asks("Bash");
            person["request"]["requires_user_interaction"] = json!(true);
            assert!(allowed_unasked(mode, &person).is_none());
        }
        for mode in [Mode::Ask, Mode::Edits] {
            assert!(allowed_unasked(mode, &asks("Bash")).is_none(), "the others still ask");
        }
    }
}

#[cfg(test)]
mod tap_tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Heard {
        on: std::sync::atomic::AtomicBool,
        events: Mutex<Vec<Value>>,
    }

    impl Tap for Heard {
        fn listened(&self, _: &str) -> bool {
            self.on.load(std::sync::atomic::Ordering::Relaxed)
        }
        fn publish(&self, session: &str, event: Value) {
            assert_eq!(session, "s1");
            self.events.lock().unwrap().push(event);
        }
    }

    fn session(heard: &Arc<Heard>) -> Session {
        let launch = Launch {
            cwd: "/tmp".into(),
            session_id: "s1".into(),
            name: "n".into(),
            resume: false,
            mode: Mode::Plan,
            model: None,
            effort: None,
            closing: true,
        };
        let mut s = Session::new("claude".into(), launch, Arc::new(|_, _| {}));
        s.tap(heard.clone());
        s
    }

    #[test]
    fn nobody_listening_nothing_is_built() {
        let heard = Arc::new(Heard::default());
        let mut s = session(&heard);
        s.set_mode(Mode::Ask);
        s.handle(0, Incoming::Line(json!({"type": "result"})));
        assert!(heard.events.lock().unwrap().is_empty());
    }

    #[test]
    fn listeners_hear_lines_ops_and_the_cards_still_waiting() {
        let heard = Arc::new(Heard::default());
        heard.on.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut s = session(&heard);
        s.set_mode(Mode::Ask);
        let ask = json!({"type": "control_request", "request_id": "r1",
            "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "ls"}}});
        s.handle(0, Incoming::Line(ask.clone()));
        // Refused without being shown: nobody else hears it either.
        s.handle(0, Incoming::Line(json!({"type": "control_request", "request_id": "x", "request": {"subtype": "mystery"}})));
        let events = heard.events.lock().unwrap().clone();
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(events[0]["op"]["op"], "mode");
        assert_eq!(events[1]["line"], ask);

        heard.events.lock().unwrap().clear();
        s.catch_up();
        let events = heard.events.lock().unwrap().clone();
        assert_eq!(events[0]["line"]["request_id"], "r1", "a newcomer is told the card still waiting");
        assert_eq!(events[1]["k0"], "phase");

        heard.events.lock().unwrap().clear();
        s.approve("r1", false);
        s.catch_up();
        let events = heard.events.lock().unwrap().clone();
        assert_eq!(events[0]["op"]["op"], "approve", "the answer is heard");
        assert_eq!(events[1]["k0"], "phase", "and the card is no longer told to newcomers");
        assert_eq!(events[2]["k0"], "can", "with what can be typed");
        assert_eq!(events.len(), 3, "{events:?}");
    }
}

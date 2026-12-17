use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use k0_engine::conversation::{Item, Phase};
use k0_engine::launch::Launch;
use k0_engine::process::Incoming;
use k0_engine::session::Session;
use k0_engine::wire::{Mode, Picture};

struct Rig {
    s: Session,
    rx: Receiver<(u64, Incoming)>,
}

fn rig() -> Rig {
    let (tx, rx) = channel();
    let launch = Launch {
        cwd: std::env::temp_dir(),
        session_id: "id".into(),
        name: "K1-Test".into(),
        resume: false,
        mode: Mode::Plan,
        model: None,
        effort: None,
        closing: true,
    };
    let sink = Arc::new(move |run, what| drop(tx.send((run, what))));
    Rig { s: Session::new(PathBuf::from(env!("CARGO_BIN_EXE_fake-claude")), launch, sink), rx }
}

impl Rig {
    fn until(&mut self, what: &str, done: impl Fn(&Session) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(&self.s) {
            let left = end
                .checked_duration_since(Instant::now())
                .unwrap_or_else(|| panic!("never: {what}\n{:#?}", self.s.talk.items));
            if let Ok((run, incoming)) = self.rx.recv_timeout(left) {
                self.s.handle(run, incoming);
            }
        }
    }
    fn turn(&mut self, text: &str) {
        self.s.say(text, &[]);
        self.until(text, |s| s.talk.phase != Phase::Working && s.talk.phase != Phase::Starting);
    }
    fn last(&self) -> String {
        match self.s.talk.items.last().unwrap() {
            Item::Claude { text, live } => {
                assert!(!live, "still streaming");
                text.clone()
            }
            Item::Notice { text, .. } => text.clone(),
            other => format!("{other:?}"),
        }
    }
    fn ask(&self) -> String {
        match &self.s.talk.items[self.s.talk.open_ask().expect("an open question")] {
            Item::Ask(a) => a.request_id.clone(),
            _ => unreachable!(),
        }
    }
}

#[test]
fn several_turns_in_one_process() {
    let mut r = rig();
    r.turn("hello");
    assert_eq!(r.last(), "new 1: hello");
    r.turn("again");
    assert_eq!(r.last(), "new 2: again");
    assert_eq!(r.s.talk.phase, Phase::Idle);
}

#[test]
fn a_question_takes_free_text() {
    let mut r = rig();
    r.turn("question");
    assert_eq!(r.s.talk.phase, Phase::Waiting);
    let id = r.ask();
    r.s.answer(&id, &[("Which colour?".into(), "turchese, però scuro".into())]);
    r.until("answer", |s| s.talk.phase == Phase::Idle);
    assert_eq!(r.last(), r#"yes {"Which colour?":"turchese, però scuro"}"#);
    assert!(r.s.answer(&id, &[]).is_empty(), "answered twice");
}

#[test]
fn a_plan_is_approved_with_a_mode() {
    let mut r = rig();
    r.turn("plan");
    let id = r.ask();
    r.s.approve_plan(&id, Mode::Edits);
    r.until("approval", |s| s.talk.phase == Phase::Idle && s.talk.mode == Mode::Edits);
}

#[test]
fn a_permission_is_refused_with_a_reason_or_by_writing() {
    let mut r = rig();
    // In Plan nothing is asked: a permission is a card in the other modes.
    r.s.set_mode(Mode::Ask);
    r.turn("permission");
    let id = r.ask();
    r.s.reject(&id, "not here");
    r.until("refusal", |s| s.talk.phase == Phase::Idle);
    assert_eq!(r.last(), "no not here");
}

#[test]
fn plan_and_dont_ask_let_a_tool_through_without_a_card() {
    for mode in [Mode::Plan, Mode::Free] {
        let mut r = rig();
        r.s.set_mode(mode);
        r.turn("permission");
        r.until("done without asking", |s| s.talk.phase == Phase::Idle);
        assert!(!s_has_card(&r), "no card in {mode:?}: {:?}", r.s.talk.items);
    }
}

fn s_has_card(r: &Rig) -> bool {
    r.s.talk.items.iter().any(|i| matches!(i, k0_engine::conversation::Item::Ask(_)))
}

#[test]
fn writing_while_a_card_is_open_is_not_an_answer() {
    let mut r = rig();
    r.turn("question");
    let id = r.ask();
    r.s.say("something else", &[]);
    // The card is still open: the message is a message, not a "No".
    assert_eq!(r.s.talk.open_ask().map(|ix| matches!(&r.s.talk.items[ix], k0_engine::conversation::Item::Ask(a) if a.request_id == id)), Some(true));
    assert!(matches!(r.s.talk.items.last(), Some(Item::You { text, .. }) if text == "something else"));
}

#[test]
fn claude_is_told_how_to_close_unless_switched_off() {
    let mut launch = Launch::new("/tmp".into(), "s1".into(), "n".into(), false, Mode::Plan);
    let told = |l: &Launch| l.args().windows(2).any(|w| w == ["--append-system-prompt", k0_engine::closing::CLOSING]);
    assert!(told(&launch));
    launch.closing = false;
    assert!(!told(&launch) && !launch.args().iter().any(|a| a == "--append-system-prompt"));
}

#[test]
fn a_mode_picked_while_asleep_is_kept() {
    let mut r = rig();
    r.s.launch.session_id = "stuck-1".into();
    r.turn("hello");
    r.s.park();
    r.until("gone", |s| !s.is_running());
    // Asleep: nobody to tell, and the next start takes it.
    r.s.set_mode(Mode::Edits);
    assert_eq!(r.s.launch.mode, Mode::Edits);
    assert!(r.s.launch.args().windows(2).any(|w| w == ["--permission-mode", "acceptEdits"]));
    // The stand-in resumes this one in "default", as a conversation left in that mode would:
    // the pick wins, and Claude Code is told.
    r.turn("mode?");
    assert_eq!(r.last(), "mode acceptEdits");
    assert_eq!(r.s.talk.mode, Mode::Edits);
}

#[test]
fn a_turn_is_interrupted() {
    let mut r = rig();
    r.s.say("essay", &[]);
    r.until("streaming", |s| matches!(s.talk.items.last(), Some(Item::Claude { live: true, .. })));
    r.s.stop();
    r.until("stopped", |s| s.talk.phase == Phase::Idle);
    assert_eq!(r.last(), "Stopped.");
}

#[test]
fn pictures_go_through() {
    let mut r = rig();
    r.s.say("", &[Picture { media_type: "image/png".into(), bytes: vec![1, 2, 3] }]);
    r.until("turn", |s| s.talk.phase == Phase::Idle);
    assert_eq!(r.last(), "new 1: pictures");
}

#[test]
fn a_request_from_the_future_is_refused_not_ignored() {
    let mut r = rig();
    r.turn("strange");
    assert_eq!(r.last(), "refused: k0 does not handle from_the_future");
}

#[test]
fn a_crash_says_why_and_the_next_message_resumes() {
    let mut r = rig();
    r.turn("crash");
    assert_eq!(r.s.talk.phase, Phase::Off);
    assert!(r.s.talk.stopped);
    assert!(r.last().contains("out of cheese"), "{}", r.last());
    r.turn("hello");
    assert_eq!(r.last(), "resumed 1: hello");
}

/// Kills the stand-in from outside and waits for the session to know.
#[cfg(unix)]
fn kill(r: &mut Rig) {
    let pid = r.s.pid().expect("running").to_string();
    assert!(std::process::Command::new("kill").args(["-TERM", &pid]).status().unwrap().success());
    r.until("gone", |s| !s.is_running());
}

#[cfg(unix)]
#[test]
fn killed_in_the_middle_it_says_so_until_somebody_writes() {
    let mut r = rig();
    r.turn("killed");
    assert!(r.s.talk.stopped);
    assert!(r.last().contains("Something outside k0 closed it"), "{}", r.last());
    // Awake again because somebody began to type: still stopped, until they send something.
    r.s.wake();
    r.until("awake", |s| s.talk.phase == Phase::Idle);
    assert!(r.s.talk.stopped);
    r.turn("hello");
    assert!(!r.s.talk.stopped);
    assert_eq!(r.last(), "resumed 1: hello");

    for waiting in ["question", "background"] {
        let mut r = rig();
        r.turn(waiting);
        kill(&mut r);
        assert!(r.s.talk.stopped, "{waiting}");
    }
}

#[cfg(unix)]
#[test]
fn killed_with_nothing_going_on_it_only_sleeps() {
    let mut r = rig();
    r.turn("hello");
    let before = r.s.talk.items.len();
    kill(&mut r);
    assert!(!r.s.talk.stopped && r.s.talk.items.len() == before);
    // Nor does k0 letting it go count, whatever is still out.
    let mut r = rig();
    r.turn("background");
    r.s.park();
    r.until("gone", |s| !s.is_running());
    assert!(!r.s.talk.stopped);
}

#[test]
fn a_quiet_session_is_parked_and_comes_back() {
    let mut r = rig();
    r.turn("hello");
    assert!(r.s.tick(Duration::from_secs(60)).is_empty(), "too early");
    assert!(r.s.is_running());
    assert!(!r.s.tick(Duration::ZERO).is_empty());
    assert_eq!(r.s.talk.phase, Phase::Off);
    r.until("gone", |s| !s.is_running());
    let before = r.s.talk.items.len();
    r.turn("back");
    assert_eq!(r.last(), "resumed 1: back");
    assert_eq!(r.s.talk.items.len(), before + 2, "parking leaves nothing on screen");
}

#[test]
fn nothing_is_parked_while_something_is_pending() {
    let mut r = rig();
    r.turn("background");
    r.s.tick(Duration::ZERO);
    assert!(r.s.is_running(), "a background command was running");
    let mut r = rig();
    r.turn("question");
    r.s.tick(Duration::ZERO);
    assert!(r.s.is_running(), "a question was open");
}

#[test]
fn writing_while_it_is_going_waits_for_the_next_one() {
    let mut r = rig();
    r.turn("hello");
    let first = r.s.pid();
    r.s.park();
    r.turn("quick");
    assert_eq!(r.last(), "resumed 1: quick");
    assert_ne!(r.s.pid(), first);
}

#[test]
fn leaving_says_when_it_is_safe() {
    let mut r = rig();
    r.turn("hello");
    r.s.park();
    r.until("gone", |s| !s.is_running());
    assert_eq!(r.last(), "new 1: hello", "leaving is not a failure");
}

#[test]
fn no_claude_at_all() {
    let mut r = rig();
    r.s = Session::new(PathBuf::from("/nowhere/claude"), r.s.launch.clone(), Arc::new(|_, _| {}));
    r.s.say("hello", &[]);
    assert!(r.last().contains("could not be started"));
}

#[test]
fn effort_and_model_are_the_real_ones() {
    let mut r = rig();
    r.s.wake();
    r.until("settings", |s| s.talk.phase == Phase::Idle && !s.talk.effort.is_empty());
    assert_eq!((r.s.talk.effort.as_str(), r.s.talk.model.as_str()), ("medium", "claude-opus-5-5"));
    r.s.set_effort("xhigh");
    r.s.set_model("sonnet");
    r.until("changed", |s| s.talk.model == "claude-sonnet-5-5");
    assert_eq!(r.s.talk.effort, "xhigh");
    // Asleep and woken again, the picks go with the next start.
    assert!(r.s.launch.args().windows(2).any(|w| w == ["--effort", "xhigh"]));
    assert!(r.s.launch.args().windows(2).any(|w| w == ["--model", "sonnet"]));
}

/// What Claude Code answers itself ends up in the next start only if it was really carried out.
#[test]
fn a_model_written_by_hand_goes_with_the_next_start() {
    let mut r = rig();
    r.turn("/model nonsense");
    r.turn("hello");
    assert_eq!(r.s.launch.model, None, "refused: the next start must not ask for it");
    r.turn("/model claude-opus-4-8");
    r.until("taken", |s| s.launch.model.is_some());
    assert_eq!(r.s.launch.model.as_deref(), Some("claude-opus-4-8"));
    r.s.set_effort("xhigh");
    r.turn("/effort auto");
    assert_eq!(r.s.launch.effort, None);
}

#[test]
fn the_effort_of_the_last_answer_is_read_from_the_past() {
    let file = std::env::temp_dir().join(format!("k0-effort-{}.jsonl", std::process::id()));
    let answer = |effort: &str, aside: bool| serde_json::json!({"type": "assistant", "isSidechain": aside, "effort": effort,
        "message": {"role": "assistant", "content": [{"type": "text", "text": "ok"}]}}).to_string();
    std::fs::write(&file, [answer("medium", false), answer("xhigh", false), answer("low", true)].join("\n")).unwrap();
    let mut talk = k0_engine::conversation::Conversation::new(Mode::Plan);
    k0_engine::history::load(&file, &mut talk).unwrap();
    let _ = std::fs::remove_file(&file);
    assert_eq!(talk.effort, "xhigh", "an agent's own effort is not the session's");
}

#[test]
fn what_it_is_doing() {
    use k0_engine::conversation::Activity;
    let mut r = rig();
    r.s.say("slow", &[]);
    r.until("reading", |s| matches!(&s.talk.activity, Activity::Tool { name, .. } if name == "Read"));
    assert_eq!(r.s.talk.activity.said(), "Reading session_view.rs");
    r.until("done", |s| s.talk.phase == Phase::Idle);
}

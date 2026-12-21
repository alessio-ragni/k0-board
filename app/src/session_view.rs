//! One conversation, in its window.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_channel::mpsc;
use futures_util::StreamExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InlineToken, Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::message_scroller::{MessageScroller, MessageScrollerState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::{ActiveTheme as _, Selectable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use k0_engine::between::{self, Peer, Read};
use k0_engine::board::Held;
use k0_engine::commands::{self, Typed, Typing};
use k0_engine::conversation::{AskKind, Change, Compacts, Item, Phase, ToolState};
use k0_engine::git::{self, Place};
use k0_engine::history;
use k0_engine::launch::claude_home;
use k0_engine::links::{self, Destination};
use k0_engine::parking;
use k0_engine::relay::{self, Op};
use k0_engine::session::Session;
use k0_engine::wire::{self, Mode, Picture};

use crate::asks::{self, Draft};
use crate::desk::{self, Opening};
use crate::drawing::{DrawingEvent, DrawingView};
use crate::memory::{self, Remembered};
use crate::peers::{self, Near};
use crate::uat_view::{UatEvent, UatView};
use crate::viewer::Viewer;
use crate::whereabouts;
use crate::{lists, look, terminal};

/// The whole of a conversation, as the box knows it when a file is held over it.
const SESSION: &str = "session";

/// What a conversation tells the window it is in.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    /// It is over here: k0 closed it, it went to a terminal, or `/exit`.
    Close,
    /// Its state or its name changed: the tabs may have to be put in another order.
    Changed,
}

/// The little list over a button beside the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Effort,
    Model,
    /// Where Claude compacts: in the side panel, under the figure it belongs to.
    Compact,
    Next,
}

/// A step of a story's road, as the list over Next says it.
#[derive(Debug, PartialEq)]
pub struct Step {
    /// Its place in the order; the two ways of doing the work share theirs.
    number: &'static str,
    pub name: &'static str,
    pub command: &'static str,
    key: &'static str,
    optional: bool,
    about: &'static str,
}

pub const STEPS: [Step; 5] = [
    Step { number: "1", name: "Discuss", command: "k0-discuss", key: "shift-s", optional: true, about: "Talk it through first, when the idea is still vague." },
    Step { number: "2", name: "Plan", command: "k0-plan", key: "shift-p", optional: false, about: "Asks you what it needs to know, then writes the plan. It can go straight on to the work." },
    Step { number: "3", name: "Work", command: "k0-work", key: "shift-w", optional: false, about: "Does what the plan says, in this session." },
    Step { number: "3", name: "Ultrawork", command: "k0-ultrawork", key: "shift-u", optional: true, about: "The same for something complex: this session leads, agents do the work. Writes the plan if there is none." },
    Step { number: "4", name: "UAT", command: "k0-uat", key: "shift-t", optional: true, about: "Tries the product for real, step by step. You are asked only for what Claude cannot do." },
];

/// The files panel: as wide as it was left, within these.
pub const FILES_WIDTH: f32 = 280.;
const FILES_NARROWEST: f32 = 230.;
const FILES_WIDEST: f32 = 720.;

/// How wide one of your messages, folded, may grow before it is cut.
const MESSAGE_WIDEST: f32 = 560.;

/// How long without a word from Claude before the window says so.
const PATIENCE: Duration = Duration::from_secs(45);

/// How often the branch in the bar is read again, while the session is on screen.
const PLACE_EVERY: Duration = Duration::from_secs(3);

/// How often a message kept as it was, because part of it is selected, is looked at again.
const SELECTION_EVERY: Duration = Duration::from_millis(500);

/// What each message needs on screen beyond what it says.
#[derive(Default)]
struct Row {
    text: Option<Entity<TextViewState>>,
    /// What `text` was last given to draw.
    said: String,
    /// A step's output, or one of your messages in full.
    unfolded: bool,
    /// The last step of a run of them: the whole run listed.
    steps_open: bool,
}

pub struct SessionView {
    session: Session,
    rows: Vec<Row>,
    drafts: HashMap<String, Draft>,
    scroll: Entity<MessageScrollerState>,
    input: Entity<TextareaState>,
    /// The pictures pasted in the box, each with the number of its `[Image n]` in the text.
    pictures: Vec<(usize, Arc<Image>)>,
    next_picture: usize,
    /// What is drawn on them, and whether one of them has the conversation's place to be drawn on.
    drawing: Option<Entity<DrawingView>>,
    drawing_open: bool,
    /// The last thing done was on a picture, not in the box: Undo is for the picture.
    drew_last: bool,
    /// Something was just written in one's own words on a card: until then they are kept in sight.
    keep_words: Option<Instant>,
    files_shown: bool,
    /// Connected: this conversation's Claude runs in k0, and this window — k0 Dev — only shows it
    /// and sends what is done here to k0 (`relay`). It never starts a Claude of its own.
    watching: bool,
    /// k0 is answering: what is done here reaches its Claude. Off, the window is read only.
    linked: bool,
    /// The ids of the lines already shown from the conversation on disk: heard live as well, they
    /// are not shown twice.
    seen: HashSet<String>,
    /// What the window was opened to send (a story's next step), held until k0 answers.
    first_words: Option<String>,
    /// The window has already said that k0 is not answering.
    offline_said: bool,
    /// The run of steps on screen: only the last one in the conversation is shown.
    last_steps: Option<usize>,
    cut: bool,
    /// Waiting for a selection to be gone, to bring the stories named in that message up to date.
    naming: Option<Task<()>>,
    story: Option<i64>,
    /// What the session was opened to do (`k0-plan`), told to k0 when it is attached.
    command: Option<String>,
    /// k0 has been told which session this story is in.
    attached: bool,
    /// Waiting for the process to be gone before a terminal takes over.
    handing_over: bool,
    park_after: Duration,
    /// When the window last changed state, for k0.
    since: i64,
    last_phase: Phase,
    /// Whether it had stopped halfway when last looked at, and whether the Mac was told.
    last_stopped: bool,
    stop_told: bool,
    /// The line picked in the list of a `/`.
    chosen: usize,
    /// What was in the box when Esc put the list away: it stays away until the text changes.
    put_away: Option<String>,
    /// The other sessions, as they were when the list under `@` was last asked for, and those
    /// picked from it: two can have one name.
    near: Vec<Near>,
    /// The commands used in this repository in the last seven days, the most used first, as k0 last
    /// said.
    recent: Vec<String>,
    tagged: Vec<(String, Peer)>,
    /// The box as it was left by the last thing typed, and the cursor in it: the list opens for
    /// what is being typed, not for a command the cursor merely goes by.
    typed_at: Option<(String, usize)>,
    /// The box the list under `/` is for when it is not the message box: one's own words on a
    /// card of questions.
    listing: Option<Entity<TextareaState>>,
    /// Where the box was last drawn: the list is placed inside it, and goes where it goes.
    box_drawn: Rc<Cell<Bounds<Pixels>>>,
    /// The repository and the branch the session works on, as last read, and the folder read.
    place: Option<Place>,
    place_of: Option<PathBuf>,
    /// The folder's files, once somebody types `@`.
    names: Option<Arc<Vec<String>>>,
    looking_for_names: bool,
    commands_kept: usize,
    /// The model and effort last written down for this folder.
    settings_kept: (String, String),
    /// This session's own model and effort, as last written down.
    picks_kept: (Option<String>, Option<String>),
    /// The id the tab was opened with: k0 knows it by that one even after a `/clear`.
    opened_as: String,
    /// How many times Claude had said how full the week is, when last looked at.
    limits_heard: usize,
    /// Whether the story has a plan: what the next step is hangs on it. Not known until k0 says.
    planned: Option<bool>,
    /// Whether it has a UAT that is waiting to be done.
    uat_waits: bool,
    menu: Option<Menu>,
    /// A file being read beside the conversation, and whether it takes the whole width.
    viewer: Option<Entity<Viewer>>,
    viewer_wide: bool,
    /// The story's UAT, beside the conversation too; a file opened over it gives it back when it
    /// is closed. Put away, it is kept: it opens again where it was.
    uat: Option<Entity<UatView>>,
    uat_shown: bool,
    /// When Claude started on the present turn, and when it last said anything at all.
    turn_started: Option<Instant>,
    last_news: Instant,
    patience: Duration,
    /// Written while a card waited for an answer: they go, in order, once it has one.
    queued: Vec<(String, Vec<Picture>)>,
    /// How wide the files panel is, and — while its edge is being dragged — where the drag began.
    files_width: f32,
    resizing: Option<(f32, f32)>,
    /// Which tab of the context panel is in front, and where the story sits, as last read.
    panel_tab: whereabouts::PanelTab,
    /// Files: what is looked for, and the two switches over the list.
    files_query: Entity<InputState>,
    only_modified: bool,
    only_documents: bool,
    sits: Option<Result<serde_json::Value, String>>,
    /// The week's allowance, as last read.
    week: Option<Result<crate::week::Week, String>>,
    /// Keeps what the tab in front shows fresh, while the panel is open.
    panel_reading: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SessionEvent> for SessionView {}

/// A line in the list under `/` or `@`.
#[derive(Clone)]
struct Suggestion {
    label: String,
    about: String,
    /// What is written once it is picked, and the bytes of the box it takes the place of.
    becomes: String,
    /// The value in use now.
    picked: bool,
    /// A session, and where it stands.
    near: Option<Near>,
    /// One of the commands most used in this repository, which a bare `/` opens with.
    first: bool,
    range: std::ops::Range<usize>,
    /// Picked with Enter, it is sent there and then: a command that takes nothing after it.
    sends: bool,
}

/// The commands used in the repository of a folder, the most used first; nothing while k0 does not
/// answer.
fn recent_commands(folder: &str) -> Option<Vec<String>> {
    let client = k0_board_view::api::Client { port: crate::serving::port() };
    let answer = client.call("GET", &format!("/api/commands/recent?repo={}", k0_board_view::api::encode(folder)), None).ok()?;
    Some(answer["commands"].as_array()?.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

type LinkHandler = dyn Fn(&SharedString, &ClickEvent, &mut Window, &mut App) + Send + Sync;

/// What a click on a link in an answer does.
pub fn follow(cwd: PathBuf) -> Box<LinkHandler> {
    Box::new(move |url, event, _, cx| match links::destination(url, &cwd) {
        // A command: into the box, or with ⌘ (Ctrl on Windows) sent there and then.
        Destination::Command(command) => {
            let send = gpui_kit::Modifiers::secondary(&event.modifiers(), cx);
            desk::command_clicked(command, send, cx)
        }
        // A file of the session's own repository is read beside the conversation.
        Destination::Open(path) | Destination::Reveal(path) if beside(&path, &cwd) => desk::file_clicked(path, cx),
        to => go(to, cx),
    })
}

/// Documents k0 cannot lay out itself: they go to the app that can, wherever they are.
const NOT_BESIDE: [&str; 7] = ["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx"];

/// Whether a file clicked in a conversation is read beside it: one inside the session's repository
/// (the folder above with `.git`, or the session's folder), and not a document only its own app reads.
pub fn beside(path: &std::path::Path, cwd: &std::path::Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    if NOT_BESIDE.contains(&ext.as_str()) {
        return false;
    }
    let real = |p: &std::path::Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let cwd = real(cwd);
    let root = cwd.ancestors().find(|d| d.join(".git").exists()).unwrap_or(&cwd);
    real(path).starts_with(root)
}

fn go(to: Destination, cx: &mut App) {
    match to {
        Destination::Web(url) => cx.open_url(&url),
        Destination::Open(path) => cx.open_with_system(&path),
        Destination::Reveal(path) => cx.reveal_path(&path),
        Destination::Story(key) => desk::open_story_key(key, cx),
        Destination::Command(command) => desk::command_clicked(command, false, cx),
        Destination::Nowhere => {}
    }
}

impl SessionView {
    pub fn new(opening: Opening, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (lines, incoming) = mpsc::unbounded();
        let sink = Arc::new(move |run, what| drop(lines.unbounded_send((run, what))));
        let resume = opening.launch.resume;
        // A conversation moved or reopened while Claude is at it: the clock runs from now.
        let at_work = matches!(opening.past.phase, Phase::Working | Phase::Starting);
        let missing = opening.claude.is_none();
        let mut session = Session::new(opening.claude.unwrap_or_else(|| "claude".into()), opening.launch, sink);
        session.talk = opening.past;
        // The list under `/` as the last Claude in this folder gave it, until this one starts.
        if let Some((known, models)) = memory::commands_for(&session.launch.cwd) {
            session.talk.commands = known;
            session.talk.models = models;
        }
        let commands_kept = session.talk.commands.len();
        // Until Claude starts and says it: the model and effort a session starts with here.
        if session.talk.model.is_empty() || session.talk.effort.is_empty() {
            let (model, effort) = memory::settings_for(&session.launch.cwd);
            if session.talk.model.is_empty() {
                session.talk.model = model;
            }
            if session.talk.effort.is_empty() {
                session.talk.effort = effort;
            }
        }
        let picks_kept = (session.launch.model.clone(), session.launch.effort.clone());
        let settings_kept = (session.talk.model.clone(), session.talk.effort.clone());
        desk::learn_commands(session.talk.commands.iter().map(|c| c.name.clone()), cx);
        if missing {
            session.talk.note("Claude Code is not on this computer. Install it from claude.com/claude-code, sign in, and open this window again.", true);
        }
        let input = cx.new(|cx| {
            let hint = if opening.watching {
                "Write to Claude — it runs in k0"
            } else {
                "Write to Claude"
            };
            let mut input = TextareaState::new(window, cx).auto_grow(2, 14).placeholder(hint);
            input.set_submit_on_enter(true, cx);
            if !opening.draft.is_empty() {
                input.set_value(opening.draft.clone(), window, cx);
            }
            input
        });
        let files_query = cx.new(|cx| InputState::new(window, cx).placeholder("Search files"));
        let subscriptions = vec![
            cx.subscribe_in(&input, window, Self::typed),
            Self::intercept(window, cx),
            cx.observe_global::<desk::StoryNames>(|this, cx| this.name_stories_again(cx)),
            cx.subscribe(&files_query, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    // A search looks in the whole repository unless "Only modified" says otherwise.
                    if !this.only_modified {
                        this.look_for_names(cx);
                    }
                    cx.notify();
                }
            }),
        ];
        let items = session.talk.items.len();
        let mut this = SessionView {
            rows: (0..items).map(|_| Row::default()).collect(),
            drafts: HashMap::new(),
            scroll: cx.new(|cx| MessageScrollerState::new(items, cx)),
            input: input.clone(),
            pictures: Vec::new(),
            next_picture: 1,
            drawing: None,
            drawing_open: false,
            drew_last: false,
            keep_words: None,
            files_shown: memory::files_shown(),
            watching: opening.watching,
            linked: false,
            seen: HashSet::new(),
            first_words: (opening.watching && !opening.send.is_empty()).then(|| opening.send.clone()),
            offline_said: false,
            last_steps: None,
            cut: opening.cut,
            naming: None,
            story: opening.story,
            command: opening.command.clone(),
            attached: opening.attached,
            handing_over: false,
            park_after: std::env::var("K0_DESK_PARK_SECONDS")
                .ok()
                .and_then(|s| s.parse().ok())
                .map_or(parking::AFTER, Duration::from_secs),
            since: now_ms(),
            last_phase: Phase::Off,
            last_stopped: session.talk.stopped,
            stop_told: session.talk.stopped,
            chosen: 0,
            put_away: None,
            near: Vec::new(),
            recent: Vec::new(),
            tagged: Vec::new(),
            typed_at: None,
            listing: None,
            box_drawn: Rc::default(),
            place: None,
            place_of: None,
            names: None,
            looking_for_names: false,
            commands_kept,
            settings_kept,
            picks_kept,
            opened_as: session.launch.session_id.clone(),
            limits_heard: 0,
            planned: None,
            menu: None,
            viewer: None,
            viewer_wide: false,
            uat: None,
            uat_shown: false,
            uat_waits: false,
            turn_started: at_work.then(Instant::now),
            last_news: Instant::now(),
            patience: std::env::var("K0_DESK_NEWS_SECONDS")
                .ok()
                .and_then(|s| s.parse().ok())
                .map_or(PATIENCE, Duration::from_secs),
            queued: Vec::new(),
            files_width: memory::files_width().unwrap_or(FILES_WIDTH),
            resizing: None,
            panel_tab: whereabouts::PanelTab::Context,
            files_query,
            only_modified: true,
            only_documents: false,
            sits: None,
            week: None,
            panel_reading: None,
            session,
            _subscriptions: subscriptions,
        };
        input.update(cx, |input, cx| input.focus(window, cx));
        this.look_for_plan(cx);
        // Context first: read as soon as the panel is open on it.
        if this.files_shown {
            this.show_panel_tab(whereabouts::PanelTab::Context, cx);
        }
        if this.watching {
            this.follow_k0(window, cx);
        } else {
            // Run here: every app connected to k0 hears it.
            this.session.tap(Arc::new(crate::link::ToListeners));
        }
        this.listen(incoming, window, cx);
        this.park_when_quiet(window, cx);
        this.keep_time(window, cx);
        this.keep_place(cx);
        this.look_for_recent(cx);
        // A new conversation has Claude ready before the first word is finished. One reopened to
        // be read costs nothing until somebody writes in it.
        if !resume && !missing && !this.watching {
            this.wake(window, cx);
        }
        if !opening.send.is_empty() && !this.watching {
            this.say(&opening.send, &[], window, cx);
        }
        this
    }

    /// The keys the box would take for itself — Tab, the arrows, Esc — looked at first, while the
    /// box has the keyboard. Key bindings come before an element's own listeners in GPUI, so this
    /// is the only place to see them first.
    fn intercept(window: &mut Window, cx: &mut Context<Self>) -> Subscription {
        let (this, mine) = (cx.weak_entity(), window.window_handle());
        cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != mine {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                if this.input.read(cx).focus_handle(cx).is_focused(window) {
                    this.keys(&event.keystroke, window, cx);
                } else if this.drawing.as_ref().is_some_and(|d| d.read(cx).note_focused(window, cx)) {
                    // Esc in the note of a mark shuts the note, not the picture.
                    if event.keystroke.key == "escape"
                        && let Some(drawing) = this.drawing.clone()
                    {
                        drawing.update(cx, |d, cx| d.close_note(cx));
                        cx.stop_propagation();
                    }
                } else if let Some(words) = this.focused_words(window, cx)
                    && (this.words_keys(&words, &event.keystroke, window, cx) || lists::key(&words, &event.keystroke, window, cx))
                {
                    // A list in one's own words on a card goes on as it does in the message box:
                    // the one under `/`, and a list being written.
                    cx.stop_propagation();
                    cx.notify();
                } else if window.focused(cx).is_none() && !event.keystroke.modifiers.modified() && this.on_screen(cx) {
                    // Nothing has the keyboard — the tab was just shown, or a click went elsewhere:
                    // the arrows and Enter are for the question waiting, and the box takes it back.
                    if this.question_keys(event.keystroke.key.as_str(), window, cx) {
                        this.focus_input(window, cx);
                        cx.stop_propagation();
                        cx.notify();
                    }
                } else if this.in_empty_own_words(window, cx) && !event.keystroke.modifiers.modified() {
                    // The box for one's own words on a question, still empty: the arrows and Enter
                    // are for the choices above it until something is written in it.
                    if this.question_keys(event.keystroke.key.as_str(), window, cx) {
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            });
        })
    }

    /// This session is the one the window shows: every tab shares the window and its keys.
    /// Told by its id: it is asked while the session itself is being changed, and cannot be read.
    fn on_screen(&self, cx: &Context<Self>) -> bool {
        let me = cx.entity_id();
        desk::desk(cx).is_some_and(|(_, d)| d.read(cx).current().is_some_and(|v| v.entity_id() == me))
    }

    /// How k0 is told about this window.
    pub fn held(&self) -> Held {
        let launch = &self.session.launch;
        Held {
            session: launch.session_id.clone(),
            state: match self.session.is_running() {
                _ if self.session.talk.stopped => "stopped",
                true => "awake",
                false => "asleep",
            },
            name: launch.name.clone(),
            cwd: launch.cwd.display().to_string(),
            updated_at: self.since,
        }
    }

    /// What k0 asked for, in a window already open: a prompt to leave in the box, or one to send.
    pub fn ordered(&mut self, draft: &str, send: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !draft.trim().is_empty() && self.input.read(cx).value().trim().is_empty() {
            put(&self.input, draft, window, cx);
        }
        if !send.trim().is_empty() {
            self.say(send, &[], window, cx);
        }
    }

    /// The story's name changed on the board. A Claude sitting idle is put to sleep, so that the
    /// next message starts it under the new name; one at work takes it at its next start.
    pub fn rename(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if name.is_empty() || self.session.launch.name == name {
            return;
        }
        self.session.launch.name = name.to_string();
        cx.emit(SessionEvent::Changed);
        if self.session.is_running() && self.session.talk.phase == Phase::Idle {
            let changes = self.session.park();
            self.show(changes, window, cx);
        }
        self.keep();
    }

    /// Closed by k0 — Done, Close, or the terminal taking over. No question asked: k0 asked
    /// already, and refuses itself while Claude is working. `done` is called once Claude has let
    /// go of the conversation, which is when something else may open it.
    pub fn close_quietly(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(Result<(), String>) + 'static,
    ) {
        let changes = self.session.park();
        self.show(changes, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..70 {
                let running = this.update(cx, |this, _| this.session.is_running()).unwrap_or(false);
                if !running {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(100)).await;
            }
            let _ = this.update(cx, |_, cx| cx.emit(SessionEvent::Close));
            done(Ok(()));
        })
        .detach();
    }

    /// Signed in again: whatever is resting here wakes with the new sign-in.
    pub fn signed_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.session.talk.needs_login = false;
        if self.session.is_running() && self.session.talk.phase == Phase::Idle {
            let changes = self.session.park();
            self.show(changes, window, cx);
        }
        let change = self.session.talk.note("Signed in. Write again to go on.", false);
        self.show(vec![change], window, cx);
    }

    /// The story on the board this session is for, if any.
    pub fn story(&self) -> Option<i64> {
        self.story
    }

    pub fn opened_as(&self) -> &str {
        &self.opened_as
    }

    /// What its tab says: the session's name, or its folder's.
    pub fn title(&self) -> String {
        let launch = &self.session.launch;
        if launch.name.is_empty() {
            launch.cwd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        } else {
            launch.name.clone()
        }
    }

    pub fn cwd(&self) -> &PathBuf {
        &self.session.launch.cwd
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// What is in the box.
    pub fn input_text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// The keyboard to the message box.
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    pub fn clear_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
    }

    pub fn is_busy(&self) -> bool {
        self.session.is_running() && matches!(self.session.talk.phase, Phase::Working | Phase::Waiting)
    }

    /// Takes what Claude prints in handfuls: however fast it comes, the screen is redrawn once.
    fn listen(
        &mut self,
        incoming: mpsc::UnboundedReceiver<(u64, k0_engine::process::Incoming)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let mut incoming = incoming.ready_chunks(512);
            while let Some(some) = incoming.next().await {
                let alive = this.update_in(cx, |this, window, cx| {
                    this.last_news = Instant::now();
                    for (run, what) in some {
                        let changes = this.session.handle(run, what);
                        this.show(changes, window, cx);
                    }
                    this.after_news(window, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn park_when_quiet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let every = (self.park_after / 4).clamp(Duration::from_millis(250), Duration::from_secs(15));
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(every).await;
                let alive = this.update_in(cx, |this, window, cx| {
                    // Half a sentence in the box means somebody is about to need it.
                    if this.input.read(cx).value().is_empty() {
                        let changes = this.session.tick(this.park_after);
                        this.show(changes, window, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// While Claude works the clock on screen moves, once a second.
    fn keep_time(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let alive = this.update(cx, |this, cx| {
                    if this.turn_started.is_some() {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// The repository and the branch in the bar, read again every few seconds while the session is
    /// on screen: a branch is changed by Claude, in a terminal, by another session.
    fn keep_place(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(wanted) = this.update(cx, |this, cx| {
                    let dir = this.folder_now();
                    (this.on_screen(cx) || this.place_of.as_ref() != Some(&dir)).then_some(dir)
                }) else {
                    break;
                };
                if let Some(dir) = wanted {
                    let reading = dir.clone();
                    let place = cx.background_executor().spawn(async move { git::place(&reading) }).await;
                    let kept = this.update(cx, |this, cx| {
                        this.place_of = Some(dir);
                        if this.place != place {
                            this.place = place;
                            cx.notify();
                        }
                    });
                    if kept.is_err() {
                        break;
                    }
                }
                cx.background_executor().timer(PLACE_EVERY).await;
            }
        })
        .detach();
    }

    /// The folder Claude is working in: the one the session was opened in, until Claude goes into
    /// a worktree — and again once that worktree is gone.
    fn folder_now(&self) -> PathBuf {
        let now = PathBuf::from(&self.session.talk.cwd);
        if now.is_dir() { now } else { self.cwd().clone() }
    }

    /// What the bar says the session is working on: `k0/main`, or the folder outside a repository.
    pub fn working_on(&self) -> String {
        match &self.place {
            Some(p) => format!("{}/{}", p.repo, p.branch),
            None => self.cwd().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        }
    }

    /// What the window says while Claude works: what it is doing, for how long, and — when it
    /// has been quiet for a long while — that nothing has come.
    pub fn liveness(&self) -> Option<String> {
        let started = self.turn_started?;
        let doing = match self.session.talk.phase {
            Phase::Starting => "Waking up".to_string(),
            Phase::Working => self.session.talk.activity.said(),
            _ => return None,
        };
        Some(liveness(&doing, started.elapsed(), self.last_news.elapsed(), self.patience))
    }

    /// Puts changes on the screen. The only place where `rows` follows `items`.
    fn show(&mut self, changes: Vec<Change>, window: &mut Window, cx: &mut Context<Self>) {
        if changes.is_empty() {
            return;
        }
        self.follow_the_clock();
        for change in changes {
            match change {
                Change::Grew(ix, more) => {
                    if let Some(text) = self.rows.get(ix).and_then(|r| r.text.clone()) {
                        text.update(cx, |text, cx| text.push_str(&more, cx));
                        self.rows[ix].said.push_str(&more);
                    }
                }
                Change::Changed(ix) if ix < self.rows.len() => {
                    if let (Item::Claude { text, live: false }, Some(view)) =
                        (&self.session.talk.items[ix], self.rows[ix].text.clone())
                    {
                        let finished = linkified(text, self.cwd(), cx);
                        view.update(cx, |view, cx| view.set_text(&finished, cx));
                        self.rows[ix].said = finished;
                    }
                    // A step changed: the line that stands for its run may say something else.
                    let end = self.run_end(ix).min(self.rows.len() - 1);
                    self.scroll.update(cx, |s, cx| s.remeasure_items(ix..end + 1, cx));
                }
                Change::Changed(_) | Change::Added | Change::Around => {}
            }
        }
        let fresh = self.session.talk.items.len() - self.rows.len();
        let first_fresh = self.rows.len();
        for ix in self.rows.len()..self.session.talk.items.len() {
            if let Item::Ask(ask) = &self.session.talk.items[ix] {
                let mut draft = Draft::new(ask, window, cx);
                let questions = matches!(ask.kind, AskKind::Questions(_));
                for q in 0..draft.count_words() {
                    let id = ask.request_id.clone();
                    let Some(own) = draft.words(q).cloned() else { continue };
                    draft._subscriptions.push(cx.subscribe_in(&own, window, move |this, own, event, window, cx| {
                        match event {
                            InputEvent::PressEnter { shift: false, .. } if questions => this.own_words_done(&id, window, cx),
                            InputEvent::Change => {
                                lists::typed(own, window, cx);
                                this.words_typed(own, window, cx);
                            }
                            _ => {}
                        }
                    }));
                }
                self.drafts.insert(ask.request_id.clone(), draft);
            }
            // A step after a step joins its run: the run stays as open as it was.
            let joins = ix > 0
                && matches!(self.session.talk.items[ix], Item::Tool { .. })
                && matches!(self.session.talk.items[ix - 1], Item::Tool { .. });
            let steps_open = joins && self.rows.get(ix - 1).is_some_and(|r| r.steps_open);
            self.rows.push(Row { steps_open, ..Row::default() });
        }
        if fresh > 0 {
            // The step that stood for its run until now gives its place up.
            if first_fresh > 0 && matches!(self.session.talk.items[first_fresh - 1], Item::Tool { .. }) {
                self.scroll.update(cx, |s, cx| s.remeasure_items(first_fresh - 1..first_fresh, cx));
            }
            self.scroll.update(cx, |s, cx| s.append(fresh, cx));
            if self.session.talk.items[self.rows.len() - fresh..].iter().any(|i| matches!(i, Item::You { .. })) {
                self.scroll.update(cx, |s, cx| s.scroll_to_end(cx));
            }
            // A newer run of steps: the one before it goes, only the last stays.
            let last_steps = self.session.talk.items.iter().rposition(|i| matches!(i, Item::Tool { .. }));
            if let Some(old) = self.last_steps.filter(|old| Some(*old) != last_steps && *old < self.rows.len()) {
                self.scroll.update(cx, |s, cx| s.remeasure_items(old..old + 1, cx));
            }
            self.last_steps = last_steps;
            // A plan is read from its first line, not from its last.
            let last = self.rows.len() - 1;
            if matches!(&self.session.talk.items[last], Item::Ask(ask) if matches!(ask.kind, AskKind::Plan(_))) {
                self.scroll.update(cx, |s, cx| s.scroll_to_item(last, cx));
            }
        }
        cx.notify();
    }

    fn after_news(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.talk.stopped != self.last_stopped {
            self.last_stopped = self.session.talk.stopped;
            self.stop_told = false;
            cx.emit(SessionEvent::Changed);
        }
        if self.session.talk.phase != self.last_phase {
            self.last_phase = self.session.talk.phase;
            self.since = now_ms();
            cx.emit(SessionEvent::Changed);
            // A turn over: it may have left a plan on the story.
            if self.last_phase == Phase::Idle {
                self.look_for_plan(cx);
                self.look_for_recent(cx);
            }
        }
        self.follow_the_clock();
        // A card answered, or taken back by Claude: what was written meanwhile goes now.
        if self.session.talk.open_ask().is_none() && !self.queued.is_empty() {
            self.send_queued(window, cx);
        }
        // How full the week is, said with every answer: written down by k0, shown by the panel.
        if self.session.talk.limits_heard != self.limits_heard {
            self.limits_heard = self.session.talk.limits_heard;
            if let Some(limits) = &self.session.talk.limits {
                let keep = !self.watching && !crate::dev();
                let news = crate::week::heard(limits, &self.session.talk.session_id, &self.session.talk.model, keep);
                if news && self.files_shown && self.panel_tab == whereabouts::PanelTab::Context {
                    self.show_panel_tab(whereabouts::PanelTab::Context, cx);
                }
            }
        }
        // A fresh list under `/`: kept for the next window in this folder, and for this one asleep.
        if self.session.talk.commands.len() != self.commands_kept {
            self.commands_kept = self.session.talk.commands.len();
            desk::learn_commands(self.session.talk.commands.iter().map(|c| c.name.clone()), cx);
            let (cwd, known, models) =
                (self.cwd().clone(), self.session.talk.commands.clone(), self.session.talk.models.clone());
            std::thread::spawn(move || drop(memory::keep_commands(&cwd, &known, &models)));
        }
        let settings = (self.session.talk.model.clone(), self.session.talk.effort.clone());
        self.keep_picks();
        // What was picked in this session is its own, and says nothing of the others in the folder.
        let launch = &self.session.launch;
        let defaults = launch.model.is_none() && launch.effort.is_none();
        if defaults && self.session.is_running() && settings != self.settings_kept && !settings.0.is_empty() {
            self.settings_kept = settings.clone();
            let cwd = self.cwd().clone();
            std::thread::spawn(move || drop(memory::keep_settings(&cwd, &settings.0, &settings.1)));
        }
        if self.handing_over && !self.session.is_running() {
            self.handing_over = false;
            self.open_terminal(window, cx);
        }
        let ready = self.session.is_running() && self.session.talk.phase != Phase::Starting;
        if let Some(story) = self.story.filter(|_| ready && !self.attached) {
            self.attached = true;
            let id = self.session.launch.session_id.clone();
            let command = self.command.clone();
            let repo = self.cwd().to_string_lossy().into_owned();
            let telling = cx.background_executor().spawn(async move {
                match command {
                    Some(command) => crate::serving::attach(story, &id, &command, &repo),
                    None => desk::board().attach(story, &id, &repo),
                }
            });
            cx.spawn_in(window, async move |this, cx| {
                if let Err(why) = telling.await {
                    let _ = this.update_in(cx, |this, window, cx| {
                        let said = format!("The note on the k0 board does not follow this window: {why}");
                        let change = this.session.talk.note(said, true);
                        this.show(vec![change], window, cx);
                    });
                }
            })
            .detach();
        }
    }

    /// One clock for the turn, started by whatever shows first that Claude is at it — the message
    /// sent, the process waking, the first news — and held, not restarted, by a question in the
    /// middle of it.
    fn follow_the_clock(&mut self) {
        let working = matches!(self.session.talk.phase, Phase::Working | Phase::Starting);
        match (working, self.turn_started) {
            (true, None) => self.turn_started = Some(Instant::now()),
            (false, Some(_)) if self.session.talk.phase != Phase::Waiting || !self.session.is_running() => {
                self.turn_started = None
            }
            _ => {}
        }
    }

    /// What was held back while a card was open, sent in the order it was written.
    fn send_queued(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (text, pictures) in std::mem::take(&mut self.queued) {
            self.say(&text, &pictures, window, cx);
        }
    }

    /// The messages waiting for a card to be answered.
    pub fn queued(&self) -> Vec<String> {
        self.queued.iter().map(|(t, _)| between::said(t).to_string()).collect()
    }

    /// A message held back is taken back: it goes back in the box, if the box is empty.
    pub fn unqueue(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.queued.len() {
            return;
        }
        let (text, _) = self.queued.remove(ix);
        // Another session's goes: only what the person wrote comes back.
        if let Read::Yours(text) = between::read(&text)
            && self.input.read(cx).value().trim().is_empty()
        {
            put(&self.input, text, window, cx);
        }
        cx.notify();
    }

    /// A command clicked in the conversation: put in the box after what is there, to be read and
    /// sent, or sent at once.
    pub fn command_clicked(&mut self, command: &str, send: bool, window: &mut Window, cx: &mut Context<Self>) {
        if send {
            return self.say(command, &[], window, cx);
        }
        // The space after it says the name is whole: the list under `/` stays shut.
        let text = commands::joined(&self.input_text(cx), command);
        put(&self.input, &format!("{text} "), window, cx);
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// A line of a list clicked in the conversation: quoted under what the box already says, with
    /// the cursor two lines below it, where the comment goes. Nothing is sent.
    pub fn quote_line(&mut self, quote: &str, window: &mut Window, cx: &mut Context<Self>) {
        if quote.is_empty() {
            return;
        }
        let before = self.input_text(cx);
        let text = match before.trim_end() {
            "" => format!("{quote}\n\n"),
            before => format!("{before}\n\n{quote}\n\n"),
        };
        put(&self.input, &text, window, cx);
        self.focus_input(window, cx);
        cx.notify();
    }

    fn stop_claude(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.watching {
            return self.remote(Op::Stop, window, cx);
        }
        self.session.stop();
    }

    /// Done from another app, here where the session's Claude runs: as if it had been done in
    /// this window.
    pub fn obey(&mut self, op: Op, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if self.watching {
            return Err("This window does not run the session either".into());
        }
        match op {
            // Not the person's: it names nobody, and a plan waiting for them goes on waiting.
            Op::Hear { text } => {
                if self.handing_over {
                    return Err("That session is moving to a terminal".into());
                }
                self.say(&text, &[], window, cx);
            }
            Op::Say { text, pictures } => {
                let text = self.with_tags(between::plain(&text), cx)?;
                match self.open_plan() {
                    Some(id) => {
                        let changes = self.session.reject(&id, &text);
                        self.answered(&id, changes, window, cx);
                    }
                    None => self.say(&text, &pictures, window, cx),
                }
            }
            Op::Answer { id, answers } => {
                let changes = self.session.answer(&id, &answers);
                if changes.is_empty() {
                    return Err("That has already been answered".into());
                }
                self.answered(&id, changes, window, cx);
            }
            Op::Approve { id, remember } => self.approve(&id, remember, window, cx),
            Op::Reject { id, why } => {
                let why = self.with_tags(between::plain(&why), cx)?;
                let changes = self.session.reject(&id, &why);
                if changes.is_empty() {
                    return Err("That has already been answered".into());
                }
                self.answered(&id, changes, window, cx);
            }
            Op::ApprovePlan { id, then } => self.approve_plan(&id, then, window, cx),
            Op::Stop => self.session.stop(),
            Op::Mode(mode) => self.set_mode(mode, window, cx),
            Op::Model(model) => self.set_model(&model, window, cx),
            Op::Effort(effort) => self.set_effort(&effort, window, cx),
        }
        cx.notify();
        Ok(())
    }

    /// Sends what was done here to k0, which does it on the session's Claude. What it changes
    /// comes back through the stream, like everything else.
    fn remote(&mut self, op: Op, window: &mut Window, cx: &mut Context<Self>) {
        if !self.linked {
            return self.offline(window, cx);
        }
        let launch = &self.session.launch;
        let (session, cwd, name, story) =
            (launch.session_id.clone(), launch.cwd.to_string_lossy().into_owned(), launch.name.clone(), self.story);
        // What was written goes back to the box when k0 refuses it: it is not lost. Not when k0 was
        // only silent, since it may still do it, and the message would go twice.
        let written = match &op {
            Op::Say { text, .. } => Some(text.clone()),
            _ => None,
        };
        // A thread of its own: k0 answers once it is done, which can take as long as opening a tab.
        let (told, sending) = futures_channel::oneshot::channel();
        std::thread::spawn(move || drop(told.send(desk::board().relay(&session, &op, &cwd, &name, story))));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Err(why)) = sending.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    let change = this.session.talk.note(format!("k0 could not do it: {why}"), true);
                    this.show(vec![change], window, cx);
                    let refused = !why.contains("did not answer");
                    if let Some(text) = written.filter(|_| refused && this.input.read(cx).value().is_empty()) {
                        put(&this.input, &text, window, cx);
                    }
                });
            }
        })
        .detach();
    }

    /// k0 is not answering: said once, and the window stays read only until it does.
    fn offline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.offline_said, true) {
            return;
        }
        let said = "k0 is not open on this Mac: open k0 to write to this session. Until then it is read only here.";
        let change = self.session.talk.note(said, false);
        self.show(vec![change], window, cx);
    }

    /// Listens to the session's Claude in k0, for as long as this window is open: when k0 answers,
    /// the conversation is read again from disk, then every event is shown as it comes. When k0
    /// goes away the window turns read only, and listens again every few seconds.
    fn follow_k0(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        enum Heard {
            Event(serde_json::Value),
            Gone,
        }
        let (tx, rx) = mpsc::unbounded::<Heard>();
        let session = self.session.launch.session_id.clone();
        std::thread::spawn(move || {
            let board = desk::board();
            loop {
                board.listen(&session, |event| tx.unbounded_send(Heard::Event(event)).is_ok());
                if tx.unbounded_send(Heard::Gone).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_secs(3));
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let mut rx = rx;
            while let Some(heard) = rx.next().await {
                let event = match heard {
                    Heard::Gone => {
                        let alive = this.update_in(cx, |this, window, cx| {
                            this.linked = false;
                            this.offline(window, cx);
                        });
                        if alive.is_err() {
                            break;
                        }
                        continue;
                    }
                    Heard::Event(serde_json::Value::Null) => continue, // k0's beat
                    Heard::Event(event) => event,
                };
                if event["k0"] == "hello" {
                    // Whatever arrives while the file is read waits in the channel, and comes after.
                    let Ok(id) = this.update(cx, |this, _| this.session.launch.session_id.clone()) else { break };
                    let past = cx
                        .background_executor()
                        .spawn(async move {
                            let file = history::transcript(&claude_home(), &id)?;
                            let mut talk = k0_engine::conversation::Conversation::new(Mode::Plan);
                            let (_, seen) = history::load_seen(&file, &mut talk).ok()?;
                            let (model, effort) = memory::picks_for(&id);
                            talk.model = model.unwrap_or_default();
                            talk.effort = effort.unwrap_or(talk.effort);
                            Some((talk, seen))
                        })
                        .await;
                    let alive = this.update_in(cx, |this, window, cx| {
                        this.linked = true;
                        this.offline_said = false;
                        if let Some((talk, seen)) = past {
                            this.seen = seen;
                            this.reset_talk(talk, window, cx);
                        }
                        if let Some(words) = this.first_words.take() {
                            this.remote(Op::Say { text: words, pictures: Vec::new() }, window, cx);
                        }
                        cx.notify();
                    });
                    if alive.is_err() {
                        break;
                    }
                    continue;
                }
                let alive = this.update_in(cx, |this, window, cx| {
                    let line = &event["line"];
                    if line["uuid"].as_str().is_some_and(|id| this.seen.contains(id)) {
                        return;
                    }
                    this.last_news = Instant::now();
                    let changes = relay::mirror(&mut this.session.talk, &event);
                    this.show(changes, window, cx);
                    this.after_news(window, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Another copy of the conversation in place of this one, drawn again from the top.
    fn reset_talk(
        &mut self,
        mut talk: k0_engine::conversation::Conversation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let old = &self.session.talk;
        talk.commands = old.commands.clone();
        talk.models = old.models.clone();
        if talk.model.is_empty() {
            talk.model = old.model.clone();
        }
        if talk.effort.is_empty() {
            talk.effort = old.effort.clone();
        }
        talk.context_window = old.context_window;
        talk.compacts = old.compacts;
        self.session.talk = talk;
        self.rows.clear();
        self.drafts.clear();
        self.last_steps = None;
        self.scroll = cx.new(|cx| MessageScrollerState::new(0, cx));
        self.show(vec![Change::Around], window, cx);
        self.scroll.update(cx, |s, cx| s.scroll_to_end(cx));
    }

    pub fn wake(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changes = self.session.wake();
        self.show(changes, window, cx);
    }

    fn typed(&mut self, _: &Entity<TextareaState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::PressEnter { shift: false, .. } => {
                self.listing = None;
                // With the list open, Enter takes the line picked in it.
                let list = self.suggestions(cx);
                match list.get(self.chosen.min(list.len().saturating_sub(1))).cloned() {
                    Some(picked) => self.take(picked, true, window, cx),
                    None => self.send(window, cx),
                }
            }
            InputEvent::Change => {
                self.chosen = 0;
                self.listing = None;
                lists::typed(&self.input, window, cx);
                let typed_at = {
                    let input = self.input.read(cx);
                    (input.value().to_string(), input.cursor())
                };
                // The list stands where the `/` was last drawn: drawn again once this text has
                // been, in case the line went to a new row and the box grew.
                let typing = commands::typing(&typed_at.0, typed_at.1);
                if matches!(&typing, Some(Typed { what: Typing::Session(_), .. })) {
                    self.look_near(cx);
                }
                if typing.is_some() {
                    cx.on_next_frame(window, |_, _, cx| cx.notify());
                }
                self.typed_at = Some(typed_at);
                // On the value in use, so that Enter by itself changes nothing.
                self.chosen = self.suggestions(cx).iter().position(|s| s.picked).unwrap_or(0);
                self.drew_last = false;
                self.forget_unnamed_pictures(cx);
                // By the time the sentence is finished, Claude has been awake for a while.
                let asleep = self.session.talk.phase == Phase::Off && self.session.launch.resume;
                if asleep && !self.handing_over && !self.watching && !self.input.read(cx).value().is_empty() {
                    self.wake(window, cx);
                }
                cx.notify();
            }
            // Come back to: another session of this repository may have used some meanwhile.
            InputEvent::Focus => self.look_for_recent(cx),
            _ => {}
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if (text.is_empty() && self.pictures.is_empty()) || self.handing_over {
            return;
        }
        if self.watching && !self.linked {
            return self.offline(window, cx);
        }
        if self.value_command(&text, window, cx) {
            self.input.update(cx, |input, cx| input.set_value("", window, cx));
            return;
        }
        // Connected: what is written goes to k0's Claude, and comes back from there.
        if self.watching {
            let (text, pictures) = self.text_and_pictures(cx);
            self.input.update(cx, |input, cx| input.set_value("", window, cx));
            self.next_picture = 1;
            self.uat_asked(&text, window, cx);
            let op = match self.open_plan() {
                Some(id) => Op::Reject { id, why: text },
                None => Op::Say { text, pictures },
            };
            return self.remote(op, window, cx);
        }
        if self.own_command(&text, window, cx) {
            self.input.update(cx, |input, cx| input.set_value("", window, cx));
            return;
        }
        // The sessions named in it are told apart before the box is emptied: not clear which one is
        // meant, nothing goes.
        if let Err(why) = self.tags_in(&text, cx) {
            let change = self.session.talk.note(why, true);
            return self.show(vec![change], window, cx);
        }
        let (text, pictures) = self.text_and_pictures(cx);
        let text = self.with_tags(between::plain(&text), cx).unwrap_or(text);
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.next_picture = 1;
        // A plan waiting for its answer: what is written is what should change. The plan is
        // turned down with it, and Claude writes it again — nothing waits in a queue.
        if let Some(id) = self.open_plan() {
            let changes = self.session.reject(&id, &text);
            return self.answered(&id, changes, window, cx);
        }
        self.say(&text, &pictures, window, cx);
    }

    /// The sessions the person named with `@` in a message. An error when one could be two.
    fn tags_in(&mut self, text: &str, cx: &mut Context<Self>) -> Result<Vec<Peer>, String> {
        let tags = between::tags(text);
        if tags.is_empty() {
            return Ok(Vec::new());
        }
        self.look_near(cx);
        let all: Vec<Peer> = self.near.iter().map(|n| n.peer.clone()).collect();
        let here = self.cwd().display().to_string();
        let mut meant: Vec<Peer> = Vec::new();
        for (_, tag) in tags {
            let found = between::named(tag, &all, &here);
            let picked = self.tagged.iter().rev().find(|(name, _)| name == tag).map(|(_, p)| p);
            let one = match found.as_slice() {
                [] if between::is_key(tag) => return Err(format!("No session is open or asleep on {tag}: there is nobody to ask.")),
                // Somebody's name, or a word: it stays what it is.
                [] => continue,
                [one] => (*one).clone(),
                many => match picked.filter(|p| many.iter().any(|m| m.id == p.id)) {
                    Some(p) => p.clone(),
                    None => return Err(format!("More than one session is called @{tag}: pick the one you mean from the list under @.")),
                },
            };
            if !meant.iter().any(|p| p.id == one.id) {
                meant.push(one);
            }
        }
        Ok(meant)
    }

    /// The person's message as Claude gets it. For every session named in it, k0 is told that the
    /// two may write to each other, and Claude how.
    fn with_tags(&mut self, text: String, cx: &mut Context<Self>) -> Result<String, String> {
        let meant = self.tags_in(&text, cx)?;
        if meant.is_empty() {
            return Ok(text);
        }
        self.tagged.clear();
        let launch = &self.session.launch;
        let me = Peer {
            id: launch.session_id.clone(),
            name: self.title(),
            cwd: launch.cwd.display().to_string(),
            story: self.story,
        };
        let with_note = format!("{text}{}", between::note(&meant));
        let telling = cx.background_executor().spawn(async move {
            meant.iter().try_for_each(|to| desk::board().link(&me, to, &text))
        });
        cx.spawn(async move |this, cx| {
            if let Err(why) = telling.await {
                let _ = this.update(cx, |this, cx| {
                    let _ = this.session.talk.note(format!("The two sessions cannot write to each other: {why}"), true);
                    this.rows.push(Row::default());
                    this.scroll.update(cx, |s, cx| s.append(1, cx));
                    cx.notify();
                });
            }
        })
        .detach();
        Ok(with_note)
    }

    /// The other sessions, read again.
    fn look_near(&mut self, cx: &mut Context<Self>) {
        self.near = peers::all(cx.entity_id(), &self.session.launch.session_id, cx);
    }

    /// The plan waiting for its answer, if one is.
    fn open_plan(&self) -> Option<String> {
        let ix = self.session.talk.open_ask()?;
        match &self.session.talk.items[ix] {
            Item::Ask(ask) if matches!(ask.kind, AskKind::Plan(_)) => Some(ask.request_id.clone()),
            _ => None,
        }
    }

    /// The commands K0 Desk does itself. True when this was one of them.
    fn own_command(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(rest) = text.strip_prefix('/') else { return false };
        match rest.split_whitespace().next().unwrap_or_default() {
            "login" => crate::login::start(cx),
            "resume" => crate::launcher::open(cx),
            "terminal" if !self.is_busy() => self.hand_over(window, cx),
            // `/plan` goes into Plan; `/plan what to plan` goes into Plan and says it.
            "plan" => {
                self.set_mode(Mode::Plan, window, cx);
                let rest = rest.trim_start_matches("plan").trim().to_string();
                if !rest.is_empty() {
                    let rest = match self.with_tags(between::plain(&rest), cx) {
                        Ok(rest) => rest,
                        Err(why) => {
                            let change = self.session.talk.note(why, true);
                            self.show(vec![change], window, cx);
                            return true;
                        }
                    };
                    self.say(&rest, &[], window, cx);
                }
            }
            "exit" | "quit" => {
                if self.is_busy() {
                    let change = self.session.talk.note("Claude is working: Stop first, or close the tab.", true);
                    self.show(vec![change], window, cx);
                } else {
                    let changes = self.session.park();
                    self.show(changes, window, cx);
                    cx.emit(SessionEvent::Close);
                }
            }
            _ => return false,
        }
        true
    }

    /// `/model opus` and `/effort high`, picked or written: the same as their buttons. Whatever k0
    /// does not know — another model's id, `/effort auto` — goes to Claude Code, which answers.
    fn value_command(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match commands::value_of(text) {
            Some(("model", value)) if self.session.talk.models.iter().any(|(m, _)| m == value) => self.set_model(value, window, cx),
            Some(("effort", value)) if wire::EFFORTS.contains(&value) => self.set_effort(value, window, cx),
            _ => return false,
        }
        true
    }

    /// Where Claude compacts from now on: Claude Code's own command, which writes it in the
    /// settings for this model.
    pub fn set_compact(&mut self, size: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.say(&format!("/autocompact {size}"), &[], window, cx);
    }

    /// A size of the conversation as if Claude Code had said it: the tests, and the pictures.
    pub fn sized(&mut self, window: Option<u64>, compacts: Option<Compacts>, cx: &mut Context<Self>) {
        self.session.talk.context_window = window;
        self.session.talk.compacts = compacts;
        cx.notify();
    }

    /// What a command can be given, with a line on each, and whether it is the one in use.
    fn values(&self, command: &str) -> Vec<(String, String, bool)> {
        let talk = &self.session.talk;
        match command {
            "effort" => wire::EFFORTS.iter().map(|e| (e.to_string(), effort_about(e).to_string(), talk.effort == *e)).collect(),
            "autocompact" => commands::COMPACT_SIZES
                .iter()
                .map(|(value, about)| {
                    let picked = match talk.compacts {
                        Some(Compacts::Auto) => *value == "auto",
                        Some(Compacts::Chosen) => talk.context_window.is_some() && commands::size(value) == talk.context_window,
                        _ => false,
                    };
                    (value.to_string(), about.to_string(), picked)
                })
                .collect(),
            _ => {
                let mut models = talk.models.clone();
                if models.is_empty() {
                    models = ["opus", "sonnet", "haiku"].iter().map(|m| (m.to_string(), String::new())).collect();
                }
                let now = model_name(&talk.model).to_lowercase();
                // One is in use, not two: a name said again in another's line is not it.
                let exact = models.iter().position(|(value, _)| *value == talk.model);
                let at = exact.or_else(|| models.iter().position(|(_, about)| !now.is_empty() && about.to_lowercase().starts_with(&now)));
                models.into_iter().enumerate().map(|(ix, (value, about))| (value, about, at == Some(ix))).collect()
            }
        }
    }

    /// What is being typed that a list is offered for, if anything is.
    fn typing(&self, cx: &App) -> Option<Typed> {
        let typing_box = self.typing_box();
        let input = typing_box.read(cx);
        let (text, cursor) = self.typed_at.as_ref()?;
        if input.cursor() != *cursor || !input.selected_range().is_empty() || input.value().as_ref() != text.as_str() {
            return None;
        }
        commands::typing(text, *cursor)
    }

    /// The lines offered where one is writing: commands after a `/`, the other sessions after an
    /// `@`, and what
    /// `/model `, `/effort ` and `/autocompact ` can be given after their names.
    fn suggestions(&mut self, cx: &mut Context<Self>) -> Vec<Suggestion> {
        let text = self.typing_box().read(cx).value().to_string();
        if self.put_away.as_deref() == Some(text.as_str()) {
            return Vec::new();
        }
        let talk = &self.session.talk;
        let Some(Typed { what, range, mut leads, mut alone }) = self.typing(cx) else { return Vec::new() };
        // In one's own words on a card, only what Claude reads in an answer: no command of k0's,
        // no setting, nothing sent by itself — and no other session to tag.
        if self.listing.is_some() {
            if !matches!(what, Typing::Command(_)) {
                return Vec::new();
            }
            (leads, alone) = (false, false);
        }
        match what {
            Typing::Command(typed) => {
                // In the middle of a message only what Claude can read there: not what k0 does
                // itself, nor a setting, which are commands only at its start.
                let mut all = if leads { commands::own() } else { Vec::new() };
                all.extend(talk.commands.iter().filter(|c| leads || !commands::VALUED.contains(&c.name.as_str())).cloned());
                // The space after the name: the one already there, one of its own, or none before
                // a closing bracket or a full stop.
                let next = text[range.end..].chars().next();
                let range = if next == Some(' ') { range.start..range.end + 1 } else { range };
                let spaced = next.is_none_or(char::is_whitespace);
                let (list, first) = commands::offered(&all, &typed, &self.recent);
                list.into_iter()
                    .take(40)
                    .enumerate()
                    .map(|(ix, c)| {
                        let takes = !c.hint.is_empty() || commands::VALUED.contains(&c.name.as_str());
                        let space = if alone { takes } else { spaced };
                        Suggestion {
                            label: format!("/{}", c.name),
                            about: if c.hint.is_empty() {
                                c.description.clone()
                            } else {
                                format!("{} — {}", c.hint, c.description)
                            },
                            becomes: format!("/{}{}", c.name, if space { " " } else { "" }),
                            range: range.clone(),
                            sends: alone && !takes,
                            picked: false,
                            near: None,
                            first: ix < first,
                        }
                    })
                    .collect()
            }
            Typing::Session(typed) => {
                let next = text[range.end..].chars().next();
                let range = if next == Some(' ') { range.start..range.end + 1 } else { range };
                let space = if next.is_none_or(char::is_whitespace) { " " } else { "" };
                peers::matching(&self.near, &typed)
                    .into_iter()
                    .take(40)
                    .map(|n| {
                        let name = between::slug(&n.peer.name);
                        Suggestion {
                            about: format!("{} · {}", n.repo, k0_board_view::logic::label(n.status)),
                            becomes: format!("@{name}{space}"),
                            label: name,
                            range: range.clone(),
                            sends: false,
                            picked: false,
                            near: Some(n.clone()),
                            first: false,
                        }
                    })
                    .collect()
            }
            Typing::Value { command, typed } => {
                let wanted = typed.to_lowercase();
                let mut values: Vec<_> = self.values(command).into_iter().filter(|(value, ..)| value.to_lowercase().contains(&wanted)).collect();
                // Any other size can be written by hand.
                if command == "autocompact" && commands::size(&typed).is_some() && !values.iter().any(|(value, ..)| commands::size(value) == commands::size(&typed)) {
                    values.insert(0, (typed.clone(), "This size".into(), false));
                }
                values
                    .into_iter()
                    .map(|(value, about, picked)| Suggestion {
                        becomes: format!("/{command} {value}"),
                        label: value,
                        about,
                        range: range.clone(),
                        sends: true,
                        picked,
                        near: None,
                        first: false,
                    })
                    .collect()
            }
        }
    }

    fn look_for_names(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.looking_for_names, true) {
            return;
        }
        let cwd = self.cwd().clone();
        let looking = cx.background_executor().spawn(async move { commands::files(&cwd) });
        cx.spawn(async move |this, cx| {
            let names = looking.await;
            let _ = this.update(cx, |this, cx| {
                this.names = Some(Arc::new(names));
                cx.notify();
            });
        })
        .detach();
    }

    /// A line picked from the list takes the place of what was typed, and of nothing else. With
    /// Enter, a command that is the whole message and needs nothing more is sent.
    fn take(&mut self, picked: Suggestion, enter: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = 0;
        if let Some(n) = &picked.near {
            self.tagged.push((picked.label.clone(), n.peer.clone()));
        }
        let cursor = picked.range.start + picked.becomes.len();
        lists::apply(&self.typing_box(), lists::Edit { range: picked.range, text: picked.becomes, cursor }, window, cx);
        if enter && picked.sends {
            self.send(window, cx);
        }
        cx.notify();
    }

    /// The keys the list and the box answer before the box does: the arrows and Tab in the list,
    /// Esc to put it away — or, with no list, to stop Claude — and ↑ in an empty box for the last
    /// message, as in a terminal.
    fn keys(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        // The keyboard is in the message box: a list left open in one's own words is not its own.
        self.listing = None;
        let list = self.suggestions(cx);
        // A picture is being drawn on: Undo is for what was drawn last, Esc puts it away.
        if self.drawing_open && self.drew_last && stroke.key == "z" && stroke.modifiers.secondary(cx) && !stroke.modifiers.shift {
            if let Some(drawing) = &self.drawing {
                drawing.update(cx, |d, cx| d.undo(cx));
            }
            cx.stop_propagation();
            return;
        }
        if self.drawing_open && list.is_empty() && stroke.key == "escape" && !stroke.modifiers.modified() {
            self.close_drawing(window, cx);
            cx.stop_propagation();
            return;
        }
        // Enter and Tab on a line of a list are for the list, unless the list under `/` is open.
        if list.is_empty() && lists::key(&self.input, stroke, window, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if stroke.modifiers.modified() {
            return;
        }
        let key = stroke.key.as_str();
        if !list.is_empty() {
            if self.list_keys(&list, key, false, window, cx) {
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        if self.input.read(cx).value().is_empty() && self.question_keys(key, window, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        match key {
            "up" if self.input.read(cx).value().is_empty() => {
                let last = self.session.talk.items.iter().rev().find_map(|i| match i {
                    Item::You { text, .. } if !text.is_empty() => Some(text.clone()),
                    _ => None,
                });
                if let Some(last) = last {
                    put(&self.input, &last, window, cx);
                    cx.stop_propagation();
                }
            }
            "escape" if self.is_busy() || (self.watching && self.session.talk.phase == Phase::Working) => {
                self.stop_claude(window, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    /// The arrows, Tab and Esc on an open list — and Enter, where the box does not take it first.
    /// True when the key was for the list.
    fn list_keys(&mut self, list: &[Suggestion], key: &str, enter: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let picked = list[self.chosen.min(list.len() - 1)].clone();
        match key {
            "down" => self.chosen = (self.chosen + 1) % list.len(),
            "up" => self.chosen = (self.chosen + list.len() - 1) % list.len(),
            "tab" => self.take(picked, false, window, cx),
            "enter" if enter => self.take(picked, true, window, cx),
            "escape" => self.put_away = Some(self.typing_box().read(cx).value().to_string()),
            _ => return false,
        }
        true
    }

    /// The keys of one's own words on a card while the list under `/` is open in them: the same
    /// as in the message box. True when the key was for the list.
    fn words_keys(&mut self, words: &Entity<TextareaState>, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.listing.as_ref() != Some(words) || stroke.modifiers.modified() {
            return false;
        }
        let list = self.suggestions(cx);
        !list.is_empty() && self.list_keys(&list, stroke.key.as_str(), true, window, cx)
    }

    /// The box the list under `/` is for: the message box, or one's own words on a card.
    fn typing_box(&self) -> Entity<TextareaState> {
        self.listing.clone().unwrap_or_else(|| self.input.clone())
    }

    /// Something typed in one's own words on a card: the list under `/` opens there as it does in
    /// the message box.
    fn words_typed(&mut self, own: &Entity<TextareaState>, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = 0;
        self.listing = Some(own.clone());
        // The box grows a moment after what is written in it.
        self.keep_words = Some(Instant::now() + Duration::from_millis(400));
        let typed_at = {
            let input = own.read(cx);
            (input.value().to_string(), input.cursor())
        };
        if commands::typing(&typed_at.0, typed_at.1).is_some() {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        self.typed_at = Some(typed_at);
        // Words are an answer: with them Answer comes, and without them it goes.
        if let Some((id, questions)) = self.open_questions()
            && let Some(draft) = self.drafts.get_mut(&id)
        {
            draft.settle(&questions, cx);
            self.remeasure_card(&id, cx);
        }
        cx.notify();
    }

    /// The list under a `/` in one's own words on this card: the question it is written in, and
    /// the list, placed from the corner of that box as the message box's is from its own.
    fn words_list(&mut self, id: &str, cx: &mut Context<Self>) -> Option<(usize, AnyElement)> {
        let listing = self.listing.clone()?;
        let draft = self.drafts.get(id)?;
        let q = (0..draft.count_words()).find(|q| draft.words(*q) == Some(&listing))?;
        let drawn = draft.drawn(q)?.get().origin;
        let list = self.suggestions(cx);
        if list.is_empty() {
            return None;
        }
        let slash = list[self.chosen.min(list.len() - 1)].range.start;
        let at = listing.read(cx).range_to_bounds(&(slash..slash)).map_or(Point::default(), |b| b.origin - drawn);
        Some((q, self.panel(list, at, cx)))
    }

    fn list(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // A list open in one's own words on a card is drawn there, not over this box.
        let list = if self.listing.is_some() { Vec::new() } else { self.suggestions(cx) };
        if list.is_empty() {
            return self.hint(cx);
        }
        // On the `/` itself, just above its line — told from the box's corner, so that a window made
        // smaller or a box that moves takes the list along. At the corner, before it has been drawn.
        let slash = list[self.chosen.min(list.len() - 1)].range.start;
        let drawn = self.box_drawn.get().origin;
        let at = self.input.read(cx).range_to_bounds(&(slash..slash)).map_or(Point::default(), |b| b.origin - drawn);
        Some(self.panel(list, at, cx))
    }

    /// The list itself, just above `at`.
    fn panel(&self, list: Vec<Suggestion>, at: Point<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let valued = list.iter().any(|s| s.picked);
        // A thin line under the most used.
        let first = list.iter().filter(|s| s.first).count();
        let chosen = self.chosen.min(list.len() - 1);
        let muted = cx.theme().muted_foreground;
        let shown: Vec<(usize, Suggestion)> =
            list.into_iter().enumerate().skip(chosen.saturating_sub(7)).take(8).collect();
        let panel = div()
            .id("suggestions")
            .test_support()
            .occlude()
            .w(px(460.))
            .flex()
            .flex_col()
            .py_1()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .shadow_lg()
            .children(shown.into_iter().map(|(ix, s)| {
                let picked = s.clone();
                div()
                    .id(("suggestion", ix))
                    .role(Role::Button)
                    .aria_label(s.label.clone())
                    .test_support()
                    .flex()
                    .gap_3()
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .when(first > 0 && ix == first, |d| d.border_t_1().border_color(cx.theme().border))
                    .when(ix == chosen, |d| d.bg(cx.theme().accent))
                    .when_some(s.near.as_ref().map(|n| n.status), |d, status| {
                        d.items_center().child(look::dot(status, 10., cx))
                    })
                    .when(valued, |d| d.child(div().w(px(14.)).flex_none().child(if s.picked { "✓" } else { "" })))
                    .child(div().flex_none().when(valued, |d| d.min_w(px(62.))).font_weight(FontWeight::MEDIUM).child(s.label))
                    .child(div().min_w_0().truncate().text_sm().text_color(muted).child(s.about))
                    .on_click(cx.listener(move |this, _, window, cx| this.take(picked.clone(), true, window, cx)))
            }));
        let above = anchored()
            .anchor(Anchor::BottomLeft)
            .offset(point(px(0.), px(-4.)))
            .snap_to_window_with_margin(px(8.))
            .child(panel);
        div().absolute().left(at.x).top(at.y).child(deferred(above)).into_any_element()
    }

    /// What the command just written waits for, in a line over the box: nothing to pick.
    fn hint(&self, cx: &App) -> Option<AnyElement> {
        let text = self.input.read(cx).value();
        let command = commands::waiting_for_more(&self.session.talk.commands, &text)?;
        let line = div()
            .id("command-hint")
            .test_support()
            .max_w(px(460.))
            .flex()
            .gap_3()
            .px_3()
            .py_1()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .child(div().flex_none().font_weight(FontWeight::MEDIUM).child(command.hint.clone()))
            .child(div().min_w_0().truncate().text_sm().text_color(cx.theme().muted_foreground).child(command.description.clone()));
        let above = anchored().anchor(Anchor::BottomLeft).offset(point(px(0.), px(-4.))).snap_to_window_with_margin(px(8.)).child(line);
        Some(div().absolute().left_0().top_0().child(deferred(above)).into_any_element())
    }

    pub fn say(&mut self, text: &str, pictures: &[Picture], window: &mut Window, cx: &mut Context<Self>) {
        self.uat_asked(text, window, cx);
        if self.watching {
            return self.remote(Op::Say { text: text.to_string(), pictures: pictures.to_vec() }, window, cx);
        }
        // A card is waiting: what is written now is not its answer. It waits, in sight, and goes
        // once the card has one.
        if self.session.talk.open_ask().is_some() && self.session.is_running() {
            self.queued.push((text.to_string(), pictures.to_vec()));
            cx.notify();
            return;
        }
        self.turn_started.get_or_insert_with(Instant::now);
        self.last_news = Instant::now();
        let changes = self.session.say(text, pictures);
        self.show(changes, window, cx);
        self.scroll.update(cx, |s, cx| s.scroll_to_end(cx));
        self.keep();
    }

    /// Claude is sent to do the UAT: it opens, to be followed.
    fn uat_asked(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let starts = |text: &str| text.split_whitespace().next() == Some("/k0-uat");
        if (starts(text) || commands::ending(text).is_some_and(starts)) && self.uat().is_none() {
            self.open_uat(window, cx);
        }
    }

    /// Goes back to a session that stopped halfway, where it was.
    pub fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.say(k0_engine::conversation::RESUME, &[], window, cx);
    }

    /// Whether it has just stopped halfway: true once for every time it does.
    pub fn take_stop(&mut self) -> bool {
        self.session.talk.stopped && !std::mem::replace(&mut self.stop_told, true)
    }

    /// What this tab is, written down: enough to open it again on the same conversation.
    pub fn remembered(&self) -> Remembered {
        let launch = &self.session.launch;
        Remembered {
            session_id: launch.session_id.clone(),
            cwd: launch.cwd.clone(),
            name: launch.name.clone(),
            mode: self.session.talk.mode.flag().to_string(),
            story: self.story,
            model: launch.model.clone(),
            effort: launch.effort.clone(),
            stopped: self.session.talk.stopped,
        }
    }

    /// A model or an effort just picked, written down for the next time this session is opened.
    /// Before anything is said there is no conversation to come back to: the first message does it.
    fn keep_picks(&mut self) {
        let launch = &self.session.launch;
        let picks = (launch.model.clone(), launch.effort.clone());
        if launch.resume && !self.watching && picks != self.picks_kept {
            self.picks_kept = picks;
            self.keep();
        }
    }

    fn keep(&self) {
        let one = self.remembered();
        std::thread::spawn(move || drop(memory::keep(one)));
    }

    pub fn set_effort(&mut self, effort: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if self.watching {
            return self.remote(Op::Effort(effort.to_string()), window, cx);
        }
        let changes = self.session.set_effort(effort);
        self.show(changes, window, cx);
        self.keep_picks();
    }

    pub fn set_model(&mut self, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if self.watching {
            return self.remote(Op::Model(model.to_string()), window, cx);
        }
        let changes = self.session.set_model(model);
        self.show(changes, window, cx);
        self.keep_picks();
    }

    pub fn menu(&self) -> Option<Menu> {
        self.menu
    }

    pub fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) { None } else { Some(menu) };
        cx.notify();
    }

    /// Shows a file beside the conversation, half the width.
    pub fn open_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let cwd = self.cwd().clone();
        self.viewer = Some(cx.new(|cx| Viewer::new(path, cwd, cx)));
        self.viewer_wide = false;
        cx.notify();
    }

    /// The story's UAT beside the conversation, half the width, where it was left.
    pub fn open_uat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(story) = self.story else { return };
        self.viewer = None;
        if !self.uat_shown {
            self.viewer_wide = false;
        }
        match &self.uat {
            Some(uat) if !self.uat_shown => uat.update(cx, |u, cx| u.watch(cx)),
            Some(_) => {}
            None => {
                let cwd = self.cwd().clone();
                let uat = cx.new(|cx| UatView::new(story, cwd, cx));
                self._subscriptions.push(cx.subscribe_in(&uat, window, |this, _, event, window, cx| match event {
                    UatEvent::Quote(quote) => this.quote_line(quote, window, cx),
                    UatEvent::Start => this.k0_action("k0-uat", window, cx),
                }));
                // Ready, or ticked to the end: the next step says so at once.
                self._subscriptions.push(cx.observe(&uat, |this, uat, cx| {
                    let waits = uat.read(cx).uat().is_some_and(|u| matches!(u["state"].as_str(), Some("ready" | "running")));
                    if this.uat_waits != waits {
                        this.uat_waits = waits;
                        cx.notify();
                    }
                }));
                self.uat = Some(uat);
            }
        }
        self.uat_shown = true;
        cx.notify();
    }

    /// The pictures of the UAT, beside the conversation.
    pub fn look_at_uat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_uat(window, cx);
        if let Some(uat) = self.uat.clone() {
            uat.update(cx, |u, cx| u.look(window, cx));
        }
    }

    fn close_uat(&mut self, cx: &mut Context<Self>) {
        self.uat_shown = false;
        self.viewer_wide = false;
        if let Some(uat) = &self.uat {
            uat.update(cx, |u, _| u.rest());
        }
        // Ticked to the end by hand, it is not the next step any more.
        self.look_for_plan(cx);
        cx.notify();
    }

    pub fn uat(&self) -> Option<&Entity<UatView>> {
        self.uat.as_ref().filter(|_| self.uat_shown)
    }

    pub fn viewer(&self) -> Option<(&Entity<Viewer>, bool)> {
        self.viewer.as_ref().map(|v| (v, self.viewer_wide))
    }

    pub fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if self.watching {
            return self.remote(Op::Mode(mode), window, cx);
        }
        let changes = self.session.set_mode(mode);
        self.show(changes, window, cx);
        if self.session.launch.resume {
            self.keep();
        }
    }

    /// A choice clicked. With one answer to give, the card moves on to the next question without one.
    pub fn pick(&mut self, id: &str, question: usize, choice: usize, many: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(questions) = self.questions(id) else { return };
        let Some(draft) = self.drafts.get_mut(id) else { return };
        draft.pick(question, choice, many);
        // The arrows go where the click was.
        draft.at = (question, choice);
        let next = draft.next_missing(&questions, question, cx).filter(|_| !many && draft.answered(question));
        if let Some(next) = next {
            self.go_to_question(id, next, window, cx);
        }
        self.remeasure_card(id, cx);
        cx.notify();
    }

    /// Brings a question of a card forward, ready for an answer or for words of one's own.
    pub fn go_to_question(&mut self, id: &str, question: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.drafts.get_mut(id) else { return };
        draft.at = (question, 0);
        if let Some(words) = draft.words(question).cloned() {
            words.update(cx, |w, cx| w.focus(window, cx));
        }
        if let Some(row) = self.session.talk.items.iter().position(|i| matches!(i, Item::Ask(a) if a.request_id == id)) {
            self.scroll.update(cx, |s, cx| {
                s.remeasure_items(row..row + 1, cx);
                s.scroll_to_item(row, cx);
            });
        }
        cx.notify();
    }

    /// The commands most used in this repository, as k0 last said.
    pub fn recent(&self) -> &[String] {
        &self.recent
    }

    /// What is written in a card's box for one's own words.
    pub fn words_text(&self, id: &str, q: usize, cx: &App) -> Option<String> {
        self.drafts.get(id)?.words(q).map(|w| w.read(cx).value().to_string())
    }

    /// The question a card is showing.
    pub fn question_at(&self, id: &str) -> Option<usize> {
        self.drafts.get(id).map(|d| d.question())
    }

    /// The card has the person's own words on it, and wears the yellow of them.
    pub fn outlined(&self, id: &str, cx: &App) -> bool {
        self.session.talk.items.iter().any(|i| {
            matches!(i, Item::Ask(ask) if ask.request_id == id && ask.answered.is_none()
                && asks::outlined(ask, self.drafts.get(id), cx))
        })
    }

    fn questions(&self, id: &str) -> Option<Vec<k0_engine::conversation::Question>> {
        self.session.talk.items.iter().find_map(|i| match i {
            Item::Ask(ask) if ask.request_id == id => match &ask.kind {
                AskKind::Questions(questions) => Some(questions.clone()),
                _ => None,
            },
            _ => None,
        })
    }

    pub fn answer(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let questions = self.session.talk.items.iter().find_map(|i| match i {
            Item::Ask(ask) if ask.request_id == id => match &ask.kind {
                AskKind::Questions(questions) => Some(questions.clone()),
                _ => None,
            },
            _ => None,
        });
        let answers = questions.zip(self.drafts.get(id)).and_then(|(q, draft)| draft.answers(&q, cx));
        if let Some(answers) = answers {
            if self.watching {
                return self.remote(Op::Answer { id: id.to_string(), answers }, window, cx);
            }
            let changes = self.session.answer(id, &answers);
            self.answered(id, changes, window, cx);
        }
    }

    pub fn approve(&mut self, id: &str, remember: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.watching {
            return self.remote(Op::Approve { id: id.to_string(), remember }, window, cx);
        }
        let changes = self.session.approve(id, remember);
        self.answered(id, changes, window, cx);
    }

    pub fn approve_plan(&mut self, id: &str, then: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if self.watching {
            return self.remote(Op::ApprovePlan { id: id.to_string(), then }, window, cx);
        }
        let changes = self.session.approve_plan(id, then);
        self.answered(id, changes, window, cx);
        self.keep();
    }

    pub fn reject(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let why = self.drafts.get(id).map(|d| d.written(0, cx)).unwrap_or_default();
        if self.watching {
            return self.remote(Op::Reject { id: id.to_string(), why }, window, cx);
        }
        let changes = self.session.reject(id, &why);
        self.answered(id, changes, window, cx);
    }

    fn answered(&mut self, id: &str, changes: Vec<Change>, window: &mut Window, cx: &mut Context<Self>) {
        self.drafts.remove(id);
        self.show(changes, window, cx);
        if self.session.talk.open_ask().is_none() && !self.queued.is_empty() {
            self.send_queued(window, cx);
        }
        self.scroll.update(cx, |s, cx| s.scroll_to_end(cx));
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// The way back. Nothing opens the conversation until this side has let go of it.
    fn hand_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.session.is_running() {
            return self.open_terminal(window, cx);
        }
        self.handing_over = true;
        let changes = self.session.park();
        self.show(changes, window, cx);
    }

    fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let launch = self.session.launch.clone();
        let (story, said_something) = (self.story, launch.resume);
        let opening = cx.background_executor().spawn(async move {
            match story {
                Some(story) => desk::board().terminal(story, said_something),
                None => {
                    let claude = k0_engine::launch::find_claude().ok_or("Claude Code is not on this computer")?;
                    terminal::resume(&claude, &launch.cwd, &launch.session_id).map_err(|e| e.to_string())
                }
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let opened = opening.await;
            let _ = this.update_in(cx, |this, window, cx| match opened {
                Ok(()) => cx.emit(SessionEvent::Close),
                Err(why) => {
                    let change = this.session.talk.note(format!("No terminal opened: {why}"), true);
                    this.show(vec![change], window, cx);
                }
            });
        })
        .detach();
    }

    /// What is pasted or dropped goes in the text where the cursor is: a picture as `[Image n]`,
    /// with a thumbnail of the same number beside the box; any other file by its name, which
    /// stands for where it is.
    fn paste(&mut self, item: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let marks: Vec<InlineToken> = brought(item)
            .into_iter()
            .map(|one| match one {
                Brought::Picture(picture) => {
                    let n = self.next_picture;
                    self.next_picture += 1;
                    self.pictures.push((n, picture));
                    // One is being drawn on: the new one is, next. Not while the box hands it over.
                    if self.drawing_open {
                        cx.defer_in(window, move |this, window, cx| this.draw_on(n, window, cx));
                    }
                    InlineToken::new(picture_id(n), wire::picture_mark(n))
                }
                Brought::File(path) => file_token(&path),
            })
            .collect();
        self.put_marks(self.input.clone(), marks, window, cx)
    }

    /// The same in one's own words on a card. An answer to a card is words only, so a picture is
    /// kept as a file and the words say where it is, for Claude to look at; the box shows it as
    /// `[Image n]`, like the message box.
    pub fn paste_in_words(&mut self, words: Entity<TextareaState>, item: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let dir = memory::folder().join("pictures");
        let mut marks = Vec::new();
        for one in brought(item) {
            let picture = match one {
                Brought::Picture(picture) => picture,
                Brought::File(path) => {
                    marks.push(file_token(&path));
                    continue;
                }
            };
            let n = self.next_picture;
            self.next_picture += 1;
            let ext = match picture.format {
                ImageFormat::Jpeg => "jpg",
                ImageFormat::Gif => "gif",
                ImageFormat::Webp => "webp",
                _ => "png",
            };
            let file = dir.join(format!("{}.{ext}", uuid::Uuid::new_v4()));
            if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, &picture.bytes)).is_ok() {
                marks.push(InlineToken::new(picture_id(n), format!("[Image: {}]", file.display())).with_label(wire::picture_mark(n)));
            }
        }
        self.put_marks(words, marks, window, cx)
    }

    /// Writes the marks in a box where its cursor is, a space after each. False with none.
    fn put_marks(&mut self, words: Entity<TextareaState>, marks: Vec<InlineToken>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if marks.is_empty() {
            return false;
        }
        // The box may be the one handing the paste over: it is written in once it is done.
        cx.defer_in(window, move |_, window, cx| {
            words.update(cx, |input, cx| {
                for mark in marks {
                    let text = mark.text().clone();
                    if input.replace_with_token(mark, window, cx).is_err() {
                        // A name with a line break in it: as plain text, on one line.
                        input.insert(text.replace(char::is_control, " "), window, cx);
                    }
                    input.insert(" ", window, cx);
                }
            });
            cx.notify();
        });
        cx.notify();
        true
    }

    /// Files let go anywhere on the session go in the message box, ready to be written after.
    fn dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        // A file read at full width hides the box: it comes back.
        self.viewer_wide = false;
        self.paste(&carried(paths), window, cx);
        self.focus_input(window, cx);
    }

    /// Files let go on the box for one's own words on a card stay in that box.
    pub fn dropped_in_words(&mut self, words: Entity<TextareaState>, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_in_words(words.clone(), &carried(paths), window, cx);
        words.update(cx, |input, cx| input.focus(window, cx));
    }

    /// The pictures whose `[Image n]` is still in the text, in the order the text names them.
    fn named_pictures(&self, cx: &App) -> Vec<(std::ops::Range<usize>, usize)> {
        let input = self.input.read(cx);
        let mut named: Vec<(std::ops::Range<usize>, usize)> = input
            .tokens()
            .iter()
            .filter_map(|span| {
                let n = span.token().id().strip_prefix("picture-")?.parse().ok()?;
                self.pictures.iter().any(|(p, _)| *p == n).then(|| (span.range(), n))
            })
            .collect();
        named.sort_by_key(|(range, _)| range.start);
        named
    }

    /// A picture whose `[Image n]` was deleted from the text is gone too.
    fn forget_unnamed_pictures(&mut self, cx: &mut Context<Self>) {
        if self.pictures.is_empty() {
            return;
        }
        let named: Vec<usize> = self.named_pictures(cx).into_iter().map(|(_, n)| n).collect();
        let before = self.pictures.len();
        self.pictures.retain(|(n, _)| named.contains(n));
        if self.pictures.len() != before {
            self.pictures_changed(cx);
        }
    }

    /// The picture takes the conversation's place, to be drawn on.
    pub fn draw_on(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let drawing = match &self.drawing {
            Some(drawing) => drawing.clone(),
            None => {
                let drawing = cx.new(DrawingView::new);
                cx.subscribe_in(&drawing, window, |this, _, event, window, cx| match event {
                    DrawingEvent::Close => this.close_drawing(window, cx),
                    DrawingEvent::ToBox => {
                        this.drew_last = true;
                        this.focus_input(window, cx);
                        cx.notify();
                    }
                })
                .detach();
                self.drawing = Some(drawing.clone());
                drawing
            }
        };
        let pictures = self.pictures.clone();
        drawing.update(cx, |d, cx| {
            d.follow(&pictures, cx);
            d.show(n, cx);
        });
        self.drawing_open = true;
        self.focus_input(window, cx);
        cx.notify();
    }

    fn close_drawing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawing_open = false;
        self.drew_last = false;
        self.focus_input(window, cx);
        cx.notify();
    }

    /// What is drawn on, for as long as it is on the screen.
    pub fn drawing(&self) -> Option<&Entity<DrawingView>> {
        self.drawing.as_ref().filter(|_| self.drawing_open)
    }

    fn pictures_changed(&mut self, cx: &mut Context<Self>) {
        if self.pictures.is_empty() {
            self.drawing_open = false;
        }
        if let Some(drawing) = &self.drawing {
            let pictures = self.pictures.clone();
            drawing.update(cx, |d, cx| d.follow(&pictures, cx));
        }
        cx.notify();
    }

    /// A thumbnail clicked away takes its `[Image n]` out of the text with it.
    fn drop_picture(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.named_pictures(cx).into_iter().find(|(_, p)| *p == n).map(|(r, _)| r);
        self.pictures.retain(|(p, _)| *p != n);
        self.pictures_changed(cx);
        if let Some(range) = range {
            self.input.update(cx, |input, cx| {
                // The space that came with it goes as well.
                let end = if input.value()[range.end..].starts_with(' ') { range.end + 1 } else { range.end };
                input.set_selected_range(range.start..end, cx);
                input.replace("", window, cx);
            });
        }
        cx.notify();
    }

    /// What goes to Claude: the text, its pictures numbered 1, 2… in the order it names them.
    fn text_and_pictures(&mut self, cx: &mut Context<Self>) -> (String, Vec<Picture>) {
        let raw = self.input.read(cx).value().to_string();
        let named = self.named_pictures(cx);
        let mut text = String::with_capacity(raw.len());
        let mut pictures = Vec::new();
        let mut going = Vec::new();
        let drawing = self.drawing.take();
        self.drawing_open = false;
        self.drew_last = false;
        let mut from = 0;
        for (range, n) in named {
            let Some((_, image)) = self.pictures.iter().find(|(p, _)| *p == n) else { continue };
            // Drawn on, it goes with what was drawn.
            pictures.push(match drawing.as_ref().and_then(|d| d.read(cx).finished(n)) {
                Some(bytes) => Picture { media_type: "image/png".into(), bytes },
                None => Picture { media_type: image.format.mime_type().to_string(), bytes: image.bytes.clone() },
            });
            going.push(n);
            text.push_str(&raw[from..range.start]);
            text.push_str(&wire::picture_mark(pictures.len()));
            from = range.end;
        }
        text.push_str(&raw[from..]);
        self.pictures.clear();
        let legend = drawing.map(|d| d.read(cx).legend(&going)).unwrap_or_default();
        (with_legend(text.trim(), &legend), pictures)
    }

    /// The arrows, Enter and the space bar on the question Claude is waiting on, while the box
    /// is empty. True when they were for the question.
    fn question_keys(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((id, questions)) = self.open_questions() else { return false };
        let Some(draft) = self.drafts.get_mut(&id) else { return false };
        match key {
            "down" | "up" => {
                let before = draft.question();
                draft.step(&questions, key == "down", cx);
                let after = draft.question();
                // Another question came up: if the keyboard was in the words of the one that
                // folded, it goes to the words of this one.
                let words = |q: usize| self.drafts.get(&id).and_then(|d| d.words(q).cloned());
                if after != before
                    && words(before).is_some_and(|w| w.read(cx).focus_handle(cx).is_focused(window))
                    && let Some(w) = words(after)
                {
                    w.update(cx, |w, cx| w.focus(window, cx));
                }
                if let Some(row) = self.ask_row(&id) {
                    self.scroll.update(cx, |s, cx| s.remeasure_items(row..row + 1, cx));
                }
            }
            "enter" | "space" => {
                let (q, c) = draft.at;
                let Some(question) = questions.get(q) else {
                    if key == "enter" {
                        self.answer(&id, window, cx);
                    }
                    return true;
                };
                if c == question.choices.len() {
                    // The box for one's own words.
                    let Some(own) = draft.words(q).cloned() else { return true };
                    if own.read(cx).focus_handle(cx).is_focused(window) {
                        // Enter in it, empty: on to the next question.
                        if key == "enter" {
                            self.question_done(&id, &questions, window, cx);
                        }
                    } else {
                        own.update(cx, |input, cx| input.focus(window, cx));
                    }
                } else if question.many {
                    draft.choose(q, c, true);
                    self.remeasure_card(&id, cx);
                } else if key == "enter" {
                    draft.choose(q, c, false);
                    self.question_done(&id, &questions, window, cx);
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }

    /// On to the next question without an answer, brought forward as a click would. When none is
    /// missing the answers go by themselves; when only this one is, it stays where it is.
    fn question_done(&mut self, id: &str, questions: &[k0_engine::conversation::Question], window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.drafts.get(id) else { return };
        let now = draft.question();
        if let Some(next) = draft.next_missing(questions, now, cx) {
            // The keyboard goes with the question only from the words of the one before.
            let in_words = draft.words(now).is_some_and(|w| w.read(cx).focus_handle(cx).is_focused(window));
            self.go_to_question(id, next, window, cx);
            if !in_words {
                self.input.update(cx, |input, cx| input.focus(window, cx));
            }
        } else {
            // Nothing goes while this one is still empty.
            self.answer(id, window, cx);
        }
        cx.notify();
    }

    /// A card is as tall as what is on it: Answer and Next question come and go.
    fn remeasure_card(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(row) = self.ask_row(id) {
            self.scroll.update(cx, |s, cx| s.remeasure_items(row..row + 1, cx));
        }
    }

    /// Enter in the box for one's own words: on to the next question, whose own words come next.
    fn own_words_done(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((open, questions)) = self.open_questions() else { return };
        if open != id {
            return;
        }
        self.question_done(id, &questions, window, cx);
    }

    /// The keyboard is in the still empty box for the own words of the question being answered.
    fn in_empty_own_words(&self, window: &Window, cx: &App) -> bool {
        let Some((id, _)) = self.open_questions() else { return false };
        let Some(draft) = self.drafts.get(&id) else { return false };
        draft.words(draft.question()).is_some_and(|w| {
            let w = w.read(cx);
            w.focus_handle(cx).is_focused(window) && w.value().is_empty()
        })
    }

    /// The box being written in on a card was drawn, with this part of the conversation in sight:
    /// when its end is lower than that, the conversation goes up by as much as is missing.
    fn follow_words(&mut self, seen: Bounds<Pixels>, cx: &mut Context<Self>) {
        const AIR: Pixels = px(12.);
        if !self.keep_words.is_some_and(|until| Instant::now() < until) {
            self.keep_words = None;
            return;
        }
        let Some((id, _)) = self.open_questions() else { return };
        let Some(drawn) = self.drafts.get(&id).and_then(|d| d.drawn(d.question())).map(|d| d.get()) else { return };
        let missing = drawn.bottom() + AIR - seen.bottom();
        if missing > px(0.5) {
            self.scroll.update(cx, |s, cx| {
                let mut top = s.logical_scroll_top();
                top.offset_in_item += missing;
                s.scroll_to_offset(top, cx);
            });
            cx.notify();
        }
    }

    /// The box for one's own words on a card, when it has the keyboard.
    fn focused_words(&self, window: &Window, cx: &App) -> Option<Entity<TextareaState>> {
        self.drafts.values().flat_map(|d| (0..d.count_words()).filter_map(|q| d.words(q))).find(|w| w.read(cx).focus_handle(cx).is_focused(window)).cloned()
    }

    /// Where the card of a question sits among the messages.
    fn ask_row(&self, id: &str) -> Option<usize> {
        self.session.talk.items.iter().position(|i| matches!(i, Item::Ask(a) if a.request_id == id))
    }

    fn open_questions(&self) -> Option<(String, Vec<k0_engine::conversation::Question>)> {
        let ix = self.session.talk.open_ask()?;
        match &self.session.talk.items[ix] {
            Item::Ask(ask) => match &ask.kind {
                AskKind::Questions(questions) => Some((ask.request_id.clone(), questions.clone())),
                _ => None,
            },
            _ => None,
        }
    }

    /// The last step of the run of steps `ix` is in: the one that stands for all of them.
    fn run_end(&self, ix: usize) -> usize {
        let items = &self.session.talk.items;
        let mut end = ix;
        while matches!(items.get(end), Some(Item::Tool { .. })) && matches!(items.get(end + 1), Some(Item::Tool { .. })) {
            end += 1;
        }
        end
    }

    /// One step, as a line, with what it gave back underneath when it is unfolded.
    fn step_line(&mut self, k: usize, owner: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(Item::Tool { name, about, output, state, steps, .. }) = self.session.talk.items.get(k).cloned() else {
            return div().into_any_element();
        };
        let muted = cx.theme().muted_foreground;
        let unfolded = self.rows[k].unfolded;
        let mark = step_mark(state, cx);
        let about = self.in_project(about);
        let steps = if steps > 0 { format!(" · {steps} steps") } else { String::new() };
        div()
            .child(
                div()
                    .id(("step", k))
                    .role(Role::Button)
                    .aria_label(format!("{name} {about}"))
                    .test_support()
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .text_sm()
                    .text_color(muted)
                    .hover(|s| s.bg(cx.theme().accent))
                    .rounded_md()
                    .child(div().text_color(mark.1).child(mark.0))
                    .child(div().font_weight(FontWeight::MEDIUM).child(name))
                    .child(div().min_w_0().truncate().child(format!("{about}{steps}")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.rows[k].unfolded = !this.rows[k].unfolded;
                        this.scroll.update(cx, |s, cx| s.remeasure_items(owner..owner + 1, cx));
                        cx.notify();
                    })),
            )
            .when(unfolded, |d| {
                d.child(
                    div()
                        .id(("output", k))
                        .mt_1()
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .p_3()
                        .rounded_md()
                        .bg(cx.theme().muted)
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_sm()
                        .child(if output.is_empty() { "Nothing to show.".to_string() } else { output }),
                )
            })
            .into_any_element()
    }

    /// A path inside the project is read from the project.
    fn in_project(&self, about: String) -> String {
        about.strip_prefix(&format!("{}/", self.cwd().display())).map(str::to_string).unwrap_or(about)
    }

    /// A run of steps, one after the other, as one line that changes where it is: the step under
    /// way and how many there have been. A click lists them all.
    fn steps_row(&mut self, end: usize, cx: &mut Context<Self>) -> AnyElement {
        let items = &self.session.talk.items;
        let mut start = end;
        while start > 0 && matches!(items[start - 1], Item::Tool { .. }) {
            start -= 1;
        }
        let failed =
            items[start..=end].iter().filter(|i| matches!(i, Item::Tool { state: ToolState::Failed, .. })).count();
        let Item::Tool { name, about, state, .. } = items[end].clone() else { return div().into_any_element() };
        let count = end - start + 1;
        let open = self.rows[end].steps_open;
        let muted = cx.theme().muted_foreground;
        let mark = step_mark(state, cx);
        let about = self.in_project(about);
        let mut tail = Vec::new();
        if count > 1 {
            tail.push(format!("{count} steps"));
        }
        if failed > 0 {
            tail.push(format!("{failed} failed"));
        }
        // One step alone has nothing more to list: no arrow, and a click shows what it gave back.
        let alone = count == 1;
        let open = open && !alone;
        let summary = div()
            .id(("tool", end))
            .role(Role::Button)
            .aria_label(format!("{name} {about}"))
            .test_support()
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .text_sm()
            .text_color(muted)
            .hover(|s| s.bg(cx.theme().accent))
            .rounded_md()
            .child(div().flex_none().w(px(10.)).child(if alone { "" } else if open { "▾" } else { "▸" }))
            .child(div().text_color(mark.1).child(mark.0))
            .child(div().font_weight(FontWeight::MEDIUM).child(name))
            .child(div().min_w_0().truncate().child(about))
            .when(!tail.is_empty(), |d| d.child(div().flex_none().child(format!("· {}", tail.join(" · ")))))
            .on_click(cx.listener(move |this, _, _, cx| {
                if alone {
                    this.rows[end].unfolded = !this.rows[end].unfolded;
                } else {
                    this.rows[end].steps_open = !this.rows[end].steps_open;
                }
                this.scroll.update(cx, |s, cx| s.remeasure_items(end..end + 1, cx));
                cx.notify();
            }));
        let output = (alone && self.rows[end].unfolded).then(|| match &self.session.talk.items[end] {
            Item::Tool { output, .. } if !output.is_empty() => output.clone(),
            _ => "Nothing to show.".to_string(),
        });
        let lines: Vec<AnyElement> = if open { (start..=end).map(|k| self.step_line(k, end, cx)).collect() } else { Vec::new() };
        div()
            .child(summary)
            .when(open, |d| d.child(div().mt_1().ml_4().pl_2().border_l_1().border_color(cx.theme().border).children(lines)))
            .when_some(output, |d, output| {
                d.child(
                    div()
                        .id(("output", end))
                        .mt_1()
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .p_3()
                        .rounded_md()
                        .bg(cx.theme().muted)
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_sm()
                        .child(output),
                )
            })
            .into_any_element()
    }

    fn row(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.session.talk.items.get(ix).cloned() else { return div().into_any_element() };
        // A step with another after it is shown by the last of its run, and of all the runs only
        // the last one in the conversation is shown: what Claude is doing, or did last.
        if matches!(item, Item::Tool { .. }) {
            let last = self.session.talk.items.iter().rposition(|i| matches!(i, Item::Tool { .. }));
            if Some(ix) != last {
                return div().into_any_element();
            }
        }
        let muted = cx.theme().muted_foreground;
        let body = match item {
            // What you wrote, you know: one line, opened with a click when it is wanted again.
            Item::You { text, pictures } if !self.rows[ix].unfolded => {
                // The k0 action it ends with is always in sight, however long the words before it.
                let (first, action) = match commands::ending(&text) {
                    Some(action) => {
                        let words = &text[..text.trim_end().len() - action.len()];
                        (said_first(words), Some(action.to_string()))
                    }
                    None => (said_first(&text), None),
                };
                let words = text.trim().lines().filter(|l| action.as_deref() != Some(l.trim()) && !l.trim().is_empty()).count();
                let more = words > 1;
                let count = match pictures {
                    0 => String::new(),
                    1 => "1 picture".into(),
                    n => format!("{n} pictures"),
                };
                let line = match (first.is_empty(), count.is_empty()) {
                    (true, _) => count,
                    (false, true) => format!("{first}{}", if more { " …" } else { "" }),
                    (false, false) => format!("{first}{} · {count}", if more { " …" } else { "" }),
                };
                // Yours, on the right, as in a chat: as wide as it needs, up to a point.
                div()
                    .flex()
                    .justify_end()
                    .child(
                        div()
                            .id(("you", ix))
                            .role(Role::Button)
                            .aria_label("Your message")
                            .test_support()
                            .max_w(px(MESSAGE_WIDEST))
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py_1()
                            .rounded_lg()
                            .bg(look::note(cx))
                            .when(!line.is_empty(), |d| d.child(div().min_w_0().truncate().child(line)))
                            .when_some(action, |d, action| d.child(div().id(("you-action", ix)).test_support().flex_none().child(action)))
                            .child(fold_button(ix, "Open your message", cx, cx.listener(move |this, _, _, cx| {
                                this.rows[ix].unfolded = true;
                                this.scroll.update(cx, |s, cx| s.remeasure_items(ix..ix + 1, cx));
                                cx.notify();
                            }))),
                    )
                    .into_any_element()
            }
            Item::You { text, pictures } => {
                let said = your_words(&text, pictures, self.cwd(), cx);
                div()
                    .flex()
                    .justify_end()
                    .child(
                        div()
                            .id(("you", ix))
                            .test_support()
                            .max_w(relative(0.8))
                            .min_w_0()
                            .p_3()
                            .rounded_lg()
                            .bg(look::note(cx))
                            .flex()
                            .items_start()
                            .gap_2()
                            .child(
                                div().min_w_0().flex_1().child(
                                    with_code_actions(TextView::new(&self.text(ix, &said, cx)), self.cwd())
                                        .selectable(true)
                                        .on_link_click(follow(self.cwd().clone())),
                                ),
                            )
                            .child(fold_button(ix, "Fold your message", cx, cx.listener(move |this, _, _, cx| {
                                this.rows[ix].unfolded = false;
                                this.scroll.update(cx, |s, cx| s.remeasure_items(ix..ix + 1, cx));
                                cx.notify();
                            }))),
                    )
                    .into_any_element()
            }
            // Another session's, on the left like Claude's and in a frame of its own: who wrote it,
            // and one line of it, opened with a click.
            Item::Session { name, text } => {
                let open = self.rows[ix].unfolded;
                let widest: DefiniteLength = if open { relative(0.8) } else { px(MESSAGE_WIDEST).into() };
                let frame = div()
                    .id(("from", ix))
                    .test_support()
                    .max_w(widest)
                    .min_w_0()
                    .px_3()
                    .py_1()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .flex()
                    .gap_2();
                let who = div().flex_none().text_color(muted).child(format!("From {name}"));
                let label = if open { "Fold the message" } else { "Open the message" };
                let fold = fold_button(ix, label, cx, cx.listener(move |this, _, _, cx| {
                    this.rows[ix].unfolded = !open;
                    this.scroll.update(cx, |s, cx| s.remeasure_items(ix..ix + 1, cx));
                    cx.notify();
                }));
                let frame = if open {
                    let said = linkified(&text, self.cwd(), cx);
                    let words = with_code_actions(TextView::new(&self.text(ix, &said, cx)), self.cwd())
                        .selectable(true)
                        .on_link_click(follow(self.cwd().clone()));
                    frame.items_start().child(div().min_w_0().flex_1().flex().flex_col().gap_1().child(who).child(words)).child(fold)
                } else {
                    let more = if text.trim().lines().count() > 1 { " …" } else { "" };
                    let line = format!("{}{more}", said_first(&text));
                    frame.items_center().child(who).child(div().min_w_0().truncate().child(line)).child(fold)
                };
                div().flex().child(frame).into_any_element()
            }
            Item::Claude { text, live } => {
                let text = if live { text } else { linkified(&text, self.cwd(), cx) };
                with_code_actions(TextView::new(&self.answer_text(ix, &text, cx)), self.cwd())
                    .selectable(true)
                    .on_link_click(follow(self.cwd().clone()))
                    .into_any_element()
            }
            Item::Tool { .. } => self.steps_row(ix, cx),
            Item::Ask(ask) => {
                let list = self.words_list(&ask.request_id, cx);
                asks::card(ix, &ask, self.drafts.get(&ask.request_id), list, self.cwd(), cx)
            }
            Item::Notice { text, bad } => {
                div().text_sm().text_color(if bad { cx.theme().danger } else { muted }).child(text).into_any_element()
            }
        };
        // Steps sit close together, like the list they are; everything else has room around it.
        let step = matches!(self.session.talk.items[ix], Item::Tool { .. } | Item::You { .. } | Item::Session { .. }) && !self.rows[ix].unfolded;
        div().w_full().px_6().map(|d| if step { d.py_0p5() } else { d.py_3() }).child(body).into_any_element()
    }

    /// The stories named in the messages already on screen, shown as the board has them now: the dot
    /// of their state and their name. A message with something selected in it is left as it is until
    /// the selection is gone, since a new text would take it away.
    fn name_stories_again(&mut self, cx: &mut Context<Self>) {
        self.naming = None;
        let mut selected = false;
        for ix in 0..self.rows.len() {
            let Some(view) = self.rows[ix].text.clone() else { continue };
            let said = match &self.session.talk.items[ix] {
                Item::Claude { text, live: false } if links::names_a_story(text) => linkified(text, self.cwd(), cx),
                Item::Session { text, .. } if links::names_a_story(text) => linkified(text, self.cwd(), cx),
                Item::You { text, pictures } if links::names_a_story(text) => your_words(text, *pictures, self.cwd(), cx),
                _ => continue,
            };
            if self.rows[ix].said == said {
                continue;
            }
            if !view.read(cx).selected_text().is_empty() {
                selected = true;
                continue;
            }
            view.update(cx, |view, cx| view.set_text(&said, cx));
            self.rows[ix].said = said;
            self.scroll.update(cx, |s, cx| s.remeasure_items(ix..ix + 1, cx));
            cx.notify();
        }
        if selected {
            self.naming = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SELECTION_EVERY).await;
                let _ = this.update(cx, |this, cx| this.name_stories_again(cx));
            }));
        }
    }

    /// What a message is drawn from, its links and its stories' dots in it. Empty until it is drawn.
    pub fn drawn(&self, ix: usize) -> &str {
        self.rows.get(ix).map_or("", |r| &r.said)
    }

    /// As [`Self::text`], for what Claude wrote: a click on the marker of a line of a list quotes it in the box.
    fn answer_text(&mut self, ix: usize, text: &str, cx: &mut Context<Self>) -> Entity<TextViewState> {
        let view = |cx: &mut Context<TextViewState>| {
            TextViewState::markdown(text, cx).on_list_item_click(
                |window, cx| Tooltip::new("Quote in your reply").build(window, cx),
                |line, _, cx| desk::line_clicked(links::quote(line.text(), line.number().map(|n| n.as_ref())), cx),
            )
        };
        let row = &mut self.rows[ix];
        row.text.get_or_insert_with(|| {
            row.said = text.to_string();
            cx.new(view)
        }).clone()
    }

    fn text(&mut self, ix: usize, text: &str, cx: &mut Context<Self>) -> Entity<TextViewState> {
        let row = &mut self.rows[ix];
        row.text.get_or_insert_with(|| {
            row.said = text.to_string();
            cx.new(|cx| TextViewState::markdown(text, cx))
        }).clone()
    }

    /// The worktree Claude went into, if it is not working in the folder it was opened in.
    fn worktree(&self) -> Option<String> {
        let now = &self.session.talk.cwd;
        let launched = self.cwd().display().to_string();
        (!now.is_empty() && *now != launched).then(|| {
            std::path::Path::new(now).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        })
    }

    /// The bar on top, all of it in the colour of the state the session is in. Verify and Done
    /// stand on its right, where the story is closed; the mode, the effort and the model are by
    /// the message box, where the next message is written.
    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let talk = &self.session.talk;
        let off = self.cannot_say();
        let working_on = self.working_on();
        // Asleep, it keeps the colour of its story's note.
        let colour = look::colour(desk::status_of(talk, self.story, cx), cx);
        let ink = look::ink_on(colour);
        let faint = ink.opacity(0.68);
        div()
            .id("session-header")
            .test_support()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_3()
            .gap_y_1()
            .px_6()
            .py_2()
            .bg(colour)
            .text_color(ink)
            .child(div().id("state-name").font_weight(FontWeight::SEMIBOLD).child(match self.turn_started {
                // How long Claude has been at it, next to what it is doing.
                Some(since) if matches!(talk.phase, Phase::Working | Phase::Starting) => {
                    format!("{} · {}", look::state_name(look::Stand::of(talk)), clock(since.elapsed()))
                }
                _ => look::state_name(look::Stand::of(talk)).to_string(),
            }))
            // A name to be read letter by letter, as in a terminal.
            .child(
                div()
                    .id("working-on")
                    .test_support()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(working_on),
            )
            .when_some(self.worktree(), |d, name| {
                d.child(
                    div()
                        .px_2()
                        .rounded_md()
                        .text_sm()
                        .text_color(rgb(0xffffff))
                        .bg(cx.theme().danger)
                        .child(format!("worktree: {name}")),
                )
            })
            .when(talk.background > 0, |d| {
                d.child(div().text_sm().text_color(faint).child(format!("{} in the background", talk.background)))
            })
            .child(div().flex_1())
            .when(self.story.is_some(), |d| {
                // Filled with the bar's colour, a shade darker: it changes as the bar does.
                let fill = darker(colour, 0.82);
                let sends = |id: &'static str, label: String, text: &'static str, cx: &mut Context<Self>| {
                    pill(id.into(), label, fill, ink, ink.opacity(0.25), !off, cx.listener(move |this, _, window, cx| this.press_closing(text, window, cx)))
                };
                d.child(sends("verify", format!("Verify  {}", crate::desk::shown_key("shift-v")), VERIFY, cx))
                    .child(sends("done", format!("Done  {}", crate::desk::shown_key("shift-d")), DONE, cx))
            })
            // Last on the right, in every session: the side panel, opened and closed (⌘F too).
            .child({
                let shown = self.files_shown;
                let icon = if shown { gpui_kit::component::IconName::PanelRightClose } else { gpui_kit::component::IconName::PanelRightOpen };
                div()
                    .id("sidebar")
                    .role(Role::Button)
                    .aria_label(if shown { "Hide the side panel" } else { "Show the side panel" })
                    .test_support()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size_6()
                    .rounded_md()
                    .cursor_pointer()
                    .text_color(ink)
                    .hover(|s| s.bg(look::ink().opacity(0.12)))
                    .child(gpui_kit::component::Icon::new(icon).size_4())
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_files(cx)))
            })
    }

    /// The side panel's head: Context, Story — on a story — and Files.
    fn panel_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |id: &'static str, label: &'static str, which: whereabouts::PanelTab, cx: &mut Context<Self>| {
            let on = self.panel_tab == which;
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .test_support()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .when(!on, |d| d.text_color(cx.theme().muted_foreground).hover(|s| s.bg(cx.theme().accent)))
                .when(on, |d| d.bg(cx.theme().accent))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.show_panel_tab(which, cx)))
        };
        div()
            .pb_2()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(tab("panel-context", "Context", whereabouts::PanelTab::Context, cx))
            .when(self.story.is_some(), |d| d.child(tab("panel-story", "Story", whereabouts::PanelTab::Story, cx)))
            .child(tab("panel-files", "Files", whereabouts::PanelTab::Files, cx))
    }

    /// A tab of the side panel brought to the front. What it shows is read again, and kept fresh
    /// while it is there: stories move while one works, and so does the week.
    pub fn show_panel_tab(&mut self, which: whereabouts::PanelTab, cx: &mut Context<Self>) {
        use whereabouts::PanelTab;
        self.panel_tab = which;
        self.panel_reading = match (which, self.story) {
            (PanelTab::Story, Some(story)) => {
                Some(Self::keep_reading(which, Duration::from_secs(5), move || whereabouts::read(story), |this, answer| this.sits = Some(answer), cx))
            }
            (PanelTab::Context, _) => {
                Some(Self::keep_reading(which, Duration::from_secs(60), crate::week::read, |this, answer| this.week = Some(answer), cx))
            }
            _ => None,
        };
        cx.notify();
    }

    /// Come here from another session's Story tab: the panel open, on Story.
    pub fn show_story(&mut self, cx: &mut Context<Self>) {
        self.files_shown = true;
        self.show_panel_tab(whereabouts::PanelTab::Story, cx);
    }

    /// The tab of the side panel in front.
    pub fn panel_tab(&self) -> whereabouts::PanelTab {
        self.panel_tab
    }

    /// Reads something away from the window, over and over, for as long as its tab is in sight.
    fn keep_reading<T: Send + 'static>(
        tab: whereabouts::PanelTab,
        every: Duration,
        read: impl Fn() -> T + Clone + Send + 'static,
        keep: impl Fn(&mut Self, T) + 'static,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let read = read.clone();
                let answer = cx.background_executor().spawn(async move { read() }).await;
                let more = this
                    .update(cx, |this, cx| {
                        keep(this, answer);
                        cx.notify();
                        this.panel_tab == tab && this.files_shown
                    })
                    .unwrap_or(false);
                if !more {
                    break;
                }
                cx.background_executor().timer(every).await;
            }
        })
    }

    /// Whether the files panel is open.
    pub fn files_shown(&self) -> bool {
        self.files_shown
    }

    /// ⌘F: the files panel opened or closed, and left that way for the next sessions too.
    pub fn toggle_files(&mut self, cx: &mut Context<Self>) {
        self.files_shown = !self.files_shown;
        let shown = self.files_shown;
        std::thread::spawn(move || drop(memory::keep_files_shown(shown)));
        if shown {
            return self.show_panel_tab(self.panel_tab, cx);
        }
        cx.notify();
    }

    /// What a button sends: the command after what the box says, all of it in one message that
    /// goes as if Send had been pressed. Nothing written is left behind, and what went is in sight.
    fn press(&mut self, command: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = commands::joined(&self.input_text(cx), command);
        put(&self.input, &text, window, cx);
        self.send(window, cx);
        cx.notify();
    }

    /// The key of the session's story, as the board has it: `K42`.
    fn story_key(&self, cx: &App) -> Option<String> {
        desk::story_by_id(self.story?, cx)?.name.split('-').next().map(str::to_string)
    }

    /// Verify or Done, with the story's key when the board has said it.
    fn press_closing(&mut self, command: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.story.is_none() || self.cannot_say() {
            return;
        }
        let command = self.story_key(cx).map_or(command.to_string(), |key| format!("{command} {key}"));
        self.press(&command, window, cx);
    }

    /// The story's Verify, from its button or the keyboard: only when there is a story and Claude
    /// can be told.
    pub fn verify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.press_closing(VERIFY, window, cx);
    }

    /// The story's Done, from its button or the keyboard.
    pub fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.press_closing(DONE, window, cx);
    }

    /// The commands most used in this repository, asked of k0 away from the window: `/` never waits.
    fn look_for_recent(&mut self, cx: &mut Context<Self>) {
        let folder = self.cwd().to_string_lossy().into_owned();
        let asking = cx.background_executor().spawn(async move { recent_commands(&folder) });
        cx.spawn(async move |this, cx| {
            if let Some(recent) = asking.await {
                let _ = this.update(cx, |this, cx| {
                    // Never under the fingers: a list that is open stays as it was read.
                    if this.typing(cx).is_none() {
                        this.recent = recent;
                    }
                });
            }
        })
        .detach();
    }

    /// Whether the story has a plan, asked of k0 away from the window.
    fn look_for_plan(&mut self, cx: &mut Context<Self>) {
        let Some(story) = self.story else { return };
        let asking = cx.background_executor().spawn(async move { whereabouts::has_plan(story) });
        cx.spawn(async move |this, cx| {
            if let Some((planned, uat)) = asking.await {
                let _ = this.update(cx, |this, cx| {
                    this.planned = Some(planned);
                    this.uat_waits = uat;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The step the story is at: Plan until it has a plan, then Work, and the UAT once there is one
    /// ready to be done. Nothing on a session with no story, nor on one that is closed or put aside.
    pub fn next_step(&self, cx: &App) -> Option<&'static Step> {
        let story = desk::story_by_id(self.story?, cx)?;
        if matches!(story.state.as_str(), "Done" | "Postponed" | "Discarded") {
            return None;
        }
        // Until k0 has said whether there is a plan, the state tells.
        let planned = self.planned.unwrap_or(story.state == "Planned");
        let wanted = if self.uat_waits {
            "k0-uat"
        } else if planned {
            "k0-work"
        } else {
            "k0-plan"
        };
        STEPS.iter().find(|s| s.command == wanted)
    }

    /// A k0 action, from the button, its list or its key: sent with the story's key. Any of them
    /// can be asked for at any time; the button only says which one comes next.
    pub fn k0_action(&mut self, command: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if self.cannot_say() || self.next_step(cx).is_none() {
            return cx.notify();
        }
        let Some(key) = self.story_key(cx) else { return };
        self.press(&format!("/{command} {key}"), window, cx);
    }

    /// The button of the story's next step, beside Mode: a click does it, the arrow on its right
    /// lists every step in order.
    fn next_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let step = self.next_step(cx)?;
        let enabled = !self.cannot_say();
        let (bg, fg, edge) = (cx.theme().secondary, cx.theme().foreground, cx.theme().border);
        let label = format!("Next: {}  {}", step.name, desk::shown_key(step.key));
        Some(
            div()
                .flex()
                .flex_none()
                // One button in two parts, a line between them: the step, and the list of all.
                .child(part(Part::Left, "next".into(), label, bg, fg, edge, enabled, cx.listener(move |this, _, window, cx| this.k0_action(step.command, window, cx))))
                .child(part(Part::Right, "next-list".into(), "▾".into(), bg, fg, edge, enabled, cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Next, cx))))
                .into_any_element(),
        )
    }

    /// The steps of a story in their order, one line each, the next one marked.
    fn steps_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let next = self.next_step(cx).map(|s| s.command);
        let muted = cx.theme().muted_foreground;
        div()
            .id("steps-menu")
            .absolute()
            .bottom(px(56.))
            .left(px(24.))
            .w(px(460.))
            .flex()
            .flex_col()
            .py_1()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }))
            .children(STEPS.iter().enumerate().map(|(ix, step)| {
                let on = next == Some(step.command);
                div()
                    .id(("step", ix))
                    .role(Role::Button)
                    .aria_label(step.name)
                    .test_support()
                    .flex()
                    .gap_3()
                    .px_3()
                    .py_1p5()
                    .cursor_pointer()
                    .hover(|s| s.bg(cx.theme().accent))
                    .when(on, |d| d.bg(cx.theme().accent))
                    .child(div().w(px(14.)).flex_none().text_color(muted).child(step.number))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(div().font_weight(FontWeight::MEDIUM).child(step.name))
                                    .when(on, |d| d.child(div().text_sm().text_color(muted).child("next")))
                                    .when(step.optional, |d| d.child(div().text_sm().text_color(muted).child("optional"))),
                            )
                            .child(div().text_sm().text_color(muted).child(step.about)),
                    )
                    .child(div().flex_none().text_sm().text_color(muted).child(desk::shown_key(step.key)))
                    .on_click(cx.listener(move |this, _, window, cx| this.k0_action(step.command, window, cx)))
            }))
            .child(div().px_3().pt_2().pb_1().text_sm().text_color(muted).child("Then Verify and Done, at the top right."))
            .into_any_element()
    }

    fn cannot_say(&self) -> bool {
        self.session.talk.phase == Phase::Waiting || self.handing_over
    }

    /// ⌘M, or a click on Mode: the next mode, round and round.
    pub fn next_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The two that get used: Plan and Don't ask, back and forth; from either of the others, Plan.
        let next = if self.session.talk.mode == Mode::Plan { Mode::Free } else { Mode::Plan };
        self.set_mode(next, window, cx);
    }

    /// ⌘⇧M: every mode in turn, Ask and Edits allowed included.
    pub fn every_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.session.talk.mode;
        let at = Mode::ALL.iter().position(|m| *m == now).unwrap_or(0);
        self.set_mode(Mode::ALL[(at + 1) % Mode::ALL.len()], window, cx);
    }

    /// The list over Effort or Model, opened from the bottom of the window.
    fn menu_panel(&self, menu: Menu, cx: &mut Context<Self>) -> AnyElement {
        if menu == Menu::Next {
            return self.steps_panel(cx);
        }
        let (key, options) = match menu {
            Menu::Effort => ("effort-option", self.values("effort")),
            _ => ("model-option", self.values("model")),
        };
        div()
            .id("composer-menu")
            .absolute()
            .bottom(px(56.))
            .right(px(24. + if self.files_shown { self.files_width } else { 0. }))
            .w(px(360.))
            .max_h(px(420.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .py_1()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }))
            .children(options.into_iter().enumerate().map(|(ix, (value, about, picked))| {
                let chosen = value.clone();
                div()
                    .id((key, ix))
                    .role(Role::Button)
                    .aria_label(value.clone())
                    .test_support()
                    .flex()
                    .gap_3()
                    .px_3()
                    .py_1p5()
                    .cursor_pointer()
                    .hover(|s| s.bg(cx.theme().accent))
                    .when(picked, |d| d.bg(cx.theme().accent))
                    .child(div().w(px(14.)).flex_none().child(if picked { "✓" } else { "" }))
                    .child(div().flex_none().font_weight(FontWeight::MEDIUM).child(value))
                    .child(div().min_w_0().truncate().text_sm().text_color(cx.theme().muted_foreground).child(about))
                    .on_click(cx.listener(move |this, _, window, cx| match menu {
                        Menu::Effort => this.set_effort(&chosen, window, cx),
                        _ => this.set_model(&chosen, window, cx),
                    }))
            }))
            .into_any_element()
    }

    fn files(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dragging = self.resizing.is_some();
        let edge = div()
            .id("files-edge")
            .test_support()
            .absolute()
            .top_0()
            .left(px(-3.))
            .w(px(6.))
            .h_full()
            .cursor_col_resize()
            .when(dragging, |d| d.bg(cx.theme().border))
            .hover(|d| d.bg(cx.theme().border))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.resizing = Some((f32::from(e.position.x), this.files_width));
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        div().relative().h_full().flex_none().child(edge).child(div()
            .id("files-panel")
            .test_support()
            .w(px(self.files_width))
            .h_full()
            .overflow_y_scroll()
            .border_l_1()
            .border_color(cx.theme().border)
            .p_4()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.panel_tabs(cx))
            .when(self.panel_tab == whereabouts::PanelTab::Context, |d| d.child(crate::context_panel::body(&self.session.talk, self.week.as_ref(), self.compacts(cx), cx)))
            .when(self.panel_tab == whereabouts::PanelTab::Story, |d| d.child(whereabouts::body(self.sits.as_ref(), cx.listener(|this, _, window, cx| this.open_uat(window, cx)), cx.listener(|this, _, window, cx| this.look_at_uat(window, cx)), cx)))
            .when(self.panel_tab == whereabouts::PanelTab::Files, |d| d.child(self.files_list(cx))))
    }

    /// Where Claude compacts, in a line that opens what it can be set to.
    fn compacts(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let talk = &self.session.talk;
        let said = match talk.compacts? {
            Compacts::Never => "Never compacts".to_string(),
            _ => format!("Compacts at {}", thousands(talk.context_window?)),
        };
        let open = self.menu == Some(Menu::Compact);
        let (muted, accent) = (cx.theme().muted_foreground, cx.theme().accent);
        Some(
            div()
                .id("compact-menu")
                .mt_1()
                .text_sm()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    if this.menu == Some(Menu::Compact) {
                        this.menu = None;
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .id("compacts")
                        .role(Role::Button)
                        .aria_label(said.clone())
                        .test_support()
                        .flex()
                        .gap_1()
                        .text_color(muted)
                        .cursor_pointer()
                        .hover(|s| s.text_color(cx.theme().foreground))
                        // Open, the sizes are right under it: a tooltip would cover them.
                        .when(!open, |d| d.tooltip(|window, cx| Tooltip::new("Where Claude summarises to make room: click to change it").build(window, cx)))
                        .child(said)
                        .child("▾")
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Compact, cx))),
                )
                .when(open, |d| {
                    d.children(self.values("autocompact").into_iter().enumerate().map(|(ix, (value, about, picked))| {
                        let chosen = value.clone();
                        div()
                            .id(("compact-option", ix))
                            .role(Role::Button)
                            .aria_label(value.clone())
                            .test_support()
                            .flex()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(accent))
                            .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
                            .child(div().w(px(14.)).flex_none().child(if picked { "✓" } else { "" }))
                            .child(value)
                            .on_click(cx.listener(move |this, _, window, cx| this.set_compact(&chosen, window, cx)))
                    }))
                })
                .into_any_element(),
        )
    }

    /// Files: a search, "Only modified" and "Only documents", and the list they leave.
    fn files_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let cwd = self.cwd().clone();
        let open = self.viewer.as_ref().map(|v| v.read(cx).path.clone());
        let query = self.files_query.read(cx).value().trim().to_string();
        let changed: Vec<&k0_engine::conversation::Touched> = self.session.talk.files.iter().rev().collect();
        let relative = |target: &str| PathBuf::from(target).strip_prefix(&cwd).map(|p| p.display().to_string()).unwrap_or_else(|_| target.to_string());
        let changed_paths: Vec<String> = changed.iter().filter(|f| !f.is_link).map(|f| relative(&f.target)).collect();
        // What can be listed: the changed ones, then — with "Only modified" off — the repository.
        let mut all: Vec<String> = changed_paths.clone();
        if !self.only_modified
            && let Some(names) = &self.names
        {
            all.extend(names.iter().filter(|n| !changed_paths.contains(n)).cloned());
        }
        let picked: Vec<String> = if query.is_empty() {
            all.clone()
        } else {
            commands::matching_files(&all, &query).into_iter().cloned().collect()
        };
        let picked: Vec<String> = picked.into_iter().filter(|p| !self.only_documents || links::is_document(p)).take(300).collect();
        let links_shown: Vec<&&k0_engine::conversation::Touched> =
            changed.iter().filter(|f| f.is_link && query.is_empty() && !self.only_documents).collect();
        let reading = !self.only_modified && self.names.is_none();
        let mut list = div().flex().flex_col().gap_1();
        for (ix, link) in links_shown.iter().enumerate() {
            let target = link.target.clone();
            let cwd = cwd.clone();
            list = list.child(
                div()
                    .id(("artifact", ix))
                    .test_support()
                    .p_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(cx.theme().accent))
                    .child(div().flex().gap_2().child("Artifact").when(link.created, |d| d.child(div().text_sm().text_color(cx.theme().success).child("new"))))
                    .child(div().text_sm().text_color(muted).truncate().child(target.clone()))
                    .on_click(move |_, _, cx| go(links::destination(&target, &cwd), cx)),
            );
        }
        for (ix, path) in picked.iter().enumerate() {
            let p = PathBuf::from(path);
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let place = p.parent().map(|f| f.display().to_string()).unwrap_or_default();
            let full = cwd.join(path);
            let shown = open.as_ref().is_some_and(|o| o == &full);
            let is_changed = changed_paths.contains(path);
            let created = changed.iter().any(|f| !f.is_link && f.created && relative(&f.target) == *path);
            list = list.child(
                div()
                    .id(("file", ix))
                    .role(Role::Button)
                    .aria_label(name.clone())
                    .test_support()
                    .p_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(cx.theme().accent))
                    .when(shown, |d| d.bg(cx.theme().accent))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().min_w_0().truncate().child(name))
                            .when(created, |d| d.child(div().text_sm().text_color(cx.theme().success).child("new")))
                            .when(is_changed && !created && !self.only_modified, |d| d.child(div().text_sm().text_color(cx.theme().warning).child("changed"))),
                    )
                    .when(!place.is_empty(), |d| d.child(div().text_sm().text_color(muted).truncate().child(place)))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_file(full.clone(), cx))),
            );
        }
        let empty = picked.is_empty() && links_shown.is_empty();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&self.files_query).small())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x_4()
                    .gap_y_1()
                    .child(look::switch("only-modified", "Only modified", self.only_modified).on_click(cx.listener(|this, _, _, cx| {
                        this.only_modified = !this.only_modified;
                        if !this.only_modified {
                            this.look_for_names(cx);
                        }
                        cx.notify();
                    })))
                    .child(look::switch("only-documents", "Only documents", self.only_documents).on_click(cx.listener(|this, _, _, cx| {
                        this.only_documents = !this.only_documents;
                        cx.notify();
                    }))),
            )
            .when(reading, |d| d.child(div().text_sm().text_color(muted).child("Reading the repository's files…")))
            .when(empty && !reading, |d| {
                d.child(div().text_sm().text_color(muted).child(if self.only_modified && query.is_empty() && !self.only_documents {
                    "What Claude changes in this conversation shows up here."
                } else {
                    "Nothing here."
                }))
            })
            .child(list)
            .into_any_element()
    }

    /// The file being read, with what to do with it on top.
    fn viewer_panel(&self, viewer: &Entity<Viewer>, cx: &mut Context<Self>) -> impl IntoElement {
        let (name, path) = {
            let v = viewer.read(cx);
            (v.name(), v.path.clone())
        };
        let place = path.parent().map(|p| p.strip_prefix(self.cwd()).unwrap_or(p).display().to_string()).unwrap_or_default();
        div()
            .id("viewer")
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .when(!self.viewer_wide, |d| d.flex_1().border_l_1().border_color(cx.theme().border))
            .when(self.viewer_wide, |d| d.flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_6()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(div().min_w_0().flex_1().truncate().text_sm().text_color(cx.theme().muted_foreground).child(place))
                    .children(crate::viewer::export_button(viewer, "viewer-export", cx))
                    .child(
                        Button::new("viewer-wide")
                            .label(if self.viewer_wide { "Half width" } else { "Full width" })
                            .small()
                            .ghost()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.viewer_wide = !this.viewer_wide;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("viewer-system")
                            .label("Open")
                            .small()
                            .ghost()
                            .tooltip("Opens it with the program this computer uses for it")
                            .on_click(cx.listener(move |this, _, _, cx| go(links::destination(&path.display().to_string(), this.cwd()), cx))),
                    )
                    .child(Button::new("viewer-close").label("Close").small().ghost().on_click(cx.listener(|this, _, _, cx| {
                        this.viewer = None;
                        this.viewer_wide = false;
                        cx.notify();
                    }))),
            )
            .child(div().flex_1().min_h_0().child(viewer.clone()))
    }

    /// The UAT, with the same head a file has.
    fn uat_panel(&self, uat: &Entity<UatView>, cx: &mut Context<Self>) -> impl IntoElement {
        let title = uat.read(cx).title();
        div()
            .id("uat")
            .test_support()
            .h_full()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .when(!self.viewer_wide, |d| d.border_l_1().border_color(cx.theme().border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_6()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(div().min_w_0().flex_1().truncate().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        Button::new("uat-wide")
                            .label(if self.viewer_wide { "Half width" } else { "Full width" })
                            .small()
                            .ghost()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.viewer_wide = !this.viewer_wide;
                                cx.notify();
                            })),
                    )
                    .child(Button::new("uat-close").label("Close").small().ghost().on_click(cx.listener(|this, _, _, cx| this.close_uat(cx)))),
            )
            .child(div().flex_1().min_h_0().child(uat.clone()))
    }

    /// A picture of the message: a double click opens it to be drawn on, the × takes it out. While
    /// one is being drawn on, a click goes to another.
    fn thumbnail(&self, n: usize, picture: &Arc<Image>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.drawing.as_ref().map_or(0, |d| d.read(cx).count(n));
        let front = self.drawing().is_some_and(|d| d.read(cx).shown() == n);
        let corner = || div().absolute().px_1().text_xs().bg(cx.theme().background);
        div()
            .id(("picture", n))
            .role(Role::Button)
            .aria_label(if count > 0 { format!("{}, {count} marks", wire::picture_mark(n)) } else { wire::picture_mark(n) })
            .test_support()
            .relative()
            .size(px(64.))
            .rounded_md()
            .overflow_hidden()
            .border_1()
            .border_color(if front { cx.theme().foreground } else { cx.theme().border })
            .cursor_pointer()
            .tooltip(|window, cx| Tooltip::new("Double click to draw on it").build(window, cx))
            .child(img(picture.clone()).size_full().object_fit(ObjectFit::Cover))
            .child(corner().top_0().left_0().rounded_br_md().child(format!("({n})")))
            .when(count > 0, |d| d.child(corner().bottom_0().left_0().rounded_tr_md().child(format!("✎ {count}"))))
            .child(
                corner()
                    .id(("picture-remove", n))
                    .role(Role::Button)
                    .aria_label("Take the picture out")
                    .test_support()
                    .top_0()
                    .right_0()
                    .rounded_bl_md()
                    .hover(|s| s.bg(cx.theme().accent))
                    .child("×")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.drop_picture(n, window, cx);
                    })),
            )
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                if this.drawing_open || e.click_count() == 2 {
                    this.draw_on(n, window, cx);
                }
            }))
    }

    /// The line that says Claude is alive while it works.
    fn alive(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let said = self.liveness()?;
        let quiet = self.last_news.elapsed() >= self.patience;
        let colour = if quiet { cx.theme().warning } else { look::state(Phase::Working, cx) };
        Some(
            div()
                .id("liveness")
                .test_support()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(
                    div()
                        .size(px(9.))
                        .flex_none()
                        .rounded_full()
                        .bg(colour)
                        .with_animation(
                            "breathing",
                            Animation::new(Duration::from_millis(1200)).repeat().with_easing(pulsating_between(0.25, 1.)),
                            |d, delta| d.opacity(delta),
                        ),
                )
                .child(div().min_w_0().truncate().child(said))
                .into_any_element(),
        )
    }

    /// The button of the mode: a click, or ⌘M, goes on to the next one. Coloured by the mode as
    /// Claude Code colours it, and as tall as Send beside it.
    fn mode_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let mode = self.session.talk.mode;
        let (bg, fg) = match look::mode(mode) {
            Some(c) => (c, Hsla::white()),
            None => (cx.theme().secondary, cx.theme().foreground),
        };
        pill(
            "mode".into(),
            format!("Mode: {}  {}", mode.label(), crate::desk::shown_key("m")),
            bg,
            fg,
            darker(bg, 0.8),
            true,
            cx.listener(|this, _, window, cx| this.next_mode(window, cx)),
        )
    }

    /// The card Claude waits on, kept in sight over the box: a plan's answers, or the question
    /// with its Answer once all have one. It stays until the card has its answer or Claude takes it back.
    fn pinned(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ix = self.session.talk.open_ask()?;
        let Item::Ask(ask) = &self.session.talk.items[ix] else { return None };
        asks::pinned(ix, ask, self.drafts.get(&ask.request_id)?, cx)
    }

    /// The messages written while a card waits, each with a way to take it back.
    fn queued_rows(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.queued.is_empty() {
            return None;
        }
        let muted = cx.theme().muted_foreground;
        Some(
            div()
                .id("queued")
                .flex()
                .flex_col()
                .gap_1()
                .children(self.queued.iter().enumerate().map(|(ix, (text, pictures))| {
                    let (first, tip) = match between::read(text) {
                        Read::From { name, text } => (format!("From {name}: {}", said_first(text)), "Does not pass it on"),
                        Read::Yours(text) => (said_first(text), "Does not send it, and puts it back in the box"),
                    };
                    let first = if pictures.is_empty() { first } else { format!("{first} · {} picture(s)", pictures.len()) };
                    div()
                        .id(("queued-row", ix))
                        .test_support()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(look::note(cx))
                        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child("Queued — goes after you answer"))
                        .child(div().min_w_0().flex_1().truncate().text_color(muted).child(first))
                        .child(
                            Button::new(("unqueue", ix))
                                .label("Cancel")
                                .small()
                                .ghost()
                                .tooltip(tip)
                                .on_click(cx.listener(move |this, _, window, cx| this.unqueue(ix, window, cx))),
                        )
                }))
                .into_any_element(),
        )
    }

    fn composer(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.list(cx);
        let drawn = self.box_drawn.clone();
        let signed_out = self.session.talk.needs_login;
        let talk = &self.session.talk;
        let phase = talk.phase;
        let stand = look::Stand::of(talk);
        let colour = look::colour(desk::status_of(talk, self.story, cx), cx);
        let effort = if talk.effort.is_empty() { "Effort".to_string() } else { format!("Effort: {}", capitalised(&talk.effort)) };
        let model = if talk.model.is_empty() { "Model".to_string() } else { format!("Model: {}", model_name(&talk.model)) };
        let next = self.next_button(cx);
        let alive = self.alive(cx);
        let view = cx.weak_entity();
        let plan = self.pinned(cx);
        let queued = self.queued_rows(cx);
        let (family, size) = look::body(cx);
        div()
            .when_some(plan, |d, plan| {
                d.border_t_1().border_color(colour).child(div().id("pinned").test_support().pt_2().pb_2().child(plan))
            })
            .px_6()
            .pt_2()
            .pb_4()
            .flex()
            .flex_col()
            .gap_2()
            .when_some(queued, |d, q| d.child(q))
            .when(!self.pictures.is_empty(), |d| {
                d.child(div().flex().gap_2().children(self.pictures.iter().map(|(n, picture)| self.thumbnail(*n, picture, cx))))
            })
            .when(signed_out, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .p_3()
                        .rounded_md()
                        .bg(look::state(Phase::Waiting, cx))
                        .text_color(rgb(0x2b2b2b))
                        .child(div().flex_1().child("Claude needs you to sign in again."))
                        .child(
                            Button::new("sign-in")
                                .label("Sign in")
                                .small()
                                .on_click(cx.listener(|_, _, _, cx| crate::login::start(cx))),
                        ),
                )
            })
            .child(
                // The box wears the colour of the state, as the bar on top does: a look down to the
                // left says where things stand.
                div()
                    .id("composer-box")
                    .test_support()
                    .relative()
                    .rounded_lg()
                    .border_2()
                    .border_color(colour)
                    // A file held over the session: this is where it will go.
                    .group_drag_over::<ExternalPaths>(SESSION, |s| s.border_color(cx.theme().foreground))
                    // The same over the box itself: without it gpui gives the box no place to look at.
                    .drag_over::<ExternalPaths>(|s, _, _, cx| s.border_color(cx.theme().foreground))
                    .child(canvas(move |bounds, _, _| drawn.set(bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
                    .child(
                        Textarea::new(&self.input)
                            .bordered(false)
                            .font_family(family)
                            .text_size(size)
                            .on_paste(move |item, window, cx| {
                                view.update(cx, |this, cx| this.paste(item, window, cx)).unwrap_or(false)
                            }),
                    )
                    .when_some(list, |d, list| d.child(list)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("send")
                            .label(format!("Send  {}", crate::desk::shown_key("enter")))
                            .small()
                            .primary()
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    )
                    .when(stand == look::Stand::Stopped, |d| {
                        d.child(
                            Button::new("resume")
                                .label("Resume")
                                .small()
                                .primary()
                                .tooltip("Claude picks the work up where it stopped")
                                .on_click(cx.listener(|this, _, window, cx| this.resume(window, cx))),
                        )
                    })
                    .when(matches!(phase, Phase::Working | Phase::Waiting), |d| {
                        d.child(
                            Button::new("stop")
                                .label("Stop")
                                .small()
                                .danger()
                                .on_click(cx.listener(|this, _, window, cx| this.stop_claude(window, cx))),
                        )
                    })
                    .child(self.mode_button(cx))
                    .children(next)
                    .child(div().flex_1().min_w_0().pl_2().children(alive))
                    .child(
                        Button::new("effort")
                            .label(effort)
                            .small()
                            .ghost()
                            .selected(self.menu == Some(Menu::Effort))
                            .tooltip("How hard Claude thinks before it answers")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Effort, cx))),
                    )
                    .child(
                        Button::new("model")
                            .label(model)
                            .small()
                            .ghost()
                            .selected(self.menu == Some(Menu::Model))
                            .tooltip("The model that answers")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Model, cx))),
                    ),
            )
    }

    /// The face and size of what is typed in the box and of what is said in the conversation:
    /// one and the same, the settings'.
    pub fn text_faces(&self, cx: &App) -> ((SharedString, Pixels), (SharedString, Pixels)) {
        (look::body(cx), look::body(cx))
    }

    /// How wide the files panel is.
    pub fn files_width(&self) -> f32 {
        self.files_width
    }

    /// The files panel's edge dragged: it is as wide as the drag says, within reason.
    fn drag_files_edge(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some((from, width)) = self.resizing else { return };
        self.files_width = (width + from - x).clamp(FILES_NARROWEST, FILES_WIDEST);
        cx.notify();
    }

    fn end_files_drag(&mut self) {
        if self.resizing.take().is_some() {
            let width = self.files_width;
            std::thread::spawn(move || drop(memory::keep_files_width(width)));
        }
    }
}

impl Render for SessionView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let words_of = this.clone();
        let empty = self.rows.is_empty();
        let muted = cx.theme().muted_foreground;
        let drawing = self.drawing().cloned();
        let viewer = self.viewer.clone().filter(|_| drawing.is_none());
        let uat = self.uat().filter(|_| viewer.is_none() && drawing.is_none()).cloned();
        let wide = (viewer.is_some() || uat.is_some()) && self.viewer_wide;
        let menu = self.menu.filter(|m| *m != Menu::Compact).map(|m| self.menu_panel(m, cx));
        let (family, size) = look::body(cx);
        let talk = div()
            .font_family(family)
            .text_size(size)
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .when(self.cut, |d| {
                d.child(div().px_6().py_1().text_sm().text_color(muted).child("This conversation is long: only its last part is shown. Claude remembers it as always."))
            })
            .child(if let Some(drawing) = drawing {
                div().id("drawing").test_support().flex_1().min_h_0().child(drawing).into_any_element()
            } else if empty {
                div().flex_1().px_6().py_4().text_color(muted).child("Say what you want done.").into_any_element()
            } else {
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        MessageScroller::new("talk", self.scroll.clone(), move |ix, _, cx| {
                            this.update(cx, |this, cx| this.row(ix, cx)).unwrap_or_else(|_| div().into_any_element())
                        })
                        .with_row_style(StyleRefinement::default().p_0())
                        .with_jump_button_label("Back to the end")
                        .size_full(),
                    )
                    .child(canvas(|_, _, _| {}, move |seen, _, window, cx| keep_words_in_sight(&words_of, seen, window, cx)).absolute().inset_0().size_full())
                    .into_any_element()
            })
            .child(self.composer(cx));
        div()
            .id("session")
            .test_support()
            .group(SESSION)
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.dropped(paths, window, cx)))
            .relative()
            .child(canvas(|_, _, _| {}, |_, _, window, _| drag_after_typing(window)).absolute().size_0())
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.header(cx))
            // Under the bar, the sessions linked to this one's root, when it has any.
            .children(desk::linked_row(cx.entity_id(), cx))
            .child(
                div()
                    .id("session-body")
                    .test_support()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(self.resizing.is_some(), |d| d.cursor_col_resize())
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                        if this.resizing.is_some() {
                            if e.pressed_button == Some(MouseButton::Left) {
                                this.drag_files_edge(f32::from(e.position.x), cx);
                            } else {
                                this.end_files_drag();
                            }
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.end_files_drag()))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.end_files_drag()))
                    .when(!wide, |d| d.child(talk))
                    .when_some(viewer, |d, viewer| d.child(self.viewer_panel(&viewer, cx)))
                    .when_some(uat, |d, uat| d.child(self.uat_panel(&uat, cx)))
                    .when(self.files_shown, |d| d.child(self.files(cx)))
                    .when_some(menu, |d, menu| d.child(menu)),
            )
    }
}

/// Files, addresses and stories made links; a story's key with its whole name, `K1700-Terminal-UI`,
/// as the board knows it.
pub fn linkified(text: &str, cwd: &std::path::Path, cx: &App) -> String {
    links::linkify_named(text, cwd, &|key| desk::story_name(key, cx), &|name| desk::known_command(name, cx))
}

/// One of your messages in full, and how many pictures went with it.
fn your_words(text: &str, pictures: usize, cwd: &std::path::Path, cx: &App) -> String {
    let said = linkified(text, cwd, cx);
    let count = match pictures {
        0 => return said,
        1 => "1 picture".to_string(),
        n => format!("{n} pictures"),
    };
    if said.is_empty() { format!("*{count}*") } else { format!("{said}\n\n*{count}*") }
}

/// The languages of a block that is a command for the terminal: it carries Run as well.
const SHELLS: [&str; 6] = ["bash", "sh", "zsh", "shell", "console", "terminal"];

/// What was copied last, and when: its button shows a tick for a moment.
static COPIED: std::sync::Mutex<Option<(String, Instant)>> = std::sync::Mutex::new(None);
const TICK: Duration = Duration::from_millis(1500);

fn just_copied(code: &str) -> bool {
    COPIED.lock().ok().and_then(|c| c.clone()).is_some_and(|(c, at)| c == code && at.elapsed() < TICK)
}

/// In the corner of every block of code, the copy icon: what is in the block goes to the clipboard,
/// and the icon is a tick for a moment. A block of commands for the terminal has Run beside it, which
/// runs them in Terminal, in the session's folder.
pub fn with_code_actions(view: TextView, cwd: &std::path::Path) -> TextView {
    let cwd = cwd.to_path_buf();
    view.code_block_actions(move |block, _, _| {
        let code = block.code();
        let shell = block.lang().is_some_and(|l| SHELLS.contains(&l.to_lowercase().as_str()));
        let copied = just_copied(&code);
        let copy = {
            let code = code.clone();
            Button::new("copy")
                .icon(if copied { gpui_kit::component::IconName::Check } else { gpui_kit::component::IconName::Copy })
                .xsmall()
                .outline()
                .tooltip(if copied { "Copied" } else { "Copy" })
                .on_click(move |_, window, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(code.to_string()));
                    if let Ok(mut c) = COPIED.lock() {
                        *c = Some((code.to_string(), Instant::now()));
                    }
                    window.refresh();
                    // The tick goes back to the icon once its moment is over.
                    let wait = cx.background_executor().timer(TICK);
                    cx.spawn(async move |cx| {
                        wait.await;
                        cx.update(|cx| cx.refresh_windows());
                    })
                    .detach();
                })
        };
        let cwd = cwd.clone();
        div()
            .flex()
            .gap_1()
            .when(shell, |d| {
                d.child(
                    Button::new("run")
                        .icon(gpui_kit::component::IconName::SquareTerminal)
                        .xsmall()
                        .outline()
                        .tooltip("Run in Terminal")
                        .on_click(move |_, _, _| {
                            if let Err(e) = crate::terminal::command(&cwd, &code) {
                                eprintln!("k0: Terminal could not be opened: {e}");
                            }
                        }),
                )
            })
            .child(copy)
    })
}

/// The 💬 at the end of one of your messages: a click opens it, or folds it again.
fn fold_button(
    ix: usize,
    label: &'static str,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(("fold", ix))
        .role(Role::Button)
        .aria_label(label)
        .test_support()
        .flex_none()
        .px_1()
        .rounded_md()
        .cursor_pointer()
        .hover(|s| s.bg(look::note_edge(cx).opacity(0.35)))
        .child("💬")
        .on_click(on_click)
        .into_any_element()
}

/// A button that is always its colour, as tall as `Button::small()`: the kit's own coloured
/// buttons fill only under the mouse.
fn pill(
    id: ElementId,
    label: String,
    bg: Hsla,
    fg: Hsla,
    edge: Hsla,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    part(Part::Whole, id, label, bg, fg, edge, enabled, on_click)
}

/// Which part of a button this is: the left one leaves the line between the two to the right one.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Whole,
    Left,
    Right,
}

#[allow(clippy::too_many_arguments)]
fn part(
    which: Part,
    id: ElementId,
    label: String,
    bg: Hsla,
    fg: Hsla,
    edge: Hsla,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .test_support()
        .flex()
        .flex_none()
        .items_center()
        .h_6()
        .px_2()
        .border_1()
        .map(|d| match which {
            Part::Whole => d.rounded_md(),
            Part::Left => d.rounded_l_md().border_r_0(),
            Part::Right => d.rounded_r_md(),
        })
        .border_color(edge)
        .bg(bg)
        .text_color(fg)
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .when(enabled, |d| {
            d.cursor_pointer().hover(move |s| s.bg(darker(bg, 0.9))).active(move |s| s.bg(darker(bg, 0.8))).on_click(on_click)
        })
        .when(!enabled, |d| d.opacity(0.5))
        .child(label)
        .into_any_element()
}

/// The same colour, darker: `by` is how much of its lightness is kept.
fn darker(c: Hsla, by: f32) -> Hsla {
    Hsla { l: c.l * by, ..c }
}

/// From here on the conversation is nearly full, and the panel says so in red.
pub const CONTEXT_FULL: f64 = 0.8;

/// 152000 as 152k, 1000000 as 1M.
pub fn thousands(n: u64) -> String {
    if n >= 1_000_000 && n.is_multiple_of(1_000_000) {
        format!("{}M", n / 1_000_000)
    } else if n >= 1000 {
        format!("{}k", (n + 500) / 1000)
    } else {
        n.to_string()
    }
}

const VERIFY: &str = "/k0-verify";

const DONE: &str = "/k0-done";

/// "medium" as the button says it: "Medium".
fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// What each effort means, in a few words.
fn effort_about(effort: &str) -> &'static str {
    match effort {
        "low" => "Quick answers, little thinking",
        "medium" => "Thinks when it helps",
        "high" => "Thinks things through",
        "xhigh" => "Thinks harder, takes longer",
        "max" => "As much thinking as it takes",
        _ => "",
    }
}

/// `1m 05s`, `45s`, `1h 02m`.
pub fn clock(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m {:02}s", s / 60, s % 60),
        _ => format!("{}h {:02}m", s / 3600, (s % 3600) / 60),
    }
}

/// The line under the conversation while Claude works.
pub fn liveness(doing: &str, elapsed: Duration, silent: Duration, patience: Duration) -> String {
    if silent >= patience {
        format!("No news for {} · {doing} · {}", clock(silent), clock(elapsed))
    } else {
        format!("{doing} · {}", clock(elapsed))
    }
}

/// What a message is shown by when it is one line: your first words in it, and not the line of
/// Claude's they answer — unless there is nothing else.
fn first_line(text: &str) -> &str {
    let lines = || text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines().find(|l| !l.starts_with('>')).or_else(|| lines().next()).unwrap_or_default()
}

/// The same line as it is shown: a file in it by its name, not by where it is.
fn said_first(text: &str) -> String {
    links::files_by_name(first_line(text))
}

/// Fills the box and leaves the cursor at the end, where the next word goes.
fn put(input: &Entity<TextareaState>, text: &str, window: &mut Window, cx: &mut App) {
    let line = text.matches('\n').count() as u32;
    let character = text.rsplit('\n').next().unwrap_or_default().encode_utf16().count() as u32;
    input.update(cx, |input, cx| {
        input.set_value(text.to_string(), window, cx);
        input.set_cursor_position(gpui_kit::component::input::Position { line, character }, window, cx);
    });
}

/// Something pasted, or dropped from outside the window.
enum Brought {
    Picture(Arc<Image>),
    /// A file that is not a picture Claude can be shown, or a folder: it is named, never read.
    File(PathBuf),
}

/// What is on the clipboard besides words: pictures, copied as such or as files, and other files.
fn brought(item: &ClipboardItem) -> Vec<Brought> {
    let mut all = Vec::new();
    for entry in &item.entries {
        match entry {
            ClipboardEntry::Image(image) => all.push(Brought::Picture(Arc::new(image.clone()))),
            ClipboardEntry::ExternalPaths(paths) => all.extend(paths.paths().iter().map(|path| {
                let format = match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
                    Some("png") => Some(ImageFormat::Png),
                    Some("jpg" | "jpeg") => Some(ImageFormat::Jpeg),
                    Some("gif") => Some(ImageFormat::Gif),
                    Some("webp") => Some(ImageFormat::Webp),
                    _ => None,
                };
                match format.and_then(|format| Some((format, std::fs::read(path).ok()?))) {
                    Some((format, bytes)) => Brought::Picture(Arc::new(Image::from_bytes(format, bytes))),
                    None => Brought::File(path.clone()),
                }
            })),
            ClipboardEntry::String(_) => {}
        }
    }
    all
}

/// Looked at after every drawing of the conversation, and done once the drawing is over: nothing
/// moves in the middle of one.
fn keep_words_in_sight(view: &WeakEntity<SessionView>, seen: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    if view.upgrade().is_some_and(|v| v.read(cx).keep_words.is_some()) {
        let view = view.clone();
        window.defer(cx, move |_, cx| drop(view.update(cx, |this, cx| this.follow_words(seen, cx))));
    }
}

/// While the last thing done in the window was typing, gpui takes nothing to be under the pointer,
/// and a file dragged in does not count as the mouse moving: it would be let go on nothing. The
/// same move, said again as the mouse's own, puts that right.
fn drag_after_typing(window: &mut Window) {
    window.on_mouse_event(|e: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && cx.has_active_drag() && window.last_input_was_keyboard() {
            let moved = e.clone();
            window.defer(cx, move |window, cx| {
                window.dispatch_event(PlatformInput::MouseMove(moved), cx);
            });
        }
    });
}

/// Files dragged in, as if they had been copied and pasted.
fn carried(paths: &ExternalPaths) -> ClipboardItem {
    ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(paths.clone())] }
}

/// A file in a box: its name is what is seen, where it is is what Claude reads.
fn file_token(path: &std::path::Path) -> InlineToken {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    InlineToken::new(format!("file-{}", path.display()), links::file_mark(path)).with_label(format!("[{}]", short_name(&name)))
}

/// A long name cut in the middle, so that how it begins and what kind of file it is both stay.
fn short_name(name: &str) -> String {
    const LONGEST: usize = 40;
    const END: usize = 12;
    let letters: Vec<char> = name.chars().collect();
    if letters.len() <= LONGEST {
        return name.to_string();
    }
    let start: String = letters[..LONGEST - END - 1].iter().collect();
    let end: String = letters[letters.len() - END..].iter().collect();
    format!("{}…{}", start.trim_end(), end.trim_start())
}

/// What a message says, and under it what the numbers on its pictures are. A k0 action stays the last
/// thing it says.
fn with_legend(text: &str, legend: &str) -> String {
    if legend.is_empty() {
        return text.to_string();
    }
    let action = commands::ending(text).unwrap_or_default();
    let said = text[..text.len() - action.len()].trim_end();
    [said, legend, action].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n")
}

fn picture_id(n: usize) -> String {
    format!("picture-{n}")
}

fn step_mark(state: ToolState, cx: &App) -> (&'static str, Hsla) {
    match state {
        ToolState::Running => ("●", look::state(Phase::Working, cx)),
        ToolState::Done => ("✓", cx.theme().success),
        ToolState::Failed => ("✕", cx.theme().danger),
    }
}

/// `claude-opus-5-5` as people say it: Opus 5.5.
fn model_name(id: &str) -> String {
    let mut parts = id.strip_prefix("claude-").unwrap_or(id).split('-');
    let name = parts.next().unwrap_or_default();
    let version: Vec<&str> = parts.take_while(|p| p.len() < 3).collect();
    let name = name.chars().next().map(|c| c.to_uppercase().collect::<String>() + &name[c.len_utf8()..]);
    format!("{} {}", name.unwrap_or_default(), version.join(".")).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::first_line;

    #[test]
    fn a_file_of_the_repository_is_read_beside() {
        let root = std::env::temp_dir().join(format!("k0-beside-{}", std::process::id()));
        let repo = root.join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("docs")).unwrap();
        for f in ["docs/a.md", "run.sh", "b.pdf"] {
            std::fs::write(repo.join(f), "x").unwrap();
        }
        std::fs::write(root.join("outside.md"), "x").unwrap();
        // From a folder inside the repository, too.
        let cwd = repo.join("docs");
        assert!(super::beside(&repo.join("docs/a.md"), &cwd));
        assert!(super::beside(&repo.join("run.sh"), &cwd));
        assert!(!super::beside(&repo.join("b.pdf"), &cwd));
        assert!(!super::beside(&repo.join("docs"), &cwd));
        assert!(!super::beside(&root.join("outside.md"), &cwd));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn alive_and_saying_so() {
        use std::time::Duration;
        let s = |n| Duration::from_secs(n);
        assert_eq!(super::liveness("Reading a.rs", s(65), s(2), s(45)), "Reading a.rs · 1m 05s");
        assert_eq!(super::liveness("Thinking", s(90), s(45), s(45)), "No news for 45s · Thinking · 1m 30s");
        assert_eq!(super::clock(s(3720)), "1h 02m");
    }

    #[test]
    fn a_message_is_shown_by_your_words() {
        assert_eq!(first_line("> 5. Say publish\n\npublish\n"), "publish");
        assert_eq!(first_line("\n  one\ntwo"), "one");
        assert_eq!(first_line("> 5. Say publish\n\n"), "> 5. Say publish");
        assert_eq!(first_line(""), "");
    }

    #[::core::prelude::v1::test]
    fn time_is_said_shortly() {
        use std::time::Duration;
        // One clock for the header and the line under the conversation.
        assert_eq!(super::clock(Duration::from_secs(34)), "34s");
        assert_eq!(super::clock(Duration::from_secs(72)), "1m 12s");
        assert_eq!(super::clock(Duration::from_secs(3780)), "1h 03m");
    }

    #[test]
    fn a_long_file_name_keeps_its_ends() {
        assert_eq!(super::short_name("notes.pdf"), "notes.pdf");
        let long = "245_PN Agenda Nord 2026-27 INIZIO corso_KET_venerd_261216_153553.pdf";
        assert_eq!(super::short_name(long), "245_PN Agenda Nord 2026-27…6_153553.pdf");
        assert!(super::short_name(&"è".repeat(90)).chars().count() <= 40);
    }

    #[test]
    fn tokens_are_said_shortly() {
        assert_eq!(super::thousands(152_400), "152k");
        assert_eq!(super::thousands(200_000), "200k");
        assert_eq!(super::thousands(1_000_000), "1M");
        assert_eq!(super::thousands(800), "800");
    }

    #[test]
    fn models_are_called_by_name() {
        assert_eq!(super::model_name("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(super::model_name("claude-haiku-5-5-20260901"), "Haiku 5.5");
        assert_eq!(super::model_name(""), "");
    }
}

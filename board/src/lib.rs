//! The k0 board, drawn natively. This file is the agreement between the board and the window
//! that hosts it: the window builds a `BoardView`, puts it on tab ⌘0, and listens for
//! `BoardEvent`s. Everything behind it is the board's own business.

pub mod api;
mod chrome;
pub mod glyph;
mod kanban;
mod list;
pub mod logic;
pub mod look;
pub mod model;
pub mod prefs;
pub mod roadmap;
pub mod tickets;
mod scaled;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::*;
use serde_json::{Value, json};

use crate::api::{Client, Refused, Reply};
use crate::logic::Edge;
use crate::model::{Board, Counts, EpicView, Live, Project, Settled, Story, StoryView};
use crate::prefs::Prefs;

/// Where the board reads and writes: k0's HTTP API (`http://127.0.0.1:<port>`).
#[derive(Clone, Debug)]
pub struct BoardApi {
    pub port: u16,
}

impl BoardApi {
    /// `K0_PORT`, or 4319 — the port the skills use.
    pub fn from_env() -> Self {
        let port = std::env::var("K0_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(4319);
        Self { port }
    }
}

/// What the person did on the board that the window has to act on.
#[derive(Clone, Debug, PartialEq)]
pub enum BoardEvent {
    /// Open (or bring forward) the session of this story in a tab. `session_id` is the
    /// story's Claude Code session when it has one.
    ///
    /// The board sends it for the double click on a note, `Quick Start`, `Resume` and the ⌘K
    /// finder's `Terminal`: with a live session it means "bring it forward", with one that has
    /// ended "resume it", and with none "start one on this story, with its own prompt".
    OpenStory { story_id: i64, session_id: Option<String>, project: PathBuf },
    /// Start a fresh session in this folder, with this text already in the box.
    NewSession { project: PathBuf, draft: String },
    /// Show this file in the window's file viewer.
    OpenFile { path: PathBuf },
    /// Added: start a fresh session that opens by SENDING `line` — `/k0-plan K42` from a note's
    /// next-step button (Discuss, Plan, Work, Ultrawork), `/k0-epic` from New epic, and
    /// `/k0-ultrawork K7` from an epic's panel. `command` is the bare name (`k0-plan`), the one
    /// k0's `POST /api/backlog/story/:id/attach` takes; `story_id` is the story the session is
    /// for, when there is one, and the window ties the session to it. `k0-ultrawork` is the one
    /// command that runs without asking permission (k0 opens it in `bypassPermissions`).
    RunCommand { story_id: Option<i64>, project: PathBuf, command: String, line: String },
    /// Added: the files of this folder — the git mark of a repository.
    OpenFiles { project: PathBuf },
    /// Added: one of k0's other pages, which the web board linked to from its top bar:
    /// `changelog`, `usage` or `whatsnew`.
    OpenPage { page: String },
    /// Added: the action of the notice the window put in the top bar with `set_notice` was
    /// pressed (for example "Switch", when the board is read from the old k0).
    NoticeAction,
}

/// A short, calm line the window puts in the board's top bar — "Running on the old k0" — with
/// an optional action beside it that comes back as `BoardEvent::NoticeAction`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notice {
    pub text: String,
    pub action: Option<String>,
    /// One line on what the action does, shown on hover.
    pub tip: String,
}

actions!(k0_board, [Find, Dismiss, ZoomIn, ZoomOut, ZoomReset]);

struct Keys;
impl Global for Keys {}

fn bind_keys(cx: &mut App) {
    if cx.has_global::<Keys>() {
        return;
    }
    cx.set_global(Keys);
    cx.bind_keys([
        KeyBinding::new("cmd-k", Find, Some("K0Board")),
        KeyBinding::new("ctrl-k", Find, Some("K0Board")),
        KeyBinding::new("escape", Dismiss, Some("K0Board")),
        KeyBinding::new("cmd-=", ZoomIn, Some("K0Board")),
        KeyBinding::new("cmd--", ZoomOut, Some("K0Board")),
        KeyBinding::new("cmd-0", ZoomReset, Some("K0BoardCanvas")),
    ]);
}

/// The zoom ladder: ten points a click.
pub const STEPS: [f32; 18] = [0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 1.8, 1.9, 2.0];

/// The menus of the bar and of the pages' titles: one at a time, under its own button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Menu {
    New,
    States,
    Types,
    Module,
    Mode,
    Repo,
}

/// Where things were drawn in the last frame: what arrows are drawn between and dropped on.
#[derive(Default)]
pub(crate) struct Geo {
    pub notes: HashMap<i64, Bounds<Pixels>>,
    pub repos: Vec<(String, Bounds<Pixels>)>,
    pub viewport: Option<Bounds<Pixels>>,
    pub content: Option<Bounds<Pixels>>,
    pub zoom_box: Option<Bounds<Pixels>>,
    pub root: Option<Bounds<Pixels>>,
    pub bar: Option<Bounds<Pixels>>,
    /// The buttons with a menu, wherever they have been put: their menus open under them.
    pub buttons: HashMap<Menu, Bounds<Pixels>>,
    /// The zoom the content was laid out at.
    pub drawn_z: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Drag {
    pub from: i64,
    pub start: Point<Pixels>,
    pub at: Point<Pixels>,
    pub live: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Choice {
    Yes,
    Alt,
}

type Then = Rc<dyn Fn(&mut BoardView, Choice, &mut Window, &mut Context<BoardView>)>;

/// The house question, in the view: what the web board asked in its confirm dialog.
#[derive(Clone)]
pub(crate) struct Ask {
    pub text: String,
    pub detail: String,
    pub items: Vec<(String, String)>,
    pub yes: String,
    pub alt: Option<String>,
    pub destructive: bool,
    pub then: Then,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Editor {
    pub story: Option<Story>,
    pub project: Option<String>,
    pub arrow_from: Option<i64>,
    pub picking: bool,
    pub active: usize,
    pub bad: bool,
    /// Asked to save without a title: said under it, in red, until one is written.
    pub title_missing: bool,
    /// The type and module picked in the editor; empty is none.
    pub kind: String,
    pub module: String,
}

#[derive(Clone, Debug)]
pub(crate) enum Side {
    Editor(Editor),
    Story(i64),
    Epic(i64),
    /// A ticket, by its key.
    Ticket(String),
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Finder {
    /// The column whose epics it is showing, `(path, name)`, or none for the whole of ⌘K.
    pub epics_of: Option<(String, String)>,
    pub at: usize,
}

pub struct BoardView {
    /// The stories whose session stopped halfway (see `set_stopped`).
    stopped: HashSet<i64>,
    pub api: BoardApi,
    pub(crate) client: Client,
    pub(crate) board: Option<Board>,
    stamp: String,
    asking: bool,
    quiet: u32,
    pub(crate) trouble: Option<String>,
    pub(crate) prefs: Prefs,
    /// Columns opened in this visit: within one visit they only ever grow.
    pub(crate) held: HashSet<String>,
    pub(crate) opened: HashSet<i64>,
    open_wait: Option<Task<()>>,
    pub(crate) arrow_hover: Option<i64>,
    pub(crate) arrow_pinned: Option<i64>,
    hide_wait: Option<Task<()>>,
    pub(crate) arrow_menu: Option<(i64, i64, Point<Pixels>)>,
    pub(crate) drag: Option<Drag>,
    pub(crate) geo: Rc<RefCell<Geo>>,
    pub(crate) pointer: Option<Point<Pixels>>,
    pub(crate) button_down: bool,
    last_frame: Option<Instant>,
    pub(crate) meta: bool,
    pub(crate) side: Option<Side>,
    pub(crate) story_view: Option<StoryView>,
    pub(crate) epic_view: Option<EpicView>,
    pub(crate) live: Option<Live>,
    follow: Option<Task<()>>,
    pub(crate) inherited_open: bool,
    pub(crate) ask: Option<Ask>,
    pub(crate) finder: Option<Finder>,
    pub(crate) menu: Option<Menu>,
    pub(crate) epic_dialog: Option<String>,
    pub(crate) toast: Option<String>,
    toast_wait: Option<Task<()>>,
    pub(crate) switching: HashSet<String>,
    globe_wait: Option<(String, Task<()>)>,
    pub(crate) counts: HashMap<i64, Counts>,
    counted_at: Option<Instant>,
    pub(crate) list_drag_over: Option<String>,
    pub(crate) projects: Vec<Project>,
    pub(crate) q_finder: Entity<InputState>,
    pub(crate) q_repo: Entity<InputState>,
    pub(crate) ed_repo: Entity<InputState>,
    pub(crate) ed_title: Entity<InputState>,
    pub(crate) ed_notes: Entity<TextareaState>,
    pub(crate) ed_epic: Entity<InputState>,
    pub(crate) focus: FocusHandle,
    pub(crate) notice: Option<Notice>,
    /// The repository's road as last read, for the Roadmap view.
    pub(crate) road: Option<roadmap::Roadmap>,
    /// The tickets as last read, when, and why they could not be.
    pub(crate) tickets: Option<Vec<tickets::Ticket>>,
    pub(crate) tickets_at: Option<Instant>,
    pub(crate) tickets_trouble: Option<String>,
    pub(crate) ticket_view: Option<tickets::TicketView>,
    pub(crate) ticket_gone: Option<String>,
    pub(crate) road_asking: bool,
    pub(crate) road_trouble: Option<String>,
    /// The brick under the pointer, whose arrows are lit.
    pub(crate) road_hover: Option<i64>,
    pub(crate) road_places: roadmap::Places,
    _subscriptions: Vec<Subscription>,
}

impl BoardView {
    pub fn new(api: BoardApi, window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let input = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let q_finder = input("K42, a word of a title or of the notes, an epic, a repository…", window, cx);
        let q_repo = input("search a repository…", window, cx);
        let ed_repo = input("search a repository…", window, cx);
        let ed_title = input("Fix-Login-Bug", window, cx);
        let ed_epic = input("none — or type a new one", window, cx);
        let ed_notes = cx.new(|cx| {
            let mut t = TextareaState::new(window, cx).placeholder("- what you want to remember about it\n- one per line");
            t.set_rows(6, cx);
            t
        });
        let subscriptions = vec![
            cx.subscribe_in(&q_finder, window, |this: &mut Self, _, e: &InputEvent, window, cx| match e {
                InputEvent::Change => {
                    if let Some(f) = &mut this.finder {
                        f.at = 0;
                    }
                    cx.notify()
                }
                InputEvent::PressEnter { secondary, .. } => {
                    let at = this.finder.as_ref().map(|f| f.at).unwrap_or(0);
                    this.act_finder(at, if *secondary { "open" } else { "terminal" }, window, cx);
                }
                _ => {}
            }),
            cx.subscribe_in(&q_repo, window, |this: &mut Self, _, e: &InputEvent, _, cx| match e {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    if let Some((path, _)) = this.repo_options(cx).into_iter().next() {
                        this.choose_repo(path, cx);
                    }
                }
                _ => {}
            }),
            cx.subscribe_in(&ed_repo, window, |this: &mut Self, _, e: &InputEvent, window, cx| match e {
                InputEvent::Change => {
                    if let Some(Side::Editor(ed)) = &mut this.side {
                        if ed.project.as_ref().is_some_and(|p| this.ed_repo.read(cx).value() != *name_in(&this.projects, p)) {
                            ed.project = None;
                        }
                        ed.picking = true;
                        ed.active = 0;
                        ed.bad = false;
                    }
                    cx.notify()
                }
                InputEvent::PressEnter { .. } => {
                    let hits = this.editor_hits(cx);
                    let at = match &this.side {
                        Some(Side::Editor(ed)) => ed.active,
                        _ => 0,
                    };
                    if let Some(p) = hits.get(at).cloned() {
                        this.choose_project(&p.path, window, cx);
                    }
                }
                InputEvent::Blur => {
                    this.resolve_project(window, cx);
                }
                _ => {}
            }),
            cx.subscribe_in(&ed_title, window, |this: &mut Self, state, e: &InputEvent, window, cx| {
                if let InputEvent::Change = e {
                    if let Some(Side::Editor(ed)) = &mut this.side
                        && std::mem::take(&mut ed.title_missing)
                    {
                        cx.notify();
                    }
                    let now = state.read(cx).value().to_string();
                    let fixed = logic::title_case(&now);
                    if fixed != now {
                        state.update(cx, |s, cx| s.set_value(fixed, window, cx));
                    }
                }
                if let InputEvent::PressEnter { secondary, .. } = e {
                    // ⌘↵ is the button under it, which is not there while the session is open.
                    let alive = matches!(&this.side, Some(Side::Editor(ed)) if ed.story.as_ref().is_some_and(|s| s.session_alive));
                    this.save((*secondary && !alive).then_some("start"), window, cx);
                }
            }),
        ];
        let prefs = Prefs::load();
        let mut this = BoardView {
            stopped: HashSet::new(),
            client: Client { port: api.port },
            api,
            board: None,
            stamp: String::new(),
            asking: false,
            quiet: 0,
            trouble: None,
            prefs,
            held: HashSet::new(),
            opened: HashSet::new(),
            open_wait: None,
            arrow_hover: None,
            arrow_pinned: None,
            hide_wait: None,
            arrow_menu: None,
            drag: None,
            geo: Rc::new(RefCell::new(Geo { drawn_z: 1.0, ..Default::default() })),
            pointer: None,
            button_down: false,
            last_frame: None,
            meta: false,
            side: None,
            story_view: None,
            epic_view: None,
            live: None,
            follow: None,
            inherited_open: false,
            ask: None,
            finder: None,
            menu: None,
            epic_dialog: None,
            toast: None,
            toast_wait: None,
            switching: HashSet::new(),
            globe_wait: None,
            counts: HashMap::new(),
            counted_at: None,
            list_drag_over: None,
            projects: Vec::new(),
            q_finder,
            q_repo,
            ed_repo,
            ed_title,
            ed_notes,
            ed_epic,
            focus: cx.focus_handle(),
            notice: None,
            road: None,
            tickets: None,
            tickets_at: None,
            tickets_trouble: None,
            ticket_view: None,
            ticket_gone: None,
            road_asking: false,
            road_trouble: None,
            road_hover: None,
            road_places: Default::default(),
            _subscriptions: subscriptions,
        };
        this.focus.focus(window, cx);
        this.refresh(cx);
        this.load_projects(cx);
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let pace = this.update(cx, |this, _| if this.quiet >= 5 { 4000 } else { 1000 }).unwrap_or(1000);
                cx.background_executor().timer(Duration::from_millis(pace)).await;
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    /// The board as last read, for whoever hosts the view.
    pub fn board(&self) -> Option<&Board> {
        self.board.as_ref()
    }

    /// Opens ⌘K's finder, for a window that wants to bind the key itself.
    pub fn open_finder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finder_for(None, window, cx);
    }

    /// The window's own line in the top bar, or none.
    pub fn set_notice(&mut self, notice: Option<Notice>, cx: &mut Context<Self>) {
        if self.notice != notice {
            self.notice = notice;
            cx.notify();
        }
    }

    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    /// What ⌘K's finder would list for this query — stories, epics, repositories — best first,
    /// for a window that draws one search of its own over everything.
    pub fn rank(&self, query: &str, limit: usize) -> Vec<logic::Row> {
        let Some(b) = &self.board else { return vec![] };
        let repos: Vec<(String, String)> = if self.backlog() && self.prefs.lane.is_none() {
            b.settled.columns.iter().map(|c| (c.path.clone(), c.name.clone())).collect()
        } else {
            vec![]
        };
        logic::rank(b.stories(), &repos, &b.settled.epics, false, query, limit)
    }

    /// Does what a finder row's button does: `"open"` shows the story or epic in the panel,
    /// `"terminal"` goes to work on it (its session), `"repo"` filters the board to it.
    pub fn act_on(&mut self, found: logic::Found, act: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.finder = None;
        self.focus.focus(window, cx);
        match found {
            logic::Found::Repo(path) => self.choose_repo(path, cx),
            logic::Found::Epic(id, _) => self.open_side_epic(id, cx),
            logic::Found::Story(id) => {
                let Some(s) = self.story(id) else { return };
                if act == "reopen" {
                    // Back on the board, with its terminal.
                    let st = s.clone();
                    self.send(cx, move |c| c.patch_story(st.id, json!({ "completed": false })), move |this, r, cx| match r {
                        Ok(_) => this.open_story(&st, cx),
                        Err(e) => this.failed("Couldn't do it", e, cx),
                    });
                } else if act == "open" || s.done() {
                    self.open_editor(Some(s), None, None, window, cx);
                } else {
                    self.go_to_work(&s, window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Every story's whole name by its key: `K1700` → `K1700-Terminal-UI`, the name its sessions go by;
    /// and every epic's, with no id: an epic is found by its key.
    pub fn story_names(&self) -> HashMap<String, k0_engine::links::StoryRef> {
        self.board
            .as_ref()
            .map(|b| {
                let whole = |key: &str, title: &str| format!("{key}-{}", title.split_whitespace().collect::<Vec<_>>().join("-"));
                let epics = b.settled.epics.iter().filter(|e| !e.key.is_empty()).map(|e| {
                    let epic = k0_engine::links::StoryRef { name: whole(&e.key, &e.title), state: e.state.clone(), status: logic::EPIC, ..Default::default() };
                    (e.key.clone(), epic)
                });
                epics
                    .chain(b.stories().iter().filter(|s| !s.key.is_empty()).map(|s| {
                        let name = whole(&s.key, &s.title);
                        let story = k0_engine::links::StoryRef { name, state: s.state.clone(), status: s.shown().into(), id: s.id, ..Default::default() };
                        (s.key.clone(), story)
                    }))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// How many stories have a session alive somewhere other than these: a terminal, the old k0.
    pub fn live_elsewhere(&self, open: &[String]) -> usize {
        self.board.as_ref().map_or(0, |b| model::live_elsewhere(b.stories(), open))
    }

    /// A story named by its key (`K1700`) taken to work as a click on it would: its tab if it has
    /// one, a new session if not. False when there is something to look at on the board instead: it
    /// does not know the key, it is an epic's and its panel opens, the story is done and its panel opens, or it waits on another and k0
    /// asks first.
    pub fn open_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let found = self.board.as_ref().and_then(|b| b.stories().iter().find(|s| s.key.eq_ignore_ascii_case(key)).cloned());
        let Some(s) = found else {
            let epic = self.board.as_ref().and_then(|b| b.settled.epics.iter().find(|e| e.key.eq_ignore_ascii_case(key)).map(|e| e.id));
            if let Some(id) = epic {
                self.open_side_epic(id, cx);
            }
            return false;
        };
        let asks = s.session_id.is_none() && s.deps.iter().any(|d| d.state != "Done");
        self.act_on(logic::Found::Story(s.id), "terminal", window, cx);
        !s.done() && !asks
    }

    /// Board or List, as the switch on the bar does.
    pub fn set_list(&mut self, list: bool, cx: &mut Context<Self>) {
        self.prefs.list = list;
        self.prefs.roadmap = false;
        self.prefs.tickets = false;
        self.prefs.save();
        cx.notify();
    }

    pub fn is_list(&self) -> bool {
        self.backlog() && self.prefs.list && !self.prefs.roadmap && !self.prefs.tickets
    }

    pub fn zoom(&self) -> f32 {
        self.prefs.view.2
    }

    /// Reads a board from an answer of `/api/board` without asking anybody: the tests, and a
    /// window that has one already.
    pub fn show(&mut self, answer: &Value, cx: &mut Context<Self>) {
        let before = self.board.as_ref().map(|b| b.settled.clone());
        let read = Board::read(answer, before.as_ref());
        self.stamp = read.stamp;
        self.take(read.board, read.same);
        cx.notify();
    }

    pub(crate) fn backlog(&self) -> bool {
        self.board.as_ref().is_some_and(|b| b.settled.backlog)
    }

    pub(crate) fn driving(&self) -> bool {
        self.board.as_ref().is_some_and(|b| b.mode == "driving")
    }

    /// The stories whose session stopped halfway, which only the window that runs them knows.
    pub fn set_stopped(&mut self, stopped: HashSet<i64>, cx: &mut Context<Self>) {
        if self.stopped != stopped {
            self.stopped = stopped;
            self.mark_stopped();
            cx.notify();
        }
    }

    fn mark_stopped(&mut self) {
        for s in self.board.iter_mut().flat_map(|b| &mut b.settled.stories) {
            s.stopped = self.stopped.contains(&s.id);
        }
    }

    fn take(&mut self, board: Board, same: bool) {
        self.quiet = if same { self.quiet + 1 } else { 0 };
        // An epic that is no longer in the answer has been deleted: the way out is taken for you.
        if let Some((key, path)) = &self.prefs.lane
            && board.settled.backlog
            && !board.settled.epics.iter().any(|e| &e.key == key && &e.project_path == path)
        {
            self.prefs.lane = None;
            self.prefs.save();
        }
        // A repository with no column left cannot be filtered to.
        if !self.prefs.repo.is_empty() && !board.settled.columns.iter().any(|c| c.path == self.prefs.repo) {
            self.prefs.repo.clear();
            self.prefs.save();
        }
        self.board = Some(board);
        self.mark_stopped();
        self.trouble = None;
    }

    /// One round of `/api/board?since=`, unless one is already out.
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        // An arrow in the air is held by a note, and a redraw would take that note away.
        if self.asking || self.drag.as_ref().is_some_and(|d| d.live) {
            return;
        }
        self.asking = true;
        let client = self.client.clone();
        let stamp = self.stamp.clone();
        let reading = cx.background_executor().spawn(async move { client.board(&stamp) });
        cx.spawn(async move |this, cx| {
            let answer = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.asking = false;
                match answer {
                    Ok(v) => {
                        let before: Option<Settled> = this.board.as_ref().map(|b| b.settled.clone());
                        let read = Board::read(&v, before.as_ref());
                        this.stamp = read.stamp;
                        let same = read.same;
                        this.take(read.board, same);
                        if this.is_list() {
                            this.ensure_counts(cx);
                        }
                        // Tickets move without the board: a comment, a day gone by.
                        if this.is_tickets() {
                            this.load_tickets(false, cx);
                        }
                        // The road is read again only when the board has moved.
                        if this.is_roadmap() && !same {
                            this.load_roadmap(cx);
                        }
                    }
                    Err(e) => {
                        this.quiet = 0;
                        this.trouble = Some(e.said);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Forget the stamp and ask again: what every write ends with.
    pub fn redraw(&mut self, cx: &mut Context<Self>) {
        self.stamp.clear();
        self.asking = false;
        self.refresh(cx);
        cx.notify();
    }

    fn load_projects(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let reading = cx.background_executor().spawn(async move { client.projects() });
        cx.spawn(async move |this, cx| {
            if let Ok(Value::Array(list)) = reading.await {
                let _ = this.update(cx, |this, cx| {
                    this.projects = list.iter().map(Project::read).collect();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Something sent to k0, and what to do with the answer; the board is asked again after it.
    pub(crate) fn send(
        &mut self,
        cx: &mut Context<Self>,
        call: impl FnOnce(&Client) -> Reply + Send + 'static,
        then: impl FnOnce(&mut Self, Reply, &mut Context<Self>) + 'static,
    ) {
        let client = self.client.clone();
        let going = cx.background_executor().spawn(async move { call(&client) });
        cx.spawn(async move |this, cx| {
            let answer = going.await;
            let _ = this.update(cx, |this, cx| {
                then(this, answer, cx);
                this.redraw(cx);
            });
        })
        .detach();
    }

    pub(crate) fn say(&mut self, text: impl Into<String>, ms: u64, cx: &mut Context<Self>) {
        self.toast = Some(text.into());
        self.toast_wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ms)).await;
            let _ = this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn failed(&mut self, verb: &str, e: Refused, cx: &mut Context<Self>) {
        self.say(format!("{verb}: {}", e.said), 8000, cx);
    }

    pub(crate) fn story(&self, id: i64) -> Option<Story> {
        self.board.as_ref().and_then(|b| b.story(id)).cloned()
    }

    pub(crate) fn edges(&self) -> Vec<Edge> {
        if self.backlog() { logic::edges_from(self.board.as_ref().map(|b| b.stories()).unwrap_or_default()) } else { vec![] }
    }

    pub(crate) fn emit(&mut self, e: BoardEvent, cx: &mut Context<Self>) {
        cx.emit(e);
    }

    // ── Into the work ────────────────────────────────────────────────────

    /// The note's double click and the finder's Terminal: its session if one runs, the
    /// conversation it left if there is one, and a fresh session if there is neither.
    pub(crate) fn go_to_work(&mut self, s: &Story, window: &mut Window, cx: &mut Context<Self>) {
        if s.session_id.is_some() {
            return self.open_story(s, cx);
        }
        self.start_story(s.clone(), window, cx);
    }

    fn open_story(&mut self, s: &Story, cx: &mut Context<Self>) {
        cx.emit(BoardEvent::OpenStory {
            story_id: s.id,
            session_id: s.session_id.clone(),
            project: PathBuf::from(&s.project_path),
        });
    }

    /// Asks first when the story waits on something unfinished; never refuses.
    pub(crate) fn may_start(
        &mut self,
        s: &Story,
        go: impl Fn(&mut BoardView, &mut Window, &mut Context<BoardView>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open: Vec<_> = s.deps.iter().filter(|d| d.state != "Done").collect();
        if open.is_empty() {
            return go(self, window, cx);
        }
        let list: Vec<String> = open.iter().map(|d| format!("{} {}", d.key, d.title)).collect();
        let text = format!(
            "“{}” waits on {}, which {} not done.",
            s.title,
            list.join(", "),
            if open.len() == 1 { "is" } else { "are" }
        );
        self.ask = Some(Ask {
            text,
            detail: String::new(),
            items: vec![],
            yes: "Start anyway".into(),
            alt: None,
            destructive: false,
            then: Rc::new(move |this, _, w, cx| go(this, w, cx)),
        });
        cx.notify();
    }

    pub(crate) fn start_story(&mut self, s: Story, window: &mut Window, cx: &mut Context<Self>) {
        let st = s.clone();
        self.may_start(&s, move |this, _, cx| this.open_story(&st, cx), window, cx);
    }

    /// The suggestion, pressed: Resume picks the conversation up, a command opens a session on it.
    pub(crate) fn next_step(&mut self, s: &Story, window: &mut Window, cx: &mut Context<Self>) {
        let Some(step) = s.next_step.clone() else { return };
        if step.action.as_deref() == Some("resume") {
            return self.open_story(s, cx);
        }
        let Some(command) = step.command else { return };
        if command == "k0-work" {
            let st = s.clone();
            return self.may_start(s, move |this, _, cx| this.run_command(&st, "k0-work", cx), window, cx);
        }
        self.run_command(s, &command, cx);
    }

    pub(crate) fn ultrawork(&mut self, s: &Story, window: &mut Window, cx: &mut Context<Self>) {
        let st = s.clone();
        self.may_start(s, move |this, _, cx| this.run_command(&st, "k0-ultrawork", cx), window, cx);
    }

    pub(crate) fn run_command(&mut self, s: &Story, command: &str, cx: &mut Context<Self>) {
        let line = format!("/{command} {}", s.key).trim().to_string();
        cx.emit(BoardEvent::RunCommand {
            story_id: Some(s.id),
            project: PathBuf::from(&s.project_path),
            command: command.into(),
            line,
        });
    }

    // ── Done, Close, Reopen, Delete ──────────────────────────────────────

    fn waited_for(&self, id: i64, keep: impl Fn(&Story) -> bool) -> Vec<Story> {
        let ids: HashSet<i64> = logic::downstream(id, &self.edges()).into_iter().collect();
        self.board.as_ref().map(|b| b.stories().iter().filter(|s| ids.contains(&s.id) && keep(s)).cloned().collect()).unwrap_or_default()
    }

    fn named(list: &[Story]) -> String {
        list.iter().map(Story::named).collect::<Vec<_>>().join(", ")
    }

    pub(crate) fn set_completed(&mut self, id: i64, completed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        let open = if completed { self.waited_for(id, |s| !s.done()) } else { vec![] };
        if open.is_empty() {
            return self.complete(id, completed, false, cx);
        }
        let n = open.len();
        self.ask = Some(Ask {
            text: format!("This one waits on {}, not done yet. Mark {} Done too?", Self::named(&open), if n == 1 { "it" } else { "them" }),
            detail: String::new(),
            items: vec![],
            yes: format!("Done, all {}", n + 1),
            alt: Some("Only this one".into()),
            destructive: false,
            then: Rc::new(move |this, c, _, cx| this.complete(id, true, c == Choice::Yes, cx)),
        });
        cx.notify();
    }

    fn complete(&mut self, id: i64, completed: bool, all: bool, cx: &mut Context<Self>) {
        self.send(
            cx,
            move |c| c.patch_story(id, json!({ "completed": completed, "downstream": all })),
            move |this, r, cx| match r {
                Ok(v) if all => {
                    let skipped = skipped_of(&v);
                    this.say(logic::group_said("Done:", v["done"].as_array().map_or(0, Vec::len), &skipped), 8000, cx)
                }
                Ok(_) => {}
                // The one refusal the whole feature exists for, said with the decisions it is about.
                Err(e) => this.say(e.told(), 12000, cx),
            },
        );
    }

    pub(crate) fn close_session(&mut self, id: i64, cx: &mut Context<Self>) {
        let open = self.waited_for(id, |s| s.alive());
        if open.is_empty() {
            return self.close(id, false, cx);
        }
        let n = open.len();
        self.ask = Some(Ask {
            text: format!("This one waits on {}, still open. Close {} too?", Self::named(&open), if n == 1 { "it" } else { "them" }),
            detail: String::new(),
            items: vec![],
            yes: format!("Close all {}", n + 1),
            alt: Some("Only this one".into()),
            destructive: false,
            then: Rc::new(move |this, c, _, cx| this.close(id, c == Choice::Yes, cx)),
        });
        cx.notify();
    }

    fn close(&mut self, id: i64, all: bool, cx: &mut Context<Self>) {
        self.say("Closing the terminal…", 10000, cx);
        self.send(
            cx,
            move |c| c.close_story(id, all),
            move |this, r, cx| match r {
                Ok(v) if all => this.say(logic::group_said("Closed", v["done"].as_array().map_or(0, Vec::len), &skipped_of(&v)), 8000, cx),
                Ok(_) => this.say("Closed. Resume picks the conversation up where it was", 4000, cx),
                Err(e) => this.failed("Couldn't do it", e, cx),
            },
        );
    }

    pub(crate) fn remove(&mut self, s: &Story, close_editor: bool, cx: &mut Context<Self>) {
        let id = s.id;
        self.ask = Some(Ask {
            text: format!("Delete “{}”?", s.title),
            detail: String::new(),
            items: vec![],
            yes: "Delete".into(),
            alt: None,
            destructive: true,
            then: Rc::new(move |this, _, _, cx| {
                this.send(
                    cx,
                    move |c| c.delete_story(id),
                    move |this, r, cx| match r {
                        Ok(_) => {
                            if close_editor {
                                this.side = None;
                            }
                        }
                        Err(e) => this.failed("Couldn't delete it", e, cx),
                    },
                )
            }),
        });
        cx.notify();
    }

    pub(crate) fn set_flag(&mut self, s: &Story, cx: &mut Context<Self>) {
        let (id, on) = (s.id, !s.starred);
        self.send(cx, move |c| c.patch_backlog_story(id, json!({ "starred": on })), |this, r, cx| {
            if let Err(e) = r {
                this.failed("Couldn't do it", e, cx)
            }
        });
    }

    pub(crate) fn set_keep(&mut self, s: &Story, cx: &mut Context<Self>) {
        let (id, on) = (s.id, !s.keep_alive);
        self.send(cx, move |c| c.patch_story(id, json!({ "keep_alive": on })), |this, r, cx| {
            if let Err(e) = r {
                this.failed("Couldn't do it", e, cx)
            }
        });
    }

    // ── Columns ──────────────────────────────────────────────────────────

    pub(crate) fn put_away(&mut self, path: &str, cx: &mut Context<Self>) {
        self.prefs.folded.insert(path.into());
        self.held.remove(path);
        self.prefs.save();
        cx.notify();
    }

    pub(crate) fn bring_back(&mut self, path: &str, cx: &mut Context<Self>) {
        self.held.insert(path.into());
        self.prefs.folded.remove(path);
        self.prefs.save();
        cx.notify();
    }

    pub(crate) fn knife(&mut self, path: &str, name: &str, all: bool, cx: &mut Context<Self>) {
        let list: Vec<Story> = logic::closable(self.board.as_ref().map(|b| b.stories()).unwrap_or_default(), path, all)
            .into_iter()
            .cloned()
            .collect();
        if list.is_empty() {
            return;
        }
        let n = list.len() as i64;
        let (path, name) = (path.to_string(), name.to_string());
        self.ask = Some(Ask {
            text: format!("Close {} in {name}?", logic::plural(n, "terminal")),
            detail: if all {
                "Everything that is not working, questions and plans waiting included. The stories stay where they are and Resume picks each one up.".into()
            } else {
                "The ones at your turn. The stories stay where they are and Resume picks each one up.".into()
            },
            items: list.iter().map(|s| (s.key.clone(), s.title.clone())).collect(),
            yes: format!("Close {n}"),
            alt: None,
            destructive: true,
            then: Rc::new(move |this, _, _, cx| {
                let (path, name) = (path.clone(), name.clone());
                this.send(cx, move |c| c.close_terminals(&path, all), move |this, r, cx| match r {
                    Ok(v) => {
                        let done = v["closed"].as_array().map_or(0, Vec::len) as i64;
                        let left: Vec<String> = skipped_of(&v).iter().map(|(k, w)| format!("{k} ({w})")).collect();
                        let tail = if left.is_empty() { String::new() } else { format!(" — left open: {}", left.join(", ")) };
                        let ms = if left.is_empty() { 4000 } else { 8000 };
                        this.say(format!("{} closed in {name}{tail}", logic::plural(done, "terminal")), ms, cx)
                    }
                    Err(e) => this.failed("Couldn't do it", e, cx),
                })
            }),
        });
        cx.notify();
    }

    /// One click switches the globe, two restart it: only stopping waits to see if a second comes.
    pub(crate) fn globe(&mut self, path: &str, up: bool, clicks: usize, cx: &mut Context<Self>) {
        if !up {
            return self.switch_server(path, "start", cx);
        }
        if clicks >= 2 {
            self.globe_wait = None;
            return self.switch_server(path, "restart", cx);
        }
        let p = path.to_string();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let _ = this.update(cx, |this, cx| {
                this.globe_wait = None;
                this.switch_server(&p, "stop", cx)
            });
        });
        self.globe_wait = Some((path.to_string(), task));
    }

    fn switch_server(&mut self, path: &str, action: &'static str, cx: &mut Context<Self>) {
        self.switching.insert(path.into());
        let p = path.to_string();
        self.send(cx, move |c| c.server(&p, action), {
            let p = path.to_string();
            move |this, r, cx| {
                this.switching.remove(&p);
                match r {
                    Ok(s) if s["state"] == "failed" => this.say(
                        s["error"].as_str().unwrap_or("The server did not come up. Hover the globe for the log.").to_string(),
                        8000,
                        cx,
                    ),
                    Ok(_) => {}
                    Err(e) => this.say(e.said, 4000, cx),
                }
            }
        });
    }

    pub(crate) fn set_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        let Some(board) = &mut self.board else { return };
        if board.mode == mode {
            return;
        }
        let before = board.mode.clone();
        board.mode = mode.into();
        board.reason = if mode == "sleep" { "sleep".into() } else { "full".into() };
        let m = mode.to_string();
        self.send(cx, move |c| c.mode(&m), move |this, r, cx| match r {
            Ok(v) => {
                if let Some(b) = &mut this.board {
                    b.mode = v["mode"].as_str().unwrap_or(&b.mode).to_string();
                    b.reason = model::text(&v["reason"]);
                }
                let reason = model::text(&v["reason"]);
                if reason == "no-permission" || reason == "unsupported" {
                    let said = logic::mode_title("", true, &reason);
                    this.say(said, 4000, cx);
                }
            }
            Err(e) => {
                if let Some(b) = &mut this.board {
                    b.mode = before;
                }
                this.say(e.said, 4000, cx)
            }
        });
    }

    // ── Arrows ───────────────────────────────────────────────────────────

    pub(crate) fn arrow(&mut self, from: i64, to: i64, what: Option<&'static str>, cx: &mut Context<Self>) {
        let failed = match what {
            Some("flip") => "Couldn't turn it round",
            Some("remove") => "Couldn't remove it",
            _ => "Couldn't draw the arrow",
        };
        self.send(cx, move |c| c.arrow(from, to, what), move |this, r, cx| {
            if let Err(e) = r {
                this.failed(failed, e, cx)
            }
        });
    }

    /// Every arrow touching a note goes, both ways, at once.
    pub(crate) fn clear_arrows(&mut self, id: i64, cx: &mut Context<Self>) {
        let gone: Vec<Edge> = self.edges().into_iter().filter(|e| e.from == id || e.to == id).collect();
        if gone.is_empty() {
            return;
        }
        self.arrow_menu = None;
        self.arrow_pinned = None;
        self.arrow_hover = None;
        let n = gone.len() as i64;
        self.send(
            cx,
            move |c| {
                let mut failed = None;
                for e in gone {
                    if let Err(err) = c.arrow(e.from, e.to, Some("remove")) {
                        failed = Some(err);
                    }
                }
                failed.map_or(Ok(Value::Null), Err)
            },
            move |this, r, cx| match r {
                Ok(_) => this.say(format!("Took away {}", logic::plural(n, "arrow")), 4000, cx),
                Err(e) => this.say(format!("Couldn't take every arrow away: {}", e.said), 8000, cx),
            },
        );
    }

    pub(crate) fn show_arrows(&mut self, id: i64, cx: &mut Context<Self>) {
        self.hide_wait = None;
        if self.drag.as_ref().is_some_and(|d| d.live) || self.arrow_hover == Some(id) {
            return;
        }
        if self.edges().iter().any(|e| e.from == id || e.to == id) {
            self.arrow_hover = Some(id);
            cx.notify();
        }
    }

    pub(crate) fn hide_arrows_soon(&mut self, cx: &mut Context<Self>) {
        self.hide_wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(320)).await;
            let _ = this.update(cx, |this, cx| {
                if this.arrow_menu.is_none() && !this.near_arrow() {
                    this.arrow_hover = None;
                    cx.notify();
                }
            });
        }));
    }

    /// The arrows of the chain that is showing, with their curves in window pixels.
    pub(crate) fn shown_arrows(&self) -> Vec<(Edge, [(f32, f32); 4])> {
        let Some(shown) = self.arrow_pinned.or(self.arrow_hover) else { return vec![] };
        let edges = self.edges();
        let ids = logic::chain(shown, &edges);
        let geo = self.geo.borrow();
        edges
            .into_iter()
            .filter(|e| ids.contains(&e.from) && ids.contains(&e.to))
            .filter_map(|e| {
                let (a, b) = (geo.notes.get(&e.from)?, geo.notes.get(&e.to)?);
                Some((e, logic::route(rect(a), rect(b))))
            })
            .collect()
    }

    pub(crate) fn arrow_at(&self, p: Point<Pixels>) -> Option<Edge> {
        let p = (f32::from(p.x), f32::from(p.y));
        self.shown_arrows().into_iter().find(|(_, c)| logic::distance(c, p) <= 12.0).map(|(e, _)| e)
    }

    fn near_arrow(&self) -> bool {
        self.pointer.is_some_and(|p| self.arrow_at(p).is_some())
    }

    /// What is under the pointer while an arrow is in the air.
    pub(crate) fn drop_under(&self, p: Point<Pixels>, from: i64) -> Option<logic::Drop> {
        let geo = self.geo.borrow();
        let note = geo.notes.iter().find(|(_, b)| b.contains(&p)).map(|(id, _)| *id);
        let repo = if note.is_none() { geo.repos.iter().find(|(_, b)| b.contains(&p)).map(|(p, _)| p.clone()) } else { None };
        logic::drop_of(note, repo.as_deref(), from)
    }

    pub(crate) fn let_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        if !drag.live {
            // A plain click: the arrows of this note stay up until something else is clicked.
            self.arrow_pinned = if self.arrow_pinned == Some(drag.from) { None } else { Some(drag.from) };
            cx.notify();
            return;
        }
        match self.drop_under(drag.at, drag.from) {
            None => self.redraw(cx),
            Some(logic::Drop::New(path)) => {
                self.arrow_pinned = Some(drag.from);
                self.open_editor(None, Some(path), Some(drag.from), window, cx);
                self.redraw(cx);
            }
            Some(logic::Drop::Link(to)) => {
                self.arrow_pinned = Some(drag.from);
                if logic::hits_loop(drag.from, to, &self.edges()) {
                    self.say("Couldn't draw the arrow: those two would wait on each other for ever", 8000, cx);
                    return self.redraw(cx);
                }
                self.arrow(drag.from, to, None, cx);
            }
        }
    }

    // ── Notes that open ──────────────────────────────────────────────────

    pub(crate) fn hover_note(&mut self, id: i64, column: &str, on: bool, cx: &mut Context<Self>) {
        if !on {
            self.open_wait = None;
            return;
        }
        if self.opened.contains(&id) || self.drag.as_ref().is_some_and(|d| d.live) {
            return;
        }
        let column = column.to_string();
        self.open_wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(140)).await;
            let _ = this.update(cx, |this, cx| {
                if this.drag.as_ref().is_some_and(|d| d.live) {
                    return;
                }
                // Only one column holds open notes: the pointer cannot be in two.
                let stories = this.board.as_ref().map(|b| b.stories().to_vec()).unwrap_or_default();
                this.opened.retain(|o| stories.iter().any(|s| s.id == *o && s.project_path == column));
                this.opened.insert(id);
                cx.notify();
            });
        }));
    }

    /// The pointer has left a column: every note it opened there closes — unless it went onto
    /// one of the arrows, which must stay where the pointer is going.
    pub(crate) fn leave_column(&mut self, cx: &mut Context<Self>) {
        self.open_wait = None;
        if self.near_arrow() || self.arrow_menu.is_some() {
            return;
        }
        if !self.opened.is_empty() {
            self.opened.clear();
            cx.notify();
        }
    }

    // ── The view: pan, zoom, the edges ───────────────────────────────────

    pub(crate) fn clamp(&mut self) {
        let geo = self.geo.borrow();
        let (Some(vp), Some(content)) = (geo.viewport, geo.content) else { return };
        let k = self.prefs.view.2 / geo.drawn_z.max(0.01);
        let (cw, ch) = (f32::from(content.size.width) * k, f32::from(content.size.height) * k);
        let (mx, my) = (cw - f32::from(vp.size.width), ch - f32::from(vp.size.height));
        drop(geo);
        let v = &mut self.prefs.view;
        v.0 = if mx > 0.0 { v.0.clamp(0.0, mx) } else { mx / 2.0 };
        v.1 = if my > 0.0 { v.1.clamp(0.0, my) } else { 0.0 };
    }

    /// Changes scale while holding still the point of the board under `(sx, sy)` in the view.
    pub(crate) fn zoom_to(&mut self, z: f32, sx: f32, sy: f32, cx: &mut Context<Self>) {
        let z = z.clamp(STEPS[0], STEPS[STEPS.len() - 1]);
        let v = &mut self.prefs.view;
        let (bx, by) = ((v.0 + sx) / v.2, (v.1 + sy) / v.2);
        v.2 = z;
        v.0 = bx * z - sx;
        v.1 = by * z - sy;
        self.clamp();
        self.prefs.save();
        cx.notify();
    }

    fn view_size(&self) -> (f32, f32) {
        self.geo.borrow().viewport.map(|b| (f32::from(b.size.width), f32::from(b.size.height))).unwrap_or((1200.0, 800.0))
    }

    pub(crate) fn nudge(&mut self, dir: i32, cx: &mut Context<Self>) {
        let z = self.prefs.view.2;
        let next = match STEPS.iter().position(|s| (s - z).abs() < 1e-4) {
            Some(i) => STEPS[(i as i32 + dir).clamp(0, STEPS.len() as i32 - 1) as usize],
            None if dir > 0 => STEPS.iter().copied().find(|s| *s > z).unwrap_or(2.0),
            None => STEPS.iter().rev().copied().find(|s| *s < z).unwrap_or(0.3),
        };
        let (w, h) = self.view_size();
        self.zoom_to(next, w / 2.0, h / 2.0, cx);
    }

    pub(crate) fn fit(&mut self, cx: &mut Context<Self>) {
        let geo = self.geo.borrow();
        let (Some(vp), Some(content)) = (geo.viewport, geo.content) else { return };
        let (cw, ch) = (f32::from(content.size.width) / geo.drawn_z, f32::from(content.size.height) / geo.drawn_z);
        drop(geo);
        if cw <= 0.0 || ch <= 0.0 {
            return;
        }
        let z = 1f32.min(f32::from(vp.size.width) / cw).min(f32::from(vp.size.height) / ch);
        let (w, h) = self.view_size();
        self.zoom_to(z, w / 2.0, h / 2.0, cx);
    }

    pub(crate) fn pan(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        self.prefs.view.0 += dx;
        self.prefs.view.1 += dy;
        self.clamp();
        cx.notify();
    }

    /// The board slides when the pointer nears an edge, faster the closer it is.
    pub(crate) fn edge_step(&mut self, window: &mut Window) {
        const EDGE: f32 = 96.0;
        const SPEED: f32 = 1200.0;
        let (Some(p), Some(vp)) = (self.pointer, self.geo.borrow().viewport) else {
            self.last_frame = None;
            return;
        };
        let linking = self.drag.as_ref().is_some_and(|d| d.live);
        let still = (self.button_down && !linking)
            || self.is_list()
            || self.ask.is_some()
            || self.finder.is_some()
            || self.epic_dialog.is_some()
            || self.menu.is_some()
            || !vp.contains(&p)
            || self.geo.borrow().zoom_box.is_some_and(|z| z.contains(&p));
        if still {
            self.last_frame = None;
            return;
        }
        let ramp = |d: f32| {
            let t = 1.0 - d / EDGE;
            if t > 0.0 { t * t } else { 0.0 }
        };
        let (x, y) = (f32::from(p.x), f32::from(p.y));
        let (l, t) = (f32::from(vp.origin.x), f32::from(vp.origin.y));
        let (r, b) = (l + f32::from(vp.size.width), t + f32::from(vp.size.height));
        let vx = (ramp(r - x) - ramp(x - l)) * SPEED;
        let vy = (ramp(b - y) - ramp(y - t)) * SPEED;
        if vx == 0.0 && vy == 0.0 {
            self.last_frame = None;
            return;
        }
        let now = Instant::now();
        if let Some(last) = self.last_frame {
            let dt = (now - last).as_secs_f32().min(0.05);
            let before = (self.prefs.view.0, self.prefs.view.1);
            self.prefs.view.0 += vx * dt;
            self.prefs.view.1 += vy * dt;
            self.clamp();
            if before == (self.prefs.view.0, self.prefs.view.1) {
                // A wall: this side is finished.
                self.last_frame = None;
                return;
            }
        }
        self.last_frame = Some(now);
        window.request_animation_frame();
    }

    // ── The epic lane ────────────────────────────────────────────────────

    pub(crate) fn enter_epic(&mut self, key: &str, path: &str, cx: &mut Context<Self>) {
        self.prefs.lane = Some((key.into(), path.into()));
        self.prefs.save();
        cx.notify();
    }

    pub(crate) fn leave_epic(&mut self, cx: &mut Context<Self>) {
        self.prefs.lane = None;
        self.prefs.save();
        cx.notify();
    }

    pub(crate) fn lane_epic(&self) -> Option<model::Epic> {
        let (key, path) = self.prefs.lane.as_ref()?;
        if !self.backlog() {
            return None;
        }
        self.board.as_ref()?.settled.epics.iter().find(|e| &e.key == key && &e.project_path == path).cloned()
    }

    pub(crate) fn choose_repo(&mut self, path: String, cx: &mut Context<Self>) {
        self.prefs.repo = path;
        self.prefs.save();
        self.menu = None;
        if self.is_roadmap() {
            self.load_roadmap(cx);
        }
        self.tickets = None;
        if self.is_tickets() {
            self.load_tickets(true, cx);
        }
        cx.notify();
    }

    pub(crate) fn repo_options(&self, cx: &App) -> Vec<(String, String)> {
        let mut all = vec![(String::new(), "All repositories".to_string())];
        if let Some(b) = &self.board {
            all.extend(b.settled.columns.iter().map(|c| (c.path.clone(), c.name.clone())));
        }
        logic::fuzzy(&all, &self.q_repo.read(cx).value(), |(_, n)| n.clone())
    }

    /// The stories in scope: the lane and the two menus, applied once for both views. The repository
    /// picked in Roadmap or Tickets is theirs: Board and List always have them all.
    pub(crate) fn pool(&self) -> (Vec<Story>, Vec<Story>) {
        let Some(b) = &self.board else { return (vec![], vec![]) };
        let lane = self.lane_epic();
        let pool: Vec<Story> = b
            .stories()
            .iter()
            .filter(|s| {
                lane.as_ref().is_none_or(|e| s.epic_key.as_deref() == Some(&e.key) && s.project_path == e.project_path)
            })
            .cloned()
            .collect();
        let labels = b.settled.backlog;
        let visible = pool
            .iter()
            .filter(|s| {
                !self.prefs.hidden.contains(&s.status)
                    && (!labels || logic::labels_pass(s, &self.prefs.hidden_types, self.prefs.module.as_deref()))
            })
            .cloned()
            .collect();
        (pool, visible)
    }

    /// A line of the types' menu: off hides the stories of that type, `""` those with none.
    pub(crate) fn toggle_type(&mut self, kind: &str, cx: &mut Context<Self>) {
        if !self.prefs.hidden_types.remove(kind) {
            self.prefs.hidden_types.insert(kind.into());
        }
        self.prefs.save();
        cx.notify();
    }

    pub(crate) fn choose_module(&mut self, module: Option<String>, cx: &mut Context<Self>) {
        self.prefs.module = module;
        self.prefs.save();
        self.menu = None;
        cx.notify();
    }

    pub(crate) fn toggle_filter(&mut self, status: &str, cx: &mut Context<Self>) {
        if !self.prefs.hidden.remove(status) {
            self.prefs.hidden.insert(status.into());
        }
        self.prefs.save();
        cx.notify();
    }

    // ── The editor ───────────────────────────────────────────────────────

    pub(crate) fn open_editor(
        &mut self,
        story: Option<Story>,
        preset: Option<String>,
        arrow_from: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = story.as_ref().map(|s| s.project_path.clone()).or(preset);
        let name = project.as_ref().map(|p| self.name_of(p)).unwrap_or_default();
        let title = story.as_ref().map(|s| s.title.clone()).unwrap_or_default();
        let notes = story.as_ref().map(|s| s.description.clone()).unwrap_or_default();
        let epic = story.as_ref().and_then(|s| s.epic_title.clone()).unwrap_or_default();
        self.ed_repo.update(cx, |s, cx| s.set_value(name, window, cx));
        self.ed_title.update(cx, |s, cx| s.set_value(title, window, cx));
        self.ed_notes.update(cx, |s, cx| s.set_value(notes, window, cx));
        self.ed_epic.update(cx, |s, cx| s.set_value(epic, window, cx));
        let focus_title = project.is_some();
        let kind = story.as_ref().map(|s| s.kind.clone()).unwrap_or_default();
        let module = story.as_ref().map(|s| s.module.clone()).unwrap_or_default();
        self.side = Some(Side::Editor(Editor {
            arrow_from: if story.is_some() { None } else { arrow_from },
            kind,
            module,
            story,
            project,
            picking: false,
            active: 0,
            bad: false,
            title_missing: false,
        }));
        if focus_title {
            self.ed_title.update(cx, |s, cx| s.focus(window, cx));
        } else {
            self.ed_repo.update(cx, |s, cx| s.focus(window, cx));
        }
        self.load_projects(cx);
        cx.notify();
    }

    pub(crate) fn name_of(&self, path: &str) -> String {
        if let Some(p) = self.projects.iter().find(|p| p.path == path) {
            return p.name.clone();
        }
        self.board.as_ref().map(|b| b.name_of(path)).unwrap_or_else(|| path.rsplit(|c: char| c == '/' || cfg!(windows) && c == '\\').next().unwrap_or(path).into())
    }

    pub(crate) fn editor_hits(&self, cx: &App) -> Vec<Project> {
        let Some(Side::Editor(ed)) = &self.side else { return vec![] };
        let q = if ed.project.is_some() { String::new() } else { self.ed_repo.read(cx).value().trim().to_lowercase() };
        let mut list = self.projects.clone();
        if list.is_empty()
            && let Some(b) = &self.board
        {
            list = b.settled.projects.clone();
            for c in &b.settled.columns {
                if !list.iter().any(|p| p.path == c.path) {
                    list.push(Project { path: c.path.clone(), name: c.name.clone(), ..Default::default() });
                }
            }
        }
        list.into_iter().filter(|p| p.name.to_lowercase().contains(&q)).take(40).collect()
    }

    pub(crate) fn choose_project(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name_of(path);
        if let Some(Side::Editor(ed)) = &mut self.side {
            ed.project = Some(path.into());
            ed.picking = false;
            ed.bad = false;
        }
        self.ed_repo.update(cx, |s, cx| s.set_value(name, window, cx));
        self.ed_title.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// On leaving the field: a real repository, or nothing.
    fn resolve_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Side::Editor(ed)) = &self.side else { return };
        if let Some(p) = ed.project.clone() {
            let name = self.name_of(&p);
            self.ed_repo.update(cx, |s, cx| s.set_value(name, window, cx));
            return;
        }
        let q = self.ed_repo.read(cx).value().trim().to_lowercase();
        let all = self.editor_hits(cx);
        let exact = all.iter().find(|p| p.name.to_lowercase() == q).cloned();
        let found: Vec<Project> = all.into_iter().filter(|p| !q.is_empty() && p.name.to_lowercase().contains(&q)).collect();
        if let Some(p) = exact.or_else(|| (found.len() == 1).then(|| found[0].clone())) {
            if let Some(Side::Editor(ed)) = &mut self.side {
                ed.project = Some(p.path.clone());
                ed.picking = false;
            }
            let name = p.name.clone();
            self.ed_repo.update(cx, |s, cx| s.set_value(name, window, cx));
        }
        cx.notify();
    }

    /// The module the editor stands on, in the repository it stands on: one picked for another
    /// repository does not count here. The story's own stays in its own repository, even when the
    /// project has dropped it.
    pub(crate) fn editor_module(&self, ed: &Editor) -> String {
        let Some(path) = &ed.project else { return String::new() };
        let own = ed.story.as_ref().is_some_and(|s| s.project_path == *path && s.module == ed.module);
        let listed = self.board.as_ref().is_some_and(|b| b.settled.modules_for(path).contains(&ed.module));
        if own || listed { ed.module.clone() } else { String::new() }
    }

    /// The type the editor stands on, by the same rule: a project's own does not follow a story into
    /// a repository that lacks it.
    pub(crate) fn editor_kind(&self, ed: &Editor) -> String {
        let Some(path) = &ed.project else { return ed.kind.clone() };
        let own = ed.story.as_ref().is_some_and(|s| s.project_path == *path && s.kind == ed.kind);
        let listed = self.board.as_ref().is_none_or(|b| b.settled.types_for(path).contains(&ed.kind));
        if own || listed { ed.kind.clone() } else { String::new() }
    }

    /// Saves the story; `then` is Quick Start or Discuss, which go once it is written.
    pub(crate) fn save(&mut self, then: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Side::Editor(ed)) = self.side.clone() else { return };
        let title = logic::title_case(&self.ed_title.read(cx).value()).trim_end_matches('-').to_string();
        let Some(project) = ed.project.clone() else {
            if let Some(Side::Editor(e)) = &mut self.side {
                e.bad = true;
            }
            self.ed_repo.update(cx, |s, cx| s.focus(window, cx));
            return self.say("Pick a repository from the list", 4000, cx);
        };
        if title.is_empty() {
            self.ed_title.update(cx, |s, cx| s.focus(window, cx));
            if let Some(Side::Editor(e)) = &mut self.side {
                e.title_missing = true;
            }
            return cx.notify();
        }
        let mut payload = json!({ "title": title, "project_path": project });
        if ed.story.is_some() {
            payload["description"] = json!(logic::bulleted(&self.ed_notes.read(cx).value()));
        }
        let typed_epic = self.ed_epic.read(cx).value().trim().to_string();
        let before_epic = ed.story.as_ref().and_then(|s| s.epic_title.clone()).unwrap_or_default();
        let backlog = self.backlog();
        let epics: Vec<model::Epic> = self.board.as_ref().map(|b| b.settled.epics.clone()).unwrap_or_default();
        let editing = ed.story.as_ref().map(|s| s.id);
        let arrow_from = ed.arrow_from;
        let had_session = ed.story.as_ref().and_then(|s| s.session_id.clone());
        // Only what changed is sent: a module its project has since dropped stays as it was.
        let mut labels = serde_json::Map::new();
        let kind = self.editor_kind(&ed);
        if backlog && kind != ed.story.as_ref().map(|s| s.kind.clone()).unwrap_or_default() {
            labels.insert("type".into(), json!(kind));
        }
        let module = self.editor_module(&ed);
        if backlog && module != ed.story.as_ref().map(|s| s.module.clone()).unwrap_or_default() {
            labels.insert("module".into(), json!(module));
        }
        let proj = project.clone();
        self.send(
            cx,
            move |c| {
                let saved = match editing {
                    Some(id) => c.patch_story(id, payload)?,
                    None => c.create_story(payload["title"].as_str().unwrap_or_default(), &proj)?,
                };
                let id = model::num(&saved["id"]);
                let mut note = None;
                // The epic goes through the backlog's own door, after the story is safe.
                if backlog && typed_epic != before_epic {
                    let key = if typed_epic.is_empty() {
                        Ok(None)
                    } else {
                        let q = typed_epic.to_lowercase();
                        match epics.iter().find(|e| {
                            e.project_path == proj && (e.title.to_lowercase() == q || e.key.to_lowercase() == q)
                        }) {
                            Some(e) => Ok(Some(e.key.clone())),
                            None => c.create_epic(&proj, &typed_epic).map(|m| Some(model::text(&m["key"]))),
                        }
                    };
                    match key.and_then(|k| c.patch_backlog_story(id, json!({ "epic_key": k }))) {
                        Ok(_) => {}
                        Err(e) => note = Some(format!("The story is saved, but: {}", e.said)),
                    }
                }
                if !labels.is_empty()
                    && let Err(e) = c.patch_backlog_story(id, serde_json::Value::Object(labels))
                {
                    note = Some(format!("The story is saved, but: {}", e.said));
                }
                if editing.is_none()
                    && let Some(from) = arrow_from
                    && let Err(e) = c.arrow(from, id, None)
                {
                    note = Some(format!("Couldn't draw the arrow: {}", e.said));
                }
                Ok(json!({ "story": saved, "note": note }))
            },
            move |this, r, cx| match r {
                Ok(v) => {
                    this.side = None;
                    if let Some(note) = v["note"].as_str() {
                        this.say(note.to_string(), 8000, cx);
                    }
                    let saved = Story::read(&v["story"]);
                    let saved = Story { project_path: project.clone(), session_id: had_session.clone(), ..saved };
                    match then {
                        Some("start") => this.open_story(&saved, cx),
                        Some("discuss") => this.run_command(&saved, "k0-discuss", cx),
                        _ => {}
                    }
                }
                Err(e) => this.say(e.said, 4000, cx),
            },
        );
    }

    // ── The panel beside: a story or an epic, followed live ──────────────

    pub(crate) fn open_side_story(&mut self, id: i64, cx: &mut Context<Self>) {
        if matches!(self.side, Some(Side::Story(o)) if o == id) {
            return self.shut_side(cx);
        }
        self.open_side(Side::Story(id), cx);
    }

    pub(crate) fn open_side_epic(&mut self, id: i64, cx: &mut Context<Self>) {
        self.open_side(Side::Epic(id), cx);
    }

    pub(crate) fn open_side(&mut self, side: Side, cx: &mut Context<Self>) {
        self.side = Some(side);
        self.story_view = None;
        self.epic_view = None;
        self.ticket_view = None;
        self.ticket_gone = None;
        self.live = None;
        self.reread(cx);
        self.follow_live(cx);
        cx.notify();
    }

    pub(crate) fn shut_side(&mut self, cx: &mut Context<Self>) {
        self.side = None;
        self.story_view = None;
        self.epic_view = None;
        self.ticket_view = None;
        self.ticket_gone = None;
        self.live = None;
        self.follow = None;
        cx.notify();
    }

    fn reread(&mut self, cx: &mut Context<Self>) {
        let side = self.side.clone();
        let client = self.client.clone();
        let reading = cx.background_executor().spawn(async move {
            match side {
                Some(Side::Story(id)) => client.story_view(id),
                Some(Side::Epic(id)) => client.epic_view(id),
                Some(Side::Ticket(key)) => client.ticket(&key),
                _ => Ok(Value::Null),
            }
        });
        cx.spawn(async move |this, cx| {
            let answer = reading.await;
            let _ = this.update(cx, |this, cx| {
                let v = match answer {
                    Ok(v) => v,
                    Err(e) => {
                        if matches!(this.side, Some(Side::Ticket(_))) && this.ticket_view.is_none() {
                            this.ticket_gone = Some(e.said);
                            cx.notify();
                        }
                        return;
                    }
                };
                match &this.side {
                    Some(Side::Story(id)) => {
                        let id = *id;
                        if let Some(view) = StoryView::read(&v).filter(|s| s.story.id == id) {
                            this.counts.insert(id, view.counts.clone());
                            this.story_view = Some(view);
                        }
                    }
                    Some(Side::Epic(id)) => {
                        if let Some(view) = EpicView::read(&v).filter(|e| e.epic.id == *id) {
                            this.epic_view = Some(view);
                        }
                    }
                    Some(Side::Ticket(key)) => {
                        if let Some(view) = tickets::TicketView::read(&v).filter(|t| t.ticket.key == *key) {
                            this.ticket_view = Some(view);
                        }
                    }
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Once a second, the cheap line; the whole thing again when it moved, or every five.
    fn follow_live(&mut self, cx: &mut Context<Self>) {
        self.follow = Some(cx.spawn(async move |this, cx| {
            let mut ticks = 0u32;
            let mut beat: Option<Live> = None;
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok((side, client)) = this.update(cx, |this, _| (this.side.clone(), this.client.clone())) else { break };
                // A ticket has no cheaper line of its own: it is read whole, every five seconds.
                if matches!(side, Some(Side::Ticket(_))) {
                    ticks += 1;
                    if ticks.is_multiple_of(5) && this.update(cx, |this, cx| this.reread(cx)).is_err() {
                        break;
                    }
                    continue;
                }
                let side_for_call = side.clone();
                let live = cx
                    .background_executor()
                    .spawn(async move {
                        match side_for_call {
                            Some(Side::Story(id)) => client.story_live(id),
                            Some(Side::Epic(id)) => client.epic_live(id),
                            _ => Ok(Value::Null),
                        }
                    })
                    .await;
                let Some(now) = live.ok().as_ref().and_then(Live::read) else { continue };
                ticks += 1;
                let moved = beat.as_ref() != Some(&now);
                beat = Some(now.clone());
                let gone = this
                    .update(cx, |this, cx| {
                        if this.side.as_ref().map(|s| format!("{s:?}")) != side.as_ref().map(|s| format!("{s:?}")) {
                            return true;
                        }
                        this.live = Some(now);
                        if moved || ticks.is_multiple_of(5) {
                            this.reread(cx);
                        }
                        cx.notify();
                        false
                    })
                    .unwrap_or(true);
                if gone {
                    break;
                }
            }
        }));
    }

    pub(crate) fn tick_check(&mut self, id: i64, pass: bool, cx: &mut Context<Self>) {
        self.send(cx, move |c| c.tick(id, pass), |this, r, cx| match r {
            Ok(_) => this.reread(cx),
            Err(e) => this.failed("Couldn't do it", e, cx),
        });
    }

    /// The counted facts of the list's rows, from the backlog's own listing, every half minute.
    pub(crate) fn ensure_counts(&mut self, cx: &mut Context<Self>) {
        if self.counted_at.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
            return;
        }
        self.counted_at = Some(Instant::now());
        let paths: Vec<String> = {
            let mut p: Vec<String> = self.pool().0.iter().map(|s| s.project_path.clone()).collect();
            p.sort();
            p.dedup();
            p
        };
        if paths.is_empty() {
            return;
        }
        let client = self.client.clone();
        let reading = cx.background_executor().spawn(async move {
            paths.iter().filter_map(|p| client.listing(p).ok()).collect::<Vec<Value>>()
        });
        cx.spawn(async move |this, cx| {
            let answers = reading.await;
            let _ = this.update(cx, |this, cx| {
                for a in answers {
                    for s in a["stories"].as_array().into_iter().flatten() {
                        this.counts.insert(model::num(&s["id"]), Counts::read(s));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A story dropped in the list: put at `at` in the group of `to_epic`.
    pub(crate) fn drop_in_list(&mut self, id: i64, to_epic: String, at: usize, cx: &mut Context<Self>) {
        let Some(b) = &self.board else { return };
        let Some(story) = b.story(id).cloned() else { return };
        let parents: HashMap<i64, Option<i64>> = b.stories().iter().map(|s| (s.id, s.parent_story_id)).collect();
        let group: Vec<(i64, i64)> = b
            .stories()
            .iter()
            .filter(|s| {
                s.project_path == story.project_path
                    && s.epic_key.clone().unwrap_or_default() == to_epic
                    && logic::depth(s, &parents) == 0
            })
            .map(|s| (s.id, s.sort_hint))
            .collect();
        let writes = logic::reorder(&group, id, story.epic_key.as_deref(), &to_epic, at);
        if writes.is_empty() {
            return;
        }
        self.send(
            cx,
            move |c| {
                for (id, sort, epic) in writes {
                    let mut body = json!({});
                    if let Some(sort) = sort {
                        body["sort_hint"] = json!(sort);
                    }
                    if let Some(epic) = epic {
                        body["epic_key"] = json!(epic);
                    }
                    c.patch_backlog_story(id, body)?;
                }
                Ok(Value::Null)
            },
            |this, r, cx| {
                if let Err(e) = r {
                    this.failed("Couldn't move it", e, cx)
                }
            },
        );
    }

    // ── New epic, and the commands an epic can run ───────────────────────

    pub(crate) fn start_epic(&mut self, path: String, cx: &mut Context<Self>) {
        self.epic_dialog = None;
        cx.emit(BoardEvent::RunCommand {
            story_id: None,
            project: PathBuf::from(path),
            command: "k0-epic".into(),
            line: "/k0-epic".into(),
        });
        cx.notify();
    }

    pub(crate) fn epic_command(&mut self, epic: &model::Epic, command: &str, cx: &mut Context<Self>) {
        cx.emit(BoardEvent::RunCommand {
            story_id: None,
            project: PathBuf::from(&epic.project_path),
            command: command.into(),
            line: format!("/{command} {}", epic.key),
        });
    }

    // ── ⌘K ───────────────────────────────────────────────────────────────

    pub(crate) fn finder_for(&mut self, column: Option<(String, String)>, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.is_none() {
            return;
        }
        let placeholder = match &column {
            Some((_, name)) => format!("An epic of {name}…"),
            None => format!(
                "K42, a word of a title or of the notes, {}a repository…",
                if self.backlog() { "an epic, " } else { "" }
            ),
        };
        self.q_finder.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.set_placeholder(placeholder, window, cx);
            s.focus(window, cx);
        });
        self.finder = Some(Finder { epics_of: column, at: 0 });
        cx.notify();
    }

    pub(crate) fn finder_rows(&self, cx: &App) -> Vec<logic::Row> {
        let (Some(b), Some(f)) = (&self.board, &self.finder) else { return vec![] };
        let q = self.q_finder.read(cx).value().to_string();
        match &f.epics_of {
            Some((path, _)) => {
                let epics: Vec<model::Epic> = b.settled.epics.iter().filter(|e| &e.project_path == path).cloned().collect();
                logic::rank(b.stories(), &[], &epics, true, &q, 50)
            }
            None => {
                let repos: Vec<(String, String)> = if self.backlog() && self.prefs.lane.is_none() {
                    b.settled.columns.iter().map(|c| (c.path.clone(), c.name.clone())).collect()
                } else {
                    vec![]
                };
                logic::rank(b.stories(), &repos, &b.settled.epics, false, &q, 50)
            }
        }
    }

    pub(crate) fn act_finder(&mut self, i: usize, act: &str, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.finder_rows(cx);
        let Some(row) = rows.get(i).cloned() else { return };
        self.act_on(row.found, act, window, cx);
    }

    /// Esc: the innermost thing open goes, one at a time.
    pub(crate) fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ask.is_some() {
            self.ask = None;
        } else if self.finder.is_some() {
            self.finder = None;
            self.focus.focus(window, cx);
        } else if let Some(Side::Editor(ed)) = &mut self.side
            && ed.picking
        {
            ed.picking = false;
        } else if self.drag.is_some() {
            self.drag = None;
        } else if self.arrow_menu.is_some() || self.arrow_pinned.is_some() {
            self.arrow_menu = None;
            self.arrow_pinned = None;
        } else if self.menu.is_some() || self.epic_dialog.is_some() {
            self.menu = None;
            self.epic_dialog = None;
        } else if self.side.is_some() {
            self.shut_side(cx);
        }
        cx.notify();
    }
}

pub(crate) fn rect(b: &Bounds<Pixels>) -> logic::Rect {
    logic::Rect {
        x: f32::from(b.origin.x),
        y: f32::from(b.origin.y),
        w: f32::from(b.size.width),
        h: f32::from(b.size.height),
    }
}

fn skipped_of(v: &Value) -> Vec<(String, String)> {
    v["skipped"]
        .as_array()
        .map(|a| a.iter().map(|s| (model::text(&s["key"]), model::text(&s["why"]))).collect())
        .unwrap_or_default()
}

fn name_in<'a>(projects: &'a [Project], path: &'a str) -> &'a str {
    projects.iter().find(|p| p.path == path).map(|p| p.name.as_str()).unwrap_or(path)
}

impl EventEmitter<BoardEvent> for BoardView {}

impl Focusable for BoardView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

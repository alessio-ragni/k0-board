//! The one window: the board on tab ⌘0, the sessions on the tabs after it, the search over
//! them on ⌘K and the settings on ⌘,. Nothing opens a second window.

use std::collections::HashMap;
use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use k0_board_view::{BoardApi, BoardEvent, BoardView, Notice};
use k0_engine::board::{Board, Story};
use k0_engine::conversation::{Conversation, Phase};
use k0_engine::history;
use k0_engine::launch::{Launch, claude_home, find_claude};
use k0_engine::wire::Mode;

use crate::launcher::{Launcher, LauncherEvent};
use crate::look;
use crate::pages::{Kind, PageEvent, PageView};
use crate::serving::{self, ServerRole};
use crate::memory::Remembered;
use crate::session_view::{SessionEvent, SessionView};
use crate::settings::{self, ThemeChoice};
use crate::viewer::Viewer;

actions!(
    k0_desk,
    [
        ShowBoard, Tab1, Tab2, Tab3, Tab4, Tab5, Tab6, Tab7, Tab8, Tab9, Search, OpenSettings, Bigger, Smaller, ToggleFiles,
        VerifyStory, DoneStory, NextMode, Back, Forward, DiscussStory, PlanStory, WorkStory, EveryMode, Quit, CheckForUpdates, RestartToUpdate, AboutK0,
        ShowChangelog, ShowUsage, ReportProblem,
        UltraworkStory, UatStory
    ]
);

/// Every key of the window, as Settings lists them: the key after ⌘ (Ctrl on Windows), and what it
/// does. The same strings are bound in [`bind`]; a test keeps the two together.
pub const SHORTCUTS: [(&str, &str); 22] = [
    ("0", "The board"),
    ("1", "The first tab with a star (2 … 9 for the next ones)"),
    ("alt-left", "Back, to where you were"),
    ("alt-right", "Forward again"),
    ("k", "Search"),
    (",", "Settings"),
    ("f", "Show or hide the side panel"),
    ("enter", "Send; in the title of a new story, Quick Start"),
    ("m", "Mode: Plan and Don't ask, back and forth (from the others, Plan)"),
    ("shift-m", "Mode: every one in turn, Ask and Edits allowed too"),
    ("shift-s", "Discuss: talk the story through first, when it is still vague (k0 action)"),
    ("shift-p", "Plan: ask what is missing and plan the story (k0 action)"),
    ("shift-w", "Work: do what the plan says (k0 action)"),
    ("shift-u", "Ultrawork: the work led by this session and done by agents (k0 action)"),
    ("shift-t", "UAT: try the product for real, step by step (k0 action)"),
    ("shift-v", "Verify: check the story against its decisions (k0 action)"),
    ("shift-d", "Done: close the story (k0 action)"),
    ("=", "Bigger text"),
    ("-", "Smaller text"),
    ("v", "Paste — pictures and files too"),
    ("c", "Copy — bold, lists and links too"),
    ("z", "Undo"),
];

/// What a click does in a conversation, listed in Settings under the keys.
pub const CLICKS: [(&str, &str); 6] = [
    ("Double click", "On the tab of a session: its name can be changed. Enter keeps it, Esc does not"),
    ("Double click", "On a picture in the box: it opens to be drawn on, with numbers and notes"),
    ("Click", "On the number or the bullet of a line Claude wrote: the line is quoted in the box, ready for your comment"),
    ("Click", "On a command Claude wrote (/k0-verify K42): put in the box, ready to send"),
    ("⌘-click", "On a command: sent at once"),
    ("Click", "On a story named in the conversation: its tab, or a session on it"),
];

/// A key as the person reads it: ⌘⇧D on a Mac, Ctrl+Shift+D on Windows.
pub fn shown_key(key: &str) -> String {
    let mac = cfg!(target_os = "macos");
    let (held, rest) = if let Some(rest) = key.strip_prefix("shift-") {
        (if mac { "⇧" } else { "Shift+" }, rest)
    } else if let Some(rest) = key.strip_prefix("alt-") {
        (if mac { "⌥" } else { "Alt+" }, rest)
    } else {
        ("", key)
    };
    let name = match rest {
        "enter" => if mac { "↵".to_string() } else { "Enter".to_string() },
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "-" => "−".to_string(),
        other => other.to_uppercase(),
    };
    format!("{}{held}{name}", if mac { "⌘" } else { "Ctrl+" })
}

/// Where a tab goes by its colour: the strong red of one that stopped halfway, then red (a question
/// for the person), orange (a plan or a permission), yellow (their turn), blue (Claude at work),
/// white (a session on no story, asleep), and those of stories over or put aside. Of one colour,
/// those awake go before those asleep.
pub fn rank(status: &str, asleep: bool) -> u8 {
    let colour = match status {
        "STOPPED" => 0,
        "ASK" => 1,
        "PLANNED" => 2,
        "IDLE" => 3,
        "WORKING" | "PLANNING" => 4,
        "BACKLOG" => 5,
        _ => 6,
    };
    colour * 2 + u8::from(asleep)
}

/// From here on a tab does not go by when it started waiting: past the reds and the orange.
const CALM: u8 = 6;

/// What the colour of a session says: where it stands while its Claude is there, and asleep what the
/// note of its story says. One on no story is white.
pub fn status_of(talk: &k0_engine::conversation::Conversation, story: Option<i64>, cx: &App) -> &'static str {
    let stand = look::Stand::of(talk);
    let note = || {
        let names = cx.try_global::<StoryNames>()?;
        names.0.values().find(|s| Some(s.id) == story).map(|s| s.status).filter(|s| !s.is_empty())
    };
    story.filter(|_| stand == look::Stand::Off).and_then(|_| note()).unwrap_or(look::status(stand))
}

/// The colour a story has wherever it is named: its note's, or what its state says when the board
/// does not have it.
pub fn story_status(id: i64, state: &str, cx: &App) -> &'static str {
    story_by_id(id, cx).map(|s| s.status).filter(|s| !s.is_empty()).unwrap_or(k0_board_view::logic::status_of_state(state))
}

/// The dots of the stories' names in the colours of the theme in force.
pub fn paint_dots(cx: &mut App) {
    let Some(names) = cx.try_global::<StoryNames>().map(|n| n.0.clone()) else { return };
    let painted = in_colour(names.clone(), cx);
    if painted != names {
        cx.set_global(StoryNames(painted));
    }
}

fn in_colour(mut names: HashMap<String, k0_engine::links::StoryRef>, cx: &App) -> HashMap<String, k0_engine::links::StoryRef> {
    for (key, story) in names.iter_mut() {
        (story.colour, story.ring) = match story.status {
            k0_board_view::logic::EPIC => (look::hex(look::epic(key, cx)), false),
            status => look::written_dot(status, cx),
        };
    }
    names
}

/// The tabs in the order they are shown: by colour (see [`rank`]); the red and the orange ones in the order they
/// stopped or started waiting, every other colour in the order its tabs were opened. A tab moves only when
/// its colour changes. `all` is in opening order: (key, rank, waiting since).
pub fn order<K: Copy>(all: &[(K, u8, u64)]) -> Vec<K> {
    let mut sorted: Vec<(usize, &(K, u8, u64))> = all.iter().enumerate().collect();
    sorted.sort_by_key(|(opened, (_, rank, since))| (*rank, if *rank < CALM { *since } else { 0 }, *opened));
    sorted.into_iter().map(|(_, (k, _, _))| *k).collect()
}

/// Every story's whole name by its key, `K1700` → `K1700-Terminal-UI`, kept where any view can
/// read it without asking the window, which may be busy.
#[derive(Default)]
pub struct StoryNames(pub HashMap<String, k0_engine::links::StoryRef>);

impl Global for StoryNames {}

/// The board's arrows by the story that waits: `id → ids it waits on`. What puts a session under
/// another (see [`crate::linked`]).
#[derive(Default, PartialEq)]
pub struct Arrows(pub HashMap<i64, Vec<i64>>);

impl Global for Arrows {}

/// One session in the row under a root's bar.
#[derive(Clone, PartialEq)]
pub struct Member {
    pub id: EntityId,
    pub name: String,
    pub status: &'static str,
    pub root: bool,
    pub story: bool,
}

/// The row under the bar of the session in front, when it belongs to a family: the root first,
/// then its linked sessions. Written by the window as it draws, read by the session in front.
#[derive(Default, Clone, PartialEq)]
pub struct Row {
    pub front: Option<EntityId>,
    pub members: Vec<Member>,
}

impl Global for Row {}

/// The whole name of a story, by its key.
pub fn story_name(key: &str, cx: &App) -> Option<k0_engine::links::StoryRef> {
    cx.try_global::<StoryNames>().and_then(|n| n.0.get(key).cloned())
}

/// Every command a session here has said it knows (the skills among them): what may be clicked
/// in a conversation.
#[derive(Default)]
pub struct KnownCommands(pub std::collections::HashSet<String>);

impl Global for KnownCommands {}

pub fn learn_commands(names: impl Iterator<Item = String>, cx: &mut App) {
    let mut known = cx.try_global::<KnownCommands>().map(|k| k.0.clone()).unwrap_or_default();
    let before = known.len();
    known.extend(names);
    if known.len() != before || cx.try_global::<KnownCommands>().is_none() {
        cx.set_global(KnownCommands(known));
    }
}

pub fn known_command(name: &str, cx: &App) -> bool {
    k0_engine::commands::own().iter().any(|c| c.name == name)
        || cx.try_global::<KnownCommands>().is_some_and(|k| k.0.contains(name))
}

/// A command clicked in a conversation, for the session on screen.
pub fn command_clicked(command: String, send: bool, cx: &mut App) {
    on_session(cx, move |s, w, cx| s.command_clicked(&command, send, w, cx));
}

/// A file of the repository clicked in a conversation: read beside it, in the session on screen.
pub fn file_clicked(path: PathBuf, cx: &mut App) {
    on_session(cx, move |s, _, cx| s.open_file(path, cx));
}

/// The marker of a line of a list clicked in a conversation, for the session on screen.
pub fn line_clicked(quote: String, cx: &mut App) {
    on_session(cx, move |s, w, cx| s.quote_line(&quote, w, cx));
}

/// The k0 menu, as things stand: About, the update (looked for, or ready to restart into),
/// Settings, the pages looked at now and then, Quit. Set again whenever the update changes, so the menu says what is waiting.
pub fn set_menus(cx: &mut App) {
    let mut items = vec![MenuItem::action("About k0", AboutK0), MenuItem::separator()];
    // k0 Dev is updated by hand: it has nothing to look for.
    if !crate::dev() {
        let ready = matches!(crate::update::state(cx), crate::update::State::Ready { .. });
        items.push(if ready {
            MenuItem::action("Restart to Update", RestartToUpdate)
        } else {
            MenuItem::action("Check for Updates…", CheckForUpdates)
        });
    }
    items.extend([
        MenuItem::action("Settings…", OpenSettings),
        MenuItem::separator(),
        MenuItem::action("Board", ShowBoard),
        MenuItem::action("Search", Search),
        MenuItem::separator(),
        // Looked at now and then: here, and not in the board's bar.
        MenuItem::action("Changelog", ShowChangelog),
        MenuItem::action("Usage", ShowUsage),
        MenuItem::separator(),
        MenuItem::action("Report a Problem…", ReportProblem),
        MenuItem::separator(),
        MenuItem::action("Quit", Quit),
    ]);
    cx.set_menus([Menu { name: "k0".into(), items, disabled: false }]);
}

/// The menu's own actions and Quit's key.
pub fn bind_menu(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| quit(cx));
    cx.on_action(|_: &CheckForUpdates, cx| crate::update::check_now(cx));
    cx.on_action(|_: &RestartToUpdate, cx| crate::update::update_pressed(cx));
    cx.on_action(|_: &AboutK0, cx| on_desk(cx, |d, _, cx| d.open_page(Kind::WhatsNew, cx)));
    cx.on_action(|_: &ShowChangelog, cx| on_desk(cx, |d, _, cx| d.open_page(Kind::Changelog, cx)));
    cx.on_action(|_: &ShowUsage, cx| on_desk(cx, |d, _, cx| d.open_page(Kind::Usage, cx)));
    cx.on_action(|_: &ReportProblem, cx| on_desk(cx, |d, _, cx| d.open_page(Kind::Report, cx)));
    let key = if cfg!(target_os = "macos") { "cmd-q" } else { "ctrl-q" };
    cx.bind_keys([KeyBinding::new(key, Quit, None)]);
    set_menus(cx);
}

/// A story as the board knows it, by its id.
pub fn story_by_id(id: i64, cx: &App) -> Option<k0_engine::links::StoryRef> {
    cx.try_global::<StoryNames>().and_then(|n| n.0.values().find(|s| s.id == id).cloned())
}

/// The row under the bar of the session `me`, when it is the one in front and belongs to a family:
/// its root first, then every session linked under it, each with its state's dot. A click brings one
/// in front in the same tab; ✓ is its Done.
pub fn linked_row(me: EntityId, cx: &App) -> Option<AnyElement> {
    let row = cx.try_global::<Row>()?;
    if row.front != Some(me) || row.members.len() < 2 {
        return None;
    }
    let root = row.members.iter().find(|m| m.root)?.id;
    let (muted, border, accent, foreground) = (cx.theme().muted_foreground, cx.theme().border, cx.theme().accent, cx.theme().foreground);
    let chips = row.members.iter().enumerate().map(|(ix, m)| {
        let (id, front) = (m.id, m.id == me);
        let colour = look::colour(m.status, cx);
        let ink = if front { look::ink_on(colour) } else { foreground };
        div()
            .id(("linked", ix))
            .test_support()
            .role(Role::Button)
            .aria_label(m.name.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap_1p5()
            .h_6()
            .px_2()
            .rounded_md()
            .border_1()
            .cursor_pointer()
            .text_sm()
            .text_color(ink)
            .map(|d| if front { d.bg(colour).border_color(colour) } else { d.border_color(border).hover(move |s| s.bg(accent)) })
            .when(!front, |d| d.child(look::dot(m.status, 8., cx)))
            .child(div().when(m.root, |d| d.font_weight(FontWeight::SEMIBOLD)).child(m.name.clone()))
            .when(!m.root && m.story, |d| {
                d.child(
                    div()
                        .id(("linked-done", ix))
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Done: close this story")
                        .flex_none()
                        .px_1()
                        .rounded_sm()
                        .text_color(ink.opacity(0.6))
                        .hover(|s| s.bg(ink.opacity(0.12)).text_color(ink))
                        .tooltip(|window, cx| Tooltip::new("Done: as its own Done button").build(window, cx))
                        .child("✓")
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            on_desk(cx, move |d, window, cx| d.done_linked(id, window, cx));
                        }),
                )
            })
            .on_click(move |_, _, cx| on_desk(cx, move |d, window, cx| d.go_to_linked(id, root, window, cx)))
    });
    Some(
        div()
            .id("linked-row")
            .test_support()
            .flex()
            .flex_none()
            .items_center()
            .gap_1p5()
            .px_6()
            .py_1p5()
            .overflow_x_scroll()
            .border_b_1()
            .border_color(border)
            .bg(cx.theme().background)
            .child(div().flex_none().text_xs().text_color(muted).child(format!("{} linked", row.members.len() - 1)))
            .children(chips)
            .into_any_element(),
    )
}

/// How many of the tabs with a star have a number to go to them with.
pub const TABS: usize = 9;

type Waiting = Box<dyn FnOnce(AnyWindowHandle, Entity<DeskView>, &mut App)>;

/// Where the one window is, once it is there.
#[derive(Default)]
pub struct Desk {
    window: Option<(AnyWindowHandle, WeakEntity<DeskView>)>,
    opening: bool,
    waiting: Vec<Waiting>,
    asking: bool,
}

impl Global for Desk {}

pub fn init(cx: &mut App) {
    cx.set_global(Desk::default());
    bind(cx);
}

/// The keys of the window, which work wherever the keyboard is.
pub fn bind(cx: &mut App) {
    macro_rules! cmd {
        ($key:literal) => {
            if cfg!(target_os = "macos") { concat!("cmd-", $key) } else { concat!("ctrl-", $key) }
        };
    }
    cx.bind_keys([
        KeyBinding::new(cmd!("0"), ShowBoard, None),
        KeyBinding::new(cmd!("1"), Tab1, None),
        KeyBinding::new(cmd!("2"), Tab2, None),
        KeyBinding::new(cmd!("3"), Tab3, None),
        KeyBinding::new(cmd!("4"), Tab4, None),
        KeyBinding::new(cmd!("5"), Tab5, None),
        KeyBinding::new(cmd!("6"), Tab6, None),
        KeyBinding::new(cmd!("7"), Tab7, None),
        KeyBinding::new(cmd!("8"), Tab8, None),
        KeyBinding::new(cmd!("9"), Tab9, None),
        KeyBinding::new(cmd!("k"), Search, None),
        KeyBinding::new(cmd!(","), OpenSettings, None),
        KeyBinding::new(cmd!("="), Bigger, None),
        KeyBinding::new(cmd!("+"), Bigger, None),
        KeyBinding::new(cmd!("shift-="), Bigger, None),
        KeyBinding::new(cmd!("-"), Smaller, None),
        KeyBinding::new(cmd!("f"), ToggleFiles, None),
        KeyBinding::new(cmd!("shift-v"), VerifyStory, None),
        KeyBinding::new(cmd!("shift-d"), DoneStory, None),
        KeyBinding::new(cmd!("shift-s"), DiscussStory, None),
        KeyBinding::new(cmd!("shift-p"), PlanStory, None),
        KeyBinding::new(cmd!("shift-w"), WorkStory, None),
        KeyBinding::new(cmd!("shift-u"), UltraworkStory, None),
        KeyBinding::new(cmd!("shift-t"), UatStory, None),
        KeyBinding::new(cmd!("m"), NextMode, None),
        KeyBinding::new(cmd!("shift-m"), EveryMode, None),
        // Not ⌘⇧ and an arrow: in a text box that selects to the end of the line, as everywhere.
        KeyBinding::new(cmd!("alt-left"), Back, None),
        KeyBinding::new(cmd!("alt-right"), Forward, None),
        // The box binds this to a key of its own: ours wins there too, as the scheme says.
        KeyBinding::new(cmd!("f"), ToggleFiles, Some("Input")),
    ]);
    cx.on_action(|_: &ShowBoard, cx| on_desk(cx, |d, _, cx| d.show(Page::Board, cx)));
    cx.on_action(|_: &Tab1, cx| on_desk(cx, |d, w, cx| d.show_number(1, w, cx)));
    cx.on_action(|_: &Tab2, cx| on_desk(cx, |d, w, cx| d.show_number(2, w, cx)));
    cx.on_action(|_: &Tab3, cx| on_desk(cx, |d, w, cx| d.show_number(3, w, cx)));
    cx.on_action(|_: &Tab4, cx| on_desk(cx, |d, w, cx| d.show_number(4, w, cx)));
    cx.on_action(|_: &Tab5, cx| on_desk(cx, |d, w, cx| d.show_number(5, w, cx)));
    cx.on_action(|_: &Tab6, cx| on_desk(cx, |d, w, cx| d.show_number(6, w, cx)));
    cx.on_action(|_: &Tab7, cx| on_desk(cx, |d, w, cx| d.show_number(7, w, cx)));
    cx.on_action(|_: &Tab8, cx| on_desk(cx, |d, w, cx| d.show_number(8, w, cx)));
    cx.on_action(|_: &Tab9, cx| on_desk(cx, |d, w, cx| d.show_number(9, w, cx)));
    cx.on_action(|_: &Back, cx| on_desk(cx, |d, w, cx| d.step(false, w, cx)));
    cx.on_action(|_: &Forward, cx| on_desk(cx, |d, w, cx| d.step(true, w, cx)));
    cx.on_action(|_: &Search, cx| on_desk(cx, |d, w, cx| d.search(w, cx)));
    cx.on_action(|_: &OpenSettings, cx| on_desk(cx, |d, _, cx| d.toggle_settings(cx)));
    cx.on_action(|_: &Bigger, cx| settings::bigger(cx));
    cx.on_action(|_: &Smaller, cx| settings::smaller(cx));
    cx.on_action(|_: &ToggleFiles, cx| on_desk(cx, |d, _, cx| d.toggle_files(cx)));
    cx.on_action(|_: &VerifyStory, cx| on_session(cx, |s, w, cx| s.verify(w, cx)));
    cx.on_action(|_: &DoneStory, cx| on_session(cx, |s, w, cx| s.done(w, cx)));
    cx.on_action(|_: &DiscussStory, cx| on_session(cx, |s, w, cx| s.k0_action("k0-discuss", w, cx)));
    cx.on_action(|_: &PlanStory, cx| on_session(cx, |s, w, cx| s.k0_action("k0-plan", w, cx)));
    cx.on_action(|_: &WorkStory, cx| on_session(cx, |s, w, cx| s.k0_action("k0-work", w, cx)));
    cx.on_action(|_: &UltraworkStory, cx| on_session(cx, |s, w, cx| s.k0_action("k0-ultrawork", w, cx)));
    cx.on_action(|_: &UatStory, cx| on_session(cx, |s, w, cx| s.k0_action("k0-uat", w, cx)));
    cx.on_action(|_: &NextMode, cx| on_session(cx, |s, w, cx| s.next_mode(w, cx)));
    cx.on_action(|_: &EveryMode, cx| on_session(cx, |s, w, cx| s.every_mode(w, cx)));
}

/// A story's key clicked in a conversation (`K1700`): its tab, or a session started on it. An epic's:
/// its panel, on the board.
pub fn open_story_key(key: String, cx: &mut App) {
    on_desk(cx, move |d, window, cx| {
        d.go_to_story(&key, window, cx);
    });
}

/// The same from the Story tab of a session's side panel: the session gone to opens on Story too,
/// so that the way back is one click.
pub fn open_story_beside(key: String, id: i64, cx: &mut App) {
    on_desk(cx, move |d, window, cx| {
        d.landing = d.go_to_story(&key, window, cx).then_some(id);
    });
}

/// "Open roadmap" in a session's context panel: the board, showing this repository's road.
pub fn open_roadmap(repo: String, cx: &mut App) {
    on_desk(cx, move |d, _, cx| {
        let board = d.board.clone();
        board.update(cx, |b, cx| b.show_roadmap(&repo, cx));
        d.show(Page::Board, cx);
    });
}

/// A key for the session on screen, if a session is.
fn on_session(cx: &mut App, f: impl FnOnce(&mut SessionView, &mut Window, &mut Context<SessionView>) + 'static) {
    on_desk(cx, move |d, window, cx| {
        if let Some(view) = d.current().filter(|_| !d.shut(cx)) {
            view.update(cx, |v, cx| f(v, window, cx));
        }
    });
}

/// A conversation somebody wants a tab for.
#[derive(Clone)]
pub struct Wanted {
    pub cwd: PathBuf,
    pub session_id: Option<String>,
    pub name: String,
    pub mode: Mode,
    pub story: Option<i64>,
    /// Put in the box, not sent: the note's own prompt.
    pub draft: String,
    /// Sent as soon as the window is there.
    pub send: String,
    /// The id is k0's, given before anything was said: kept even with no conversation behind it.
    pub given_id: bool,
    /// k0 already knows which session the story is in.
    pub attached: bool,
    /// What the session is opened to do (`k0-plan`), told to k0 when it is tied to its story.
    pub command: Option<String>,
    /// Opened to be read only: its Claude runs elsewhere (k0 Dev, a story at work in k0).
    pub watching: bool,
    /// It had stopped halfway when k0 was last closed.
    pub stopped: bool,
}

impl Wanted {
    pub fn fresh(cwd: PathBuf) -> Self {
        let name = cwd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Wanted {
            cwd,
            session_id: None,
            name,
            mode: Mode::Plan,
            story: None,
            draft: String::new(),
            send: String::new(),
            given_id: false,
            attached: false,
            command: None,
            watching: false,
            stopped: false,
        }
    }

    pub fn story(story: &Story) -> Self {
        Wanted {
            cwd: PathBuf::from(&story.project_path),
            session_id: story.session_id.clone(),
            name: story.session_name(),
            mode: Mode::Plan,
            story: Some(story.id),
            draft: if story.session_id.is_none() { story.prompt.clone() } else { String::new() },
            send: String::new(),
            given_id: false,
            attached: false,
            command: None,
            watching: false,
            stopped: false,
        }
    }

    pub fn remembered(one: &Remembered) -> Self {
        Wanted {
            cwd: one.cwd.clone(),
            session_id: Some(one.session_id.clone()),
            name: one.name.clone(),
            mode: Mode::parse(&one.mode).unwrap_or(Mode::Plan),
            story: one.story,
            draft: String::new(),
            send: String::new(),
            given_id: false,
            attached: false,
            command: None,
            watching: false,
            stopped: one.stopped,
        }
    }

    /// What k0 asked for: a story's session, opened here instead of in a terminal.
    pub fn ordered(order: &k0_engine::board::Order) -> Self {
        Wanted {
            cwd: PathBuf::from(&order.cwd),
            session_id: Some(order.session.clone()),
            name: order.name.clone(),
            mode: Mode::parse(&order.mode).unwrap_or(Mode::Plan),
            story: order.story,
            draft: order.draft.clone(),
            send: order.send.clone(),
            given_id: true,
            attached: true,
            command: None,
            watching: false,
            stopped: false,
        }
    }
}

/// What a window needs to start from, gathered away from the screen.
pub struct Opening {
    pub launch: Launch,
    pub claude: Option<PathBuf>,
    pub past: Conversation,
    pub cut: bool,
    pub story: Option<i64>,
    pub draft: String,
    pub send: String,
    pub attached: bool,
    pub command: Option<String>,
    /// Read only: Claude is not started here, and the box says where to write.
    pub watching: bool,
}

impl Opening {
    pub fn gather(wanted: Wanted) -> Self {
        // The window must never be the one to wait for this.
        k0_engine::launch::search_path();
        let mut past = Conversation::new(wanted.mode);
        let transcript = wanted.session_id.as_ref().and_then(|id| history::transcript(&claude_home(), id));
        let cut = transcript.as_ref().is_some_and(|file| history::load(file, &mut past).unwrap_or(false));
        // A session that never said anything left no conversation, and cannot be resumed: it
        // starts again, under a new id because the old one may still be taken.
        let resume = transcript.is_some();
        let keep = resume || wanted.given_id;
        let session_id = wanted.session_id.filter(|_| keep).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        // A new conversation starts in the mode it was asked for; an old one in the one it was left in.
        let mode = if resume { past.mode } else { wanted.mode };
        past.mode = mode;
        // The same for the model and the effort, which Claude Code forgets between one start and the
        // next. One that was never picked, or was before k0 wrote it down: the last answer's effort.
        let (model, effort) = if resume { crate::memory::picks_for(&session_id) } else { (None, None) };
        let effort = effort.or_else(|| Some(past.effort.clone()).filter(|e| resume && !e.is_empty()));
        // It had stopped halfway before k0 was started again, and nobody has gone back to it since.
        if wanted.stopped && resume {
            past.interrupted("It was in the middle of something.");
        }
        past.model = model.clone().unwrap_or_default();
        past.effort = effort.clone().unwrap_or_default();
        Opening {
            launch: Launch {
                cwd: wanted.cwd,
                session_id,
                name: wanted.name,
                resume,
                mode,
                model,
                effort,
                closing: settings::read().0.closing_summary,
            },
            claude: find_claude(),
            past,
            cut,
            story: wanted.story,
            draft: wanted.draft,
            send: wanted.send,
            attached: wanted.attached,
            command: wanted.command,
            // k0 Dev never runs a Claude: every session it opens is connected to k0's.
            watching: wanted.watching || crate::dev(),
        }
    }
}

/// The window and what it shows, as soon as it is open — and never in the middle of something
/// the window itself is doing: a click or a key in it holds it until it is over.
pub fn with_desk(cx: &mut App, then: impl FnOnce(AnyWindowHandle, Entity<DeskView>, &mut App) + 'static) {
    if let Some((handle, view)) = desk(cx) {
        return cx.defer(move |cx| then(handle, view, cx));
    }
    let state = cx.global_mut::<Desk>();
    state.waiting.push(Box::new(then));
    if std::mem::replace(&mut state.opening, true) {
        return;
    }
    let opened = gpui_kit::open_window(window_options(cx), cx, |window, cx| cx.new(|cx| DeskView::new(window, cx)));
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| {
            let state = cx.global_mut::<Desk>();
            state.opening = false;
            let waiting = std::mem::take(&mut state.waiting);
            if let Ok((handle, view)) = opened {
                state.window = Some((handle, view.downgrade()));
                for then in waiting {
                    then(handle, view.clone(), cx);
                }
            }
        });
    })
    .detach();
}

/// Opens the window, on the board, if it is not open yet.
pub fn open_window(cx: &mut App) {
    with_desk(cx, |_, _, _| {});
}

/// The window, if it is open.
pub fn desk(cx: &App) -> Option<(AnyWindowHandle, Entity<DeskView>)> {
    let (handle, view) = cx.try_global::<Desk>()?.window.clone()?;
    let view = view.upgrade().filter(|_| cx.windows().contains(&handle))?;
    Some((handle, view))
}

/// Does something to the window from an action: it waits for nothing.
fn on_desk(cx: &mut App, f: impl FnOnce(&mut DeskView, &mut Window, &mut Context<DeskView>) + 'static) {
    if let Some((handle, view)) = desk(cx) {
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| view.update(cx, |d, cx| f(d, window, cx)));
        });
    }
}

/// The tab a conversation is in: found by the id it was opened with, or by the one it has now —
/// `/clear` moves a tab on to another conversation.
pub fn find(session_id: &str, cx: &App) -> Option<(AnyWindowHandle, Entity<SessionView>)> {
    windows(cx).into_iter().find(|(_, view)| {
        let view = view.read(cx);
        view.opened_as() == session_id || view.session().launch.session_id == session_id
    })
}

pub fn is_open(session_id: &str, cx: &App) -> bool {
    find(session_id, cx).is_some()
}

pub fn open_ids(cx: &App) -> Vec<String> {
    windows(cx).iter().map(|(_, v)| v.read(cx).session().launch.session_id.clone()).collect()
}

/// Every conversation with a tab, and the window it is in.
pub fn windows(cx: &App) -> Vec<(AnyWindowHandle, Entity<SessionView>)> {
    let Some((handle, view)) = desk(cx) else { return Vec::new() };
    view.read(cx).sessions.iter().map(|s| (handle, s.clone())).collect()
}

/// Brings a conversation's tab forward.
pub fn show_session(session_id: &str, cx: &mut App) -> bool {
    let Some((handle, view)) = find(session_id, cx) else { return false };
    let id = view.entity_id();
    on_desk(cx, move |d, window, cx| {
        d.show(Page::Session(id), cx);
        window.activate_window();
    });
    let _ = handle;
    true
}

/// Opens a session in a tab without going to it: another session wrote to it, and the person is
/// busy somewhere else.
pub fn open_behind(wanted: Wanted, cx: &mut App, then: impl FnOnce(Result<(), String>, &mut App) + 'static) {
    let gathering = cx.background_executor().spawn(async move { Opening::gather(wanted) });
    cx.spawn(async move |cx| {
        let opening = gathering.await;
        cx.update(|cx| {
            with_desk(cx, move |handle, desk, cx| {
                // Opened by somebody else in the meantime: that tab will do.
                if find(&opening.launch.session_id, cx).is_some() {
                    return then(Ok(()), cx);
                }
                let added = handle.update(cx, |_, window, cx| desk.update(cx, |d, cx| d.add_behind(opening, window, cx)));
                then(added.map(drop).map_err(|_| "The window is gone".to_string()), cx);
            });
        });
    })
    .detach();
}

/// At start: the tabs that had a star come back behind what is in front, asleep, in their places.
/// One with no conversation to go back to, or already open, is left as it is.
pub fn reopen_starred(cx: &mut App) {
    let starred = crate::memory::starred();
    if starred.is_empty() {
        return;
    }
    let known = crate::memory::all();
    for id in starred {
        if is_open(&id, cx) {
            continue;
        }
        if let Some(one) = known.iter().find(|r| r.session_id == id) {
            // Their places come from the stars, not from which of them is ready first.
            open_behind(Wanted::remembered(one), cx, |_, _| {});
        }
    }
}

pub fn open(wanted: Wanted, cx: &mut App) {
    open_then(wanted, cx, |_, _| {});
}

/// Opens a tab, or brings forward the one there is, and says when it is on screen.
pub fn open_then(wanted: Wanted, cx: &mut App, then: impl FnOnce(Result<(), String>, &mut App) + 'static) {
    if let Some(id) = &wanted.session_id
        && let Some((handle, view)) = find(id, cx)
    {
        let entity = view.entity_id();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                view.update(cx, |view, cx| view.ordered(&wanted.draft, &wanted.send, window, cx));
            });
            on_desk(cx, move |d, _, cx| d.show(Page::Session(entity), cx));
            then(Ok(()), cx);
        });
        return;
    }
    let gathering = cx.background_executor().spawn(async move { Opening::gather(wanted) });
    cx.spawn(async move |cx| {
        let opening = gathering.await;
        cx.update(|cx| {
            with_desk(cx, move |handle, desk, cx| {
                let added = handle.update(cx, |_, window, cx| desk.update(cx, |d, cx| d.add(opening, window, cx)));
                then(added.map(drop).map_err(|_| "The window is gone".to_string()), cx);
            });
        });
    })
    .detach();
}

/// A conversation already gathered, in a tab of its own. The tests start their made-up ones here.
pub fn open_gathered(opening: Opening, cx: &mut App) {
    with_desk(cx, move |handle, desk, cx| {
        let _ = handle.update(cx, |_, window, cx| desk.update(cx, |d, cx| d.add(opening, window, cx)));
    });
}

/// The window k0 lives in: most of the screen, with its own title bar of tabs.
/// The argument that opens the window minimized, taking neither the screen nor the keyboard.
pub const BEHIND: &str = "--behind";

fn behind() -> bool {
    std::env::args().any(|a| a == BEHIND)
}

/// The window to the Dock, as soon as it is there.
pub fn minimize(cx: &mut App) {
    with_desk(cx, |window, _, cx| {
        let _ = window.update(cx, |_, window, _| window.minimize_window());
    });
}

fn window_options(cx: &App) -> WindowOptions {
    let room = cx.primary_display().map(|d| d.bounds().size).unwrap_or(size(px(1440.), px(900.)));
    let wanted = size(room.width * 0.9, room.height * 0.86);
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, wanted, cx)),
        window_min_size: Some(size(px(640.), px(420.))),
        app_id: Some("com.k0-board.desk".into()),
        focus: !behind(),
        ..TitleBar::window_options()
    }
}

/// Quitting takes every Claude with it, so it asks when one of them is in the middle of something.
pub fn quit(cx: &mut App) {
    let busy = windows(cx).iter().filter(|(_, v)| v.read(cx).is_busy()).count();
    let window = desk(cx).map(|(w, _)| w);
    let Some(window) = window.filter(|_| busy > 0) else {
        serving::stop(cx);
        return cx.quit();
    };
    if std::mem::replace(&mut cx.global_mut::<Desk>().asking, true) {
        return;
    }
    let said = if busy == 1 {
        "Claude is still working in one session.".into()
    } else {
        format!("Claude is still working in {busy} sessions.")
    };
    let answer = window.update(cx, |_, w, cx| {
        w.prompt(PromptLevel::Warning, &said, Some("Quitting stops it. The conversations are kept."), &["Quit", "Cancel"], cx)
    });
    cx.spawn(async move |cx| {
        let yes = match answer {
            Ok(answer) => answer.await == Ok(0),
            Err(_) => true,
        };
        cx.update(|cx| {
            cx.global_mut::<Desk>().asking = false;
            if yes {
                serving::stop(cx);
                cx.quit();
            }
        });
    })
    .detach();
}

pub fn board() -> Board {
    Board::default()
}

/// What the window shows under the tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Board,
    Session(EntityId),
    Settings,
    /// One of k0's other pages: Changelog, Usage, What's New, a repository's files.
    Other,
}

/// A place somebody was in, to go back to.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Board,
    Session(EntityId),
    Settings,
    Page(Kind),
}

/// How many places back ⌘⌥← can go.
const TRAIL: usize = 100;

/// What the update button says: the version it installs, so it is known before pressing.
fn update_label(version: &str) -> String {
    format!("Update k0 ({version})")
}

/// The calm line in the title bar once an update is downloaded: Restart, which waits for the
/// sessions at work, and Force restart, which does not.
/// The way to say that something is wrong, always in the corner.
fn report_button(cx: &mut Context<DeskView>) -> AnyElement {
    let (muted, over) = (cx.theme().muted_foreground, cx.theme().accent);
    div()
        .id("report-problem")
        .test_support()
        .role(Role::Button)
        .aria_label("Report a Problem")
        .flex_none()
        .size(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .hover(move |s| s.bg(over))
        .tooltip(|window, cx| Tooltip::new("Report a Problem").build(window, cx))
        .child(k0_board_view::glyph::glyph(k0_board_view::glyph::Glyph::Bug, px(17.), muted))
        .on_click(cx.listener(|this, _, _, cx| this.open_page(Kind::Report, cx)))
        .into_any_element()
}

fn update_notice(cx: &mut Context<DeskView>) -> Option<AnyElement> {
    use crate::update::{self, State};
    let muted = cx.theme().muted_foreground;
    let small = |id: &'static str, label: &str| Button::new(id).label(label.to_string()).small();
    let (said, buttons): (Option<String>, Vec<AnyElement>) = match update::state(cx) {
        // One button: it updates now when nothing is at work, and asks when something is.
        State::Ready { version, .. } => (
            None,
            vec![
                small("update-k0", &update_label(&version))
                    .primary()
                    .tooltip(format!("k0 {version} is ready: every tab comes back after it"))
                    .on_click(|_, _, cx| update::update_pressed(cx))
                    .into_any_element(),
            ],
        ),
        State::Asking { busy, .. } => (
            Some(format!("{busy} session{} working", if busy == 1 { "" } else { "s" })),
            vec![
                small("update-wait", "Wait").primary().on_click(|_, _, cx| update::restart(false, cx)).into_any_element(),
                small("update-now", "Update now").ghost().on_click(|_, _, cx| update::restart(true, cx)).into_any_element(),
                small("update-cancel", "Cancel").ghost().on_click(|_, _, cx| update::cancel(cx)).into_any_element(),
            ],
        ),
        State::Note(note) => (
            Some(note),
            vec![small("update-dismiss", "OK").ghost().on_click(|_, _, cx| update::dismiss(cx)).into_any_element()],
        ),
        State::Waiting { busy, .. } => (
            Some(format!("Updating when {busy} session{} finish{}", if busy == 1 { "" } else { "s" }, if busy == 1 { "es" } else { "" })),
            vec![small("update-cancel", "Cancel").ghost().on_click(|_, _, cx| update::cancel(cx)).into_any_element()],
        ),
        _ => return None,
    };
    Some(
        div()
            .id("update-notice")
            .test_support()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .text_sm()
            .when_some(said, |d, said| d.child(div().id("update-said").test_support().text_color(muted).child(said)))
            .children(buttons)
            .into_any_element(),
    )
}

/// Settings' line about the version: which one this is, and the one button that goes with where
/// the update stands — look now, or restart into the one downloaded.
fn updates_row(cx: &mut Context<DeskView>) -> AnyElement {
    use crate::update::State;
    let muted = cx.theme().muted_foreground;
    let version = div().id("app-version").test_support().font_weight(FontWeight::MEDIUM).child(format!("k0 {}", crate::update::VERSION));
    let line = div().flex().items_center().gap_3().child(version);
    if crate::dev() {
        return line.child(div().text_sm().text_color(muted).child("k0 Dev is updated by hand.")).into_any_element();
    }
    let (said, button): (Option<String>, Option<AnyElement>) = match crate::update::state(cx) {
        State::Ready { version, .. } => (
            Some(format!("k0 {version} is downloaded.")),
            Some(Button::new("settings-restart").label("Restart to Update").primary().on_click(|_, _, cx| crate::update::update_pressed(cx)).into_any_element()),
        ),
        State::Fetching(version) => (Some(format!("Downloading k0 {version}…")), None),
        State::Waiting { busy, .. } => (Some(format!("Updating when {busy} session{} finish.", if busy == 1 { "" } else { "s" })), None),
        State::Note(note) => (
            Some(note),
            Some(Button::new("settings-check").label("Check for Updates").outline().on_click(|_, _, cx| crate::update::check_now(cx)).into_any_element()),
        ),
        State::Failed(why) => (
            Some(why),
            Some(Button::new("settings-check").label("Check for Updates").outline().on_click(|_, _, cx| crate::update::check_now(cx)).into_any_element()),
        ),
        _ => (None, Some(Button::new("settings-check").label("Check for Updates").outline().on_click(|_, _, cx| crate::update::check_now(cx)).into_any_element())),
    };
    line.children(button).children(said.map(|s| div().id("updates-said").test_support().text_sm().text_color(muted).child(s))).into_any_element()
}

/// The room "+N more" takes, always the same, so that its number never moves the tabs.
const MORE_REMS: f32 = 5.5;
/// The update's words and buttons are never wider than this.
const UPDATE_WIDEST: f32 = 380.;

/// The tabs with a star never take more of the bar than this: past it they scroll among themselves.
const STARS_WIDEST: f32 = 0.6;

/// A tab kept beside the board's.
#[derive(Clone, Debug, PartialEq)]
struct Star {
    /// The session it is on, as it is written down for the next start.
    session: String,
    /// Its tab; none for one starred before a restart and not open yet.
    tab: Option<EntityId>,
}

/// What the strip of tabs showed the last time it was laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Strip {
    /// The sessions' tabs not wholly in sight.
    pub hidden: usize,
    /// The tabs are wider than the bar, "+N more" left out of the sum.
    pub overflows: bool,
    /// How wide the strip is.
    pub width: f32,
}

/// `tabs` are the left and right of every tab in the strip, where they would be unscrolled, the
/// first `pages` of them not sessions; `view` the left and right of the strip, `offset` how far it
/// is scrolled (negative to the right), `more` the room "+N more" is taking from it now.
pub fn strip(tabs: &[(f32, f32)], pages: usize, view: (f32, f32), offset: f32, more: f32) -> Strip {
    let hidden = tabs.iter().skip(pages).filter(|(left, right)| left + offset < view.0 - 1. || right + offset > view.1 + 1.).count();
    let width = view.1 - view.0;
    let all = tabs.first().zip(tabs.last()).map_or(0., |(first, last)| last.1 - first.0);
    Strip { hidden, overflows: all > width + more + 1., width }
}

/// A tab: one among the others, or the one in front — filled with its session's state, the colour
/// of the bar under it, or with the page's own paper for the pages. The board's is always filled, in
/// the colour of a primary button: dark on light paper, light on dark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TabLook {
    Plain,
    Front(Option<Hsla>),
    Board { front: bool },
}

impl TabLook {
    /// Written in the dark ink of the state colours.
    fn inked(&self) -> bool {
        matches!(self, TabLook::Front(Some(_)))
    }
}

pub fn tab_look(active: bool, colour: Option<Hsla>) -> TabLook {
    if active { TabLook::Front(colour) } else { TabLook::Plain }
}

/// A tab's shape, the same for all of them. The one in front is a tab: it reaches down and joins what
/// it shows, in that one's colour.
fn shaped_tab(id: ElementId, look: TabLook, cx: &App) -> Stateful<Div> {
    let base = div()
        .id(id)
        .role(Role::Tab)
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .cursor_pointer()
        .text_sm();
    // Every tab has the same shape, in front or not: one behind shows its outline under the
    // pointer, as a tab does, never the fill of a button.
    let shaped = base.self_end().h(px(31.)).rounded_t(px(8.)).border_t_1().border_l_1().border_r_1();
    match look {
        TabLook::Plain => shaped
            .border_color(gpui_kit::transparent_black())
            .hover(|s| s.border_color(cx.theme().title_bar_border)),
        TabLook::Board { front } => shaped
            .bg(cx.theme().button_primary)
            .border_color(cx.theme().button_primary)
            .text_color(cx.theme().button_primary_foreground)
            .when(!front, |d| d.hover(|s| s.bg(cx.theme().button_primary_hover))),
        TabLook::Front(fill) => {
            let fill = fill.unwrap_or(cx.theme().background);
            shaped
                .bg(fill)
                .font_weight(FontWeight::SEMIBOLD)
                .border_color(cx.theme().title_bar_border)
                .when(look.inked(), |d| d.text_color(look::ink()))
        }
    }
}

/// How thick the line under the tabs is while the board is in front.
const BOARD_LINE: f32 = 3.;

/// What is pressed in the title bar. On Windows the whole bar is the handle the window is moved by,
/// and Windows keeps for itself a click anywhere on it: what is laid over it has to cover it. A Mac
/// tells a click from a drag by itself, and there a tab moves the window too.
///
/// It goes on what holds the tabs, not on each: covered, a strip no longer hears the wheel.
fn pressed<E: InteractiveElement>(over: E) -> E {
    if cfg!(windows) { over.occlude() } else { over }
}

/// How a key with a number is written on a tab.
fn number_key(n: usize) -> String {
    if cfg!(target_os = "macos") { format!("⌘{n}") } else { format!("Ctrl {n}") }
}

/// The name of a tab while it is being changed, in the tab itself.
struct Renaming {
    of: EntityId,
    /// The story's key, which is not a name and cannot be changed: `K1724-`. Empty with no story.
    key: String,
    was: String,
    input: Entity<InputState>,
    /// Being told to k0: nothing more is done with it until k0 answers.
    saving: bool,
    /// Why k0 would not have it.
    trouble: Option<String>,
    _typed: Subscription,
}

/// A session's name as what stays and what can be changed: `K1724-` and `Context`.
pub fn parted(name: &str) -> (&str, &str) {
    let figures = name.strip_prefix('K').map_or(0, |r| r.bytes().take_while(u8::is_ascii_digit).count());
    if figures > 0 && name.as_bytes().get(figures + 1) == Some(&b'-') { name.split_at(figures + 2) } else { ("", name) }
}

pub struct DeskView {
    board: Entity<BoardView>,
    sessions: Vec<Entity<SessionView>>,
    used: HashMap<EntityId, u64>,
    clock: u64,
    page: Page,
    /// Where Done on the settings goes back to.
    back: Page,
    /// Settings has a tab: open until its × is pressed, whatever tab is in front meanwhile.
    settings_open: bool,
    /// k0 Mobile's part of the settings, there while they are open.
    mobile: Option<Entity<crate::mobile::MobileCard>>,
    /// Settings' line about the folder of the projects, while Settings is open.
    projects: Option<Entity<crate::setup::FolderCard>>,
    /// What has to be there before the board is of any use: in the board's place until it is.
    setup: Option<Entity<crate::setup::SetupView>>,
    search: Option<Entity<Launcher>>,
    /// A file the board asked to show.
    file: Option<Entity<Viewer>>,
    /// The page on `Page::Other`.
    extra: Option<Entity<PageView>>,
    /// The switch to our own k0, waiting for a yes.
    confirm_switch: bool,
    title: String,
    /// The strip of tabs, which scrolls sideways when they do not all fit.
    strip: ScrollHandle,
    /// What it showed when it was last laid out.
    strip_was: Strip,
    /// The tab last brought into sight, its place and the strip's width then: only when one of them
    /// changes is it brought again, so that scrolling away from it is never undone.
    strip_at: Option<(Page, bool, usize, f32)>,
    /// The tabs with a star, in the order they were given it.
    stars: Vec<Star>,
    /// Their own strip, beside the board's tab, and what it showed when it was last laid out.
    stars_strip: ScrollHandle,
    stars_was: Strip,
    /// The story gone to from another session's Story tab, until its own tab is in front.
    landing: Option<i64>,
    /// The places that were in front, in order, and which of them is in front now: ⌘⌥← and ⌘⌥→.
    trail: Vec<Place>,
    trail_at: usize,
    /// The sessions waiting for the person, with the moment they started to.
    waiting_since: HashMap<EntityId, u64>,
    /// Which sessions sit under which, as the arrows say: only the roots have a tab.
    families: crate::linked::Families<EntityId>,
    /// The root a linked session in front was gone to from, when it is under more than one.
    entered_from: Option<EntityId>,
    /// The arrows the board last had, so that only a change of them is written.
    board_arrows: Option<HashMap<i64, Vec<i64>>>,
    renaming: Option<Renaming>,
    _subscriptions: Vec<Subscription>,
}

impl DeskView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let board = cx.new(|cx| BoardView::new(BoardApi { port: serving::port() }, window, cx));
        // The board binds ⌘K, ⌘=, ⌘− and ⌘0 for itself; the window takes them back, bound after
        // it: one search, ⌘+/⌘− the text everywhere, and ⌘0 always the board.
        take_keys_from_board(cx);
        let mut subscriptions = vec![
            cx.subscribe_in(&board, window, Self::board_said),
            // The stories' names and states, for the links in the conversations, read again as the
            // board changes, whatever page is in front.
            cx.observe(&board, |this, board, cx| {
                let board = board.read(cx);
                if board.board().is_none() {
                    return;
                }
                let names = in_colour(board.story_names(), cx);
                let arrows = Arrows(
                    board.board().map(|b| b.stories().iter().filter(|s| !s.deps.is_empty()).map(|s| (s.id, s.deps.iter().map(|d| d.id).collect())).collect()).unwrap_or_default(),
                );
                if cx.try_global::<StoryNames>().is_none_or(|n| n.0 != names) {
                    cx.set_global(StoryNames(names));
                }
                // Written only when the board's own arrows change, not at every round of it.
                if this.board_arrows.as_ref() != Some(&arrows.0) {
                    this.board_arrows = Some(arrows.0.clone());
                    cx.set_global(arrows);
                    cx.notify();
                }
            }),
            cx.observe_window_appearance(window, |_, _, cx| look::apply(cx)),
            // New arrows may put a session under another, or give one its tab back.
            cx.observe_global::<Arrows>(|this, cx| {
                this.relink(cx);
                cx.notify();
            }),
        ];
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let busy = this.upgrade().map_or(0, |d| d.read(cx).sessions.iter().filter(|s| s.read(cx).is_busy()).count());
            if busy == 0 {
                return true;
            }
            let answer = window.prompt(
                PromptLevel::Warning,
                "Claude is still working here.",
                Some("Closing the window stops it. The conversations are kept."),
                &["Close", "Cancel"],
                cx,
            );
            let handle = window.window_handle();
            cx.spawn(async move |cx| {
                if answer.await == Ok(0) {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                }
            })
            .detach();
            false
        });
        let setup = crate::setup::view(cx);
        if let Some(setup) = &setup {
            subscriptions.push(cx.observe(setup, |_, _, cx| cx.notify()));
        }
        DeskView {
            board,
            sessions: Vec::new(),
            used: HashMap::new(),
            waiting_since: HashMap::new(),
            families: crate::linked::Families::flat(&[]),
            entered_from: None,
            board_arrows: None,
            clock: 0,
            page: Page::Board,
            back: Page::Board,
            settings_open: false,
            mobile: None,
            projects: None,
            setup,
            search: None,
            file: None,
            extra: None,
            confirm_switch: false,
            title: String::new(),
            strip: ScrollHandle::new(),
            strip_was: Strip::default(),
            strip_at: None,
            stars: crate::memory::starred().into_iter().map(|session| Star { session, tab: None }).collect(),
            stars_strip: ScrollHandle::new(),
            stars_was: Strip::default(),
            landing: None,
            trail: vec![Place::Board],
            trail_at: 0,
            renaming: None,
            _subscriptions: subscriptions,
        }
        .with_notice(cx)
    }

    fn with_notice(mut self, cx: &mut Context<Self>) -> Self {
        self.refresh_notice(cx);
        self
    }

    /// Nothing is worked on until the k0 account is open (`SetupView::shut`).
    fn shut(&self, cx: &App) -> bool {
        self.setup.as_ref().is_some_and(|s| s.read(cx).shut())
    }

    /// The first page, when the board waits for it.
    pub fn setup(&self) -> Option<&Entity<crate::setup::SetupView>> {
        self.setup.as_ref()
    }

    pub fn board_view(&self) -> &Entity<BoardView> {
        &self.board
    }

    /// The page on `Page::Other`, when one is open.
    pub fn extra(&self) -> Option<&Entity<PageView>> {
        self.extra.as_ref()
    }

    pub fn confirming_switch(&self) -> bool {
        self.confirm_switch
    }

    /// The line in the board's top bar: which k0 the board is read from, a switch under way, or
    /// nothing at all when it is ours.
    pub fn refresh_notice(&mut self, cx: &mut Context<Self>) {
        let (role, port, switching) = match cx.try_global::<serving::Serving>() {
            Some(s) => (s.role.clone(), s.port, s.switching.clone()),
            None => (ServerRole::Looking, serving::port(), None),
        };
        let notice = match switching {
            Some(said) if said == serving::SWITCHING => Some(Notice { text: said, action: None, tip: String::new() }),
            Some(why) if role == ServerRole::ClientOfOld => {
                Some(Notice { text: format!("The switch failed: {why}"), action: Some("Try again".into()), tip: String::new() })
            }
            Some(why) => Some(Notice { text: why, action: Some("OK".into()), tip: String::new() }),
            None => serving::notice(&role, port).map(|(text, action, tip)| Notice { text, action, tip }),
        };
        self.board.update(cx, |b, cx| b.set_notice(notice, cx));
    }

    fn notice_pressed(&mut self, cx: &mut Context<Self>) {
        let role = serving::role(cx);
        if role == ServerRole::ClientOfOld {
            self.confirm_switch = true;
        } else if cx.has_global::<serving::Serving>() {
            cx.global_mut::<serving::Serving>().switching = None;
            self.refresh_notice(cx);
        }
        cx.notify();
    }

    /// Yes, switch: the old k0 goes, ours comes.
    pub fn switch_now(&mut self, cx: &mut Context<Self>) {
        self.confirm_switch = false;
        let port = cx.try_global::<serving::Serving>().map_or_else(serving::port, |s| s.port);
        let cfg = serving::config(port);
        let dictate = serving::bundle().is_some()
            && std::fs::read_to_string(&cfg.config).is_ok_and(|text| serving::dictation_on(&text));
        cx.defer(move |cx| serving::switch(cfg, dictate, cx));
        cx.notify();
    }

    /// One of k0's other pages, under the tabs.
    pub fn open_page(&mut self, kind: Kind, cx: &mut Context<Self>) {
        // A report being written is not begun again: what is in its note stays.
        if kind == Kind::Report && self.extra.as_ref().is_some_and(|p| p.read(cx).kind == kind) {
            return self.show(Page::Other, cx);
        }
        let port = cx.try_global::<serving::Serving>().map_or_else(serving::port, |s| s.port);
        let page = cx.new(|cx| PageView::new(kind, port, cx));
        let subscription = cx.subscribe(&page, |this, _, event: &PageEvent, cx| match event {
            PageEvent::Close => {
                this.extra = None;
                this.forget(|p| matches!(p, Place::Page(_)));
                this.show(Page::Board, cx);
            }
        });
        self._subscriptions.push(subscription);
        self.extra = Some(page);
        self.show(Page::Other, cx);
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn sessions(&self) -> &[Entity<SessionView>] {
        &self.sessions
    }

    pub fn searching(&self) -> bool {
        self.search.is_some()
    }

    /// The session on screen, if a session is.
    pub fn current(&self) -> Option<Entity<SessionView>> {
        match self.page {
            Page::Session(id) => self.sessions.iter().find(|s| s.entity_id() == id).cloned(),
            _ => None,
        }
    }

    /// The sessions' tabs as they are shown: those with a star first, in the order they were given it,
    /// which no colour changes; then the others by colour.
    /// Only the roots have one: a session linked under another is in the row under its bar.
    pub fn tabs(&self, cx: &App) -> Vec<Entity<SessionView>> {
        let mut tabs = self.starred();
        tabs.extend(self.by_colour(cx).into_iter().filter(|s| !self.has_star(s.entity_id())));
        tabs
    }

    /// The tabs with a star, in the order they were given it: ⌘1 … ⌘9. A session with a star that
    /// has gone under another keeps it, and shows it again once it has its tab back.
    pub fn starred(&self) -> Vec<Entity<SessionView>> {
        self.stars
            .iter()
            .filter_map(|star| self.sessions.iter().find(|s| Some(s.entity_id()) == star.tab && !self.families.hides(s.entity_id())).cloned())
            .collect()
    }

    /// Who sits under whom, read again from the sessions open and the board's arrows.
    fn relink(&mut self, cx: &App) {
        let open: Vec<(EntityId, Option<i64>)> = self.sessions.iter().map(|s| (s.entity_id(), s.read(cx).story())).collect();
        self.families = match cx.try_global::<Arrows>() {
            Some(arrows) => crate::linked::families(&open, &arrows.0),
            None => crate::linked::Families::flat(&open.iter().map(|(k, _)| *k).collect::<Vec<_>>()),
        };
        if self.entered_from.is_some_and(|r| !self.families.is_root(r)) {
            self.entered_from = None;
        }
    }

    /// The root whose tab is in front: the session in front when it has a tab, otherwise the root it
    /// was gone to from, or the first it is under.
    pub fn front_root(&self) -> Option<EntityId> {
        let Page::Session(id) = self.page else { return None };
        let roots = self.families.roots_of(id);
        self.entered_from.filter(|r| roots.contains(r)).or_else(|| roots.first().copied())
    }

    /// A session of the row, clicked: it comes in front in the same tab, its root's.
    pub fn go_to_linked(&mut self, id: EntityId, root: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        self.entered_from = (id != root).then_some(root);
        self.go_to(id, window, cx);
    }

    /// Done on a session of the row: what its own Done button does, sent to it.
    pub fn done_linked(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.sessions.iter().find(|s| s.entity_id() == id).cloned() {
            view.update(cx, |v, cx| v.done(window, cx));
        }
    }

    /// The row the session in front shows under its bar: its root and all that is linked under it.
    fn row(&self, cx: &App) -> Row {
        let Some(root) = self.front_root() else { return Row::default() };
        let linked = self.families.linked(root);
        if linked.is_empty() {
            return Row::default();
        }
        let members = std::iter::once(root)
            .chain(linked.iter().copied())
            .filter_map(|id| self.sessions.iter().find(|s| s.entity_id() == id))
            .map(|s| {
                let v = s.read(cx);
                let id = s.entity_id();
                Member { id, name: v.title(), status: status_of(&v.session().talk, v.story(), cx), root: id == root, story: v.story().is_some() }
            })
            .collect();
        Row { front: self.current().map(|c| c.entity_id()), members }
    }

    fn has_star(&self, id: EntityId) -> bool {
        self.stars.iter().any(|s| s.tab == Some(id))
    }

    /// The star of a tab, clicked: given, it goes after those that have one; taken away, the tab goes
    /// back among the others. What is in front stays in front.
    pub fn toggle_star(&mut self, id: EntityId, cx: &mut Context<Self>) {
        if self.has_star(id) {
            self.stars.retain(|s| s.tab != Some(id));
        } else if let Some(view) = self.sessions.iter().find(|s| s.entity_id() == id) {
            let session = view.read(cx).session().launch.session_id.clone();
            self.stars.push(Star { session, tab: Some(id) });
        }
        self.keep_stars();
        cx.notify();
    }

    fn keep_stars(&self) {
        let _ = crate::memory::keep_starred(self.stars.iter().map(|s| s.session.as_str()).filter(|s| !s.is_empty()));
    }

    /// After a `/clear` a tab is on another conversation: its star is written down on that one.
    fn follow_star(&mut self, view: &Entity<SessionView>, cx: &App) {
        let now = &view.read(cx).session().launch.session_id;
        let Some(star) = self.stars.iter_mut().find(|s| s.tab == Some(view.entity_id()) && s.session != *now) else { return };
        star.session = now.clone();
        self.keep_stars();
    }

    /// Every session by its colour, star or not: the first is the one that needs the person most.
    /// Only the roots, each in the colour of the one in its family that needs the person most.
    fn by_colour(&self, cx: &App) -> Vec<Entity<SessionView>> {
        let fact = |s: &Entity<SessionView>| {
            let v = s.read(cx);
            let talk = &v.session().talk;
            let asleep = look::Stand::of(talk) == look::Stand::Off;
            (rank(status_of(talk, v.story(), cx), asleep), self.waiting_since.get(&s.entity_id()).copied().unwrap_or(u64::MAX))
        };
        let facts: Vec<(EntityId, u8, u64)> = self
            .sessions
            .iter()
            .filter(|s| !self.families.hides(s.entity_id()))
            .map(|s| {
                let (rank, since) = std::iter::once(s.entity_id())
                    .chain(self.families.linked(s.entity_id()).iter().copied())
                    .filter_map(|id| self.sessions.iter().find(|m| m.entity_id() == id))
                    .map(fact)
                    .min()
                    .unwrap_or((u8::MAX, u64::MAX));
                (s.entity_id(), rank, since)
            })
            .collect();
        order(&facts).into_iter().filter_map(|id| self.sessions.iter().find(|s| s.entity_id() == id).cloned()).collect()
    }

    /// Which sessions wait for the person, or stopped halfway, and since when: the first to ask is the first tab.
    fn note_waiting(&mut self, cx: &mut Context<Self>) {
        // The notes of those that stopped halfway turn as red as their tabs.
        let stopped = self
            .sessions
            .iter()
            .map(|s| s.read(cx))
            .filter(|s| look::Stand::of(&s.session().talk) == look::Stand::Stopped)
            .filter_map(|s| s.story())
            .collect();
        self.board.update(cx, |b, cx| b.set_stopped(stopped, cx));
        for s in &self.sessions {
            let id = s.entity_id();
            let talk = &s.read(cx).session().talk;
            if talk.phase == Phase::Waiting || look::Stand::of(talk) == look::Stand::Stopped {
                if !self.waiting_since.contains_key(&id) {
                    self.clock += 1;
                    self.waiting_since.insert(id, self.clock);
                }
            } else {
                self.waiting_since.remove(&id);
            }
        }
    }

    /// What is in front now goes at the end of the trail, unless the trail is what led there. Going
    /// somewhere else after a step back leaves what was ahead behind, as in a browser.
    fn been(&mut self, cx: &App) {
        let place = match self.page {
            Page::Board => Place::Board,
            Page::Session(id) => Place::Session(id),
            Page::Settings => Place::Settings,
            Page::Other => match &self.extra {
                Some(page) => Place::Page(page.read(cx).kind.clone()),
                None => return,
            },
        };
        if self.trail.get(self.trail_at) == Some(&place) {
            return;
        }
        self.trail.truncate(self.trail_at + 1);
        self.trail.push(place);
        if self.trail.len() > TRAIL {
            self.trail.remove(0);
        }
        self.trail_at = self.trail.len() - 1;
    }

    /// A tab closed is no place to go back to; the same place twice in a row, then, is one.
    fn forget(&mut self, gone: impl Fn(&Place) -> bool) {
        let mut kept: Vec<Place> = Vec::with_capacity(self.trail.len());
        let mut at = 0;
        for (ix, place) in self.trail.drain(..).enumerate() {
            if !gone(&place) && kept.last() != Some(&place) {
                kept.push(place);
            }
            if ix == self.trail_at {
                at = kept.len().saturating_sub(1);
            }
        }
        if kept.is_empty() {
            kept.push(Place::Board);
        }
        (self.trail, self.trail_at) = (kept, at);
    }

    /// ⌘⌥← and ⌘⌥→: back to what was in front before, and forward again. At either end, nothing.
    pub fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let next = if forward { self.trail_at + 1 } else { self.trail_at.wrapping_sub(1) };
        let Some(place) = self.trail.get(next).cloned() else { return };
        // Already where it is going: `been` finds it there and writes nothing.
        self.trail_at = next;
        match place {
            Place::Board => self.show(Page::Board, cx),
            Place::Session(id) => self.go_to(id, window, cx),
            Place::Settings => self.toggle_settings(cx),
            Place::Page(kind) if self.extra.as_ref().is_some_and(|p| p.read(cx).kind == kind) => self.show(Page::Other, cx),
            Place::Page(kind) => self.open_page(kind, cx),
        }
    }

    fn add(&mut self, opening: Opening, window: &mut Window, cx: &mut Context<Self>) -> Entity<SessionView> {
        let view = self.add_behind(opening, window, cx);
        self.show(Page::Session(view.entity_id()), cx);
        view
    }

    /// A tab more, and the one in front stays in front.
    fn add_behind(&mut self, opening: Opening, window: &mut Window, cx: &mut Context<Self>) -> Entity<SessionView> {
        let view = cx.new(|cx| SessionView::new(opening, window, cx));
        let subscription = cx.subscribe_in(&view, window, move |this, view, event, window, cx| match event {
            SessionEvent::Close => this.remove(view.entity_id(), window, cx),
            SessionEvent::Changed => {
                this.follow_star(view, cx);
                this.note_waiting(cx);
                cx.notify()
            }
        });
        self._subscriptions.push(subscription);
        // Starred before a restart: the star is there again, in its old place.
        let session = view.read(cx).session().launch.session_id.clone();
        if let Some(star) = self.stars.iter_mut().find(|s| s.tab.is_none() && s.session == session) {
            star.tab = Some(view.entity_id());
        }
        self.sessions.push(view.clone());
        self.relink(cx);
        self.note_waiting(cx);
        cx.notify();
        view
    }

    fn remove(&mut self, id: EntityId, _window: &mut Window, cx: &mut Context<Self>) {
        // Back to its root when it was shown under one.
        let back_to = self.front_root().filter(|r| *r != id && self.page == Page::Session(id));
        self.sessions.retain(|s| s.entity_id() != id);
        self.relink(cx);
        self.used.remove(&id);
        self.waiting_since.remove(&id);
        if self.has_star(id) {
            self.stars.retain(|s| s.tab != Some(id));
            self.keep_stars();
        }
        self.forget(|p| *p == Place::Session(id));
        self.note_waiting(cx);
        if self.page == Page::Session(id) {
            // Back to its root, or to the session that needs the person most, or the board.
            let next = back_to.or_else(|| self.by_colour(cx).first().map(|s| s.entity_id()));
            self.page = next.map_or(Page::Board, Page::Session);
            self.been(cx);
        }
        cx.notify();
    }

    /// A story taken to work, or the board in front when what there is to see is there.
    fn go_to_story(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let to_work = self.board.clone().update(cx, |b, cx| b.open_key(key, window, cx));
        if !to_work {
            self.file = None;
            self.show(Page::Board, cx);
        }
        to_work
    }

    pub fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        if let Page::Session(id) = page
            && !self.families.hides(id)
        {
            self.entered_from = None;
        }
        if let Page::Session(id) = page {
            self.clock += 1;
            self.used.insert(id, self.clock);
            if let Some(story) = self.landing.take()
                && let Some(view) = self.sessions.iter().find(|s| s.entity_id() == id && s.read(cx).story() == Some(story)).cloned()
            {
                view.update(cx, |v, cx| v.show_story(cx));
            }
        }
        if page != Page::Settings {
            self.back = page;
        }
        self.page = page;
        self.strip_at = None;
        self.search = None;
        self.been(cx);
        cx.notify();
    }

    /// A session gone to by its tab or its key: in front, the keyboard in its box, ready to write.
    pub fn go_to(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Page::Session(id), cx);
        if let Some(view) = self.current() {
            view.update(cx, |v, cx| v.focus_input(window, cx));
        }
    }

    /// A double click on a tab: its name becomes a box, all of it selected, with the key left outside.
    pub fn rename_tab(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.sessions.iter().find(|s| s.entity_id() == id) else { return };
        let (name, story) = (view.read(cx).title(), view.read(cx).story().is_some());
        let (key, was) = if story { parted(&name) } else { ("", name.as_str()) };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(was.to_string()));
        let typed = cx.subscribe_in(&input, window, move |this, input, event, window, cx| match event {
            // A story's name is written as on the board: the dashes come by themselves.
            InputEvent::Change if story => {
                let now = input.read(cx).value().to_string();
                let fixed = k0_board_view::logic::title_case(&now);
                if fixed != now {
                    input.update(cx, |s, cx| s.set_value(fixed, window, cx));
                }
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.save_name(window, cx),
            _ => {}
        });
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.renaming = Some(Renaming { of: id, key: key.to_string(), was: was.to_string(), input, saving: false, trouble: None, _typed: typed });
        cx.notify();
    }

    /// The name in the box is the tab's: a story's is its title, on the board and wherever it is
    /// written; a session with no story has only this one.
    fn save_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.renaming.as_mut().filter(|r| !r.saving) else { return };
        let new = r.input.read(cx).value().trim().trim_matches('-').to_string();
        if new.is_empty() || new == r.was {
            return self.end_renaming(window, cx);
        }
        let (id, name) = (r.of, format!("{}{new}", r.key));
        let Some(view) = self.sessions.iter().find(|s| s.entity_id() == id).cloned() else { return self.end_renaming(window, cx) };
        let Some(story) = view.read(cx).story() else {
            self.end_renaming(window, cx);
            return view.update(cx, |v, cx| v.rename(&name, window, cx));
        };
        r.saving = true;
        let asking = cx.background_executor().spawn(async move {
            k0_board_view::api::Client { port: serving::port() }.patch_story(story, serde_json::json!({ "title": new })).map_err(|e| e.said)
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = asking.await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(_) => {
                    this.end_renaming(window, cx);
                    view.update(cx, |v, cx| v.rename(&name, window, cx));
                }
                // What was written stays there, with why: it can be put right or let go with Esc.
                Err(why) => {
                    if let Some(r) = &mut this.renaming {
                        (r.saving, r.trouble) = (false, Some(why));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The box goes, and the keyboard is back where one was writing.
    fn end_renaming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.renaming.take() else { return };
        // Clicked away to write somewhere else: the keyboard stays there.
        if r.input.read(cx).focus_handle(cx).is_focused(window)
            && let Some(view) = self.current()
        {
            view.update(cx, |v, cx| v.focus_input(window, cx));
        }
        cx.notify();
    }

    /// The box a tab's name is changed in, for the tests: what stays, what is written, what is wrong.
    pub fn renaming(&self, cx: &App) -> Option<(String, String, Option<String>)> {
        self.renaming.as_ref().map(|r| (r.key.clone(), r.input.read(cx).value().to_string(), r.trouble.clone()))
    }

    fn name_box(&self, r: &Renaming, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let written = r.input.read(cx).value().chars().count();
        div()
            .id("tab-name")
            .test_support()
            .flex()
            .flex_none()
            .items_center()
            .cursor_text()
            // The strip is the title bar: a press in the box is for the box, not to move the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.save_name(window, cx)))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.end_renaming(window, cx);
                }
            }))
            .child(r.key.clone())
            .child(
                div()
                    .h(px(22.))
                    // As wide as what is in it, growing with it.
                    .w(px((written as f32 * 8.2 + 18.).clamp(90., 420.)))
                    .rounded_sm()
                    .bg(cx.theme().background)
                    .text_color(cx.theme().foreground)
                    .flex()
                    .items_center()
                    .child(Input::new(&r.input).appearance(false).xsmall().text_size(cx.theme().font_size * 0.875)),
            )
            .when_some(r.trouble.clone(), |d, why| {
                let whole = why.clone();
                d.child(
                    div()
                        .id("tab-name-trouble")
                        .role(Role::Group)
                        .aria_label(why.clone())
                        .test_support()
                        .ml_2()
                        .max_w(px(260.))
                        .truncate()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(why)
                        .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx)),
                )
            })
    }

    /// ⌘1 … ⌘9: the tabs with a star, and no other.
    pub fn show_number(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.starred().get(n.wrapping_sub(1)) {
            let id = tab.entity_id();
            self.go_to(id, window, cx);
        }
    }

    /// ⌘, and the menu's Settings…: its tab opened, or brought in front.
    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = true;
        self.mobile.get_or_insert_with(|| cx.new(crate::mobile::MobileCard::new));
        self.projects.get_or_insert_with(|| cx.new(crate::setup::FolderCard::new));
        self.search = None;
        self.strip_at = None;
        self.page = Page::Settings;
        self.been(cx);
        cx.notify();
    }

    /// Settings' ×: the tab goes, and the one before it comes back.
    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.mobile = None;
        self.projects = None;
        self.forget(|p| *p == Place::Settings);
        if self.page == Page::Settings {
            let back = self.back;
            self.show(back, cx);
        }
        cx.notify();
    }

    pub fn settings_open(&self) -> bool {
        self.settings_open
    }

    /// ⌘F: the files of the session on screen, shown or hidden — and remembered for the next ones.
    pub fn toggle_files(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.current() {
            view.update(cx, |v, cx| v.toggle_files(cx));
            cx.notify();
        }
    }

    pub fn search_view(&self) -> Option<Entity<Launcher>> {
        self.search.clone()
    }

    /// ⌘K: the search, over whatever is on screen.
    pub fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.is_some() {
            self.search = None;
            cx.notify();
            return;
        }
        let board = self.board.downgrade();
        let launcher = cx.new(|cx| Launcher::new(board, window, cx));
        let subscription = cx.subscribe_in(&launcher, window, |this, _, event: &LauncherEvent, window, cx| match event {
            LauncherEvent::Dismiss => {
                this.search = None;
                cx.notify();
            }
            LauncherEvent::Board(found, act) => {
                this.search = None;
                // Its panel, an epic, a repository: shown on the board. Going to work opens a tab.
                if *act != "terminal" {
                    this.show(Page::Board, cx);
                    this.file = None;
                }
                let (found, act) = (found.clone(), *act);
                this.board.update(cx, |b, cx| b.act_on(found, act, window, cx));
                cx.notify();
            }
        });
        self._subscriptions.push(subscription);
        self.search = Some(launcher);
        cx.notify();
    }

    fn board_said(&mut self, _: &Entity<BoardView>, event: &BoardEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.clone() {
            BoardEvent::OpenStory { story_id, session_id, .. } => {
                // Read from here: the window is in the middle of an update, `find` would read it.
                let here = session_id.and_then(|id| {
                    self.sessions.iter().find(|s| {
                        let s = s.read(cx);
                        s.opened_as() == id || s.session().launch.session_id == id
                    })
                });
                if let Some(view) = here {
                    let id = view.entity_id();
                    self.show(Page::Session(id), cx);
                    return;
                }
                cx.defer(move |cx| crate::launcher::bring_story(story_id, cx, |_, _| {}));
            }
            BoardEvent::NewSession { project, draft } => {
                cx.defer(move |cx| open(Wanted { draft, ..Wanted::fresh(project) }, cx));
            }
            BoardEvent::OpenFile { path } => self.show_file(path, cx),
            BoardEvent::RunCommand { story_id, project, command, line } => self.run_command(story_id, project, command, line, cx),
            BoardEvent::OpenFiles { project } => self.open_page(Kind::Files { project }, cx),
            BoardEvent::OpenPage { page } => {
                if let Some(kind) = Kind::parse(&page) {
                    self.open_page(kind, cx);
                }
            }
            BoardEvent::NoticeAction => self.notice_pressed(cx),
        }
    }

    /// A session that opens by sending `line` — `/k0-plan K42` — tied to its story. A story with
    /// a tab already gets the line there.
    pub fn run_command(&mut self, story: Option<i64>, project: PathBuf, command: String, line: String, cx: &mut Context<Self>) {
        if let Some(id) = story
            && let Some(view) = self.sessions.iter().find(|s| s.read(cx).story() == Some(id)).cloned()
        {
            let entity = view.entity_id();
            self.show(Page::Session(entity), cx);
            cx.defer(move |cx| {
                if let Some((handle, _)) = desk(cx) {
                    let _ = handle.update(cx, |_, window, cx| view.update(cx, |v, cx| v.ordered("", &line, window, cx)));
                }
            });
            return;
        }
        let on_board = story.and_then(|id| self.board.read(cx).board().and_then(|b| b.story(id)).cloned());
        let mut wanted = Wanted::fresh(project);
        if let Some(s) = on_board {
            let title = s.title.split_whitespace().collect::<Vec<_>>().join("-");
            wanted.name = if s.key.is_empty() { title } else { format!("{}-{title}", s.key) };
        }
        // `/k0-ultrawork` drives sessions without asking, as k0 opens it.
        wanted.mode = if matches!(command.as_str(), "k0-ultrawork" | "k0-ultracode") { Mode::Free } else { Mode::Plan };
        wanted.story = story;
        wanted.send = line;
        wanted.command = Some(command);
        cx.defer(move |cx| open(wanted, cx));
    }

    /// A file from the board, over the board, the whole width.
    pub fn show_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let cwd = path.parent().map(PathBuf::from).unwrap_or_default();
        self.file = Some(cx.new(|cx| Viewer::new(path, cwd, cx)));
        self.page = Page::Board;
        self.been(cx);
        cx.notify();
    }

    fn tab_bar(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = self.tabs(cx);
        let stars = self.starred().len();
        // Settings and the page open come before the other sessions in the strip.
        let pages = usize::from(self.settings_open) + usize::from(self.extra.is_some());
        // Which of the two strips the tab in front is in, and its place there.
        let front = match self.page {
            Page::Board => None,
            Page::Settings => Some((false, 0)),
            Page::Other => Some((false, usize::from(self.settings_open))),
            Page::Session(_) => {
                let id = self.front_root();
                tabs.iter().position(|v| Some(v.entity_id()) == id).map(|ix| if ix < stars { (true, ix) } else { (false, pages + ix - stars) })
            }
        };
        let at = front.map(|(star, ix)| (self.page, star, ix, if star { self.stars_was.width } else { self.strip_was.width }));
        if at != self.strip_at {
            self.strip_at = at;
            if let Some((star, ix)) = front {
                let strip = if star { &self.stars_strip } else { &self.strip };
                strip.scroll_to_item(ix);
            }
        }
        let muted = cx.theme().muted_foreground;
        let tab = |id: ElementId, active: bool, cx: &App| shaped_tab(id, tab_look(active, None), cx).test_support();
        let on_board = self.page == Page::Board;
        // The board's tab stays where it is; the others scroll beside it.
        let board = shaped_tab("tab-board".into(), TabLook::Board { front: on_board }, cx)
            .test_support()
            .aria_label("Board")
            .flex_none()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("k0"))
            // k0 Dev says so, so that it is never taken for the k0 one works in.
            .when(crate::dev(), |d| {
                d.child(div().px_1().rounded_sm().text_xs().font_weight(FontWeight::BOLD).bg(cx.theme().warning).text_color(look::ink()).child("DEV"))
            })
            .child(div().text_xs().text_color(cx.theme().button_primary_foreground.opacity(0.6)).child(number_key(0)))
            .on_click(cx.listener(|this, _, _, cx| this.show(Page::Board, cx)));
        let board = pressed(board);
        // Every tab as wide as its name. The wheel over them, or a swipe, scrolls them sideways.
        let mut bar = pressed(div())
            .id("tab-strip")
            .test_support()
            .overflow_x_scroll()
            .track_scroll(&self.strip)
            .flex()
            .items_center()
            .h_full()
            .gap_1()
            .min_w_0()
            // On Windows no wider than its tabs: the window is moved by what is left empty.
            .map(|d| if cfg!(windows) { d.flex_initial() } else { d.flex_1() });
        // Settings is a page like the others: a white tab with its ×, right after the board's.
        if self.settings_open {
            bar = bar.child(
                tab("tab-settings".into(), self.page == Page::Settings, cx)
                    .aria_label("Settings")
                    .flex_none()
                    .child(div().min_w_0().truncate().child("Settings"))
                    .child(
                        div()
                            .id("tab-settings-close")
                            .role(Role::Button)
                            .aria_label("Close Settings")
                            .test_support()
                            .flex_none()
                            .px_1()
                            .rounded_sm()
                            .text_color(muted)
                            .hover(|s| s.bg(cx.theme().accent))
                            .child("×")
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_settings(cx);
                            })),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_settings(cx))),
            );
        }
        if let Some(extra) = self.extra.clone() {
            let active = self.page == Page::Other;
            bar = bar.child(
                tab("tab-page".into(), active, cx)
                    .aria_label(extra.read(cx).kind.title())
                    .flex_none()
                    .max_w_full()
                    .child(div().min_w_0().truncate().child(extra.read(cx).kind.title()))
                    .child(
                        div()
                            .id("tab-page-close")
                            .role(Role::Button)
                            .aria_label("Close this page")
                            .test_support()
                            .flex_none()
                            .px_1()
                            .rounded_sm()
                            .text_color(muted)
                            .hover(|s| s.bg(cx.theme().accent))
                            .child("×")
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.extra = None;
                                this.forget(|p| matches!(p, Place::Page(_)));
                                if this.page == Page::Other {
                                    this.show(Page::Board, cx);
                                }
                                cx.notify();
                            })),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.show(Page::Other, cx))),
            );
        }
        // The tabs with a star stay where they are, as the board's does, while the others scroll.
        let starred = (stars > 0).then(|| {
            pressed(div())
                .id("tab-starred")
                .test_support()
                .overflow_x_scroll()
                .track_scroll(&self.stars_strip)
                .flex()
                .flex_none()
                .items_center()
                .h_full()
                .gap_1()
                .mr_1()
                .max_w(relative(STARS_WIDEST))
                .children(tabs[..stars].iter().enumerate().map(|(ix, view)| self.session_tab(ix, view, true, cx)))
        });
        for (ix, view) in tabs.iter().enumerate().skip(stars) {
            bar = bar.child(self.session_tab(ix, view, false, cx));
        }
        // Live sessions without a tab here — in a terminal, say: one click away, in the search.
        let open = self.sessions.iter().map(|s| s.read(cx).session().launch.session_id.clone()).collect::<Vec<_>>();
        let elsewhere = self.board.read(cx).live_elsewhere(&open);
        let (drawn, stars_drawn) = (self.strip_was, self.stars_was);
        let count = elsewhere + drawn.hidden + stars_drawn.hidden;
        let room = rems(MORE_REMS);
        let more = (elsewhere > 0 || drawn.overflows || stars_drawn.overflows).then(|| {
            let slot = pressed(div()).w(room).h_full().flex_none().flex().items_center();
            if count == 0 {
                return slot;
            }
            slot.child(
                tab("tab-more".into(), false, cx)
                    .aria_label("More sessions")
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(muted)
                    .child(format!("+{count} more"))
                    .on_click(cx.listener(|this, _, window, cx| this.search(window, cx))),
            )
        });
        // What is in sight is known only once the tabs are laid out: measured right after them, and
        // drawn again when it is not what "+N more" says.
        let taken = if more.is_some() { f32::from(room.to_pixels(window.rem_size())) } else { 0. };
        let (handle, stars_handle, this, all) = (self.strip.clone(), self.stars_strip.clone(), cx.weak_entity(), pages + tabs.len() - stars);
        let measure = canvas(
            move |_, _, cx| {
                let shown = |handle: &ScrollHandle, all: usize, pages: usize, taken: f32| {
                    let spans: Vec<(f32, f32)> =
                        (0..all).filter_map(|ix| handle.bounds_for_item(ix)).map(|b| (f32::from(b.left()), f32::from(b.right()))).collect();
                    let view = handle.bounds();
                    strip(&spans, pages, (f32::from(view.left()), f32::from(view.right())), f32::from(handle.offset().x), taken)
                };
                let now = shown(&handle, all, pages, taken);
                // "+N more" takes its room from the others, never from these.
                let stars_now = if stars > 0 { shown(&stars_handle, stars, 0, 0.) } else { Strip::default() };
                if (now, stars_now) != (drawn, stars_drawn) {
                    cx.defer(move |cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.strip_was = now;
                            this.stars_was = stars_now;
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0();
        // No line under the tabs: the tab in front runs straight into the bar of its colour. What is
        // in the bar is laid over it, so that the tabs, however wide together, never widen it.
        TitleBar::new().border_b_0().child(
            div().relative().w_full().h_full().child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .pr_3()
                    .gap_2()
                    // No gap around "+N more": its room is all it takes from the strip.
                    .child(div().flex().flex_1().min_w_0().h_full().items_center().child(board.mr_1()).children(starred).child(bar).children(more).child(measure))
                    // On the right the update, when there is one, and always the bug, the last of all;
                    // Settings is in the k0 menu and on ⌘,.
                    .child(
                        pressed(div())
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_2()
                            .children(update_notice(cx).map(|n| div().max_w(px(UPDATE_WIDEST)).overflow_hidden().child(n)))
                            .child(report_button(cx)),
                    ),
            ),
        )
    }

    /// A session's tab, the `ix`th shown: its star, when it has one or is in front, its dot, its name
    /// and, with a star, its key.
    fn session_tab(&self, ix: usize, view: &Entity<SessionView>, starred: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = view.entity_id();
        let session = view.read(cx);
        let name = session.title();
        let active = self.front_root() == Some(id);
        // In front, the tab has the colour of the bar under it, whichever of its family is shown;
        // behind, that of the one in its family that needs the person most.
        let status = self.tab_status(id, active, cx);
        let colour = look::colour(status, cx);
        let (strong, faint) = if active {
            (look::ink_on(colour), look::ink_on(colour).opacity(0.6))
        } else {
            (cx.theme().foreground, cx.theme().muted_foreground)
        };
        shaped_tab(("tab", ix + 1).into(), tab_look(active, Some(colour)), cx)
            .test_support()
            .aria_label(name.clone())
            .flex_none()
            // Cut only when the name alone is wider than the whole strip.
            .max_w_full()
            .when(active, |d| d.child(self.star(id, starred, strong, faint, cx)))
            // Behind, one with a star only shows it: a click there goes to the tab, as anywhere on it.
            .when(starred && !active, |d| {
                d.child(div().id(("tab-starred-mark", ix + 1)).test_support().flex_none().text_color(strong).child(Icon::new(IconName::StarFill).size_3p5()))
            })
            // The dot says a tab's state; the one in front is all that colour already.
            .when(!active, |d| d.child(look::dot(status, 9., cx)))
            .map(|d| match self.renaming.as_ref().filter(|r| r.of == id) {
                Some(r) => d.child(self.name_box(r, cx)),
                None => d.child(div().min_w_0().truncate().child(name)),
            })
            .when(starred && ix < TABS, |d| d.child(div().flex_none().text_xs().text_color(faint).child(number_key(ix + 1))))
            .when(active, |d| {
                d.child(
                    div()
                        .id("tab-close")
                        .role(Role::Button)
                        .aria_label("Close this tab")
                        .test_support()
                        .flex_none()
                        .px_1()
                        .rounded_sm()
                        .text_color(look::ink().opacity(0.6))
                        .hover(|s| s.bg(look::ink().opacity(0.1)))
                        .child("×")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_tab(id, window, cx);
                        })),
                )
            })
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                if e.click_count() == 2 {
                    // The title bar under it takes a double click for the window's size.
                    cx.stop_propagation();
                    return this.rename_tab(id, window, cx);
                }
                this.go_to(id, window, cx)
            }))
    }

    /// The star of the tab in front: an outline, full and dark under the pointer and once it is given.
    /// Only there can it be given or taken away.
    fn star(&self, id: EntityId, starred: bool, strong: Hsla, faint: Hsla, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let group: SharedString = "tab-star".into();
        let says = if starred { "Remove the star" } else { "Star: keep it next to k0" };
        let icon = |name: IconName, colour: Hsla| div().absolute().inset_0().flex().items_center().justify_center().text_color(colour).child(Icon::new(name).size_3p5());
        div()
            .id("tab-star")
            .group(group.clone())
            .role(Role::Button)
            .aria_label(says)
            .test_support()
            .relative()
            .flex_none()
            .size_5()
            .mx(px(-3.))
            .cursor_pointer()
            .tooltip(move |window, cx| Tooltip::new(says).build(window, cx))
            .map(|d| {
                if starred {
                    return d.child(icon(IconName::StarFill, strong));
                }
                d.child(icon(IconName::Star, faint).group_hover(group.clone(), |s| s.invisible()))
                    .child(icon(IconName::StarFill, strong).invisible().group_hover(group, |s| s.visible()))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_star(id, cx);
            }))
    }

    /// The colour of a root's tab: in front, the session shown; behind, the most pressing of its family.
    fn tab_status(&self, root: EntityId, active: bool, cx: &App) -> &'static str {
        let of = |s: &Entity<SessionView>| {
            let v = s.read(cx);
            status_of(&v.session().talk, v.story(), cx)
        };
        if active && let Some(current) = self.current() {
            return of(&current);
        }
        std::iter::once(root)
            .chain(self.families.linked(root).iter().copied())
            .filter_map(|id| self.sessions.iter().find(|s| s.entity_id() == id))
            .map(|s| {
                let v = s.read(cx);
                let st = of(s);
                (rank(st, look::Stand::of(&v.session().talk) == look::Stand::Off), st)
            })
            .min_by_key(|(r, _)| *r)
            .map_or("", |(_, st)| st)
    }

    /// What the strip of tabs shows now, for the tests: the tabs out of sight are those of both strips.
    pub fn strip_shown(&self) -> Strip {
        Strip { hidden: self.strip_was.hidden + self.stars_was.hidden, ..self.strip_was }
    }

    /// How a tab looks, for the tests: in front or not, and in which colour.
    pub fn tab_looks(&self, cx: &App) -> Vec<(String, TabLook)> {
        let mut out = vec![("Board".to_string(), TabLook::Board { front: self.page == Page::Board })];
        for view in self.tabs(cx) {
            let v = view.read(cx);
            let active = self.front_root() == Some(view.entity_id());
            out.push((v.title(), tab_look(active, Some(look::colour(self.tab_status(view.entity_id(), active, cx), cx)))));
        }
        out
    }

    /// Closes a session's tab: Claude is let go of, the conversation stays where it always is.
    fn close_tab(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.sessions.iter().find(|s| s.entity_id() == id).cloned() else { return };
        if view.read(cx).is_busy() {
            let answer = window.prompt(
                PromptLevel::Warning,
                "Claude is still working here.",
                Some("Closing the tab stops it. The conversation is kept."),
                &["Close", "Cancel"],
                cx,
            );
            cx.spawn_in(window, async move |this, cx| {
                if answer.await == Ok(0) {
                    let _ = this.update_in(cx, |this, window, cx| this.let_go(view, window, cx));
                }
            })
            .detach();
            return;
        }
        self.let_go(view, window, cx);
    }

    fn let_go(&mut self, view: Entity<SessionView>, window: &mut Window, cx: &mut Context<Self>) {
        view.update(cx, |v, cx| v.close_quietly(window, cx, |_| {}));
    }

    fn settings_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let now = settings::get(cx);
        let muted = cx.theme().muted_foreground;
        let row = |title: &'static str, about: &'static str| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_sm().text_color(muted).child(about))
        };
        let pick = |id: SharedString, label: String, on: bool| {
            let b = Button::new(id).label(label);
            if on { b.primary() } else { b.outline() }
        };
        div()
            .id("settings-page")
            .size_full()
            .overflow_y_scroll()
            .bg(cx.theme().background)
            .child(
                div()
                    .max_w(px(760.))
                    .mx_auto()
                    .px_8()
                    .py_8()
                    .flex()
                    .flex_col()
                    .gap_8()
                    .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child("Settings"))
                    // The version and its update, as Cursor has them: one line, one button.
                    .child(row("Updates", "k0 looks for a newer version when it starts and every hour, and downloads it by itself.").child(updates_row(cx)))
                    .child(row("Problems", "Something in k0 does not work as it should? Tell whoever makes it: you see what is sent, and nothing leaves before you press Send.").child(
                        div().flex().child(
                            Button::new("settings-report")
                                .label("Report a Problem…")
                                .outline()
                                .on_click(cx.listener(|this, _, _, cx| this.open_page(Kind::Report, cx))),
                        ),
                    ))
                    .children(self.projects.clone())
                    .child(row("Theme", if cfg!(target_os = "macos") { "Light, dark, or as the Mac is." } else { "Light, dark, or as Windows is." }).child(div().flex().gap_2().children(
                        ThemeChoice::ALL.map(|choice| {
                            pick(format!("theme-{}", choice.key()).into(), choice.label().into(), now.theme == choice)
                                .on_click(move |_, _, cx| settings::change(cx, |s| s.theme = choice))
                        }),
                    )))
                    .child(row("Font", "The letters of everything in the window.").child(
                        div().flex().flex_wrap().gap_2().children(settings::families(cx, &now.font_family).into_iter().enumerate().map(
                            |(ix, family)| {
                                let on = family.eq_ignore_ascii_case(&now.font_family);
                                let chosen = family.clone();
                                pick(format!("font-{ix}").into(), family, on)
                                    .on_click(move |_, _, cx| settings::change(cx, |s| s.font_family = chosen.clone()))
                            },
                        )),
                    ))
                    .child(
                        row("Size", if cfg!(target_os = "macos") { "⌘+ and ⌘− do the same from anywhere." } else { "Ctrl++ and Ctrl+− do the same from anywhere." }).child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(Button::new("font-smaller").label("A−").on_click(|_, _, cx| settings::smaller(cx)))
                                .child(div().min_w(px(64.)).text_center().child(format!("{:.0} pt", now.font_size)))
                                .child(Button::new("font-bigger").label("A+").on_click(|_, _, cx| settings::bigger(cx))),
                        ),
                    )
                    .child(row("Notifications", "A notification when a story needs an answer or an approval.").child(
                        div().flex().gap_2().children([(true, "On"), (false, "Off")].map(|(on, label)| {
                            pick(format!("notifications-{}", label.to_lowercase()).into(), label.into(), now.notifications == on)
                                .on_click(move |_, _, cx| settings::change(cx, |s| s.notifications = on))
                        })),
                    ))
                    .child(row("Handovers", "When a session hands work to another repository, the story it creates there starts its own session, in Plan. Off: you start it from the board.").child(
                        div().flex().gap_2().children([(true, "On"), (false, "Off")].map(|(on, label)| {
                            pick(format!("handover-autostart-{}", label.to_lowercase()).into(), label.into(), now.handover_autostart == on)
                                .on_click(move |_, _, cx| settings::change(cx, |s| s.handover_autostart = on))
                        })),
                    ))
                    .child(row("Closing summary", "When a piece of work ends, Claude says what it did and what is left for you, in numbered lines you can click to answer. A change counts from the next new conversation.").child(
                        div().flex().gap_2().children([(true, "On"), (false, "Off")].map(|(on, label)| {
                            pick(format!("closing-summary-{}", label.to_lowercase()).into(), label.into(), now.closing_summary == on)
                                .on_click(move |_, _, cx| settings::change(cx, |s| s.closing_summary = on))
                        })),
                    ))
                    .children(self.mobile.clone())
                    .child(row("Shortcuts", "The keys of the window. They cannot be changed yet.").child(
                        div().id("shortcuts").test_support().flex().flex_col().gap_1().children(SHORTCUTS.iter().map(|(key, what)| {
                            div()
                                .flex()
                                .gap_4()
                                .child(div().w(px(120.)).flex_none().font_weight(FontWeight::MEDIUM).child(shown_key(key)))
                                .child(div().child(*what))
                        }))
                        .children(CLICKS.iter().map(|(how, what)| {
                            let how = how.replace("⌘", if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" });
                            div()
                                .flex()
                                .gap_4()
                                .child(div().w(px(120.)).flex_none().font_weight(FontWeight::MEDIUM).child(how))
                                .child(div().child(*what))
                        })),
                    ))
                    .child(row("k0's server", "Where the board is read from.").child(
                        div().text_sm().child(server_said(&serving::role(cx), cx.try_global::<serving::Serving>().map_or_else(serving::port, |s| s.port))),
                    ))
                    .child(div().text_sm().text_color(muted).child(format!(
                        "Kept in {}. Claude can change it too: ask it for “a dark theme” or “a bigger font”.",
                        settings::file().display()
                    ))),
            )
    }
}

impl DeskView {
    /// The switch, asked inside the window: what it will do, and two buttons, "Not now" first.
    fn switch_sheet(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let port = cx.try_global::<serving::Serving>().map_or_else(serving::port, |s| s.port);
        let plan = serving::switch_plan(k0_mac::cmd::uid(), port, false);
        div()
            .id("switch-overlay")
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(90.))
            .bg(gpui_kit::black().opacity(0.35))
            .on_click(cx.listener(|this, _, _, cx| {
                this.confirm_switch = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("switch-sheet")
                    .w(px(620.))
                    .max_w_full()
                    .p_6()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().popover)
                    .shadow_2xl()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("Run the board from this k0?"))
                    .child(div().text_sm().child(
                        "The old k0 serves the board now. Switching stops it and its menu-bar app, waits for the port to be free, \
                         and starts this k0's own server. Your stories stay where they are: both read the same database.",
                    ))
                    .child(div().text_sm().text_color(muted).child("What it runs:"))
                    .child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(cx.theme().muted)
                            .text_xs()
                            .font_family(cx.theme().mono_font_family.clone())
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(plan.iter().map(|step| div().child(step.to_string()))),
                    )
                    .child(div().text_sm().text_color(muted).child(
                        "The old k0 is not uninstalled: it starts again at the next login unless you remove it.",
                    ))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(Button::new("switch-cancel").label("Not now").on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_switch = false;
                                cx.notify();
                            })))
                            .child(
                                Button::new("switch-confirm")
                                    .label("Switch")
                                    .danger()
                                    .on_click(cx.listener(|this, _, _, cx| this.switch_now(cx))),
                            ),
                    ),
            )
    }
}

/// The settings' line about the server.
fn server_said(role: &ServerRole, port: u16) -> String {
    match role {
        ServerRole::Looking => format!("Read from port {port}."),
        ServerRole::Serving => format!("This k0's own, on port {port}."),
        ServerRole::ClientOfRust => format!("Another k0 app or k0-server, on port {port}."),
        ServerRole::ClientOfOld => format!("The old k0, on port {port}. The Switch on the board moves it here."),
        ServerRole::Blocked => format!("Port {port} is taken by something that is not k0."),
        ServerRole::Failed(why) => format!("This k0's own did not start: {why}"),
    }
}

struct BoardKeys;
impl Global for BoardKeys {}

fn take_keys_from_board(cx: &mut App) {
    if cx.has_global::<BoardKeys>() {
        return;
    }
    cx.set_global(BoardKeys);
    let (k, plus, minus, zero) = if cfg!(target_os = "macos") {
        ("cmd-k", "cmd-=", "cmd--", "cmd-0")
    } else {
        ("ctrl-k", "ctrl-=", "ctrl--", "ctrl-0")
    };
    cx.bind_keys([
        KeyBinding::new(k, Search, Some("K0Board")),
        KeyBinding::new("ctrl-k", Search, Some("K0Board")),
        KeyBinding::new(plus, Bigger, Some("K0Board")),
        KeyBinding::new(minus, Smaller, Some("K0Board")),
        KeyBinding::new(zero, ShowBoard, Some("K0BoardCanvas")),
    ]);
}

/// The server changed hands, or a switch moved on: the board's line follows.
pub fn server_changed(cx: &mut App) {
    if let Some((handle, view)) = desk(cx) {
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, _, cx| {
                view.update(cx, |d, cx| {
                    d.refresh_notice(cx);
                    d.board.update(cx, |b, cx| b.redraw(cx));
                    cx.notify();
                })
            });
        });
    }
}

impl Render for DeskView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.relink(cx);
        let row = self.row(cx);
        if cx.try_global::<Row>() != Some(&row) {
            cx.set_global(row);
        }
        let title = match self.page {
            Page::Board => if crate::dev() { "k0 Dev".to_string() } else { "k0".to_string() },
            Page::Settings => "Settings".to_string(),
            Page::Other => self.extra.as_ref().map(|p| p.read(cx).kind.title()).unwrap_or_default(),
            Page::Session(_) => self.current().map(|s| s.read(cx).title()).unwrap_or_default(),
        };
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        let content: AnyElement = match self.page {
            Page::Board if self.setup.as_ref().is_some_and(|s| s.read(cx).showing()) => {
                self.setup.clone().expect("it is there").into_any_element()
            }
            Page::Session(_) if self.shut(cx) => {
                self.setup.clone().expect("it is there").into_any_element()
            }
            Page::Board => match self.file.clone() {
                Some(file) => div()
                    .size_full()
                    .flex()
                    .flex_col()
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
                            .children(crate::viewer::export_button(&file, "board-file-export", cx))
                            .child(Button::new("board-file-close").label("Close").small().ghost().on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.file = None;
                                    cx.notify();
                                },
                            ))),
                    )
                    .child(div().flex_1().min_h_0().child(file))
                    .into_any_element(),
                None => self.board.clone().into_any_element(),
            },
            Page::Session(_) => match self.current() {
                Some(view) => view.into_any_element(),
                None => self.board.clone().into_any_element(),
            },
            Page::Settings => self.settings_page(cx).into_any_element(),
            Page::Other => match self.extra.clone() {
                Some(page) => page.into_any_element(),
                None => self.board.clone().into_any_element(),
            },
        };
        div()
            .id("desk")
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            // k0 Dev says so across the top, so it is never taken for k0.
            .when(crate::dev(), |d| {
                d.child(
                    div()
                        .id("dev-bar")
                        .test_support()
                        .w_full()
                        .flex_none()
                        .py_1()
                        // Clear of the window's three buttons, which sit over this bar on a Mac.
                        .pl(px(if cfg!(target_os = "macos") { 84. } else { 16. }))
                        .pr_4()
                        .bg(gpui_kit::rgb(0xfde68a))
                        .text_color(gpui_kit::rgb(0x5c4400))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child("k0 Dev — the development version, to try a build. The sessions' Claude runs in k0."),
                )
            })
            .child(self.tab_bar(window, cx))
            // What a session's coloured bar is to its tab, thin: the board has nothing to say in it.
            .when(self.page == Page::Board, |d| {
                d.child(div().id("board-line").test_support().w_full().flex_none().h(px(BOARD_LINE)).bg(cx.theme().button_primary))
            })
            .child(
                div().relative().flex_1().min_h_0().child(content).when(self.confirm_switch, |d| d.child(self.switch_sheet(cx))).when_some(self.search.clone(), |d, search| {
                    d.child(
                        div()
                            .id("search-overlay")
                            .absolute()
                            .inset_0()
                            .flex()
                            .justify_center()
                            .pt_10()
                            .bg(gpui_kit::black().opacity(0.35))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.search = None;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .id("search-panel")
                                    .w(px(820.))
                                    .max_w_full()
                                    .h(relative(0.75))
                                    .rounded_lg()
                                    .overflow_hidden()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .shadow_2xl()
                                    .on_click(|_, _, cx| cx.stop_propagation())
                                    .child(search),
                            ),
                    )
                }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn the_key_is_not_the_name() {
        assert_eq!(parted("K1724-Context"), ("K1724-", "Context"));
        assert_eq!(parted("K7-A-B"), ("K7-", "A-B"));
        for whole in ["Kitchen-Sink", "K-9", "K12", "Just looking", ""] {
            assert_eq!(parted(whole), ("", whole));
        }
    }

    #[::core::prelude::v1::test]
    fn stopped_then_red_then_orange_then_yellow_then_blue_then_white() {
        // Opened in this order. c asked first, then a; p's plan came before q's; b is your turn; d works; e sleeps;
        // s stopped halfway after all of them.
        let all = [
            ('a', rank("ASK", false), 7), ('q', rank("PLANNED", false), 5), ('b', rank("IDLE", false), 0), ('c', rank("ASK", false), 3),
            ('p', rank("PLANNED", false), 1), ('d', rank("WORKING", false), 0), ('e', rank("BACKLOG", true), 0), ('s', rank("STOPPED", false), 9),
        ];
        assert_eq!(order(&all), ['s', 'c', 'a', 'p', 'q', 'b', 'd', 'e']);
        // Within a colour, the order they were opened: blue d before blue f, opened later.
        let all = [('d', 8, 0), ('b', 10, 0), ('f', 8, 0)];
        assert_eq!(order(&all), ['d', 'f', 'b']);
        assert_eq!(order(&[('a', 8, 0), ('b', 8, 0)]), ['a', 'b'], "one colour, nothing moves");
        // Asleep on a story that is your turn: yellow too, after those awake and before the blue.
        assert_eq!(order(&[('z', rank("IDLE", true), 0), ('w', rank("PLANNING", false), 0), ('y', rank("IDLE", false), 0)]), ['y', 'z', 'w']);
    }

    #[::core::prelude::v1::test]
    fn the_tabs_out_of_sight_are_counted() {
        // A page, then four sessions of different widths, 600 in all.
        let tabs = [(100., 180.), (184., 300.), (304., 480.), (484., 560.), (564., 700.)];
        let seen = |view, offset, more| strip(&tabs, 1, view, offset, more);
        assert_eq!(seen((100., 700.), 0., 0.), Strip { hidden: 0, overflows: false, width: 600. }, "room for all");
        assert_eq!(seen((100., 500.), 0., 0.).hidden, 2, "past the right edge");
        assert_eq!(seen((100., 400.), 0., 0.).hidden, 3, "half in sight is not in sight");
        assert_eq!(seen((100., 500.), -150., 0.).hidden, 2, "one past each edge");
        assert_eq!(seen((100., 500.), -200., 0.).hidden, 1, "at the end; the page is not counted");
        assert!(seen((100., 500.), 0., 88.).overflows);
        assert!(!seen((100., 620.), 0., 88.).overflows, "they fit once \"+N more\" is gone");
        assert_eq!(strip(&[], 0, (100., 500.), 0., 0.), Strip { hidden: 0, overflows: false, width: 400. });
    }

    #[::core::prelude::v1::test]
    fn the_update_button_says_the_version_it_installs() {
        assert_eq!(update_label("1.2.3"), "Update k0 (1.2.3)");
        assert_eq!(update_label("local build"), "Update k0 (local build)", "a build with no number");
    }

    #[::core::prelude::v1::test]
    fn keys_are_said_as_the_platform_says_them() {
        if cfg!(target_os = "macos") {
            assert_eq!(shown_key("shift-d"), "⌘⇧D");
            assert_eq!(shown_key("alt-left"), "⌘⌥←");
            assert_eq!(shown_key("enter"), "⌘↵");
            assert_eq!(shown_key("f"), "⌘F");
        } else {
            assert_eq!(shown_key("shift-d"), "Ctrl+Shift+D");
            assert_eq!(shown_key("alt-left"), "Ctrl+Alt+←");
            assert_eq!(shown_key("enter"), "Ctrl+Enter");
        }
    }

}

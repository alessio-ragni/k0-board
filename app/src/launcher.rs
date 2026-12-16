//! The one search, ⌘K, wherever the keyboard is — the board included. It lies over the window
//! and lists, best first: the sessions open in a tab, then what the board's own finder finds
//! (stories by number, title and notes, epics, repositories — ranked by the board's rules), then
//! the conversations opened here before that belong to no story. Under the box, the repositories
//! with sessions open and how many: one of them, pressed, keeps only its lines.
//!
//! ↑↓ move, Enter takes the line's main button (a story's session), ⌘Enter opens the story on the
//! board, Esc puts the search away.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use gpui_kit::base::input::{MoveDown, MoveUp};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use k0_board_view::BoardView;
use k0_board_view::logic::{Found, Row};
use k0_board_view::model::Story;
use k0_engine::launch::open_elsewhere;

use crate::desk::{self, Wanted};
use crate::look;
use crate::memory::{self, Remembered};

#[derive(Clone)]
pub enum Entry {
    /// A session with a tab: its id, its name, its folder, where it stands.
    Open(String, String, String, look::Stand),
    /// What the board's finder found.
    Found(Row),
    Conversation(Remembered),
}

pub enum LauncherEvent {
    Dismiss,
    /// Something on the board: `act` is the finder's — `terminal` (go to work on it), `open`
    /// (its panel), `reopen`, `repo` (filter the board to it).
    Board(Found, &'static str),
}

impl EventEmitter<LauncherEvent> for Launcher {}

pub struct Launcher {
    query: Entity<InputState>,
    board: WeakEntity<BoardView>,
    conversations: Vec<Remembered>,
    /// The only repository listed, by its path.
    repo: Option<String>,
    at: usize,
    _subscriptions: Vec<Subscription>,
}

/// ⌘K from anywhere: the search, in the window.
pub fn open(cx: &mut App) {
    desk::with_desk(cx, |handle, view, cx| {
        let _ = handle.update(cx, |_, window, cx| {
            view.update(cx, |d, cx| {
                if !d.searching() {
                    d.search(window, cx)
                }
            })
        });
    });
}

/// Opens a story in a tab, from wherever it is. The board is read again first: between the
/// list being drawn and the click, the story may have started in a terminal, and opening it
/// twice is the one thing that must not happen. `then` hears of trouble.
pub fn bring_story(story: i64, cx: &mut App, then: impl FnOnce(Option<String>, &mut App) + 'static) {
    let mine = desk::open_ids(cx);
    // The old k0 opens its sessions here when K0 Desk is its terminal: it is asked, and the tab
    // comes back as its order, so it always knows where the session is.
    if crate::link::on() {
        let asking = cx.background_executor().spawn(async move {
            let board = desk::board();
            let story = board.stories()?.into_iter().find(|s| s.id == story).ok_or("That story is closed.")?;
            let id = story.session_id.clone().unwrap_or_default();
            if story.alive && !story.window.starts_with("desk:") && !mine.contains(&id) {
                if story.status != "IDLE" {
                    return Err(
                        "Claude is busy in its terminal: it moves when it is free.".to_string(),
                    );
                }
                board.close_terminal(story.id)?;
                for _ in 0..80 {
                    if open_elsewhere(&id, None).is_none() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            board.start(story.id, story.session_id.is_some())
        });
        cx.spawn(async move |cx| {
            let done = asking.await;
            cx.update(|cx| then(done.err(), cx));
        })
        .detach();
        return;
    }
    let moving = cx.background_executor().spawn(async move {
        let board = desk::board();
        let story = board.stories()?.into_iter().find(|s| s.id == story).ok_or("That story is closed.")?;
        // k0 Dev runs no Claude: the story's session is k0's, and this window connects to it.
        // Nothing open elsewhere is closed from here either.
        if crate::dev() {
            return Ok(Wanted { watching: true, ..Wanted::story(&story) });
        }
        let wanted = Wanted::story(&story);
        let Some(id) = story.session_id.filter(|id| !mine.contains(id) && open_elsewhere(id, None).is_some()) else {
            return Ok(wanted);
        };
        if story.busy {
            return Err("Claude is working in its terminal: let it finish.".to_string());
        }
        board.close_terminal(story.id)?;
        for _ in 0..80 {
            if open_elsewhere(&id, None).is_none() {
                return Ok(wanted);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("Its terminal is still open.".to_string())
    });
    cx.spawn(async move |cx| {
        let done = moving.await;
        cx.update(|cx| match done {
            Ok(wanted) => {
                desk::open(wanted, cx);
                then(None, cx);
            }
            Err(why) => then(Some(why), cx),
        });
    })
    .detach();
}

/// Where a story's session stands, as the dot of its line.
pub fn stand_of(s: &Story) -> look::Stand {
    use look::Stand;
    if !s.alive() {
        return Stand::Off;
    }
    match s.status.as_str() {
        "ASK" => Stand::Answer,
        "PLANNED" => Stand::Approval,
        "IDLE" => Stand::Idle,
        "WORKING" | "PLANNING" => Stand::Working,
        _ => Stand::Off,
    }
}

/// The repository a session belongs to: its story's, or the deepest one its folder is in — a
/// worktree is inside its own — or that folder, when the board knows none.
fn repo_of(session: &str, cwd: &str, stories: &[Story]) -> String {
    let of_story = stories.iter().find(|s| s.session_id.as_deref() == Some(session)).map(|s| &s.project_path);
    let around = || {
        stories
            .iter()
            .map(|s| &s.project_path)
            .filter(|p| !p.is_empty() && Path::new(cwd).starts_with(p))
            .max_by_key(|p| p.len())
    };
    of_story.or_else(around).cloned().unwrap_or_else(|| cwd.to_string())
}

/// The repositories with sessions open and how many each, the most first. Open is a tab here, even
/// asleep, or a Claude running for a story anywhere else; one that is both counts once.
pub fn repos(open: &[(String, String, String, look::Stand)], stories: &[Story]) -> Vec<(String, usize)> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for (id, _, cwd, _) in open {
        if seen.insert(id) {
            *counts.entry(repo_of(id, cwd, stories)).or_default() += 1;
        }
    }
    for s in stories.iter().filter(|s| s.alive()) {
        if s.session_id.as_deref().is_none_or(|id| seen.insert(id)) {
            *counts.entry(s.project_path.clone()).or_default() += 1;
        }
    }
    let mut all: Vec<(String, usize)> = counts.into_iter().collect();
    all.sort_by(|(a, x), (b, y)| y.cmp(x).then_with(|| last_part(a).cmp(last_part(b))).then_with(|| a.cmp(b)));
    all
}

fn last_part(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Every line of the search, best first: open tabs, the board's finder, past conversations. With
/// `repo`, only that repository's.
pub fn entries(
    query: &str,
    repo: Option<&str>,
    open: &[(String, String, String, look::Stand)],
    found: Vec<Row>,
    stories: &[Story],
    conversations: &[Remembered],
) -> Vec<Entry> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
    let matches = |text: String| {
        let text = text.to_lowercase();
        words.iter().all(|w| text.contains(w.as_str()))
    };
    let within = |path: &str| repo.is_none_or(|r| r == path);
    let here: Vec<&String> = open.iter().map(|(id, ..)| id).collect();
    let tabs = open
        .iter()
        .filter(|(_, name, cwd, _)| matches(format!("{name} {cwd}")))
        .filter(|(id, _, cwd, _)| repo.is_none() || within(&repo_of(id, cwd, stories)))
        .map(|(id, name, cwd, stand)| Entry::Open(id.clone(), name.clone(), cwd.clone(), *stand));
    // A story whose session has a tab is that tab already.
    let found = found.into_iter().filter(|r| match r.found {
        Found::Story(id) => !stories.iter().any(|s| s.id == id && s.session_id.as_ref().is_some_and(|sid| here.contains(&sid))),
        _ => true,
    });
    let found = found.filter(|r| match &r.found {
        Found::Story(id) => repo.is_none() || stories.iter().any(|s| s.id == *id && within(&s.project_path)),
        Found::Epic(_, path) | Found::Repo(path) => within(path),
    });
    // A conversation about a story is on the board already, as that story.
    let loose = conversations
        .iter()
        .filter(|c| c.story.is_none_or(|id| !stories.iter().any(|s| s.id == id)))
        .filter(|c| !here.contains(&&c.session_id))
        .filter(|c| matches(format!("{} {}", c.name, c.cwd.display())))
        .filter(|c| repo.is_none() || within(&repo_of(&c.session_id, &c.cwd.display().to_string(), stories)))
        .cloned()
        .map(Entry::Conversation);
    tabs.chain(found.map(Entry::Found)).chain(loose).collect()
}

impl Launcher {
    pub fn new(board: WeakEntity<BoardView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder("K42, a word of a title or of the notes, an epic, a repository, a session…")
        });
        query.update(cx, |q, cx| q.focus(window, cx));
        let mine = window.window_handle();
        let mut subscriptions = vec![cx.subscribe(&query, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                this.at = 0;
                cx.notify()
            }
            InputEvent::PressEnter { secondary, .. } => this.take(this.at, *secondary, cx),
            _ => {}
        })];
        let this = cx.weak_entity();
        // Esc puts the search away, whoever has the keyboard.
        subscriptions.push(cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == mine && event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                let _ = this.update(cx, |_, cx| cx.emit(LauncherEvent::Dismiss));
            }
        }));
        if let Some(board) = board.upgrade() {
            // The board read again: the lines follow it.
            subscriptions.push(cx.observe(&board, |_, _, cx| cx.notify()));
        }
        let mut this = Launcher { query, board, conversations: Vec::new(), repo: None, at: 0, _subscriptions: subscriptions };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let reading = cx.background_executor().spawn(async { memory::all() });
        cx.spawn(async move |this, cx| {
            let conversations = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.conversations = conversations;
                cx.notify();
            });
        })
        .detach();
    }

    fn stories(&self, cx: &App) -> Vec<Story> {
        self.board.upgrade().and_then(|b| b.read(cx).board().map(|b| b.stories().to_vec())).unwrap_or_default()
    }

    /// The sessions with a tab: their id, name, folder and where they stand.
    fn open_tabs(cx: &App) -> Vec<(String, String, String, look::Stand)> {
        desk::windows(cx)
            .iter()
            .map(|(_, v)| {
                let v = v.read(cx);
                let s = v.session();
                (s.launch.session_id.clone(), v.title(), s.launch.cwd.display().to_string(), look::Stand::of(&s.talk))
            })
            .collect()
    }

    pub fn entries(&self, cx: &App) -> Vec<Entry> {
        let query = self.query.read(cx).value().to_string();
        // The finder's first 50 may hold none of the repository picked: then it is asked for all.
        let limit = if self.repo.is_some() { usize::MAX } else { 50 };
        let found = self.board.upgrade().map(|b| b.read(cx).rank(&query, limit)).unwrap_or_default();
        entries(&query, self.repo.as_deref(), &Self::open_tabs(cx), found, &self.stories(cx), &self.conversations)
    }

    /// The repositories under the box, as they are written there.
    pub fn repositories(&self, cx: &App) -> Vec<(String, String)> {
        let mut all = repos(&Self::open_tabs(cx), &self.stories(cx));
        // The one picked stays, to be let go of, when its last session is closed.
        if let Some(picked) = &self.repo
            && !all.iter().any(|(path, _)| path == picked)
        {
            all.push((picked.clone(), 0));
        }
        let board = self.board.upgrade();
        let board = board.as_ref().and_then(|b| b.read(cx).board());
        all.into_iter()
            .map(|(path, n)| {
                let name = board.map(|b| b.name_of(&path)).unwrap_or_else(|| last_part(&path).to_string());
                (path, format!("{name} ({n})"))
            })
            .collect()
    }

    /// A repository pressed: only its lines, or all of them again. The keyboard stays in the box.
    fn pick_repo(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.repo = (self.repo.as_ref() != Some(&path)).then_some(path);
        self.at = 0;
        self.query.update(cx, |q, cx| q.focus(window, cx));
        cx.notify();
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let picking = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picking.await
                && let Some(folder) = paths.into_iter().next()
            {
                cx.update(|cx| desk::open(Wanted::fresh(folder), cx));
                let _ = this.update(cx, |_, cx| cx.emit(LauncherEvent::Dismiss));
            }
        })
        .detach();
    }

    /// Enter on a line: its main button; with ⌘, the story's panel on the board.
    fn take(&mut self, at: usize, secondary: bool, cx: &mut Context<Self>) {
        let entries = self.entries(cx);
        let Some(entry) = entries.get(at.min(entries.len().saturating_sub(1))).cloned() else { return };
        match entry {
            Entry::Open(id, ..) => {
                desk::show_session(&id, cx);
                cx.emit(LauncherEvent::Dismiss);
            }
            Entry::Found(row) => {
                let act = match (&row.found, secondary) {
                    (Found::Repo(_), _) => "repo",
                    (Found::Epic(..), _) | (_, true) => "open",
                    _ => "terminal",
                };
                cx.emit(LauncherEvent::Board(row.found, act));
            }
            Entry::Conversation(one) => {
                desk::open(Wanted::remembered(&one), cx);
                cx.emit(LauncherEvent::Dismiss);
            }
        }
    }

    fn line(&self, ix: usize, entry: Entry, query: &str, stories: &[Story], cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let on = ix == self.at;
        let line = div()
            .id(("search-line", ix))
            .test_support()
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .h(px(52.))
            .px_6()
            .border_b_1()
            .border_color(cx.theme().border)
            .when(on, |d| d.bg(cx.theme().accent))
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                if e.click_count() >= 2 {
                    return this.take(ix, false, cx);
                }
                this.at = ix;
                cx.notify();
            }));
        let text = |title: AnyElement, below: String| {
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(title))
                .child(div().text_xs().text_color(muted).truncate().child(below))
        };
        let plain = |s: String| s.into_any_element();
        let button = |id: &'static str, label: &str| Button::new((id, ix)).label(label.to_string()).small();
        match entry {
            Entry::Open(id, name, cwd, stand) => line
                .child(dot(stand))
                .child(text(plain(name), format!("{cwd} · {} · open in a tab", look::state_name(stand))))
                .child(button("show", "Show").primary().on_click(cx.listener(move |_, _, _, cx| {
                    desk::show_session(&id, cx);
                    cx.emit(LauncherEvent::Dismiss);
                })))
                .into_any_element(),
            Entry::Conversation(one) => {
                let wanted = Wanted::remembered(&one);
                line.child(dot(look::Stand::Off))
                    .child(text(plain(one.name), format!("{} · a past conversation", one.cwd.display())))
                    .child(button("open", "Open").on_click(cx.listener(move |_, _, _, cx| {
                        desk::open(wanted.clone(), cx);
                        cx.emit(LauncherEvent::Dismiss);
                    })))
                    .into_any_element()
            }
            Entry::Found(row) => {
                let found = row.found.clone();
                let act = |label: &str, what: &'static str, id: &'static str| {
                    let found = found.clone();
                    button(id, label).on_click(cx.listener(move |_, _, _, cx| cx.emit(LauncherEvent::Board(found.clone(), what))))
                };
                let board = self.board.upgrade();
                let board = board.as_ref().and_then(|b| b.read(cx).board().cloned());
                match &row.found {
                    Found::Repo(path) => {
                        let name = board.as_ref().map(|b| b.name_of(path)).unwrap_or_default();
                        line.child(tag("repo", cx.theme().muted, cx.theme().foreground))
                            .child(text(marked(&name, &row.at), "Show only this repository on the board".into()))
                            .child(act("Filter the board", "repo", "found-repo"))
                            .into_any_element()
                    }
                    Found::Epic(id, _) => {
                        let Some(e) = board.as_ref().and_then(|b| b.settled.epics.iter().find(|e| e.id == *id)).cloned() else {
                            return line.into_any_element();
                        };
                        let (done, total) = e.done_total();
                        line.child(tag(&e.key, cx.theme().muted, cx.theme().foreground))
                            .child(text(marked(&e.title, &row.at), format!("{} · Epic · {done} of {total} done", e.project_name)))
                            .child(act("Open", "open", "found-open"))
                            .into_any_element()
                    }
                    Found::Story(id) => {
                        let Some(s) = stories.iter().find(|s| s.id == *id).cloned() else { return line.into_any_element() };
                        let stand = stand_of(&s);
                        let mut below = format!("{} · {}", s.project_name, s.state);
                        if s.alive() {
                            below.push_str(&format!(" · {}", look::state_name(stand)));
                        }
                        if row.notes {
                            let snippet = k0_board_view::logic::snippet(&s.description, query, 80);
                            if !snippet.is_empty() {
                                below = format!("{below} · “{snippet}”");
                            }
                        }
                        let go = if s.done() {
                            act(if s.session_id.is_some() { "Resume" } else { "Start" }, "reopen", "found-go")
                        } else if s.alive() {
                            act("Show", "terminal", "found-go")
                        } else if s.session_id.is_some() {
                            act("Resume", "terminal", "found-go")
                        } else {
                            act("Start", "terminal", "found-go")
                        };
                        line.when(s.done(), |d| d.opacity(0.6))
                            .child(dot(stand))
                            .child(div().flex_none().w(px(52.)).text_sm().font_weight(FontWeight::BOLD).child(s.key.clone()))
                            .child(text(marked(&s.title, &row.at), below))
                            .child(act("On the board", "open", "found-open").ghost())
                            .child(go.primary())
                            .into_any_element()
                    }
                }
            }
        }
    }
}

/// The title, with the letters that matched underlined.
fn marked(text: &str, at: &[usize]) -> AnyElement {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let ranges: Vec<std::ops::Range<usize>> =
        at.iter().filter_map(|c| chars.get(*c).map(|(b, ch)| *b..*b + ch.len_utf8())).collect();
    let style = HighlightStyle {
        underline: Some(UnderlineStyle { thickness: px(1.), color: None, wavy: false }),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    StyledText::new(text.to_string()).with_highlights(ranges.into_iter().map(|r| (r, style))).into_any_element()
}

fn tag(text: &str, bg: Hsla, fg: Hsla) -> Div {
    div()
        .flex_none()
        .w(px(52.))
        .flex()
        .justify_center()
        .py(px(2.))
        .rounded_md()
        .bg(bg)
        .text_color(fg)
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .child(text.to_string())
}

fn dot(stand: impl Into<look::Stand>) -> Div {
    div().size(px(10.)).flex_none().rounded_full().bg(look::state(stand))
}

impl Render for Launcher {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = self.entries(cx);
        let repositories = self.repositories(cx);
        let stories = self.stories(cx);
        let query = self.query.read(cx).value().to_string();
        let muted = cx.theme().muted_foreground;
        let count = entries.len();
        self.at = self.at.min(count.saturating_sub(1));
        let this = cx.weak_entity();
        let unread = self.board.upgrade().is_none_or(|b| b.read(cx).board().is_none());
        let said = unread.then_some("The board is not read yet: only sessions and past conversations are listed.");
        div()
            .id("search")
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().popover)
            .text_color(cx.theme().foreground)
            .capture_action(cx.listener(move |this, _: &MoveDown, _, cx| {
                if count > 0 {
                    this.at = (this.at + 1) % count;
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .capture_action(cx.listener(move |this, _: &MoveUp, _, cx| {
                if count > 0 {
                    this.at = (this.at + count - 1) % count;
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_6()
                    .py_4()
                    .child(div().flex_1().child({
                        let (family, size) = crate::look::body(cx);
                        Input::new(&self.query).font_family(family).text_size(size)
                    }))
                    .child(Button::new("folder").label("Open a folder…").on_click(cx.listener(|this, _, _, cx| this.pick_folder(cx)))),
            )
            .when(!repositories.is_empty(), |d| {
                d.child(div().flex().flex_wrap().gap_2().px_6().pb_3().children(repositories.into_iter().enumerate().map(|(ix, (path, label))| {
                    let picked = self.repo.as_ref() == Some(&path);
                    let button = Button::new(("search-repo", ix)).label(label).small();
                    let button = if picked { button.primary() } else { button.secondary() };
                    button.on_click(cx.listener(move |this, _, window, cx| this.pick_repo(path.clone(), window, cx)))
                })))
            })
            .when_some(said, |d, said| d.child(div().px_6().pb_2().text_sm().text_color(muted).child(said)))
            .when(count == 0, |d| {
                d.child(div().px_6().py_4().text_color(muted).child(if query.trim().is_empty() && self.repo.is_none() { "Nothing open yet." } else { "Nothing matches that." }))
            })
            .child(
                div().flex_1().min_h_0().child(
                    uniform_list("entries", count, move |range, _, cx| {
                        this.update(cx, |this, cx| range.map(|ix| this.line(ix, entries[ix].clone(), &query, &stories, cx)).collect::<Vec<_>>())
                            .unwrap_or_default()
                    })
                    .size_full(),
                ),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .px_6()
                    .py_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .text_xs()
                    .text_color(muted)
                    .child("↵ session")
                    .child("⌘↵ on the board")
                    .child("↑↓ move")
                    .child("esc close"),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn story(id: i64, key: &str, title: &str, session: Option<&str>) -> Story {
        Story {
            id,
            key: key.into(),
            title: title.into(),
            project_path: "/r".into(),
            project_name: "r".into(),
            session_id: session.map(str::to_string),
            session_alive: session.is_some(),
            updated_at: id,
            ..Default::default()
        }
    }

    #[::core::prelude::v1::test]
    fn one_search_over_tabs_board_and_the_past() {
        let stories = vec![story(1, "K1", "Fix Login", Some("s1")), story(2, "K2", "Login Page", None)];
        let found = k0_board_view::logic::rank(&stories, &[], &[], false, "login", 50);
        let open = vec![("s1".to_string(), "K1-Fix-Login".to_string(), "/r".to_string(), look::Stand::Idle)];
        let past = vec![
            Remembered { session_id: "p".into(), cwd: PathBuf::from("/x"), name: "login spike".into(), mode: "plan".into(), story: None, model: None, effort: None, stopped: false },
            Remembered { session_id: "q".into(), cwd: PathBuf::from("/x"), name: "login of K2".into(), mode: "plan".into(), story: Some(2), model: None, effort: None, stopped: false },
        ];
        let lines = entries("login", None, &open, found, &stories, &past);
        let kinds: Vec<String> = lines
            .iter()
            .map(|e| match e {
                Entry::Open(id, ..) => format!("tab {id}"),
                Entry::Found(r) => format!("{:?}", r.found),
                Entry::Conversation(c) => format!("past {}", c.session_id),
            })
            .collect();
        // K1 has a tab, so it is that tab and not a second line; K2's conversation is K2.
        assert_eq!(kinds, ["tab s1", "Story(2)", "past p"]);
    }

    #[::core::prelude::v1::test]
    fn one_repository_of_many() {
        let at = |id, key: &str, path: &str, session: Option<&str>| Story { project_path: path.into(), ..story(id, key, "Fix", session) };
        let stories = vec![
            at(1, "K1", "/r/shop", Some("s1")),
            at(2, "K2", "/r/shop-two", Some("s2")),
            at(3, "K3", "/r/shop", None),
            at(4, "K4", "/r/api", Some("s4")),
        ];
        let tab = |id: &str, cwd: &str| (id.to_string(), format!("tab {id}"), cwd.to_string(), look::Stand::Off);
        // K1 has a tab and is alive: once. One without a story works in a worktree of the shop.
        let open = vec![tab("s1", "/r/shop"), tab("loose", "/r/shop/.claude/worktrees/x"), tab("far", "/else/where")];
        let wanted = [("/r/shop", 2), ("/r/api", 1), ("/r/shop-two", 1), ("/else/where", 1)];
        assert_eq!(repos(&open, &stories), wanted.map(|(p, n)| (p.to_string(), n)));

        let past = |id: &str, cwd: &str| Remembered {
            session_id: id.into(), cwd: PathBuf::from(cwd), name: format!("fix {id}"), mode: "plan".into(), story: None, model: None, effort: None, stopped: false,
        };
        let past = vec![past("p1", "/r/shop"), past("p2", "/r/shop-two")];
        let found = || -> Vec<Row> {
            let of = |found| Row { found, at: vec![], notes: false };
            let mut all: Vec<Row> = (1..=4).map(|id| of(Found::Story(id))).collect();
            all.extend(["/r/shop", "/r/api"].map(|p| of(Found::Epic(9, p.into()))));
            all.extend(["/r/shop", "/r/api"].map(|p| of(Found::Repo(p.into()))));
            all
        };
        let lines = |query: &str, repo| -> Vec<String> {
            entries(query, repo, &open, found(), &stories, &past)
                .iter()
                .map(|e| match e {
                    Entry::Open(id, ..) => id.clone(),
                    Entry::Found(r) => format!("{:?}", r.found),
                    Entry::Conversation(c) => c.session_id.clone(),
                })
                .collect()
        };
        assert_eq!(lines("", Some("/r/shop")), ["s1", "loose", "Story(3)", "Epic(9, \"/r/shop\")", "Repo(\"/r/shop\")", "p1"]);
        assert_eq!(lines("loose", Some("/r/shop"))[0], "loose", "with the words written too");
        assert!(!lines("loose", Some("/r/shop")).contains(&"s1".to_string()));
        assert_eq!(lines("", None).len(), 3 + 3 + 4 + 2, "all of them without one");
    }

    #[::core::prelude::v1::test]
    fn the_dot_of_a_story() {
        let mut s = story(1, "K1", "A", Some("s"));
        s.status = "ASK".into();
        assert_eq!(stand_of(&s), look::Stand::Answer);
        s.status = "PLANNED".into();
        assert_eq!(stand_of(&s), look::Stand::Approval);
        s.session_alive = false;
        assert_eq!(stand_of(&s), look::Stand::Off);
    }
}

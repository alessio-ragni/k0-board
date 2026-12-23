//! The board, drawn with nothing on the screen, against a stand-in for k0 that answers with the
//! recorded boards in `fixtures/` and writes down every request the board sends. Nothing here
//! talks to a real k0, and nothing opens a session or a terminal.
//!
//! `K0_DESK_SHOTS=<folder>` keeps a picture of every step, light and dark.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::*;
use k0_board_view::{BoardApi, BoardEvent, BoardView};
use serde_json::{Value, json};

const BOARD: &str = include_str!("fixtures/board.json");
const STORY: &str = include_str!("fixtures/story.json");
const EPIC: &str = include_str!("fixtures/epic.json");
const ROADMAP: &str = include_str!("fixtures/roadmap.json");
const TICKETS: &str = include_str!("fixtures/tickets.json");
const TICKET: &str = include_str!("fixtures/ticket.json");
const R: &str = "/tmp/k0-board-fixture/";

#[derive(Default)]
struct Fake {
    board: Value,
    asked: Vec<(String, String, Value)>,
}

/// A k0 that answers the board's reads from the fixtures and keeps every write.
fn stand_in() -> (u16, Arc<Mutex<Fake>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let fake = Arc::new(Mutex::new(Fake { board: serde_json::from_str(BOARD).unwrap(), asked: vec![] }));
    let shared = fake.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            if reader.read_line(&mut first).is_err() {
                continue;
            }
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            let mut parts = first.split_whitespace();
            let (method, path) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
            let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let answer = {
                let mut f = shared.lock().unwrap();
                let plain = path.split('?').next().unwrap_or("").to_string();
                match (method.as_str(), plain.as_str()) {
                    ("GET", "/api/board") => f.board.clone(),
                    ("GET", "/api/projects") => f.board["projects"].clone(),
                    ("GET", p) if p.starts_with("/api/backlog/story/") && p.ends_with("/live") => {
                        json!({ "state": "Working", "round": { "n": 2, "estimated_total": 3 }, "decisions": 4, "checks_passed": 2, "session": { "status": "ASK", "alive": true } })
                    }
                    ("GET", "/api/backlog/roadmap") => {
                        f.asked.push((method.clone(), path.clone(), Value::Null));
                        serde_json::from_str(ROADMAP).unwrap()
                    }
                    ("GET", "/api/tickets") => {
                        f.asked.push((method.clone(), path.clone(), Value::Null));
                        serde_json::from_str(TICKETS).unwrap()
                    }
                    ("GET", "/api/tickets/T12") => serde_json::from_str(TICKET).unwrap(),
                    ("GET", p) if p.starts_with("/api/backlog/story/") => serde_json::from_str(STORY).unwrap(),
                    ("GET", p) if p.starts_with("/api/backlog/epic/") && p.ends_with("/live") => json!({ "state": "Open", "round": { "n": 4, "estimated_total": 6 } }),
                    ("GET", p) if p.starts_with("/api/backlog/epic/") => serde_json::from_str(EPIC).unwrap(),
                    ("GET", "/api/backlog") => json!({ "stories": [{ "id": 1, "decisions_total": 5, "decisions_open": 4, "checks_total": 4, "checks_passed": 2, "violations_open": 1 }] }),
                    ("POST", "/api/story") => json!({ "id": 99, "key": "K99", "title": body["title"], "project_path": body["project_path"] }),
                    // A change answers with the story it changed, as k0 does.
                    ("PATCH", p) if p.strip_prefix("/api/story/").is_some_and(|id| id.parse::<i64>().is_ok()) => {
                        f.asked.push((method.clone(), path.clone(), body.clone()));
                        json!({ "id": p["/api/story/".len()..].parse::<i64>().unwrap(), "title": body["title"], "project_path": body["project_path"] })
                    }
                    _ => {
                        f.asked.push((method.clone(), path.clone(), body.clone()));
                        json!({ "ok": true, "id": 99, "key": "K9", "done": [], "skipped": [], "closed": [] })
                    }
                }
            };
            let text = answer.to_string();
            let _ = write!(stream, "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{text}", text.len());
        }
    });
    (port, fake)
}

struct Rig {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    view: Entity<BoardView>,
    fake: Arc<Mutex<Fake>>,
    events: Arc<Mutex<Vec<BoardEvent>>>,
    shots: usize,
    dark: bool,
}

fn rig(dark: bool) -> Rig {
    let (port, fake) = stand_in();
    let mut cx = HeadlessAppContext::with_platform(
        platform::current_platform(true).text_system(),
        Arc::new(assets::Assets),
        platform::current_headless_renderer,
    );
    cx.allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    });
    let mut made = None;
    let window = cx
        .open_window(size(px(1440.), px(900.)), |window, cx| {
            let view = cx.new(|cx| BoardView::new(BoardApi { port }, window, cx));
            made = Some(view.clone());
            cx.new(|cx| base::Root::new(view, window, cx))
        })
        .unwrap();
    let view = made.unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    cx.update(|cx| {
        cx.subscribe(&view, move |_, e: &BoardEvent, _| seen.lock().unwrap().push(e.clone())).detach();
    });
    let mut r = Rig { cx, window: window.into(), view, fake, events, shots: 0, dark };
    r.cx.simulate_window_scale_factor_change(r.window, 2.);
    r.until("the board", |v| v.board().is_some());
    r
}

impl Rig {
    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.advance_clock(Duration::from_millis(50));
        self.cx.run_until_parked();
    }

    fn until(&mut self, what: &str, done: impl Fn(&BoardView) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            self.settle();
            self.on(|w, cx| w.render_frame(cx));
            let view = self.view.clone();
            if self.cx.update(|cx| done(view.read(cx))) {
                return;
            }
            assert!(Instant::now() < end, "never: {what}");
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    /// Draws until an element is there: what it shows comes from the server.
    fn appears(&mut self, id: &'static str) {
        let end = Instant::now() + Duration::from_secs(10);
        while !self.has(id) {
            assert!(Instant::now() < end, "never: {id}");
            std::thread::sleep(Duration::from_millis(15));
            self.frame();
        }
    }

    fn until_gone(&mut self, id: &'static str) {
        let end = Instant::now() + Duration::from_secs(10);
        while self.has(id) {
            assert!(Instant::now() < end, "still there: {id}");
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn on<T>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> T) -> T {
        let out = self.cx.update_window(self.window, |_, window, cx| f(window, cx)).unwrap();
        self.cx.run_until_parked();
        out
    }

    fn with<T>(&mut self, f: impl FnOnce(&mut BoardView, &mut Window, &mut Context<BoardView>) -> T) -> T {
        let view = self.view.clone();
        let out = self.on(|w, cx| view.update(cx, |v, cx| f(v, w, cx)));
        self.settle();
        out
    }

    fn frame(&mut self) {
        self.on(|w, cx| w.render_frame(cx));
        self.settle();
        self.on(|w, cx| w.render_frame(cx));
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.frame();
        self.on(|w, cx| w.click(id, cx));
        self.settle();
    }

    fn has(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.frame();
        self.on(|w, _| w.try_find(id).is_some())
    }

    fn bounds(&mut self, id: impl Into<ElementId>) -> Bounds<Pixels> {
        let id = id.into();
        self.frame();
        self.on(|w, _| w.find(id).bounds())
    }

    fn asked(&mut self) -> Vec<(String, String, Value)> {
        self.settle();
        std::mem::take(&mut self.fake.lock().unwrap().asked)
    }

    fn events(&mut self) -> Vec<BoardEvent> {
        std::mem::take(&mut self.events.lock().unwrap())
    }

    fn shot(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("K0_DESK_SHOTS") else { return };
        for _ in 0..4 {
            self.frame();
            std::thread::sleep(Duration::from_millis(40));
        }
        self.shots += 1;
        let tone = if self.dark { "dark" } else { "light" };
        let file = PathBuf::from(dir).join(format!("board-{tone}-{:02}-{name}.png", self.shots));
        match self.cx.capture_screenshot(self.window) {
            Ok(picture) => picture.save(&file).unwrap(),
            Err(e) => println!("no picture of {name}: {e}"),
        }
    }
}

fn note(id: i64) -> SharedString {
    format!("note-{id}").into()
}

fn the_board_as_it_stands(dark: bool) {
    let mut r = rig(dark);
    r.frame();
    r.shot("board");
    for repo in ["k0-desk", "site", "payments"] {
        assert!(r.has(SharedString::from(format!("column-{R}{repo}"))), "a column for {repo}");
    }
    assert!(r.has("Old"), "the quiet repositories fold into Old");
    assert!(r.has("Others"), "the repositories with no stories");
    assert!(!r.has(SharedString::from(format!("column-{R}notes"))), "notes was last touched days before the rest");
    assert!(!r.has(note(8)), "Done is filtered away by default");
    // Inside a column, whoever waits for you comes first.
    let ys: Vec<f32> = [1, 2, 3, 4, 5].iter().map(|id| f32::from(r.bounds(note(*id)).origin.y)).collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]), "ASK, PLANNED, IDLE, WORKING, BACKLOG: {ys:?}");
}

fn notes_open_and_their_buttons_act(dark: bool) {
    let mut r = rig(dark);
    // At rest a note shows no buttons; the pointer stopping on it brings them out.
    assert!(!r.has("next-5"));
    let at = r.bounds(note(5)).center();
    r.on(|w, cx| w.pointer_move(at, None, cx));
    r.cx.advance_clock(Duration::from_millis(200));
    r.until("the note opens", |v| v.board().is_some());
    r.frame();
    assert!(r.has("next-5"), "Discuss on the open note");
    assert!(r.has("done-5"), "Done beside it");
    r.shot("note-open");
    r.click("next-5");
    assert_eq!(
        r.events(),
        [BoardEvent::RunCommand {
            story_id: Some(5),
            project: PathBuf::from(format!("{R}k0-desk")),
            command: "k0-discuss".into(),
            line: "/k0-discuss K17".into()
        }]
    );
    // A double click goes into the work: here, a session that is waiting for an answer.
    r.frame();
    r.on(|w, cx| w.double_click(note(1), cx));
    r.settle();
    assert_eq!(
        r.events(),
        [BoardEvent::OpenStory { story_id: 1, session_id: Some("s-12".into()), project: PathBuf::from(format!("{R}k0-desk")) }]
    );
    // Flag and sun go straight to k0; they show under the pointer.
    let at = r.bounds(note(5)).center();
    r.on(|w, cx| w.pointer_move(at, None, cx));
    r.click("flag-5");
    r.click("keep-5");
    let asked = r.asked();
    assert!(asked.iter().any(|(m, p, b)| m == "PATCH" && p == "/api/backlog/story/5" && b["starred"] == true), "{asked:?}");
    assert!(asked.iter().any(|(m, p, b)| m == "PATCH" && p == "/api/story/5" && b["keep_alive"] == true), "{asked:?}");
}

fn done_asks_about_what_it_waits_on() {
    let mut r = rig(false);
    let at = r.bounds(note(3)).center();
    r.on(|w, cx| w.pointer_move(at, None, cx));
    r.cx.advance_clock(Duration::from_millis(200));
    r.settle();
    r.click("done-3");
    assert!(r.has("ask"), "K15 waits on K14: the question comes first");
    r.shot("ask");
    r.click("ask-yes");
    let asked = r.asked();
    assert!(
        asked.iter().any(|(m, p, b)| m == "PATCH" && p == "/api/story/3" && b["completed"] == true && b["downstream"] == true),
        "{asked:?}"
    );
}

fn arrows_show_flip_and_are_drawn() {
    let mut r = rig(false);
    // On a note with arrows, the chain shows.
    let at = r.bounds(note(3)).center();
    r.on(|w, cx| w.pointer_move(at, None, cx));
    r.settle();
    r.until("the arrows", |v| v.board().is_some());
    r.shot("arrows");
    // A click on the arrow between K15 and K14 offers Flip and Remove.
    let (a, b) = (r.bounds(note(3)), r.bounds(note(2)));
    let x = f32::from(a.right()) + 36.0;
    let y = (f32::from(a.center().y) + f32::from(b.center().y)) / 2.0;
    let mid = point(px(x + 10.), px(y));
    r.on(|w, cx| {
        w.pointer_move(mid, None, cx);
        w.pointer_down(mid, MouseButton::Left, cx);
        w.pointer_up(mid, MouseButton::Left, cx);
    });
    r.settle();
    assert!(r.has("arrow-menu"), "the two words on the arrow");
    r.shot("arrow-menu");
    r.click("arrow-flip");
    let asked = r.asked();
    assert!(asked.iter().any(|(_, p, b)| p == "/api/backlog/dependency" && b == &json!({ "story_id": 3, "depends_on": 2, "flip": true })), "{asked:?}");

    // Drawing one: from the handle of K12 onto K18.
    let from = r.bounds("tie-1").center();
    let to = r.bounds(note(6)).center();
    r.on(|w, cx| {
        w.pointer_move(from, None, cx);
        w.pointer_down(from, MouseButton::Left, cx);
        w.pointer_move(point(from.x + px(20.), from.y + px(20.)), Some(MouseButton::Left), cx);
        w.pointer_move(to, Some(MouseButton::Left), cx);
    });
    r.settle();
    r.shot("arrow-drawing");
    r.on(|w, cx| w.pointer_up(to, MouseButton::Left, cx));
    let asked = r.asked();
    assert!(asked.iter().any(|(_, p, b)| p == "/api/backlog/dependency" && b == &json!({ "story_id": 1, "depends_on": 6 })), "{asked:?}");

    // One that would close a loop is refused before anything is sent: K14 onto K15, which waits on it.
    let from = r.bounds("tie-2").center();
    let to = r.bounds(note(3)).center();
    r.on(|w, cx| {
        w.pointer_move(from, None, cx);
        w.pointer_down(from, MouseButton::Left, cx);
        w.pointer_move(point(from.x + px(20.), from.y), Some(MouseButton::Left), cx);
        w.pointer_move(to, Some(MouseButton::Left), cx);
        w.pointer_up(to, MouseButton::Left, cx);
    });
    assert!(r.asked().is_empty(), "a loop is not sent");

    // Onto a repository: a new story there, which the arrow will point at.
    let from = r.bounds("tie-1").center();
    let to = r.bounds(SharedString::from(format!("Others-{R}recipes"))).center();
    r.on(|w, cx| {
        w.pointer_move(from, None, cx);
        w.pointer_down(from, MouseButton::Left, cx);
        w.pointer_move(point(from.x + px(30.), from.y), Some(MouseButton::Left), cx);
        w.pointer_move(to, Some(MouseButton::Left), cx);
        w.pointer_up(to, MouseButton::Left, cx);
    });
    r.settle();
    assert!(r.has("editor"), "the editor opens for the new story");
    r.shot("arrow-new-story");
    r.on(|w, cx| w.input("hello world", cx));
    r.click("editor-start");
    let asked = r.asked();
    assert!(asked.iter().any(|(_, p, b)| p == "/api/backlog/dependency" && b == &json!({ "story_id": 1, "depends_on": 99 })), "{asked:?}");
    let events = r.events();
    assert!(matches!(&events[..], [BoardEvent::OpenStory { story_id: 99, session_id: None, .. }]), "{events:?}");
}

fn zoom_and_pan() {
    let mut r = rig(false);
    r.click("z-out");
    assert!((r.with(|v, _, _| v.zoom()) - 0.9).abs() < 1e-4);
    r.click("z-fit");
    let z = r.with(|v, _, _| v.zoom());
    assert!(z < 1.0 && (z - 0.9).abs() > 1e-3, "the whole board fits: {z}");
    r.shot("zoom-fit");
    r.click("z-level");
    assert!((r.with(|v, _, _| v.zoom()) - 1.0).abs() < 1e-4);
    for _ in 0..12 {
        r.click("z-out");
    }
    assert!((r.with(|v, _, _| v.zoom()) - 0.3).abs() < 1e-4, "30% is the floor");
    r.shot("zoom-30");
    for _ in 0..20 {
        r.click("z-in");
    }
    assert!((r.with(|v, _, _| v.zoom()) - 2.0).abs() < 1e-4, "200% is the ceiling");
    r.click("z-level");
    // A pinch zooms under the fingers.
    let vp = r.bounds("viewport");
    r.on(|w, cx| {
        w.dispatch_event(PinchEvent { position: vp.center(), delta: 0.25, ..Default::default() }.to_platform_input(), cx);
    });
    let z = r.with(|v, _, _| v.zoom());
    assert!((z - 1.25).abs() < 1e-3, "{z}");
}

fn filters_columns_and_the_lane() {
    let mut r = rig(false);
    r.frame();
    assert!(f32::from(r.bounds("top-bar").size.height) <= 48., "one thin row: {:?}", r.bounds("top-bar"));
    r.click("state-filter");
    under(&mut r, "state-filter", "state-menu");
    r.shot("state-menu");
    r.click("filter-BACKLOG");
    assert!(!r.has(note(5)), "the line takes Backlog off the board");
    r.click("filter-IDLE");
    assert!(r.has("state-menu"), "it stays open, to switch more than one");
    r.click("filter-IDLE");
    r.click("filter-BACKLOG");
    assert!(r.has(note(5)));
    r.on(|w, cx| w.press("escape", cx));
    r.settle();
    assert!(!r.has("state-menu"), "Esc shuts it");
    r.click(SharedString::from(format!("fold-{R}payments")));
    assert!(!r.has(SharedString::from(format!("column-{R}payments"))), "put away");
    assert!(r.has(SharedString::from(format!("Old-{R}payments"))), "into Old");
    r.shot("put-away");
    r.click(SharedString::from(format!("Old-{R}payments")));
    assert!(r.has(SharedString::from(format!("column-{R}payments"))), "and back");
    // Into an epic from its label on a note.
    let at = r.bounds(note(5)).center();
    r.on(|w, cx| w.pointer_move(at, None, cx));
    r.cx.advance_clock(Duration::from_millis(200));
    r.settle();
    r.click("epic-5");
    assert!(r.has("epic-out"), "the lane strip");
    assert!(!r.has(SharedString::from(format!("column-{R}site"))), "only the epic's repository");
    r.shot("lane");
    r.click("epic-out");
    assert!(r.has(SharedString::from(format!("column-{R}site"))));
    // The knife on site takes its one terminal at your turn, after asking.
    r.click(SharedString::from(format!("knife-{R}site")));
    r.click("ask-yes");
    let asked = r.asked();
    assert!(
        asked.iter().any(|(_, p, b)| p == "/api/projects/close-terminals" && b["project_path"] == format!("{R}site") && b["all"] == false),
        "{asked:?}"
    );
}

fn the_list_and_its_panel(dark: bool) {
    let mut r = rig(dark);
    r.click("list");
    assert!(r.with(|v, _, _| v.is_list()));
    r.shot("list");
    r.click("story-1");
    r.until("the story", |v| v.board().is_some());
    r.frame();
    assert!(r.has("panel-close"), "the panel beside the rows");
    r.shot("list-story");
    r.on(|w, cx| w.scroll("side", ScrollDelta::Pixels(point(px(0.), px(-900.))), cx));
    r.settle();
    r.shot("list-story-lower");
    r.click(("tick", 2usize));
    let asked = r.asked();
    assert!(asked.iter().any(|(m, p, b)| m == "PATCH" && p == "/api/backlog/check/23" && b["state"] == "pass"), "{asked:?}");
    r.on(|w, cx| w.press("escape", cx));
    r.settle();
    assert!(!r.has("panel-close"), "Esc shuts the panel");
    // The first click folds the group, the second opens it and the epic beside it.
    r.click(SharedString::from(format!("epic-row-{R}k0-desk|K3")));
    assert!(!r.has("story-1"), "folded");
    r.click(SharedString::from(format!("epic-row-{R}k0-desk|K3")));
    r.until("the epic", |v| v.board().is_some());
    r.frame();
    r.shot("list-epic");
    r.click("epic-ultrawork");
    assert_eq!(
        r.events(),
        [BoardEvent::RunCommand {
            story_id: None,
            project: PathBuf::from(format!("{R}k0-desk")),
            command: "k0-ultrawork".into(),
            line: "/k0-ultrawork K3".into()
        }]
    );
    r.click("kanban");
}

fn the_roadmap(dark: bool) {
    let mut r = rig(dark);
    r.click("roadmap");
    assert!(r.with(|v, _, _| v.is_roadmap()));
    // With every repository on the board, the road asks which one.
    r.with(|v, _, cx| v.show_roadmap("", cx));
    assert!(r.has(("road-repo", 0usize)), "a road is one repository's");
    r.with(|v, _, cx| v.show_roadmap(&format!("{R}k0-desk"), cx));
    r.until("the road", |v| v.is_roadmap());
    r.frame();
    r.until("the bricks", |_| true);
    assert!(r.has(("brick", 2usize)), "a story is a brick");
    assert!(r.has(("road-stage", 0usize)), "the strip of stages");
    assert!(r.has("road-shelf"), "what is out has a band of its own");
    assert!(r.has("shelved-K9") && r.has("shelved-K17"), "postponed epics and stories, with their reason");
    let asked = r.asked();
    assert!(asked.iter().any(|(m, p, _)| m == "GET" && p.starts_with("/api/backlog/roadmap?repo=")), "{asked:?}");
    // Stories in order: what is waited on comes before what waits.
    let (a, b) = (r.bounds(("brick", 2usize)), r.bounds(("brick", 1usize)));
    assert!(a.origin.x < b.origin.x || a.origin.y < b.origin.y, "K14 before K12");
    r.shot("roadmap");
    r.click(("brick", 3usize));
    r.frame();
    assert!(r.has("panel-close"), "a brick opens its story beside the road");
    r.shot("roadmap-story");
    r.on(|w, cx| w.press("escape", cx));
    r.settle();
    // The repository is picked in the title, and is the road's alone: the board has them all.
    r.click("repo-filter");
    under(&mut r, "repo-filter", "repo-menu");
    r.click("repo-filter");
    r.click("kanban");
    assert!(!r.with(|v, _, _| v.is_roadmap()), "Board takes the road away");
    assert!(!r.has("repo-filter"), "no repository to pick over the board");
    assert!(r.has(SharedString::from(format!("column-{R}site"))), "and every column is there");
}

fn the_tickets(dark: bool) {
    let mut r = rig(dark);
    r.click("tickets-view");
    assert!(r.with(|v, _, _| v.is_tickets() && !v.is_list() && !v.is_roadmap()));
    r.appears("ticket-T12");
    assert!(r.has("ticket-T7"), "every ticket is a row");
    assert!(r.has("link-T12-1") && r.has("ticket-story-row-T12"), "its links and its story are columns");
    r.shot("tickets");
    // The menus of the bar count here too.
    r.click("type-filter");
    r.click("type-filter-Bug");
    assert!(!r.has("ticket-T12") && r.has("ticket-T10"));
    r.click("type-filter-Bug");
    r.click("type-filter");
    r.with(|v, _, cx| v.show_tickets(&format!("{R}k0-desk"), cx));
    r.appears("ticket-T12");
    assert!(r.asked().iter().any(|(_, p, _)| p.starts_with("/api/tickets?repo=")), "one repository's, when one is chosen");

    r.click("ticket-T12");
    r.appears("ticket-panel");
    assert!(r.has(("ticket-link", 1usize)), "the links are a list of their own");
    r.shot("ticket");
    assert!(r.asked().iter().all(|(m, _, _)| m == "GET"), "there is nothing to change here");
    // To the story that does the work, and back to the ticket from there.
    r.click("ticket-story-panel-T12");
    r.appears("story-ticket-T12");
    r.shot("story-tickets");
    r.click("story-ticket-T12");
    r.appears("ticket-panel");
    r.on(|w, cx| w.press("escape", cx));
    r.settle();
    assert!(!r.has("ticket-panel"));
    for (other, id) in [("roadmap", "roadmap"), ("list", "list"), ("kanban", "kanban")] {
        r.click("tickets-view");
        r.click(id);
        assert!(!r.with(|v, _, _| v.is_tickets()), "{other} takes the tickets away");
    }
}

fn the_finder() {
    let mut r = rig(false);
    r.frame();
    r.on(|w, cx| w.press("cmd-k", cx));
    r.settle();
    assert!(r.has("finder"));
    r.on(|w, cx| w.input("pricing", cx));
    r.settle();
    r.shot("finder");
    r.on(|w, cx| w.press("enter", cx));
    r.settle();
    assert_eq!(
        r.events(),
        [BoardEvent::OpenStory { story_id: 9, session_id: Some("s-4".into()), project: PathBuf::from(format!("{R}site")) }]
    );
    // The number on a column: its unfinished epics, and nothing where there are none.
    assert!(!r.has(SharedString::from(format!("epics-{R}notes"))), "no epic, no number");
    r.click(SharedString::from(format!("epics-{R}site")));
    assert!(r.has("finder"));
    r.shot("finder-epics");
}

fn the_editor(dark: bool) {
    let mut r = rig(dark);
    let at = r.bounds(note(5)).center();
    r.on(|w, cx| w.pointer_move(at, None, cx));
    r.settle();
    r.click("corner-5");
    assert!(r.has("editor"));
    r.shot("editor");
    r.click("editor-save");
    let asked = r.asked();
    assert!(asked.iter().any(|(m, p, b)| m == "PATCH" && p == "/api/story/5" && b["title"] == "Menubar-Modes"), "{asked:?}");
}

/// K1879: a title that is missing is said under it until one is written, and ⌘↵ in it is Quick Start.
fn a_title_missing_and_the_key(dark: bool) {
    let mut r = rig(dark);
    let new = |r: &mut Rig| {
        r.click("new-story");
        r.click("new-kind-story");
        r.click("editor-repo");
        r.click(("editor-repo-row", 0usize));
    };
    let press = |r: &mut Rig, key: &'static str| {
        r.on(|w, cx| w.press(key, cx));
        r.settle();
    };
    let go = if cfg!(target_os = "macos") { "cmd-enter" } else { "ctrl-enter" };

    new(&mut r);
    r.click("editor-start");
    assert!(r.has("editor-title-missing") && !r.has("toast"), "no title: said under it");
    r.cx.advance_clock(Duration::from_secs(10));
    assert!(r.has("editor-title-missing"), "and it stays");
    assert!(r.events().is_empty(), "nothing starts");
    r.shot("editor-title-missing");
    r.on(|w, cx| w.input("fix it", cx));
    r.settle();
    assert!(!r.has("editor-title-missing"), "writing takes it away");

    press(&mut r, "enter");
    r.until_gone("editor");
    assert!(r.events().is_empty(), "Enter alone only saves");

    new(&mut r);
    press(&mut r, go);
    assert!(r.has("editor-title-missing"), "the key asks for the title too");
    r.on(|w, cx| w.input("fix it", cx));
    press(&mut r, go);
    r.until_gone("editor");
    let events = r.events();
    assert!(matches!(&events[..], [BoardEvent::OpenStory { story_id: 99, session_id: None, .. }]), "{events:?}");
}

/// A menu of the bar opens right under its own button, wherever the bar has put it.
fn under(r: &mut Rig, button: &'static str, menu: &'static str) {
    let (b, m) = (r.bounds(button), r.bounds(menu));
    let gap = f32::from(m.top() - b.bottom());
    assert!((0. ..12.).contains(&gap), "{menu} is {gap} px below {button}");
    assert!(m.left() <= b.right() && m.right() >= b.left(), "{menu} is beside {button}");
}

/// K1273: a type and a module on the note, picked in the editor, filtered from the bar.
fn types_and_modules(dark: bool) {
    let mut r = rig(dark);
    {
        let mut f = r.fake.lock().unwrap();
        f.board["types"] = json!(["Bug", "Feature", "Change", "Question", "Chore"]);
        f.board["types"].as_array_mut().unwrap().push(json!("Content"));
        f.board["columns"][0]["types"] = f.board["types"].clone();
        f.board["columns"][0]["modules"] = json!(["Search", "Map"]);
        let stories = f.board["stories"].as_array_mut().unwrap();
        for s in stories.iter_mut() {
            if s["id"] == json!(5) {
                s["type"] = json!("Bug");
                s["module"] = json!("Search");
            }
        }
    }
    r.with(|v, _, cx| v.redraw(cx));
    r.until("labels", |v| v.board().is_some_and(|b| b.stories().iter().any(|s| s.kind == "Bug")));
    r.frame();
    assert!(r.has("type-5") && r.has("module-5"), "the note wears its type and its module");
    assert!(!r.has("type-6"), "a note nobody labelled wears nothing");
    r.shot("labels");

    r.click("type-filter");
    under(&mut r, "type-filter", "type-menu");
    r.shot("type-menu");
    r.click("type-filter-Bug");
    assert!(!r.has(note(5)) && r.has(note(6)), "Bug switched off takes the bugs off the board");
    r.click("type-filter-none");
    assert!(!r.has(note(6)), "None takes the stories with no type");
    r.click("type-filter-Bug");
    r.click("type-filter-none");
    r.click("type-filter");
    assert!(!r.has("type-menu"), "its own button shuts it");
    r.click("type-filter");
    r.click("state-filter");
    assert!(r.has("state-menu") && !r.has("type-menu"), "one click from a menu to another");
    r.click("state-menu-scrim");
    assert!(!r.has("state-menu"), "a click elsewhere shuts it");
    assert!(r.has(note(5)), "the bugs are back");
    assert!(r.has(note(6)), "and those with no type");

    r.click("module-filter");
    assert!(r.has("module-menu"));
    under(&mut r, "module-filter", "module-menu");
    r.shot("module-menu");
    r.click(("module-row", 2usize));
    assert!(r.has(note(5)) && !r.has(note(6)), "only the stories about Search");
    r.click("module-filter");
    r.click(("module-row", 0usize));
    assert!(r.has(note(6)), "All modules again");

    let at = r.bounds(note(5)).center();
    r.on(|w, cx| w.pointer_move(at, None, cx));
    r.settle();
    r.click("corner-5");
    assert!(r.has(("editor-type", 5usize)) && r.has(("editor-module", 1usize)), "the editor offers the types, the project's own last, and its modules");
    r.shot("editor-labels");
    r.click(("editor-type", 1usize));
    r.click(("editor-module", 1usize));
    r.click("editor-save");
    let asked = r.asked();
    assert!(
        asked.iter().any(|(m, p, b)| m == "PATCH" && p == "/api/backlog/story/5" && b == &json!({ "type": "Feature", "module": "Map" })),
        "{asked:?}"
    );
}

/// A module picked for one repository does not follow a new story into another that lacks it.
fn a_module_stays_in_its_repository() {
    let mut r = rig(false);
    {
        let mut f = r.fake.lock().unwrap();
        f.board["columns"][0]["modules"] = json!(["Search", "Map"]);
        f.board["columns"][0]["types"] = json!(["Bug", "Feature", "Change", "Question", "Chore", "Content"]);
    }
    r.with(|v, _, cx| v.redraw(cx));
    r.until("modules", |v| v.board().is_some_and(|b| !b.settled.columns[0].modules.is_empty()));
    let projects = r.fake.lock().unwrap().board["projects"].clone();
    let row = |name: &str| projects.as_array().unwrap().iter().position(|p| p["name"] == name).unwrap();
    r.click(SharedString::from(format!("add-{R}k0-desk")));
    r.on(|w, cx| w.input("Feed-Is-Broken", cx));
    r.click(("editor-type", 0usize));
    r.click(("editor-module", 1usize));
    r.click("editor-repo");
    r.click(("editor-repo-row", row("site")));
    assert!(r.has(("editor-type", 4usize)) && !r.has(("editor-module", 0usize)), "site has no modules to offer");
    assert!(!r.has(("editor-type", 5usize)), "nor the other project's own type");
    r.asked();
    r.click("editor-discuss");
    let sent: Vec<Value> = r.asked().into_iter().filter(|(m, p, _)| m == "PATCH" && p == "/api/backlog/story/99").map(|(_, _, b)| b).collect();
    assert_eq!(sent, vec![json!({ "type": "Bug" })], "the type is kept, the other repository's module is not sent");
}

fn the_bar_the_globe_and_new_things() {
    let mut r = rig(false);
    // The globe of a server that is up: one click stops it, after waiting to see if a second comes.
    r.click(SharedString::from(format!("globe-{R}site")));
    r.cx.advance_clock(Duration::from_millis(300));
    let asked = r.asked();
    assert!(asked.iter().any(|(_, p, b)| p == "/api/server" && b["action"] == "stop" && b["path"] == format!("{R}site")), "{asked:?}");
    // The modes: the one in use is in the bar, another is asked for from its menu.
    assert!(!r.has("mode-sleep"));
    r.click("mode");
    under(&mut r, "mode", "mode-menu");
    r.shot("mode-menu");
    r.click("mode-sleep");
    assert!(!r.has("mode-menu"), "picked, and shut");
    let asked = r.asked();
    assert!(asked.iter().any(|(_, p, b)| p == "/api/mode" && b["mode"] == "sleep"), "{asked:?}");
    // The plus: Story or Epic; an epic is a session that opens on /k0-epic.
    r.click("new-story");
    assert!(r.has("new-menu"));
    under(&mut r, "new-story", "new-menu");
    r.shot("new-menu");
    r.click("new-kind-epic");
    assert!(r.has("epic-new"));
    r.click(("epic-repo", 2usize));
    r.shot("new-epic");
    r.click("epic-go");
    assert_eq!(
        r.events(),
        [BoardEvent::RunCommand { story_id: None, project: PathBuf::from(format!("{R}payments")), command: "k0-epic".into(), line: "/k0-epic".into() }]
    );
    // The git mark of a repository is the door to its files; a note has none.
    r.click(SharedString::from(format!("git-{R}k0-desk")));
    assert_eq!(r.events(), [BoardEvent::OpenFiles { project: PathBuf::from(format!("{R}k0-desk")) }]);
    assert!(!r.has(SharedString::from(format!("git-{R}k0-desk-1"))), "no git mark on a note");
    // A double click on a note's arrow handle takes all its arrows away.
    let at = r.bounds(note(3)).center();
    r.on(|w, cx| w.pointer_move(at, None, cx));
    r.frame();
    r.on(|w, cx| w.double_click("tie-3", cx));
    let asked = r.asked();
    assert!(asked.iter().any(|(_, p, b)| p == "/api/backlog/dependency" && b == &json!({ "story_id": 3, "depends_on": 2, "remove": true })), "{asked:?}");
    // Driving mode: everything larger, the columns queued by urgency.
    r.fake.lock().unwrap().board["mode"] = json!("driving");
    r.with(|v, _, cx| v.redraw(cx));
    r.until("driving", |v| v.board().is_some_and(|b| b.mode == "driving"));
    r.shot("driving");
}

/// A repository's name is read whole over its column, however long: on a second line if it must.
fn a_long_name_is_never_cut() {
    let mut r = rig(false);
    r.frame();
    let id = SharedString::from(format!("name-{R}k0-desk"));
    let short = r.bounds(id.clone());
    let mut called = |name: &'static str| {
        for c in r.fake.lock().unwrap().board["columns"].as_array_mut().unwrap() {
            if c["path"] == format!("{R}k0-desk") {
                c["name"] = json!(name);
            }
        }
        r.with(|v, _, cx| v.redraw(cx));
        r.until(name, |v| v.board().is_some_and(|b| b.settled.columns.iter().any(|c| c.name == name)));
        r.frame();
        r.bounds(id.clone())
    };
    let usual = called("shop-website.com");
    assert_eq!(usual.size.height, short.size.height, "sixteen letters fit on one line, beside the epics, the mark and the globe");
    let long = called("lennys-newsletterpodcastdata-all-of-it");
    assert!(long.size.height > short.size.height * 1.5, "on two lines: {short:?} → {long:?}");
    r.shot("a long name");
}

/// A real board has some forty repositories: the names in Old and Others are read down a long
/// list, and grow with the app's text (⌘+).
fn forty_repositories_and_the_text_size(dark: bool) {
    let mut r = rig(dark);
    {
        let mut f = r.fake.lock().unwrap();
        let mut projects = f.board["projects"].as_array().cloned().unwrap_or_default();
        for i in 0..34 {
            let name = format!("{}-{i:02}", ["shop-import", "blog-website", "my-notes", "scrape-tool", "site-legacy"][i % 5]);
            projects.push(json!({ "name": name, "path": format!("{R}{name}"), "last_used": 1790000000000i64 - i as i64 * 1000, "known": true, "git": null }));
        }
        f.board["projects"] = json!(projects);
    }
    r.with(|v, _, cx| v.redraw(cx));
    r.until("forty", |v| v.board().is_some_and(|b| b.settled.projects.len() >= 40));
    r.frame();
    let row = SharedString::from(format!("Others-{R}blog-website-01"));
    assert!(r.has(row.clone()), "the repositories without stories are listed in Others");
    let before = r.bounds(row.clone()).size.height;
    r.shot("forty repositories");
    r.cx.update(|cx| {
        Theme::global_mut(cx).font_size = px(20.);
        cx.refresh_windows();
    });
    r.frame();
    let after = r.bounds(row).size.height;
    let grown = f32::from(after) / f32::from(before);
    assert!((grown - 1.25).abs() < 0.08, "the board grows with the app's text: {before:?} → {after:?}");
    r.shot("forty repositories, text bigger");
    r.cx.update(|cx| Theme::global_mut(cx).font_size = px(16.));
}

fn main() {
    let home = std::env::temp_dir().join(format!("k0-board-test-{}", std::process::id()));
    unsafe { std::env::set_var("K0_DESK_HOME", &home) };
    // `cargo test -p k0-board-view --test board -- <words>`: only the tests whose name holds them.
    // The flags cargo hands every test binary (`--include-ignored`, `--nocapture`…) are not names.
    let only = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let tests: Vec<(&str, Box<dyn Fn()>)> = vec![
        ("the board as it stands", Box::new(|| the_board_as_it_stands(false))),
        ("the board as it stands, dark", Box::new(|| the_board_as_it_stands(true))),
        ("notes open and their buttons act", Box::new(|| notes_open_and_their_buttons_act(false))),
        ("notes open, dark", Box::new(|| notes_open_and_their_buttons_act(true))),
        ("done asks about what it waits on", Box::new(done_asks_about_what_it_waits_on)),
        ("arrows show, flip and are drawn", Box::new(arrows_show_flip_and_are_drawn)),
        ("zoom and pan", Box::new(zoom_and_pan)),
        ("filters, columns and the lane", Box::new(filters_columns_and_the_lane)),
        ("the list and its panel", Box::new(|| the_list_and_its_panel(false))),
        ("the list, dark", Box::new(|| the_list_and_its_panel(true))),
        ("the roadmap", Box::new(|| the_roadmap(false))),
        ("the roadmap, dark", Box::new(|| the_roadmap(true))),
        ("the tickets", Box::new(|| the_tickets(false))),
        ("the tickets, dark", Box::new(|| the_tickets(true))),
        ("the finder", Box::new(the_finder)),
        ("the editor", Box::new(|| the_editor(false))),
        ("the bar, the globe and new things", Box::new(the_bar_the_globe_and_new_things)),
        ("the editor, dark", Box::new(|| the_editor(true))),
        ("a title missing and the key", Box::new(|| a_title_missing_and_the_key(false))),
        ("a title missing, dark", Box::new(|| a_title_missing_and_the_key(true))),
        ("types and modules", Box::new(|| types_and_modules(false))),
        ("a module stays in its repository", Box::new(a_module_stays_in_its_repository)),
        ("a long name is never cut", Box::new(a_long_name_is_never_cut)),
        ("forty repositories and the text size", Box::new(|| forty_repositories_and_the_text_size(false))),
        ("forty repositories, dark", Box::new(|| forty_repositories_and_the_text_size(true))),
    ];
    let mut ran = 0;
    for (name, test) in tests {
        if only.as_deref().is_some_and(|o| !name.contains(o)) {
            continue;
        }
        let _ = std::fs::remove_dir_all(&home);
        test();
        println!("ok: {name}");
        ran += 1;
    }
    println!("board: {ran} passed");
    assert!(ran > 0 || only.is_some(), "no test ran");
    let _ = std::fs::remove_dir_all(home);
}

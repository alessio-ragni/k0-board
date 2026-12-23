//! The real window, driven by clicks and keys, with nothing on the screen.
//!
//! Against the stand-in by default. `K0_DESK_REAL=<folder>` runs a tour with the Claude Code
//! installed here instead, which costs a few messages of the plan; `K0_DESK_SHOTS=<folder>` keeps
//! a picture of every step.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::Theme;
use gpui_kit::component::ThemeMode;
use gpui_kit::test::{ClickOptions, TestWindowExt as _};
use gpui_kit::*;
use k0_desk::desk::{self, DeskView, Opening, Page};
use k0_desk::session_view::SessionView;
use k0_engine::conversation::{AskKind, Conversation, Item, Phase, TaskItem, TaskState, ToolState, Touched};
use k0_engine::launch::{Launch, find_claude};
use k0_engine::wire::Mode;

struct Rig {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    view: Entity<SessionView>,
    shots: usize,
}

fn app() -> HeadlessAppContext {
    let mut cx = HeadlessAppContext::with_platform(
        platform::current_platform(true).text_system(),
        Arc::new(assets::Assets),
        platform::current_headless_renderer,
    );
    cx.allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        desk::init(cx);
        // What is copied, the formatted text beside the plain one: never this computer's clipboard.
        k0_desk::copying::init(cx, |copied, cx| {
            cx.write_to_clipboard(match copied.html {
                Some(html) => ClipboardItem::new_string_with_metadata(copied.plain, html),
                None => ClipboardItem::new_string(copied.plain),
            })
        });
        let mode = if std::env::var_os("K0_DESK_DARK").is_some() { ThemeMode::Dark } else { ThemeMode::Light };
        Theme::change(mode, None, cx);
        k0_desk::look::paint(cx);
    });
    cx
}

fn opening(cwd: PathBuf, claude: Option<PathBuf>, past: Conversation, resume: bool, name: &str) -> Opening {
    let launch = Launch {
        cwd,
        session_id: uuid::Uuid::new_v4().to_string(),
        name: name.into(),
        resume,
        mode: Mode::Plan,
        model: None,
        effort: None,
        closing: true,
    };
    Opening {
        launch,
        claude,
        past,
        cut: false,
        story: None,
        draft: String::new(),
        send: String::new(),
        attached: false,
        command: None,
        watching: false,
    }
}

fn rig(cwd: PathBuf, claude: Option<PathBuf>, past: Conversation, resume: bool) -> Rig {
    rig_of(size(px(1440.), px(900.)), cwd, claude, past, resume)
}

fn rig_of(room: Size<Pixels>, cwd: PathBuf, claude: Option<PathBuf>, past: Conversation, resume: bool) -> Rig {
    let mut cx = app();
    let opening = opening(cwd, claude, past, resume, "K42-Trial");
    let mut made = None;
    let window = cx
        .open_window(room, |window, cx| {
            let view = cx.new(|cx| SessionView::new(opening, window, cx));
            made = Some(view.clone());
            cx.new(|cx| base::Root::new(view, window, cx))
        })
        .unwrap();
    let mut rig = Rig { cx, window: window.into(), view: made.unwrap(), shots: 0 };
    rig.cx.simulate_window_scale_factor_change(rig.window, 2.);
    rig
}

/// The one window, as the program opens it, with the conversations given in tabs.
fn desk_rig(openings: Vec<Opening>) -> Rig {
    let mut cx = app();
    cx.update(|cx| {
        k0_desk::settings::init(cx);
        let dark = std::env::var_os("K0_DESK_DARK").is_some();
        k0_desk::settings::change(cx, |s| {
            *s = k0_desk::settings::Settings::default();
            s.theme = if dark { k0_desk::settings::ThemeChoice::Dark } else { k0_desk::settings::ThemeChoice::Light };
        });
    });
    let count = openings.len();
    for one in openings {
        cx.update(|cx| desk::open_gathered(one, cx));
    }
    cx.update(desk::open_window);
    let end = Instant::now() + Duration::from_secs(30);
    let (window, view) = loop {
        cx.run_until_parked();
        let there = cx.update(|cx| desk::desk(cx).filter(|(_, d)| d.read(cx).sessions().len() == count));
        if let Some((window, desk)) = there {
            let first = cx.update(|cx| desk.read(cx).sessions().first().cloned());
            break (window, first);
        }
        assert!(Instant::now() < end, "the window never opened");
        std::thread::sleep(Duration::from_millis(10));
    };
    cx.simulate_window_scale_factor_change(window, 2.);
    Rig { cx, window, view: view.expect("at least one conversation"), shots: 0 }
}

fn stand_in() -> Option<PathBuf> {
    let name = if cfg!(windows) { "fake-claude.exe" } else { "fake-claude" };
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target"));
    let path = target.join("debug").join(name);
    assert!(path.is_file(), "first: cargo build -p k0-engine --bin fake-claude");
    Some(path)
}

impl Rig {
    fn until(&mut self, what: &str, done: impl Fn(&SessionView) -> bool) {
        let end = Instant::now() + Duration::from_secs(240);
        loop {
            self.settle();
            let view = self.view.clone();
            if self.cx.update(|cx| done(view.read(cx))) {
                return;
            }
            assert!(Instant::now() < end, "never: {what}");
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.advance_clock(Duration::from_millis(50));
        self.cx.run_until_parked();
    }

    fn on<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let out = self.cx.update_window(self.window, |_, window, cx| f(window, cx)).unwrap();
        self.settle();
        out
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.on(|w, cx| {
            w.render_frame(cx);
            w.click(id, cx);
        });
    }

    fn write(&mut self, text: &str) {
        self.on(|w, cx| {
            w.render_frame(cx);
            w.input(text, cx);
        });
    }

    /// A key as a Mac writes it: ⌘ is Ctrl elsewhere, as the window binds it (`cmd!`).
    fn press(&mut self, key: &str) {
        let key = if cfg!(target_os = "macos") { key.to_string() } else { key.replace("cmd-", "ctrl-") };
        self.on(|w, cx| w.press(&key, cx));
    }

    fn phase(&mut self) -> Phase {
        let view = self.view.clone();
        self.cx.update(|cx| view.read(cx).session().talk.phase)
    }

    fn items(&mut self) -> Vec<Item> {
        let view = self.view.clone();
        self.cx.update(|cx| view.read(cx).session().talk.items.clone())
    }

    fn turn(&mut self, text: &str) {
        self.write(text);
        self.press("enter");
        self.until(text, |v| !matches!(v.session().talk.phase, Phase::Working | Phase::Starting));
    }

    fn shot(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("K0_DESK_SHOTS") else { return };
        for _ in 0..6 {
            self.settle();
            self.on(|w, cx| w.render_frame(cx));
            std::thread::sleep(Duration::from_millis(80));
        }
        self.shots += 1;
        let file = PathBuf::from(dir).join(format!("{:02}-{name}.png", self.shots));
        match self.cx.capture_screenshot(self.window) {
            Ok(picture) => picture.save(&file).unwrap(),
            Err(e) => println!("no picture of {name}: {e}"),
        }
    }
}

fn last_ask(items: &[Item]) -> usize {
    items.iter().rposition(|i| matches!(i, Item::Ask(_))).expect("a card")
}

fn said(items: &[Item]) -> String {
    items
        .iter()
        .rev()
        .find_map(|i| match i {
            Item::Claude { text, .. } => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Its Claude killed in the middle of the work: the strong red, first of all the tabs, and Resume.
fn a_session_stopped_halfway() {
    use k0_desk::look::{Stand, state, state_name};
    let asks = opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false, "K31-Asks");
    let falls = opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false, "K32-Falls");
    let mut r = desk_rig(vec![asks, falls]);
    let asks = session_named(&mut r, "K31-Asks");
    r.view = asks.clone();
    r.on(|w, cx| asks.update(cx, |v, cx| v.say("question", &[], w, cx)));
    r.until("a question", |v| v.session().talk.phase == Phase::Waiting);
    let falls = session_named(&mut r, "K32-Falls");
    r.view = falls.clone();
    r.on(|w, cx| falls.update(cx, |v, cx| v.say("killed", &[], w, cx)));
    r.until("stopped", |v| Stand::of(&v.session().talk) == Stand::Stopped);
    assert_eq!(tab_titles(&mut r).iter().position(|t| t == "K32-Falls"), Some(0), "before the one with a question");
    assert!(r.cx.update(|cx| state(Stand::Stopped, cx) != state(Stand::Answer, cx)));
    assert_eq!(state_name(Stand::Stopped), "Stopped");
    assert!(falls.read_with(&r.cx, |v, _| v.remembered().stopped), "and it stays so across a restart");
    assert!(r.cx.update(|cx| falls.update(cx, |v, _| v.take_stop())), "the Mac is told");
    assert!(!r.cx.update(|cx| falls.update(cx, |v, _| v.take_stop())), "once");

    // Half a sentence wakes Claude, and the tab stays red: nobody has gone back to it yet.
    let id = falls.entity_id();
    r.on(|_, cx| desk::desk(cx).unwrap().1.update(cx, |d, cx| d.show(desk::Page::Session(id), cx)));
    r.shot("a session stopped halfway");
    r.on(|w, cx| falls.update(cx, |v, cx| v.focus_input(w, cx)));
    r.write("wait");
    r.until("awake", |v| v.session().talk.phase == Phase::Idle);
    assert!(shown(&mut r, "resume"));
    r.click("resume");
    r.until("back at it", |v| v.session().talk.phase == Phase::Idle && !v.session().talk.stopped);
    assert!(said(&r.items()).starts_with("resumed 1: You were interrupted"), "{}", said(&r.items()));
    assert_eq!(falls.read_with(&r.cx, |v, cx| v.input_text(cx)), "wait", "what was being written is still there");
    assert!(!shown(&mut r, "resume"));
}

fn writing_and_sending() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.until("ready", |v| v.session().talk.phase == Phase::Idle);
    r.turn("perché così è più veloce");
    assert_eq!(said(&r.items()), "new 1: perché così è più veloce");
    // Shift and Enter starts a line and sends nothing.
    r.write("one");
    r.press("shift-enter");
    r.write("two");
    assert_eq!(r.items().len(), 2);
    r.press("enter");
    r.until("second turn", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() == 4);
    assert_eq!(said(&r.items()), "new 2: one\ntwo");
    // No Commit, no Push, and no button for a skill used here: only the box and the mode.
    r.turn("/release now");
    let shown = r.on(|w, cx| {
        w.render_frame(cx);
        (w.try_find("commit").is_some(), w.try_find("push").is_some(), w.try_find(("skill", 0usize)).is_some())
    });
    assert_eq!(shown, (false, false, false));
}

fn answering_with_clicks() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.turn("question");
    let ix = last_ask(&r.items());
    assert!(!shown(&mut r, ("answer", ix)) && !shown(&mut r, ("pinned-answer", ix)), "nothing picked, no Answer");
    assert!(shown(&mut r, ("show-question", ix)), "the question stays over the box");
    r.click(SharedString::from(format!("choice-{ix}-0-0")));
    r.click(SharedString::from(format!("choice-{ix}-0-1")));
    r.click(("answer", ix));
    r.until("answer", |v| v.session().talk.phase == Phase::Idle);
    assert_eq!(said(&r.items()), r#"yes {"Which colour?":"Blue"}"#, "one choice replaces the other");

    r.turn("plan");
    let ix = last_ask(&r.items());
    r.click(("go-edits", ix));
    r.until("plan", |v| v.session().talk.phase == Phase::Idle && v.session().talk.mode == Mode::Edits);

    // Writing while the plan waits is what should change in it: the plan is turned down with
    // those words, for Claude to write it again — nothing waits in a queue.
    r.turn("plan");
    r.write("and then the tests");
    r.press("enter");
    r.until("the plan turned down", |v| v.session().talk.phase == Phase::Idle);
    assert!(r.view.read_with(&r.cx, |v, _| v.queued()).is_empty(), "nothing queued");
    assert!(said(&r.items()).contains("and then the tests"), "{}", said(&r.items()));

    r.turn("permission");
    let ix = last_ask(&r.items());
    r.click(("no", ix));
    r.until("no", |v| v.session().talk.phase == Phase::Idle);
    assert!(said(&r.items()).starts_with("no The user said no"));

    // One click on Mode goes on to the next mode, round and round.
    let before = r.view.read_with(&r.cx, |v, _| v.session().talk.mode);
    r.click("mode");
    r.until("the next mode", move |v| v.session().talk.mode != before);
}

fn answering_with_keys() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.turn("question");
    // Down to the second choice, Enter: one question, one choice, the answer goes.
    r.press("down");
    r.shot("a question, the arrows on its second choice");
    r.press("enter");
    r.until("answer", |v| v.session().talk.phase == Phase::Idle);
    assert_eq!(said(&r.items()), r#"yes {"Which colour?":"Blue"}"#);
}

fn a_picture_is_pasted() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.until("ready", |v| v.session().talk.phase == Phase::Idle);
    let picture = Image::from_bytes(ImageFormat::Png, include_bytes!("../../assets/icon.ico").to_vec());
    r.cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&picture)));
    let paste = if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" };
    r.press(paste);
    r.press("enter");
    r.until("turn", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() == 2);
    // The picture is named where it was pasted, and goes with its name.
    assert!(matches!(&r.items()[0], Item::You { text, pictures: 1 } if text == "[Image 1]"), "{:?}", r.items()[0]);
    assert_eq!(said(&r.items()), "new 1: pictures");
}

/// A screenshot of a page: a dark header, some lines, a button.
fn a_screenshot() -> Image {
    let mut page = image::RgbaImage::from_pixel(1600, 900, image::Rgba([250, 250, 248, 255]));
    let mut block = |x: u32, y: u32, w: u32, h: u32, c: [u8; 3]| {
        for (px, py) in (x..x + w).flat_map(|x| (y..y + h).map(move |y| (x, y))) {
            page.put_pixel(px, py, image::Rgba([c[0], c[1], c[2], 255]));
        }
    };
    block(0, 0, 1600, 110, [32, 62, 130]);
    for i in 0..6 {
        block(80, 220 + i * 60, 900 - i * 70, 18, [190, 190, 186]);
    }
    block(1240, 220, 260, 70, [32, 62, 130]);
    let mut bytes = std::io::Cursor::new(Vec::new());
    page.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    Image::from_bytes(ImageFormat::Png, bytes.into_inner())
}

/// The pen, down at the first of these places of the picture's room, through the others and up:
/// each is a part of the room's width and height. One place alone is a click.
fn draw(r: &mut Rig, through: &[(f32, f32)], button: MouseButton) {
    let room = r.on(|w, cx| {
        w.render_frame(cx);
        w.find("drawing-room").bounds()
    });
    let at = |p: &(f32, f32)| room.origin + point(room.size.width * p.0, room.size.height * p.1);
    let (first, last) = (at(&through[0]), at(through.last().unwrap()));
    r.on(|w, cx| w.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: first, ..Default::default() }), cx));
    r.on(|w, cx| w.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position: first, click_count: 1, ..Default::default() }), cx));
    for p in &through[1..] {
        r.on(|w, cx| w.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at(p), pressed_button: Some(button), ..Default::default() }), cx));
    }
    r.on(|w, cx| w.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position: last, click_count: 1, ..Default::default() }), cx));
}

/// Waits until the note of this number is open, or none is.
fn noting(r: &mut Rig, n: Option<usize>) {
    let end = Instant::now() + Duration::from_secs(10);
    let now = |r: &mut Rig| r.view.read_with(&r.cx, |v, cx| v.drawing().and_then(|d| d.read(cx).noting()));
    while now(r) != n {
        assert!(Instant::now() < end, "the note of {n:?} never opened, but {:?}", now(r));
        r.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn a_picture_is_drawn_on() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.until("ready", |v| v.session().talk.phase == Phase::Idle);
    let twice = |r: &mut Rig, n: usize| {
        r.on(|w, cx| {
            w.render_frame(cx);
            w.click_with_options(("picture", n), ClickOptions::new().with_count(2), cx);
        })
    };
    let marks = |r: &mut Rig| r.view.read_with(&r.cx, |v, cx| v.drawing().map_or(0, |d| d.read(cx).marks().all.len()));
    let paste = |r: &mut Rig| {
        r.cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&a_screenshot())));
        r.press("cmd-v");
    };
    paste(&mut r);
    // One click does nothing to it any more: only the × takes it out.
    r.click(("picture", 1usize));
    assert!(shown(&mut r, ("picture", 1usize)) && !shown(&mut r, "drawing"));
    twice(&mut r, 1);
    assert!(shown(&mut r, "drawing") && shown(&mut r, "composer-box"), "in the conversation's place, over the box");

    // An arrow in three strokes is one mark, and its note opens once the pen rests.
    draw(&mut r, &[(0.3, 0.1), (0.31, 0.2), (0.3, 0.35)], MouseButton::Left);
    draw(&mut r, &[(0.28, 0.3), (0.3, 0.35)], MouseButton::Left);
    draw(&mut r, &[(0.32, 0.3), (0.3, 0.35)], MouseButton::Left);
    assert_eq!(marks(&mut r), 1);
    noting(&mut r, Some(1));
    r.write("lower than this");
    r.shot("a note on a mark");
    r.press("enter");
    noting(&mut r, None);

    // Pointing, with Control held as when one speaks: the right button on a Mac. The note is at once there.
    r.click(("pen", 1usize));
    draw(&mut r, &[(0.8, 0.3)], MouseButton::Right);
    noting(&mut r, Some(2));
    r.write("only the icon");
    r.press("escape");
    noting(&mut r, None);
    assert!(shown(&mut r, "drawing"), "Esc shut the note, not the picture");
    // Undo takes the last one, and its number is not given again.
    draw(&mut r, &[(0.5, 0.8)], MouseButton::Left);
    noting(&mut r, Some(3));
    r.press("enter");
    r.press("cmd-z");
    assert_eq!(marks(&mut r), 2);

    // Another picture pasted meanwhile is the one in front, and the numbers go on.
    paste(&mut r);
    r.until("the second picture", |v| v.drawing().is_some());
    assert_eq!(r.view.read_with(&r.cx, |v, cx| v.drawing().map(|d| d.read(cx).shown())), Some(2));
    draw(&mut r, &[(0.4, 0.5)], MouseButton::Left);
    noting(&mut r, Some(4));
    r.press("enter");
    r.write("do these");
    r.click(("picture", 1usize));
    r.shot("drawing on a picture");
    r.press("escape");
    assert!(!shown(&mut r, "drawing"));
    r.shot("a message with pictures drawn on");
    r.press("enter");
    r.until("turn", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() == 2);
    let Item::You { text, pictures: 2 } = &r.items()[0] else { panic!("{:?}", r.items()[0]) };
    assert!(text.starts_with("[Image 1] [Image 2] do these\n\nThe numbers on the pictures:\n(1) drawn on [Image 1], "), "{text}");
    assert!(text.contains(": lower than this\n(2) a point on [Image 1], ") && text.contains(": only the icon\n(4) a point on [Image 2], "), "{text}");

    // The × takes the picture and its name out.
    paste(&mut r);
    r.click(("picture-remove", 1usize));
    assert!(!shown(&mut r, ("picture", 1usize)));
    assert_eq!(r.view.read_with(&r.cx, |v, cx| v.input_text(cx)).trim(), "");
}

/// A long answer in one's own words stays in sight while it is written, and folds to one line.
fn a_long_answer_stays_in_sight() {
    let mut r = rig_of(size(px(900.), px(560.)), std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.turn("questions");
    let ix = last_ask(&r.items());
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.go_to_question("q2", 1, w, cx)));
    for i in 0..7 {
        r.write(&format!("line {i} of an answer that goes on for quite a while and then some more"));
        r.press("shift-enter");
    }
    r.write("the end");
    for _ in 0..4 {
        r.on(|w, cx| w.render_frame(cx));
    }
    let (words, composer) = r.on(|w, cx| {
        w.render_frame(cx);
        (w.find(("own-words", 1usize)).bounds(), w.find("pinned").bounds())
    });
    assert!(words.bottom() <= composer.top() + px(1.), "the box ends at {:?}, under {:?}", words.bottom(), composer.top());
    r.shot("a long answer being written");
    r.on(|w, cx| view.update(cx, |v, cx| v.go_to_question("q2", 0, w, cx)));
    let folded = r.on(|w, cx| {
        w.render_frame(cx);
        w.find(SharedString::from(format!("question-{ix}-1"))).bounds()
    });
    assert!(folded.size.height < px(60.), "one line, however many were written: {:?}", folded.size);
    r.shot("a long answer folded");
}

/// Files held over an element and let go there, as the Finder does it.
fn drop_on(r: &mut Rig, id: impl Into<ElementId>, files: &[PathBuf]) {
    let id = id.into();
    let at = r.on(|w, cx| {
        w.render_frame(cx);
        w.find(id).bounds().center()
    });
    let paths = ExternalPaths(files.iter().cloned().collect());
    r.on(|w, cx| w.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Entered { position: at, paths }), cx));
    r.on(|w, cx| w.render_frame(cx));
    r.shot("a file held over the session");
    r.on(|w, cx| w.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Submit { position: at }), cx));
    r.on(|w, cx| w.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Exited), cx));
}

/// A folder of its own, with a PDF whose name has spaces and accents, and a picture.
fn files_to_drop(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("k0-drop-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (pdf, png) = (dir.join("245_PN Agenda Nord 2026-27 perché (inizio) corso_KET_153553.pdf"), dir.join("photo.png"));
    std::fs::write(&pdf, "%PDF").unwrap();
    std::fs::write(&png, include_bytes!("../../assets/icon.ico")).unwrap();
    (dir, pdf, png)
}

fn a_file_is_dropped() {
    let (dir, pdf, png) = files_to_drop("box");
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.until("ready", |v| v.session().talk.phase == Phase::Idle);

    // Anywhere on the session: its name in the box, and the next words go after it.
    drop_on(&mut r, "session", std::slice::from_ref(&pdf));
    r.write("read it");
    r.shot("a file in the box");
    let want = format!("[File: {}] read it", pdf.display());
    assert_eq!(input(&mut r), want);
    r.press("enter");
    r.until("turn", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() == 2);
    assert!(matches!(&r.items()[0], Item::You { text, pictures: 0 } if *text == want), "{:?}", r.items()[0]);
    assert!(said(&r.items()).contains(&pdf.display().to_string()), "Claude reads where it is: {}", said(&r.items()));
    r.shot("a file in a message sent");

    // On the box itself: a file, a picture and a folder together.
    drop_on(&mut r, "composer-box", &[pdf.clone(), png, dir.clone()]);
    assert_eq!(input(&mut r), format!("[File: {}] [Image 1] [File: {}] ", pdf.display(), dir.display()));
    r.press("enter");
    r.until("turn", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() == 4);
    assert!(matches!(&r.items()[2], Item::You { pictures: 1, .. }), "{:?}", r.items()[2]);

    // Copied in the Finder and pasted. Deleted, the whole mark goes.
    let copied = ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths([pdf.clone()].into_iter().collect()))] };
    r.cx.update(|cx| cx.write_to_clipboard(copied));
    r.press(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
    assert_eq!(input(&mut r), format!("[File: {}] ", pdf.display()));
    r.press("backspace");
    r.press("backspace");
    assert_eq!(input(&mut r), "");
    let _ = std::fs::remove_dir_all(dir);
}

fn a_file_dropped_in_own_words() {
    let (dir, pdf, _) = files_to_drop("words");
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.turn("question");
    drop_on(&mut r, ("own-words", 0usize), std::slice::from_ref(&pdf));
    r.write("this");
    let words = r.view.read_with(&r.cx, |v, cx| v.words_text("q1", 0, cx));
    assert_eq!(words, Some(format!("[File: {}] this", pdf.display())));
    assert_eq!(input(&mut r), "", "and not in the message box too");
    let _ = std::fs::remove_dir_all(dir);
}

fn a_window_reopened_sleeps_until_somebody_writes() {
    let mut past = Conversation::new(Mode::Ask);
    past.say("before", 0);
    past.phase = Phase::Off;
    let mut r = rig(std::env::temp_dir(), stand_in(), past, true);
    r.settle();
    assert_eq!(r.phase(), Phase::Off);
    r.write("h");
    r.until("awake", |v| v.session().talk.phase == Phase::Idle);
    r.write("ello");
    r.press("enter");
    r.until("turn", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() == 3);
    assert_eq!(said(&r.items()), "resumed 1: hello");
}

fn lists_write_themselves() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.until("ready", |v| v.session().talk.phase == Phase::Idle);
    r.write("- ");
    r.write("milk");
    assert_eq!(input(&mut r), "• milk", "a dash at the start of a line is a bullet");
    r.press("enter");
    assert_eq!(input(&mut r), "• milk\n• ", "Enter goes on with the list");
    r.write("eggs");
    r.press("tab");
    assert_eq!(input(&mut r), "• milk\n    • eggs", "Tab moves the line in");
    r.press("shift-tab");
    assert_eq!(input(&mut r), "• milk\n• eggs", "Shift-Tab moves it out");
    r.press("enter");
    r.press("enter");
    assert_eq!(input(&mut r), "• milk\n• eggs\n", "Enter on an empty line of the list ends it");
    r.write("1. one");
    r.press("enter");
    assert_eq!(input(&mut r), "• milk\n• eggs\n1. one\n2. ");
    r.shot("a list being written");
    r.press("enter");
    r.write("plain");
    r.press("shift-enter");
    r.write("line");
    assert_eq!(input(&mut r), "• milk\n• eggs\n1. one\nplain\nline", "Shift and Enter is a plain line");
    assert_eq!(r.items().len(), 0, "nothing sent yet");
    r.press("enter");
    r.until("sent", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() == 2);

    // The same in one's own words on a card.
    r.turn("question");
    let id = "q1".to_string();
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.go_to_question("q1", 0, w, cx)));
    r.write("- ");
    r.write("red");
    r.press("enter");
    r.write("dark");
    let words = r.view.read_with(&r.cx, |v, cx| v.words_text(&id, 0, cx));
    assert_eq!(words.as_deref(), Some("• red\n• dark"), "{:?} {:?}", r.items().last(), input(&mut r));
}

fn a_picture_in_own_words() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.turn("question");
    let ix = last_ask(&r.items());
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.go_to_question("q1", 0, w, cx)));
    let picture = Image::from_bytes(ImageFormat::Png, include_bytes!("../../assets/icon.ico").to_vec());
    r.cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&picture)));
    r.press(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
    r.write("this one");
    let words = r.view.read_with(&r.cx, |v, cx| v.words_text("q1", 0, cx)).unwrap_or_default();
    assert_eq!(words, "[Image 1] this one");
    assert!(shown(&mut r, "own-picture-1") && !shown(&mut r, ("picture", 1usize)), "its thumbnail is on the card, not over the message box");
    r.shot("a picture in one's own words");
    r.click(("answer", ix));
    r.until("answered", |v| v.session().talk.phase == Phase::Idle);
    let told = said(&r.items());
    let path = told.split_once("[Image 1: ").and_then(|(_, w)| w.split(']').next()).map(PathBuf::from);
    assert!(path.is_some_and(|p| p.is_file()), "the picture is kept as a file the words name: {told}");
    let Item::Ask(card) = &r.items()[ix] else { panic!() };
    assert_eq!(card.answered.as_deref(), Some("[Image 1] this one"), "and the card says its number, not where it is");
}

/// A picture of an answer is drawn on as one of a message is: its box is under it meanwhile.
fn a_picture_of_an_answer_is_drawn_on() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.turn("question");
    let ix = last_ask(&r.items());
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.go_to_question("q1", 0, w, cx)));
    let paste = |r: &mut Rig| {
        r.cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&a_screenshot())));
        r.press(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
    };
    paste(&mut r);
    paste(&mut r);
    r.click("own-picture-remove-1");
    assert!(!shown(&mut r, "own-picture-1") && shown(&mut r, "own-picture-2"), "the × takes one out");
    r.on(|w, cx| {
        w.render_frame(cx);
        w.click_with_options("own-picture-2", ClickOptions::new().with_count(2), cx);
    });
    assert!(shown(&mut r, "drawing") && shown(&mut r, ("own-words", 0usize)), "in the conversation's place, over the answer's box");
    assert!(!shown(&mut r, "composer-box") && !shown(&mut r, "send"), "one box at a time");
    draw(&mut r, &[(0.3, 0.1), (0.31, 0.2), (0.3, 0.35)], MouseButton::Left);
    noting(&mut r, Some(1));
    r.write("lower");
    r.press("enter");
    noting(&mut r, None);
    r.write("like this");
    assert_eq!(r.view.read_with(&r.cx, |v, cx| v.words_text("q1", 0, cx)).as_deref(), Some("[Image 2] like this"), "the × left the cursor where it was");
    r.shot("drawing on a picture of an answer");
    r.press("escape");
    assert!(!shown(&mut r, "drawing") && shown(&mut r, "composer-box"), "Esc goes back to the card");
    r.click(("answer", ix));
    r.until("answered", |v| v.session().talk.phase == Phase::Idle);
    let told = said(&r.items());
    assert!(told.contains("[Image 1: ") && told.contains("like this") && told.contains("(1) drawn on [Image 1], ") && told.contains(": lower"), "{told}");
    let path = told.split_once("[Image 1: ").and_then(|(_, w)| w.split(']').next()).map(PathBuf::from).unwrap();
    assert_ne!(std::fs::read(path).unwrap(), a_screenshot().bytes, "with what was drawn on it");
}

fn a_message_waits_for_the_question() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.turn("question");
    let ix = last_ask(&r.items());
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.focus_input(w, cx)));
    r.write("meanwhile");
    r.press("enter");
    assert_eq!(r.view.read_with(&r.cx, |v, _| v.queued()), ["meanwhile"], "held back, not a No");
    assert_eq!(r.phase(), Phase::Waiting, "the question is still open");
    assert!(shown(&mut r, ("queued-row", 0usize)) && shown(&mut r, "pinned"));
    r.shot("a message queued under an open question");
    // Taken back: it goes back in the box.
    r.click(("unqueue", 0usize));
    assert!(r.view.read_with(&r.cx, |v, _| v.queued()).is_empty());
    assert_eq!(input(&mut r), "meanwhile");
    r.on(|w, cx| view.update(cx, |v, cx| v.focus_input(w, cx)));
    r.press("enter");
    assert_eq!(r.view.read_with(&r.cx, |v, _| v.queued()), ["meanwhile"]);
    r.click(SharedString::from(format!("choice-{ix}-0-0")));
    r.click(("answer", ix));
    r.until("the answer, then the message", |v| {
        v.session().talk.phase == Phase::Idle && v.queued().is_empty() && said(&v.session().talk.items).ends_with("meanwhile")
    });
    let items = r.items();
    assert!(items.iter().any(|i| matches!(i, Item::Ask(a) if a.answered.as_deref() == Some("Red"))), "the answer was the choice");
}

fn the_clock_runs_from_the_send() {
    let mut past = Conversation::new(Mode::Plan);
    past.say("before", 0);
    past.phase = Phase::Off;
    let mut r = rig(std::env::temp_dir(), stand_in(), past, true);
    r.settle();
    let view = r.view.clone();
    // Sent to a sleeping session: the clock is there before Claude has said a word.
    let alive = r.cx.update_window(r.window, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.say("slow", &[], w, cx);
            v.liveness()
        })
    });
    assert!(alive.unwrap().is_some_and(|l| l.ends_with("0s")), "a clock from the send");
    r.until("reading", |v| v.liveness().is_some_and(|l| l.starts_with("Reading")));
    r.shot("working, the clock by Send");
    r.until("done", |v| v.session().talk.phase == Phase::Idle);
    // Moved here while Claude is at it: the clock is there from the start.
    let mut past = Conversation::new(Mode::Plan);
    past.say("at work elsewhere", 0);
    let r = rig(std::env::temp_dir(), stand_in(), past, true);
    assert!(r.view.read_with(&r.cx, |v, _| v.liveness()).is_some(), "a session moved here at work");
}

/// The files panel starts closed: opened, as ⌘F does.
fn show_files(r: &mut Rig) {
    // The side panel starts closed: the icon on the right of the bar opens it, as ⌘F does.
    if !r.view.read_with(&r.cx, |v, _| v.files_shown()) {
        r.click("sidebar");
    }
    assert!(r.view.read_with(&r.cx, |v, _| v.files_shown()), "the side panel opened");
    // It opens on Context, always.
    r.click("panel-files");
}

/// A k0 that answers where story 42 sits, that it has no plan, and how the week is going; it says
/// how often it was asked the first.
fn whereabouts_k0() -> (u16, Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{BufRead as _, BufReader, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
            }
            let body = if first.contains("/api/backlog/story/42/whereabouts") {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                serde_json::json!({
                    "story": { "id": 42, "key": "K42", "title": "Trial", "state": "Working", "project_path": "/tmp/k0-road" },
                    "repo_name": "k0-road",
                    "epic": { "id": 3, "key": "K3", "title": "Rust-Port", "why": "", "progress": { "done": 1, "total": 4 } },
                    "before": [{ "id": 40, "key": "K40", "title": "Engine", "state": "Done", "project_path": "/tmp/k0-road" }],
                    "after": [{ "id": 44, "key": "K44", "title": "Window", "state": "Planned", "project_path": "/tmp/k0-road" },
                              { "id": 50, "key": "K50", "title": "Checkout", "state": "Working", "project_path": "/tmp/shop", "repo_name": "shop" }],
                    "handovers": {
                        "from": { "id": 50, "key": "K50", "title": "Checkout", "state": "Working", "project_path": "/tmp/shop", "repo_name": "shop" },
                        "to": [{ "id": 51, "key": "K51", "title": "Rate-Limits-Migration", "state": "Backlog", "project_path": "/tmp/shop-api", "repo_name": "shop-api" }]
                    },
                    "out": [{ "label": "K3·D5", "text": "No web view inside the app.", "later_key": "K47" }]
                })
                .to_string()
            } else if first.contains("/api/backlog/story/42 ") {
                serde_json::json!({ "id": 42, "plan": "" }).to_string()
            } else if first.contains("/api/usage") {
                // A week two days and a half old, read every hour: 20% the first day, 5% the second.
                let now = k0_desk::week::now();
                let reset = now + 9 * 43_200;
                let start = reset - 7 * 86_400;
                let samples: Vec<_> = (0..60)
                    .map(|h| {
                        let week = if h < 24 { h as f64 * 20. / 23. } else { 20. + (h - 23) as f64 * 5. / 36. };
                        serde_json::json!({ "at": (start + h * 3600) * 1000, "week": week, "week_resets": reset })
                    })
                    .collect();
                serde_json::json!({ "limits": [{ "account": "a", "samples": samples }], "totals": {} }).to_string()
            } else {
                "{}".to_string()
            };
            let _ = write!(stream, "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        }
    });
    (port, asked)
}

fn where_it_sits() {
    // A session with no story has no Story tab.
    let mut plain = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Edits), true);
    show_files(&mut plain);
    assert!(plain.on(|w, cx| {
        w.render_frame(cx);
        w.try_find("panel-story").is_none() && w.try_find("panel-context").is_some()
    }), "Story is for a story");
    let (port, asked) = whereabouts_k0();
    unsafe { std::env::set_var("K0_PORT", port.to_string()) };
    let mut cx = app();
    let mut o = opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Edits), true, "K42-Trial");
    o.story = Some(42);
    let mut made = None;
    let window = cx
        .open_window(size(px(1440.), px(900.)), |window, cx| {
            let view = cx.new(|cx| SessionView::new(o, window, cx));
            made = Some(view.clone());
            cx.new(|cx| base::Root::new(view, window, cx))
        })
        .unwrap();
    let mut r = Rig { cx, window: window.into(), view: made.unwrap(), shots: 0 };
    r.cx.simulate_window_scale_factor_change(r.window, 2.);
    show_files(&mut r);
    r.click("panel-story");
    let end = Instant::now() + Duration::from_secs(10);
    while !r.on(|w, cx| {
        w.render_frame(cx);
        w.try_find(("where-before", 0usize)).is_some()
    }) {
        assert!(Instant::now() < end, "where it sits was never shown");
        r.settle();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(asked.load(std::sync::atomic::Ordering::SeqCst) >= 1);
    assert!(r.on(|w, _| w.try_find(("where-after", 0usize)).is_some() && w.try_find("open-roadmap").is_some()));
    // Who handed it over and what it handed over, said once: not again among what comes after.
    assert!(shown(&mut r, ("where-handed-by", 0usize)) && shown(&mut r, ("where-handed-to", 0usize)));
    assert!(!shown(&mut r, ("where-after", 1usize)), "K50 is at the top already");
    // The epic is named as a story is; what the board does not have has nowhere to go.
    let epic = r.on(|w, _| w.find(("where-epic", 0usize)).label().map(|l| l.to_string()));
    assert_eq!(epic.as_deref(), Some("K3-Rust-Port, 1 of 4 done"));
    assert!(!shown(&mut r, ("where-later", 0usize)));
    r.shot("where it sits");
    r.click("panel-files");
    assert!(r.on(|w, cx| {
        w.render_frame(cx);
        w.try_find(("where-before", 0usize)).is_none()
    }), "Files is in front again");
}

/// From a story to the one it handed over and back, a click each way, the Story tab in front on
/// both; one that is done opens on the board, in sight.
fn a_handover_is_a_click_away() {
    let root = std::env::temp_dir().join(format!("k0-desk-handover-{}", std::process::id()));
    let k0 = old_k0(&root);
    unsafe { std::env::set_var("K0_PORT", k0.port.to_string()) };
    let on = |story: i64, name: &str| {
        let mut o = opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), true, name);
        o.launch.session_id = format!("s-handover-{story}");
        o.story = Some(story);
        o
    };
    let mut r = desk_rig(vec![on(5, "K17-Menubar-Modes"), on(6, "K18-Search-Everything")]);
    let end = |id: i64, key: &str, title: &str, state: &str| {
        serde_json::json!({ "id": id, "key": key, "title": title, "state": state, "project_path": "/tmp/elsewhere", "repo_name": "elsewhere" })
    };
    let sits = |from: serde_json::Value, to: serde_json::Value| {
        serde_json::json!({ "story": { "project_path": "/tmp/here" }, "epic": null, "before": [], "after": [], "out": [], "handovers": { "from": from, "to": to } })
    };
    {
        let mut board: serde_json::Value = serde_json::from_str(BOARD_FIXTURE).unwrap();
        for s in board["stories"].as_array_mut().unwrap() {
            if let Some(id @ (5 | 6)) = s["id"].as_i64() {
                s["session_id"] = format!("s-handover-{id}").into();
                s["session_alive"] = 1.into();
            }
        }
        let mut pages = k0.pages.lock().unwrap();
        pages.insert("board".into(), board);
        let to = serde_json::json!([end(6, "K18", "Search-Everything", "Discussed"), end(8, "K20", "Old-Experiment", "Done")]);
        pages.insert("backlog/story/5/whereabouts".into(), sits(serde_json::Value::Null, to));
        pages.insert("backlog/story/6/whereabouts".into(), sits(end(5, "K17", "Menubar-Modes", "Backlog"), serde_json::json!([])));
    }
    let d = desk_of(&mut r);
    wait_for(&mut r, "the board with both sessions", |r| {
        r.cx.update(|cx| d.read(cx).board_view().read(cx).board().is_some_and(|b| [5, 6].iter().all(|id| b.story(*id).is_some_and(|s| s.session_id.is_some()))))
    });
    let tab = |r: &mut Rig, story: i64| r.cx.update(|cx| d.read(cx).sessions().iter().find(|s| s.read(cx).story() == Some(story)).cloned()).unwrap();
    let (sender, receiver) = (tab(&mut r, 5), tab(&mut r, 6));
    let there = |r: &mut Rig, view: &Entity<SessionView>| {
        let tab = r.cx.update(|cx| (view.read(cx).files_shown(), view.read(cx).panel_tab()));
        assert_eq!((page(r), tab), (Page::Session(view.entity_id()), (true, k0_desk::whereabouts::PanelTab::Story)));
    };
    r.on(|_, cx| d.update(cx, |d, cx| d.show(Page::Session(sender.entity_id()), cx)));
    r.view = sender.clone();
    show_files(&mut r);
    r.click("panel-story");
    wait_for(&mut r, "what it handed over", |r| shown(r, ("where-handed-to", 1usize)));
    r.shot("a handover, from who sent it");
    r.click(("where-handed-to", 0usize));
    there(&mut r, &receiver);
    wait_for(&mut r, "who handed it over", |r| shown(r, ("where-handed-by", 0usize)));
    r.shot("a handover, from who got it");
    r.click(("where-handed-by", 0usize));
    there(&mut r, &sender);
    // Gone to by its tab, a session keeps the tab of the panel it had.
    r.on(|_, cx| receiver.update(cx, |v, cx| v.show_panel_tab(k0_desk::whereabouts::PanelTab::Context, cx)));
    r.on(|_, cx| d.update(cx, |d, cx| d.show(Page::Session(receiver.entity_id()), cx)));
    assert_eq!(r.cx.update(|cx| receiver.read(cx).panel_tab()), k0_desk::whereabouts::PanelTab::Context);
    r.on(|_, cx| d.update(cx, |d, cx| d.show(Page::Session(sender.entity_id()), cx)));
    wait_for(&mut r, "what it handed over, again", |r| shown(r, ("where-handed-to", 1usize)));
    r.click(("where-handed-to", 1usize));
    assert_eq!(page(&mut r), Page::Board, "a story that is done is looked at on the board");
    r.shot("a handover that is done");
    let _ = std::fs::remove_dir_all(root);
}

/// A conductor and the sessions it drives: one tab, and a row under its bar to go from one to another.
fn linked_sessions_under_their_root() {
    let on = |story: i64, name: &str| {
        let mut o = opening(std::env::temp_dir(), None, Conversation::new(Mode::Plan), false, name);
        o.story = Some(story);
        o
    };
    let mut r = desk_rig(vec![on(901, "K901-Ultrawork-Trial"), on(902, "K902-Engine-Tests"), on(903, "K903-Sign-Helper"), on(904, "K904-Elsewhere")]);
    let d = desk_of(&mut r);
    assert_eq!(tab_titles(&mut r).len(), 4, "no arrows, a tab each");
    // The conductor waits on what it drives, and K904 waits on K903 too: K903 is under both.
    r.cx.update(|cx| cx.set_global(desk::Arrows([(901, vec![902, 903]), (904, vec![903])].into())));
    r.settle();
    // The window reads the arrows again as it draws.
    shown(&mut r, "session");
    let mut titles = tab_titles(&mut r);
    titles.sort();
    assert_eq!(titles, vec!["K901-Ultrawork-Trial".to_string(), "K904-Elsewhere".to_string()], "only the roots have a tab");
    let conductor = session_named(&mut r, "K901-Ultrawork-Trial");
    r.on(|w, cx| d.update(cx, |d, cx| d.go_to(conductor.entity_id(), w, cx)));
    r.view = conductor.clone();
    assert!(shown(&mut r, "linked-row"), "the row under the conductor's bar");
    r.shot("linked sessions under their root");
    // A click on one of the row: it comes in front, and the conductor's tab stays the one in front.
    r.click(("linked", 1usize));
    r.settle();
    let tests = session_named(&mut r, "K902-Engine-Tests");
    assert_eq!(page(&mut r), Page::Session(tests.entity_id()));
    assert_eq!(r.cx.update(|cx| d.read(cx).front_root()), Some(conductor.entity_id()));
    r.view = tests.clone();
    assert!(shown(&mut r, "linked-row"), "the row stays in sight");
    r.shot("a linked session in front");
    // The one under two roots is in both rows.
    let other = session_named(&mut r, "K904-Elsewhere");
    r.on(|w, cx| d.update(cx, |d, cx| d.go_to(other.entity_id(), w, cx)));
    r.view = other.clone();
    assert!(shown(&mut r, ("linked", 1usize)), "K903 under K904 too");
    // The root closed, its sessions have their tabs again.
    r.cx.update(|cx| cx.set_global(desk::Arrows(Default::default())));
    r.settle();
    shown(&mut r, "session");
    assert_eq!(tab_titles(&mut r).len(), 4);
}

/// One colour for a story: its note's, on its tab, in Story, in a message, in ⌘K and under an `@`.
fn one_colour_for_a_story() {
    use k0_desk::look;
    let root = std::env::temp_dir().join(format!("k0-desk-colours-{}", std::process::id()));
    let k0 = old_k0(&root);
    unsafe { std::env::set_var("K0_PORT", k0.port.to_string()) };
    // The story, how the board has it, and what its colour has to say.
    let all = [
        (1, "ASK", "Working", "ASK"), (2, "PLANNED", "Planned", "PLANNED"), (5, "IDLE", "Working", "IDLE"), (4, "WORKING", "Working", "WORKING"),
        (6, "PLANNING", "Working", "PLANNING"), (13, "BACKLOG", "Backlog", "BACKLOG"), (14, "BACKLOG", "Postponed", "POSTPONED"),
        (15, "BACKLOG", "Discarded", "DISCARDED"), (8, "COMPLETED", "Done", "COMPLETED"), (12, "IDLE", "Working", "STOPPED"),
    ];
    let mut board: serde_json::Value = serde_json::from_str(BOARD_FIXTURE).unwrap();
    let mut rows = Vec::new();
    for s in board["stories"].as_array_mut().unwrap() {
        let Some((id, status, state, _)) = all.iter().find(|(id, ..)| s["id"] == *id) else { continue };
        (s["status"], s["state"]) = ((*status).into(), (*state).into());
        if *id == 5 {
            (s["session_id"], s["session_alive"]) = ("s-colours-5".into(), 0.into());
        }
        rows.push(serde_json::json!({ "id": id, "key": s["key"], "title": s["title"], "state": state, "project_path": "/tmp/here" }));
    }
    // One the board has never heard of: its state says it.
    rows.push(serde_json::json!({ "id": 999, "key": "K999", "title": "Far-Away", "state": "Discarded", "project_path": "/tmp/far", "repo_name": "far" }));
    let keys = rows.iter().map(|s| s["key"].as_str().unwrap().to_string()).collect::<Vec<_>>().join(", ");
    {
        let mut pages = k0.pages.lock().unwrap();
        pages.insert("board".into(), board);
        pages.insert("backlog/story/5/whereabouts".into(), serde_json::json!({ "story": { "project_path": "/tmp/here" }, "epic": null, "before": rows, "after": [], "out": [] }));
    }
    let mut past = Conversation::new(Mode::Ask);
    past.items.push(Item::Claude { live: false, text: format!("All of them: {keys}.") });
    past.phase = Phase::Off;
    let mut o = opening(std::env::temp_dir(), stand_in(), past, true, "K17-Menubar-Modes");
    o.launch.session_id = "s-colours-5".into();
    o.story = Some(5);
    let mut fell = Conversation::new(Mode::Ask);
    (fell.phase, fell.stopped) = (Phase::Off, true);
    let mut stopped = opening(std::env::temp_dir(), stand_in(), fell, true, "K2-Refund-Flow");
    stopped.story = Some(12);
    let mut r = desk_rig(vec![o, stopped]);
    let d = desk_of(&mut r);
    wait_for(&mut r, "the stories' colours", |r| r.cx.update(|cx| desk::story_status(12, "", cx) == "STOPPED" && desk::story_status(1, "", cx) == "ASK"));
    let asleep = session_named(&mut r, "K17-Menubar-Modes");
    r.on(|_, cx| d.update(cx, |d, cx| d.show(Page::Session(asleep.entity_id()), cx)));
    r.view = asleep.clone();
    for dark in [false, true] {
        r.cx.update(|cx| {
            k0_desk::settings::change(cx, |s| s.theme = if dark { k0_desk::settings::ThemeChoice::Dark } else { k0_desk::settings::ThemeChoice::Light });
            look::apply(cx);
        });
        r.settle();
        r.cx.update(|cx| {
            let note = |id: i64| d.read(cx).board_view().read(cx).board().unwrap().story(id).unwrap().clone();
            for (id, _, _, says) in all {
                let s = note(id);
                assert_eq!((s.shown(), desk::story_status(id, "", cx)), (says, says), "{} on its note and where it is named", s.key);
                let (colour, ring) = look::written_dot(says, cx);
                let named = desk::story_name(&s.key, cx).unwrap();
                assert_eq!((named.status, named.colour, named.ring), (says, colour, ring), "{} in a message", s.key);
                assert_eq!(ring, dark && says == "DISCARDED", "black on dark paper is an edge");
            }
            assert_eq!(desk::story_status(999, "Discarded", cx), "DISCARDED");
            // Its tab, asleep: the yellow of its note, and its name still says it sleeps.
            let yellow = k0_desk::desk::TabLook::Front(Some(look::colour("IDLE", cx)));
            assert!(d.read(cx).tab_looks(cx).contains(&("K17-Menubar-Modes".to_string(), yellow)));
            assert_eq!(look::Stand::of(&asleep.read(cx).session().talk), look::Stand::Off);
            let near = k0_desk::peers::all(d.entity_id(), "", cx);
            for (id, _, _, says) in all {
                if let Some(n) = near.iter().find(|n| n.peer.story == Some(id)) {
                    assert_eq!(n.status, says, "{} under an @", n.peer.name);
                }
            }
        });
        show_files(&mut r);
        r.click("panel-story");
        wait_for(&mut r, "every story", |r| shown(r, ("where-before", 10usize)));
        if dark {
            r.shot("every colour a story can have, in the dark");
        } else {
            r.shot("every colour a story can have");
        }
    }
    let said = r.cx.update(|cx| k0_desk::session_view::linkified(&keys, &std::env::temp_dir(), &[], cx));
    assert!(said.contains("[K17-Menubar-Modes ●](<k0:story/K17?IDLE#"), "{said}");
    r.cx.update(|cx| k0_desk::settings::change(cx, |s| s.theme = k0_desk::settings::ThemeChoice::Light));
    let _ = std::fs::remove_dir_all(root);
}

/// An epic is named as a story is, in Story and in a message, with the colour it has on the board; a
/// click opens its panel there, and ⌘⌥← comes back.
fn an_epic_is_named_like_a_story() {
    use k0_desk::look;
    let root = std::env::temp_dir().join(format!("k0-desk-epic-{}", std::process::id()));
    let k0 = old_k0(&root);
    unsafe { std::env::set_var("K0_PORT", k0.port.to_string()) };
    let mut board: serde_json::Value = serde_json::from_str(BOARD_FIXTURE).unwrap();
    (board["epics"][0]["key"], board["epics"][0]["title"]) = ("K90".into(), "Sellers-Live-And-Their-Script".into());
    {
        let mut pages = k0.pages.lock().unwrap();
        pages.insert("board".into(), board);
        pages.insert(
            "backlog/story/5/whereabouts".into(),
            serde_json::json!({ "story": { "project_path": "/tmp/here" }, "before": [], "after": [],
                "epic": { "id": 1, "key": "K90", "title": "Sellers-Live-And-Their-Script", "progress": { "done": 3, "total": 15 } },
                "out": [{ "label": "K90·D1", "text": "Not on the phone.", "later_key": "K8" }] }),
        );
    }
    let mut past = Conversation::new(Mode::Ask);
    past.items.push(Item::Claude { live: false, text: "It is part of K90, after K8.".into() });
    past.phase = Phase::Idle;
    let mut o = opening(std::env::temp_dir(), stand_in(), past, true, "K17-Menubar-Modes");
    o.story = Some(5);
    let mut r = desk_rig(vec![o]);
    let d = desk_of(&mut r);
    wait_for(&mut r, "the epic's name", |r| r.cx.update(|cx| desk::story_name("K90", cx).is_some()));
    let session = Page::Session(r.view.entity_id());
    r.on(|_, cx| d.update(cx, |d, cx| d.show(session, cx)));
    for dark in [true, false] {
        r.cx.update(|cx| {
            k0_desk::settings::change(cx, |s| s.theme = if dark { k0_desk::settings::ThemeChoice::Dark } else { k0_desk::settings::ThemeChoice::Light });
            look::apply(cx);
            let named = desk::story_name("K90", cx).unwrap();
            assert_eq!((named.name.as_str(), named.status, named.id), ("K90-Sellers-Live-And-Their-Script", "EPIC", 0));
            assert_eq!(named.colour, look::hex(look::epic("K90", cx)), "its colour on the board, dark: {dark}");
        });
    }
    assert!(drawn(&mut r, 0).contains("[K90-Sellers-Live-And-Their-Script ●](<k0:story/K90?EPIC#"), "{}", drawn(&mut r, 0));
    show_files(&mut r);
    r.click("panel-story");
    wait_for(&mut r, "the epic", |r| shown(r, ("where-epic", 0usize)));
    assert!(shown(&mut r, ("where-later", 0usize)), "what was left for later is a story to go to");
    r.shot("an epic named like a story");
    r.click(("where-epic", 0usize));
    assert_eq!(page(&mut r), Page::Board);
    wait_for(&mut r, "its panel", |r| shown(r, "panel-close"));
    r.press("cmd-alt-left");
    assert_eq!(page(&mut r), session, "and back");
    let _ = std::fs::remove_dir_all(root);
}

/// ⌘⌥← and ⌘⌥→, as a browser's back and forward: the board and the pages are places too.
fn back_and_forward() {
    let one = |name: &str| opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), true, name);
    let mut r = desk_rig(vec![one("K1-First"), one("K2-Second"), one("K3-Third")]);
    let d = desk_of(&mut r);
    let [first, second, third] = ["K1-First", "K2-Second", "K3-Third"].map(|n| Page::Session(session_named(&mut r, n).entity_id()));
    let go = |r: &mut Rig, to: Page| r.on(|_, cx| d.update(cx, |d, cx| d.show(to, cx)));
    for to in [Page::Board, first, second] {
        go(&mut r, to);
    }
    r.press("cmd-,");
    assert_eq!(page(&mut r), Page::Settings);
    for (key, at) in [("left", second), ("left", first), ("left", Page::Board), ("right", first), ("right", second), ("right", Page::Settings), ("right", Page::Settings)] {
        r.press(&format!("cmd-alt-{key}"));
        assert_eq!(page(&mut r), at, "{key}");
    }
    // Somewhere else after going back: what was ahead is left behind.
    r.press("cmd-alt-left");
    r.press("cmd-alt-left");
    assert_eq!(page(&mut r), first);
    go(&mut r, third);
    r.press("cmd-alt-right");
    assert_eq!(page(&mut r), third, "nothing ahead any more");
    // A page comes back too, and the one gone to again and again is one place.
    r.on(|_, cx| d.update(cx, |d, cx| d.open_page(k0_desk::pages::Kind::Usage, cx)));
    go(&mut r, second);
    go(&mut r, second);
    r.press("cmd-alt-left");
    assert_eq!(page(&mut r), Page::Other);
    r.press("cmd-alt-left");
    assert_eq!(page(&mut r), third);
    // Closed, a tab is no place to go back to.
    r.press("cmd-alt-left");
    assert_eq!(page(&mut r), first);
    r.press("cmd-alt-right");
    r.press("cmd-alt-right");
    r.click("tab-page-close");
    assert_eq!(page(&mut r), Page::Board);
    r.press("cmd-alt-left");
    assert_eq!(page(&mut r), third, "the page is gone, the session before it is not");
}

/// Context in front, the next step beside Mode whatever the story's state, and no figures left
/// anywhere else.
fn context_and_the_next_step() {
    let (port, _) = whereabouts_k0();
    unsafe { std::env::set_var("K0_PORT", port.to_string()) };
    let mut past = Conversation::new(Mode::Edits);
    past.phase = Phase::Idle;
    past.model = "claude-opus-5-5".into();
    past.context_used = Some(330_000);
    past.context_window = Some(1_000_000);
    for (id, subject, state) in [("1", "Read the story", TaskState::Done), ("2", "Write the panel", TaskState::Doing), ("3", "Try it in k0 Dev", TaskState::Todo)] {
        past.tasks.push(TaskItem { id: id.into(), subject: subject.into(), doing: String::new(), state });
    }
    let mut cx = app();
    let story = |state: &str| {
        let one = k0_engine::links::StoryRef { name: "K42-Trial".into(), state: state.into(), id: 42, ..Default::default() };
        desk::StoryNames([("K42".to_string(), one)].into())
    };
    cx.update(|cx| cx.set_global(story("Working")));
    let mut o = opening(std::env::temp_dir(), stand_in(), past, true, "K42-Trial");
    o.story = Some(42);
    o.attached = true;
    let mut made = None;
    let window = cx
        .open_window(size(px(1440.), px(900.)), |window, cx| {
            let view = cx.new(|cx| SessionView::new(o, window, cx));
            made = Some(view.clone());
            cx.new(|cx| base::Root::new(view, window, cx))
        })
        .unwrap();
    let mut r = Rig { cx, window: window.into(), view: made.unwrap(), shots: 0 };
    r.cx.simulate_window_scale_factor_change(r.window, 2.);
    if !r.view.read_with(&r.cx, |v, _| v.files_shown()) {
        r.click("sidebar");
    }
    wait_for(&mut r, "the week", |r| shown(r, "week"));
    for ix in 0..7usize {
        assert!(shown(&mut r, ("week-day", ix)), "seven days");
    }
    assert!(!shown(&mut r, ("week-day", 7usize)));
    assert!(shown(&mut r, "context") && shown(&mut r, ("task", 2usize)));
    r.shot("context");
    let on_the_right = r.on(|w, cx| {
        w.render_frame(cx);
        w.find("context").bounds().origin.x > w.find("composer-box").bounds().right()
    });
    assert!(on_the_right, "in the panel, not in the bar");
    // As narrow as it goes, seven days still fit.
    let edge = r.on(|w, cx| {
        w.render_frame(cx);
        w.find("files-edge").bounds().center()
    });
    r.on(|w, cx| w.drag(edge, edge + point(px(400.), px(0.)), cx));
    r.shot("context, narrow");
    // Where it compacts, under the figure, and what it can be set to.
    let sized = |r: &mut Rig, window, compacts| {
        let view = r.view.clone();
        r.cx.update(|cx| view.update(cx, |v, cx| v.sized(window, compacts, cx)));
    };
    use k0_engine::conversation::Compacts;
    sized(&mut r, Some(500_000), Some(Compacts::Chosen));
    r.click("compacts");
    for ix in 0..4usize {
        assert!(shown(&mut r, ("compact-option", ix)));
    }
    r.shot("where it compacts");
    r.click("compacts");
    assert!(!shown(&mut r, ("compact-option", 0usize)));
    // Not known: the tokens alone, and no line to change.
    sized(&mut r, None, None);
    assert!(shown(&mut r, "context") && !shown(&mut r, "compacts"));
    r.shot("context, size not known");

    // Being worked on, and still there: Plan, until there is a plan.
    let next = |r: &mut Rig| r.cx.update(|cx| r.view.read(cx).next_step(cx).map(|s| s.name));
    assert_eq!(next(&mut r), Some("Plan"));
    let order = r.on(|w, cx| {
        w.render_frame(cx);
        let x = |id: &'static str| f32::from(w.find(id).bounds().origin.x);
        x("mode") < x("next") && x("next") < x("next-list") && x("next-list") < x("effort")
    });
    assert!(order, "Mode, then the next step, then Effort");
    let (step, list) = r.on(|w, _| (w.find("next").bounds(), w.find("next-list").bounds()));
    assert_eq!(step.right(), list.left(), "one button in two parts, no gap");
    r.click("next-list");
    for ix in 0..4usize {
        assert!(shown(&mut r, ("step", ix)));
    }
    r.shot("the steps in order");
    r.click(("step", 0usize));
    assert_eq!(r.view.read_with(&r.cx, |v, _| v.menu()), None, "picked, and the list is gone");
    r.until("discuss", |v| v.session().talk.phase == Phase::Idle && !v.session().talk.items.is_empty());
    assert!(matches!(&r.items()[0], Item::You { text, .. } if text == "/k0-discuss K42"), "{:?}", r.items());
    r.click("next");
    r.until("plan", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() >= 4);
    assert!(r.items().iter().any(|i| matches!(i, Item::You { text, .. } if text == "/k0-plan K42")));
    r.cx.update(|cx| cx.set_global(story("Done")));
    assert_eq!(next(&mut r), None, "a closed story has no next step");
    assert!(!shown(&mut r, "next"));

    // A command clicked: a space after it, and no list over the box.
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.command_clicked("/k0-work", false, w, cx)));
    assert_eq!(input(&mut r), "/k0-work ");
    assert!(!listed(&mut r));
    // Another after it, and what was there stays.
    r.on(|w, cx| view.update(cx, |v, cx| v.command_clicked("/k0-verify K42", false, w, cx)));
    assert_eq!(input(&mut r), "/k0-work /k0-verify K42 ");
    assert!(!listed(&mut r));
    r.shot("two commands clicked");

    // What a button sends is one message with what the box said, and the box is empty after.
    r.cx.update(|cx| cx.set_global(story("Working")));
    let yours = |r: &mut Rig| -> Vec<String> {
        r.items().iter().filter_map(|i| if let Item::You { text, .. } = i { Some(text.clone()) } else { None }).collect()
    };
    let pressed = |r: &mut Rig, before: &str, id: &'static str, sent: &str| {
        let had = yours(r).len();
        r.on(|w, cx| view.update(cx, |v, cx| v.clear_input(w, cx)));
        if !before.is_empty() {
            r.on(|w, cx| view.update(cx, |v, cx| v.ordered(before, "", w, cx)));
        }
        r.click(id);
        assert_eq!(input(r), "", "{id}: nothing is left behind");
        r.until("sent", |v| v.session().talk.phase == Phase::Idle);
        let all = yours(r);
        assert_eq!(all[had..], [sent.to_string()], "{id}: one message, with all of it");
        let ix = r.items().iter().rposition(|i| matches!(i, Item::You { .. })).unwrap();
        assert!(shown(r, ("you-action", ix)), "{id}: what was sent is in sight");
    };
    pressed(&mut r, "", "verify", "/k0-verify K42");
    pressed(&mut r, "", "done", "/k0-done K42");
    pressed(&mut r, "It works.\nAll of it.", "done", "It works.\nAll of it. /k0-done K42");
    r.shot("a button, with what was written");
    pressed(&mut r, "/k0-verify K42 ", "verify", "/k0-verify K42");
    pressed(&mut r, "only the first page", "next", "only the first page /k0-plan K42");
}

/// A story's UAT, on a server of its own: opened half the width at the first step left, ticked,
/// changed by Claude under the eyes of who reads it, and quoted in the box.
fn the_uat_beside_the_conversation() {
    use serde_json::{Value, json};
    let base = std::env::temp_dir().join(format!("k0-desk-uat-{}", std::process::id()));
    let repo = base.join("home/shop");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    let server = k0_server::start_with(k0_server::Config::scratch(&base), k0_server::services::run::Fake::new()).unwrap();
    unsafe { std::env::set_var("K0_PORT", server.port().to_string()) };
    let port = server.port();
    let ask = move |method: &str, path: &str, body: Value| -> Value {
        k0_board_view::api::Client { port }.call(method, path, Some(&body)).unwrap_or_else(|e| panic!("{method} {path}: {}", e.said))
    };
    let story = ask("POST", "/api/backlog/story", json!({ "project_path": repo, "title": "Trial" }));
    let id = story["id"].as_i64().unwrap();
    let key = story["key"].as_str().unwrap().to_string();
    let url = format!("/api/backlog/story/{id}/uat");

    let mut cx = app();
    let one = k0_engine::links::StoryRef { name: format!("{key}-Trial"), state: "Working".into(), id, ..Default::default() };
    cx.update(|cx| cx.set_global(desk::StoryNames([(key.clone(), one)].into())));
    let mut past = Conversation::new(Mode::Edits);
    past.say("Build the shop.", 0);
    past.items.push(Item::Claude { live: false, text: "Built. There is a UAT ready, when you want it.".into() });
    past.phase = Phase::Idle;
    let mut o = opening(repo.clone(), stand_in(), past, true, "K1-Trial");
    o.story = Some(id);
    o.attached = true;
    let mut made = None;
    let window = cx
        .open_window(size(px(1440.), px(900.)), |window, cx| {
            let view = cx.new(|cx| SessionView::new(o, window, cx));
            made = Some(view.clone());
            cx.new(|cx| base::Root::new(view, window, cx))
        })
        .unwrap();
    let mut r = Rig { cx, window: window.into(), view: made.unwrap(), shots: 0 };
    r.cx.simulate_window_scale_factor_change(r.window, 2.);
    let next = |r: &mut Rig| r.cx.update(|cx| r.view.read(cx).next_step(cx).map(|s| s.name));
    assert_eq!(next(&mut r), Some("Plan"), "no UAT, nothing about one");
    let open = |r: &mut Rig| {
        let view = r.view.clone();
        r.on(|w, cx| view.update(cx, |v, cx| v.open_uat(w, cx)));
    };
    open(&mut r);
    wait_for(&mut r, "that there is none", |r| shown(r, "uat-none"));

    // Claude writes it: it comes up by itself.
    let looks: Vec<Value> = (1..=14).map(|i| json!({ "action": format!("Open page {i} of `localhost:8084/shop`"), "expect": format!("The things on page {i}"), "actor": "Anna" })).collect();
    let whole = json!({ "title": "The shop, before it opens", "intro": "Two people: **Anna** buys, **Bruno** runs the shop.", "state": "ready",
        "risks": "It writes on the test shop only: nobody else sees it.", "restore": "Empty the cart.", "parts": [
            { "title": "Who are you", "steps": [{ "action": "Open the shop", "expect": "It asks who you are", "actor": "Anna" }, { "action": "Sign in", "expect": "Your name, at the top", "actor": "Anna" }] },
            { "title": "Looking around", "about": "Nothing is bought here.", "steps": looks },
            { "title": "Buying", "steps": [{ "action": "Press **Buy**", "expect": "A receipt", "actor": "Anna", "touches": "test" }, { "action": "See the order come in", "expect": "One order, paid", "actor": "Bruno" }] }] });
    let made = ask("POST", &url, whole);
    let step = |part: usize, n: usize| made["parts"][part]["steps"][n]["id"].as_i64().unwrap();
    let (first, second) = (step(0, 0) as usize, step(0, 1) as usize);
    let part = |i: usize| made["parts"][i]["id"].as_i64().unwrap() as usize;
    wait_for(&mut r, "the steps", |r| shown(r, ("uat-tick", first)));
    let half = r.on(|w, cx| {
        w.render_frame(cx);
        let (uat, talk) = (w.find("uat").bounds(), w.find("composer-box").bounds());
        uat.origin.x >= talk.right() && f32::from(uat.size.width) > 400.
    });
    assert!(half, "beside the conversation");
    assert_eq!(next(&mut r), Some("UAT"), "ready: it is the next step");
    r.shot("a uat beside");
    let now = |r: &mut Rig| -> Value {
        let uat = r.view.read_with(&r.cx, |v, _| v.uat().cloned()).expect("the UAT is open");
        uat.read_with(&r.cx, |u, _| u.uat().cloned().unwrap_or_default())
    };

    // Ticked by hand: written down as yours; the part over is closed, and can be opened.
    r.click(("uat-tick", first));
    r.click(("uat-tick", second));
    wait_for(&mut r, "the first part over", |r| now(r)["parts"][0]["done"] == true);
    assert_eq!((now(&mut r)["parts"][0]["steps"][0]["by"].as_str(), now(&mut r)["counts"]["next"].as_str()), (Some("user"), Some("2.1")));
    assert!(!shown(&mut r, ("uat-tick", first)), "closed");
    r.click(("uat-part", part(0)));
    assert!(shown(&mut r, ("uat-tick", first)), "and opened again");
    r.click(("uat-part", part(0)));

    // The number quotes the step, and sends nothing.
    let third = step(1, 0) as usize;
    r.click(("uat-number", third));
    assert_eq!(input(&mut r), "> 2.1 Open page 1 of `localhost:8084/shop`\n\n");
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.clear_input(w, cx)));

    // The risks, accepted here.
    r.click("uat-accept");
    wait_for(&mut r, "the risks accepted", |r| now(r)["risks_accepted_at"].is_number());
    assert!(!shown(&mut r, "uat-accept"));

    // Scrolled down to where Claude is; what it writes meanwhile moves nothing.
    for n in 0..12 {
        ask("PATCH", &format!("/api/backlog/uat/step/{}", step(1, n)), json!({ "state": "pass", "note": "There." }));
    }
    ask("PATCH", &format!("/api/backlog/uat/step/{}", step(1, 12)), json!({ "state": "doing" }));
    wait_for(&mut r, "Claude at 2.13", |r| now(r)["counts"]["next"] == "2.13");
    r.click("uat-next");
    let scrolled = |r: &mut Rig| {
        r.on(|w, cx| w.render_frame(cx));
        let uat = r.view.read_with(&r.cx, |v, _| v.uat().cloned()).unwrap();
        uat.read_with(&r.cx, |u, _| u.scrolled())
    };
    let there = scrolled(&mut r);
    assert!(there < -100., "gone down to it: {there}");
    r.shot("claude doing the uat");
    ask("PATCH", &format!("/api/backlog/uat/step/{}", step(1, 12)), json!({ "state": "blocked", "note": "It wants a code sent to your phone." }));
    wait_for(&mut r, "one for you", |r| now(r)["counts"]["blocked"] == 1);
    assert_eq!(scrolled(&mut r), there, "where one reads does not move");

    // Two pictures: small under their steps, and turned by hand, with what to look at in them.
    assert!(!shown(&mut r, "uat-pictures"), "nothing to look at yet");
    let folder = PathBuf::from(now(&mut r)["pictures"].as_str().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    for (n, shade) in [(0, 90u8), (1, 160)] {
        image::RgbaImage::from_pixel(600, 320, image::Rgba([shade, 140, 200, 255])).save(folder.join(format!("2.{}.png", n + 1))).unwrap();
        let look = json!({ "look": [{ "x": 60, "y": 60, "w": 200, "h": 40, "says": "The price" }, { "x": 60, "y": 200, "w": 120, "h": 40, "says": "The button" }] });
        if n == 0 {
            std::fs::write(folder.join("2.1.json"), look.to_string()).unwrap();
        }
        ask("PATCH", &format!("/api/backlog/uat/step/{}", step(1, n)), json!({ "state": "pass", "note": "There.", "shot": format!("2.{}.png", n + 1) }));
    }
    wait_for(&mut r, "the pictures", |r| shown(r, "uat-pictures"));
    assert_eq!(now(&mut r)["counts"]["pictures"], 2);
    let looking = |r: &mut Rig| {
        let uat = r.view.read_with(&r.cx, |v, _| v.uat().cloned()).unwrap();
        uat.read_with(&r.cx, |u, _| u.looking())
    };
    r.click("uat-pictures");
    assert_eq!(looking(&mut r), Some((1, 2)));
    let at = |r: &mut Rig, id: &'static str| r.on(|w, cx| {
        w.render_frame(cx);
        w.find(id).bounds().origin.x
    });
    assert!(at(&mut r, "show-back") < at(&mut r, "show-at") && at(&mut r, "show-at") < at(&mut r, "show-next"), "< 1/2 >");
    assert!(shown(&mut r, ("show-mark", 0usize)) && shown(&mut r, ("show-mark", 1usize)), "what to look at, in words");
    r.shot("the pictures of a uat, and where to look");
    for _ in 0..200 {
        r.settle();
    }
    assert_eq!(looking(&mut r), Some((1, 2)), "nothing turns by itself");
    let next_at = at(&mut r, "show-next");
    r.click("show-next");
    assert_eq!((looking(&mut r), at(&mut r, "show-next")), (Some((2, 2)), next_at), "and the arrow stays under the pointer");
    assert!(!shown(&mut r, ("show-mark", 0usize)), "no marks written, none drawn");
    r.press("right");
    assert_eq!(looking(&mut r), Some((2, 2)), "the last one is the last one");
    r.press("left");
    assert_eq!(looking(&mut r), Some((1, 2)));
    r.press("escape");
    assert_eq!(looking(&mut r), None, "back to the steps");

    // Closed and opened: where it was.
    r.click("uat-close");
    assert!(!shown(&mut r, "uat"));
    wait_for(&mut r, "the next step", |r| next(r) == Some("UAT"));
    if !r.view.read_with(&r.cx, |v, _| v.files_shown()) {
        r.click("sidebar");
    }
    r.click("panel-story");
    wait_for(&mut r, "the UAT under the story", |r| shown(r, "open-uat"));
    r.shot("a uat under its story");
    r.click("open-uat");
    assert!(shown(&mut r, "uat"));
    assert_eq!(scrolled(&mut r), there, "it opens where it was left");

    // Something does not work: written down, and quoted for you to say what.
    let last = step(1, 13) as usize;
    r.click(("uat-wrong", last));
    wait_for(&mut r, "it doesn't work", |r| now(r)["counts"]["failed"] == 1);
    assert!(input(&mut r).starts_with("> 2.14 Open page 14"), "{}", input(&mut r));
    r.on(|w, cx| view.update(cx, |v, cx| v.clear_input(w, cx)));

    // Claude is sent to it, with the story's key.
    r.click("uat-start");
    r.until("sent", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() >= 4);
    let sent = format!("/k0-uat {key}");
    assert!(r.items().iter().any(|i| matches!(i, Item::You { text, .. } if *text == sent)), "{:?}", r.items());
    server.shutdown();
    unsafe { std::env::set_var("K0_PORT", "1") };
    let _ = std::fs::remove_dir_all(base);
}

fn the_files_panel_is_dragged() {
    let mut past = Conversation::new(Mode::Edits);
    past.say("change it", 0);
    past.files.push(Touched { target: "/tmp/a/src/main.rs".into(), is_link: false, created: false });
    past.phase = Phase::Idle;
    let mut r = rig(std::env::temp_dir(), stand_in(), { let mut c = Conversation::new(Mode::Edits); c.say("change it", 0); c.files = past.files.clone(); c.phase = Phase::Idle; c }, true);
    show_files(&mut r);
    let before = r.view.read_with(&r.cx, |v, _| v.files_width());
    let edge = r.on(|w, cx| {
        w.render_frame(cx);
        w.find("files-edge").bounds()
    });
    let from = edge.center();
    r.on(|w, cx| w.drag(from, point(from.x - px(140.), from.y), cx));
    let after = r.view.read_with(&r.cx, |v, _| v.files_width());
    assert!((after - before - 140.).abs() < 2., "{before} → {after}");
    r.shot("the files panel, wider");
    let end = Instant::now() + Duration::from_secs(5);
    while k0_desk::memory::files_width().is_none_or(|w| (w - after).abs() > 1.) {
        assert!(Instant::now() < end, "the width was never kept");
        std::thread::sleep(Duration::from_millis(20));
    }
    let again = rig(std::env::temp_dir(), stand_in(), past, true);
    assert!((again.view.read_with(&again.cx, |v, _| v.files_width()) - after).abs() < 1., "and it stays");
    let _ = std::fs::remove_file(k0_desk::memory::folder().join("layout.json"));
}

fn your_messages_on_the_right() {
    let mut past = Conversation::new(Mode::Edits);
    past.say("Short one", 0);
    past.items.push(Item::Claude { live: false, text: "Claude's answer stays on the left, the way a chat reads.".into() });
    past.say("A longer message of mine\nwith a second line", 2);
    past.phase = Phase::Idle;
    let mut r = rig(std::env::temp_dir(), stand_in(), past, true);
    let (first, second, body) = r.on(|w, cx| {
        w.render_frame(cx);
        (w.find(("you", 0usize)).bounds(), w.find(("you", 2usize)).bounds(), w.find("session-body").bounds())
    });
    let talk_right = body.right() - px(k0_desk::session_view::FILES_WIDTH);
    for b in [first, second] {
        assert!(b.right() > talk_right - px(40.), "on the right: {b:?} in {body:?}");
        assert!(b.size.width < px(600.), "as wide as it needs: {b:?}");
    }
    assert!(first.size.width < second.size.width, "the short one is narrower");
    r.shot("your messages on the right");
    r.click(("fold", 2usize));
    let open = r.on(|w, cx| {
        w.render_frame(cx);
        w.find(("you", 2usize)).bounds()
    });
    assert!(open.right() > talk_right - px(40.), "opened, still on the right");
    r.shot("your message opened, on the right");
}

fn a_line_is_quoted_with_a_click() {
    let said = "**What I did**\n\n1. Wrote the page.\n2. Checked the address.\n\n\
                **What's left for you**\n\n3. Say `publish` and it goes online.\n4. Read it first.\n\n- A bullet\n  - Inside it\n- [gone](nowhere/gone.md)\n";
    let mut past = Conversation::new(Mode::Plan);
    past.items.push(Item::Claude { live: false, text: said.into() });
    past.phase = Phase::Idle;
    let mut r = desk_rig(vec![opening(std::env::temp_dir(), stand_in(), past, true, "K5-Lines")]);
    let line = |start: &str| ElementId::from(("list-item", said.find(start).unwrap()));
    let marker = |r: &mut Rig, start: &str| {
        let line = line(start);
        r.on(|w, cx| {
            w.render_frame(cx);
            w.within(line).find("list-marker").bounds()
        })
    };
    r.shot("lists at rest");
    let at_rest = marker(&mut r, "3. ");
    r.on(|w, cx| w.within(line("3. ")).hover("list-marker", cx));
    assert_eq!(marker(&mut r, "3. "), at_rest, "nothing moves under the pointer");
    r.shot("a number under the pointer");
    r.on(|w, cx| w.hover(line("- A"), cx));
    r.shot("a bullet under the pointer");

    // The number first, words of yours, then the text of another line.
    r.on(|w, cx| w.within(line("3. ")).click("list-marker", cx));
    assert_eq!(input(&mut r), "> 3. Say publish and it goes online.\n\n");
    r.write("publish");
    // The text of a line is there to be selected: one click, two, three, and nothing is quoted.
    let before = input(&mut r);
    for count in 1..=3 {
        let there = ClickOptions::new().with_offset(point(px(60.), px(8.))).with_count(count);
        r.on(|w, cx| w.click_with_options(line("4. "), there, cx));
        assert_eq!(input(&mut r), before, "{count} clicks on the text quote nothing");
    }
    r.on(|w, cx| w.within(line("4. ")).click("list-marker", cx));
    r.write("done");
    assert_eq!(input(&mut r), "> 3. Say publish and it goes online.\n\npublish\n\n> 4. Read it first.\n\ndone");
    r.on(|w, cx| w.within(line("- A")).click("list-marker", cx));
    assert!(input(&mut r).ends_with("done\n\n> A bullet\n\n"), "a bullet has no number");
    assert_eq!(r.items().len(), 1, "and nothing was sent");
    r.shot("three lines quoted");

    // What is not a click on the line: a link in it, and text dragged over to select it.
    let before = input(&mut r);
    r.on(|w, cx| w.click_at(line("- [gone]"), point(px(40.), px(10.)), cx));
    assert_eq!(input(&mut r), before, "the link's own click");
    let at = r.on(|w, cx| {
        w.render_frame(cx);
        w.find(line("4. ")).bounds().origin
    });
    r.on(|w, cx| w.drag(at + point(px(30.), px(10.)), at + point(px(90.), px(10.)), cx));
    assert_eq!(input(&mut r), before, "selected, not quoted");
    // The text stays selected, and the next plain click is a click again: the line inside alone.
    r.on(|w, cx| w.within(line("- Inside")).click("list-marker", cx));
    assert_eq!(input(&mut r), format!("{}\n\n> Inside it\n\n", before.trim_end()));
}

/// What is selected is copied with its formatting: the plain text with WhatsApp's marks, and HTML.
fn a_selection_is_copied_with_its_formatting() {
    let first = "Nobody found **a free hour**.\n\n1. First thing\n2. **Second:** see `code*x*y`\n3. Third thing\n\n- [ ] to do\n";
    let second = "Another, and a longer answer to tell the lines apart, all of it here to take up some room before the list.\n\n\
                  - **one**\n- two\n";
    let mut past = Conversation::new(Mode::Plan);
    past.items.push(Item::Claude { live: false, text: first.into() });
    past.items.push(Item::Claude { live: false, text: second.into() });
    past.phase = Phase::Idle;
    let mut r = desk_rig(vec![opening(std::env::temp_dir(), stand_in(), past, true, "K5-Copying")]);
    let line = |text: &str, start: &str| ElementId::from(("list-item", text.find(start).unwrap()));
    let bounds = |r: &mut Rig, id: ElementId| {
        r.on(|w, cx| {
            w.render_frame(cx);
            w.find(id).bounds()
        })
    };
    let copy = if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-c" };
    let copied = |r: &mut Rig| {
        r.press(copy);
        let item = r.cx.update(|cx| cx.read_from_clipboard()).expect("something copied");
        (item.text().unwrap(), item.metadata().cloned())
    };
    let one = bounds(&mut r, line(first, "1. "));
    let two = bounds(&mut r, line(first, "2. "));
    let three = bounds(&mut r, line(first, "3. "));
    let last = bounds(&mut r, line(second, "- two"));
    // From the words over the list to the end of its second line.
    let top = point(one.left() + px(1.), one.top() - px(18.));
    let end = |b: Bounds<Pixels>| point(b.left() + px(500.), b.center().y);
    r.on(|w, cx| w.drag(top, end(two), cx));
    r.shot("a selection to copy");
    let (plain, html) = copied(&mut r);
    assert_eq!(plain, "Nobody found *a free hour*.\n\n1. First thing\n2. *Second:* see `code*x*y`");
    let html = html.expect("formatted too");
    assert!(html.contains("<strong>a free hour</strong>") && html.contains("<ol><li>First thing</li>"), "{html}");
    assert!(html.contains("<code>code*x*y</code>"), "{html}");

    // Begun inside the list: its numbers stay.
    r.on(|w, cx| w.drag(point(two.left() + px(22.), two.center().y), end(three), cx));
    let (plain, html) = copied(&mut r);
    assert_eq!(plain, "2. *Second:* see `code*x*y`\n3. Third thing");
    assert!(html.unwrap().contains("<ol start=\"2\">"));

    // One word, bold or code as it may be, is the word alone.
    let word = |x: f32| ClickOptions::new().with_offset(point(px(x), px(10.))).with_count(2);
    r.on(|w, cx| w.click_with_options(line(first, "2. "), word(40.), cx));
    assert_eq!(copied(&mut r), ("Second".into(), None));

    // Over two answers.
    r.on(|w, cx| w.drag(point(three.left() + px(22.), three.center().y), end(last), cx));
    let (plain, html) = copied(&mut r);
    assert!(plain.starts_with("3. Third thing\n\n- ☐ to do\n\nAnother, and"), "{plain}");
    assert!(plain.ends_with("the list.\n\n- *one*\n- two"), "{plain}");
    assert!(html.unwrap().contains("<ul><li><strong>one</strong></li><li>two</li></ul>"));

    // All of the answer.
    r.on(|w, cx| w.click_at(line(second, "- two"), point(px(30.), px(10.)), cx));
    r.press(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    assert!(copied(&mut r).0.ends_with("the list.\n\n- *one*\n- two"));

    // A line with a box to tick has no bullet: the box is what quotes it.
    r.on(|w, cx| w.within(line(first, "- [ ]")).click("list-marker", cx));
    assert_eq!(input(&mut r), "> to do\n\n");
}

/// What the message at `ix` is drawn from.
fn drawn(r: &mut Rig, ix: usize) -> String {
    r.on(|w, cx| w.render_frame(cx));
    let view = r.view.clone();
    r.cx.update(|cx| view.read(cx).drawn(ix).to_string())
}

/// A story's dot and name in the messages already on screen are the ones the board has now.
fn a_story_named_in_a_message_follows_the_board() {
    let board = |r: &mut Rig, title: &str, state: &str| {
        let (status, colour) = match state {
            "Backlog" => ("BACKLOG", 0xe2dfd6),
            "Working" => ("WORKING", 0xa9c9f5),
            "Done" => ("COMPLETED", 0xb7e8c4),
            _ => ("ASK", 0xfbb4b4),
        };
        let story = k0_engine::links::StoryRef { name: format!("K1751-{title}"), state: state.into(), id: 1, status, colour, ring: false };
        r.cx.update(|cx| cx.set_global(desk::StoryNames([("K1751".to_string(), story)].into())));
        r.settle();
    };
    let mut past = Conversation::new(Mode::Plan);
    past.items.push(Item::Claude { live: false, text: "Made **K1751 · Sellers**, open it.".into() });
    past.say("And K1751 then?\nTell me", 1);
    past.items.push(Item::Claude { live: false, text: "Nothing to open here.".into() });
    past.items.push(Item::Claude { live: true, text: "Still writing of K1751".into() });
    past.phase = Phase::Idle;
    let mut r = desk_rig(vec![opening(std::env::temp_dir(), stand_in(), past, true, "K5-Following")]);
    board(&mut r, "Sellers", "Backlog");
    r.click(("fold", 1usize));
    assert_eq!(drawn(&mut r, 0), "Made **[K1751-Sellers ●](<k0:story/K1751?BACKLOG#e2dfd6>)**, open it.");
    assert_eq!(drawn(&mut r, 1), "And [K1751-Sellers ●](<k0:story/K1751?BACKLOG#e2dfd6>) then?\nTell me\n\n*1 picture*");
    r.shot("a story before it is worked on");

    board(&mut r, "Sellers", "Working");
    assert_eq!(drawn(&mut r, 0), "Made **[K1751-Sellers ●](<k0:story/K1751?WORKING#a9c9f5>)**, open it.");
    assert!(drawn(&mut r, 1).starts_with("And [K1751-Sellers ●](<k0:story/K1751?WORKING"), "your own message too");
    assert_eq!(drawn(&mut r, 2), "Nothing to open here.");
    assert_eq!(drawn(&mut r, 3), "Still writing of K1751", "an answer being written is left to finish");
    r.shot("the same story at work");

    board(&mut r, "Buyers", "Review");
    assert_eq!(drawn(&mut r, 0), "Made **[K1751-Buyers ●](<k0:story/K1751?ASK#fbb4b4>) · Sellers**, open it.", "renamed: what was written is another name now");

    // Selected, it keeps its words until the selection is gone.
    let copy = if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-c" };
    r.on(|w, cx| {
        w.render_frame(cx);
        let at = w.find(("fold", 1usize)).bounds();
        let body = w.find("session-body").bounds();
        let y = at.top() - px(48.);
        w.drag(point(body.left() + px(26.), y), point(body.left() + px(400.), y), cx);
    });
    r.press(copy);
    let copied = r.cx.update(|cx| cx.read_from_clipboard()).and_then(|c| c.text()).unwrap_or_default();
    assert!(copied.contains("K1751-Buyers"), "the first answer is selected: {copied:?}");
    assert!(copied.contains("K1751-Buyers 🔴"), "copied, its dot is one anybody can see: {copied:?}");
    board(&mut r, "Buyers", "Done");
    assert!(drawn(&mut r, 0).contains("?ASK#"), "not under a selection");
    assert!(drawn(&mut r, 1).contains("?COMPLETED#"), "the others at once");
    r.on(|w, cx| w.click("session-body", cx));
    let end = Instant::now() + Duration::from_secs(10);
    while !drawn(&mut r, 0).contains("?COMPLETED#") {
        assert!(Instant::now() < end, "never brought up to date");
    }
}

/// With a conversation in front, a story moved on the board changes its dot there.
fn a_change_on_the_board_reaches_a_conversation() {
    let root = std::env::temp_dir().join(format!("k0-desk-follow-{}", std::process::id()));
    let k0 = old_k0(&root);
    let mut r = board_rig(k0.port, false);
    let mut past = Conversation::new(Mode::Plan);
    past.items.push(Item::Claude { live: false, text: "See K17.".into() });
    past.phase = Phase::Idle;
    let one = opening(std::env::temp_dir(), stand_in(), past, true, "Following");
    r.cx.update(|cx| desk::open_gathered(one, cx));
    let d = desk_of(&mut r);
    wait_for(&mut r, "its tab", |r| r.cx.update(|cx| d.read(cx).sessions().len() == 1));
    r.view = r.cx.update(|cx| d.read(cx).sessions()[0].clone());
    let before = drawn(&mut r, 0);
    assert!(before.starts_with("See [K17-"), "{before}");
    assert!(!before.contains("POSTPONED"));
    fn postpone(v: &mut serde_json::Value) {
        if v["key"] == "K17" && v["state"].is_string() {
            v["state"] = "Postponed".into();
        }
        match v {
            serde_json::Value::Object(o) => o.values_mut().for_each(postpone),
            serde_json::Value::Array(a) => a.iter_mut().for_each(postpone),
            _ => {}
        }
    }
    let mut board: serde_json::Value = serde_json::from_str(BOARD_FIXTURE).unwrap();
    postpone(&mut board);
    k0.pages.lock().unwrap().insert("board".into(), board);
    wait_for(&mut r, "the dot of a story put aside", |r| drawn(r, 0).contains("?POSTPONED#"));
    let _ = std::fs::remove_dir_all(root);
}

/// Every way an answer writes a web address is a link in its line: the click is the link's own, and
/// the line is quoted from its marker.
fn an_address_is_a_link_wherever_it_is_written() {
    let said = "**Cosa resta a te**\n\n- `localhost:8084/orders/view/a1b2c3d4-0000-42c0` (il tuo ordine) e premi «Invia»\n\
                - `https://my-shop.com` in code\n- localhost:8084/admin with no code\n- k0-board.com with no scheme\n- `logger.info` is code\n";
    let mut past = Conversation::new(Mode::Plan);
    past.items.push(Item::Claude { live: false, text: said.into() });
    past.phase = Phase::Idle;
    let mut r = desk_rig(vec![opening(std::env::temp_dir(), stand_in(), past, true, "K5-Addresses")]);
    r.shot("addresses in an answer");
    // A line is known by where it starts in the text shown, links made.
    let shown = k0_engine::links::linkify(said, &std::env::temp_dir());
    let line = |start: &str| ElementId::from(("list-item", shown.find(start).unwrap()));
    for address in ["- [`localhost", "- [`https", "- [localhost", "- [k0-board"] {
        r.on(|w, cx| w.click_at(line(address), point(px(50.), px(10.)), cx));
        assert_eq!(input(&mut r), "", "{address}: the link's own click, not a line quoted");
    }
    r.on(|w, cx| w.click_at(line("- `logger"), point(px(50.), px(10.)), cx));
    assert_eq!(input(&mut r), "", "the text of a line quotes nothing either");
    r.on(|w, cx| w.within(line("- `logger")).click("list-marker", cx));
    assert_eq!(input(&mut r), "> logger.info is code\n\n", "its marker does");
}

/// A file named without its folder is a link when it can only be one, in the messages already on
/// screen too, and one to read opens beside the conversation wherever it is.
fn a_file_named_alone_is_a_link() {
    let root = std::env::temp_dir().join(format!("k0-named-{}", std::process::id()));
    let (repo, launch) = (root.join("repo"), root.join("launch"));
    for f in ["repo/.git/x", "repo/src/deep.rs", "repo/a/README.md", "repo/b/README.md", "launch/2-question.md"] {
        let f = root.join(f);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, "x").unwrap();
    }
    let said = format!("- `2-question.md` to send\n- `deep.rs` in the repository\n- `README.md` is two\n- all in `{}`\n", launch.display());
    let mut past = Conversation::new(Mode::Plan);
    past.items.push(Item::Claude { live: false, text: said });
    past.phase = Phase::Idle;
    let mut r = desk_rig(vec![opening(repo.clone(), stand_in(), past, true, "K5-Files")]);
    wait_for(&mut r, "the repository's files", |r| drawn(r, 0).contains("[`deep.rs`](<"));
    let shown = drawn(&mut r, 0);
    assert!(shown.contains("[`2-question.md`](<") && shown.contains("- `README.md` is two"), "{shown}");
    r.shot("files named alone");
    let line = ElementId::from(("list-item", shown.find("- [`2-q").unwrap()));
    r.on(|w, cx| w.click_at(line, point(px(50.), px(10.)), cx));
    let view = r.view.clone();
    let open = r.cx.update(|cx| view.read(cx).viewer().map(|(v, wide)| (v.read(cx).path.clone(), wide)));
    let (path, wide) = open.expect("read beside the conversation");
    assert_eq!((path.canonicalize().unwrap(), wide), (launch.join("2-question.md").canonicalize().unwrap(), false));
    r.settle();
    let _ = std::fs::remove_dir_all(root);
}

fn one_face_and_one_size() {
    let mut r = rig(std::env::temp_dir(), None, Conversation::new(Mode::Plan), false);
    let ((box_face, box_size), (talk_face, talk_size)) = r.cx.update(|cx| r.view.read(cx).text_faces(cx));
    assert_eq!((&box_face, box_size), (&talk_face, talk_size), "the box and the conversation write alike");
    let theme = r.cx.update(|cx| (Theme::global(cx).font_family.clone(), Theme::global(cx).font_size));
    assert_eq!((box_face, box_size), theme, "and as the settings say");
    r.settle();
}

fn the_tabs_are_tabs() {
    use k0_desk::desk::TabLook;
    let mut working = Conversation::new(Mode::Plan);
    working.say("busy elsewhere", 0);
    working.phase = Phase::Off;
    let one = opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false, "K1-Front");
    let two = opening(std::env::temp_dir(), None, working, true, "K2-Behind");
    let mut r = desk_rig(vec![one, two]);
    let desk = desk_of(&mut r);
    let looks = |r: &mut Rig| r.cx.update(|cx| desk.read(cx).tab_looks(cx));
    let filled = |r: &mut Rig, status: &str| TabLook::Front(Some(r.cx.update(|cx| k0_desk::look::colour(status, cx))));
    let asleep = looks(&mut r);
    let white = filled(&mut r, "BACKLOG");
    assert!(asleep.contains(&("K2-Behind".to_string(), white)), "on no story, asleep is white: {asleep:?}");
    r.shot("tabs, a sleeping session in front");
    r.view = session_named(&mut r, "K1-Front");
    for ix in 1..=2usize {
        r.click(("tab", ix));
        if looks(&mut r).iter().any(|(n, l)| n == "K1-Front" && *l != TabLook::Plain) {
            break;
        }
    }
    r.until("ready", |v| v.session().talk.phase == Phase::Idle);
    // A session in front: its tab is filled with its state, the yellow of Your turn here.
    let front = looks(&mut r);
    let fronts: Vec<_> = front[1..].iter().filter(|(_, l)| *l != TabLook::Plain).collect();
    assert_eq!(fronts.len(), 1, "{front:?}");
    assert_eq!(fronts[0].1, filled(&mut r, "IDLE"), "{front:?}");
    // And it reaches down to the bar it belongs to.
    let (tab, bar) = r.on(|w, cx| {
        w.render_frame(cx);
        let tab = w.find_all(("tab", 1usize)).into_iter().chain(w.find_all(("tab", 2usize))).map(|t| t.bounds()).max_by(|a, b| a.size.height.partial_cmp(&b.size.height).unwrap());
        (tab, w.find("session-header").bounds())
    });
    let tab = tab.expect("a tab in front");
    assert!((f32::from(tab.bottom()) - f32::from(bar.top())).abs() <= 2., "joined: {tab:?} over {bar:?}");
    r.shot("tabs, a session in front");
    // Working: the tab turns blue with its bar.
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.say("slow", &[], w, cx)));
    r.until("working", |v| v.session().talk.phase == Phase::Working);
    let now = looks(&mut r);
    let blue = filled(&mut r, "PLANNING");
    assert!(now.iter().any(|(_, l)| *l == blue), "in Plan, the light blue of its note: {now:?}");
    r.shot("tabs, a working session in front");
    r.until("done", |v| v.session().talk.phase == Phase::Idle);
    // What it waits for has a colour of its own, as on the board: red for a question, orange for a
    // plan or a permission.
    use k0_desk::look::{Stand, state_name, status};
    assert_eq!((state_name(Stand::Answer), state_name(Stand::Approval)), ("Needs answer", "Needs approval"));
    assert_ne!(filled(&mut r, "ASK"), filled(&mut r, "PLANNED"));
    for (asks, stand) in [("question", Stand::Answer), ("plan", Stand::Approval), ("permission", Stand::Approval)] {
        if asks == "permission" {
            // In Plan and in Don't ask nothing stops for a permission.
            r.on(|w, cx| view.update(cx, |v, cx| v.obey(k0_engine::relay::Op::Mode(Mode::Ask), w, cx))).unwrap();
            r.until("asking each time", |v| v.session().talk.mode == Mode::Ask);
        }
        r.on(|w, cx| view.update(cx, |v, cx| v.say(asks, &[], w, cx)));
        r.until(asks, |v| v.session().talk.phase == Phase::Waiting);
        let now = looks(&mut r);
        let colour = filled(&mut r, status(stand));
        assert!(now.iter().any(|(_, l)| *l == colour), "{asks}: {now:?}");
        if asks == "plan" {
            r.shot("tabs, a plan to approve in front");
        }
        let Item::Ask(ask) = &r.items()[last_ask(&r.items())] else { unreachable!() };
        let no = k0_engine::relay::Op::Reject { id: ask.request_id.clone(), why: "not now".into() };
        r.on(|w, cx| view.update(cx, |v, cx| v.obey(no, w, cx))).unwrap();
        r.until("turned down", |v| v.session().talk.phase == Phase::Idle);
    }
    // The board's tab is filled with a session in front too; the line under the tabs is not there.
    assert_eq!(looks(&mut r)[0].1, TabLook::Board { front: false });
    assert!(!shown(&mut r, "board-line"));
    // The board in front: none of the others filled, and its thin line from side to side.
    r.press("cmd-0");
    let board = looks(&mut r);
    assert_eq!(board[0].1, TabLook::Board { front: true }, "{board:?}");
    let (line, wide) = r.on(|w, _| (w.find("board-line").bounds(), w.viewport_size().width));
    assert!(line.size.width == wide && f32::from(line.size.height) <= 4., "{line:?}");
    assert!(board[1..].iter().all(|(_, l)| *l == TabLook::Plain), "{board:?}");
    r.shot("tabs, the board in front");
    // Changelog and Usage are in the k0 menu: each opens its page, in a tab.
    r.cx.update(k0_desk::desk::bind_menu);
    for (action, title) in [(Box::new(k0_desk::desk::ShowChangelog) as Box<dyn Action>, "Changelog"), (Box::new(k0_desk::desk::ShowUsage), "Usage"), (Box::new(k0_desk::desk::ReportProblem), "Report a Problem")] {
        r.on(|w, cx| w.dispatch_action(action, cx));
        let (page, open) = r.cx.update(|cx| (desk.read(cx).page(), desk.read(cx).extra().map(|p| p.read(cx).kind.title())));
        assert_eq!((page, open.as_deref()), (Page::Other, Some(title)));
        assert!(shown(&mut r, "tab-page") && !shown(&mut r, "board-line"));
    }
}

/// A tab with a star stays beside the board's, in the order the stars were given, with ⌘1 … ⌘9.
fn the_tabs_with_a_star() {
    let names = ["K1-First", "K2-Second", "K3-Third", "K4-Fourth"];
    let mut r = desk_rig(names.iter().map(|n| opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false, n)).collect());
    let d = desk_of(&mut r);
    wait_for(&mut r, "all ready", |r| {
        let d = desk_of(r);
        r.cx.update(|cx| d.read(cx).sessions().iter().all(|s| s.read(cx).session().talk.phase == Phase::Idle))
    });
    assert_eq!(tab_titles(&mut r), names);
    let id = |r: &mut Rig, name: &str| Page::Session(session_named(r, name).entity_id());
    let marks = |r: &mut Rig| (1..=4usize).filter(|ix| shown(r, ("tab-starred-mark", *ix))).collect::<Vec<_>>();
    // A tab shows a star only once it is in front, where it can be given.
    r.press("cmd-0");
    assert!(!shown(&mut r, "tab-star") && marks(&mut r).is_empty(), "the board in front: no star anywhere");
    r.click(("tab", 3usize));
    let star = r.on(|w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find_all("tab-star").len(), 1, "the one in front, and no other");
        w.hover("tab-star", cx);
        (w.find(("tab", 3usize)).bounds(), w.find("tab-star").bounds())
    });
    assert!(star.0.left() <= star.1.left() && star.1.right() <= star.0.right(), "in its tab: {star:?}");
    r.shot("tabs, a star under the pointer");
    // The star of the third, then of the second: beside the board, the first given first.
    r.click("tab-star");
    assert_eq!(tab_titles(&mut r), ["K3-Third", "K1-First", "K2-Second", "K4-Fourth"]);
    assert_eq!(page(&mut r), id(&mut r, "K3-Third"), "it stays in front");
    r.click(("tab", 3usize));
    assert_eq!(marks(&mut r), [1], "the star given is seen from the other tabs");
    r.click("tab-star");
    assert_eq!(tab_titles(&mut r), ["K3-Third", "K2-Second", "K1-First", "K4-Fourth"], "after the one that was there");
    // Behind, a star is not a button: a click on it goes to the tab.
    r.click(("tab-starred-mark", 1usize));
    assert_eq!(page(&mut r), id(&mut r, "K3-Third"));
    assert_eq!(tab_titles(&mut r), ["K3-Third", "K2-Second", "K1-First", "K4-Fourth"], "and takes nothing away");
    // Only these have a key.
    r.press("cmd-0");
    r.press("cmd-3");
    assert_eq!(page(&mut r), Page::Board, "the third tab has no star, and no key");
    r.press("cmd-2");
    assert_eq!(page(&mut r), id(&mut r, "K2-Second"));
    r.press("cmd-1");
    assert_eq!(page(&mut r), id(&mut r, "K3-Third"));
    r.shot("tabs, a starred one in front");

    // No colour moves them: one that asks, with no star, goes first among the others.
    let asking = session_named(&mut r, "K4-Fourth");
    r.on(|w, cx| asking.update(cx, |v, cx| v.say("question", &[], w, cx)));
    r.view = asking;
    r.until("the question", |v| v.session().talk.phase == Phase::Waiting);
    assert_eq!(tab_titles(&mut r), ["K3-Third", "K2-Second", "K4-Fourth", "K1-First"]);
    // Nor their own: the second with a star asks too, and stays second.
    let starred = session_named(&mut r, "K2-Second");
    r.on(|w, cx| starred.update(cx, |v, cx| v.say("question", &[], w, cx)));
    r.view = starred;
    r.until("its question", |v| v.session().talk.phase == Phase::Waiting);
    assert_eq!(tab_titles(&mut r), ["K3-Third", "K2-Second", "K4-Fourth", "K1-First"]);
    // Settings comes after them.
    r.press("cmd-,");
    let (board, stars, settings) = r.on(|w, cx| {
        w.render_frame(cx);
        (w.find("tab-board").bounds(), w.find("tab-starred").bounds(), w.find("tab-settings").bounds())
    });
    assert!(board.right() <= stars.left() && stars.right() <= settings.left(), "{board:?} {stars:?} {settings:?}");
    r.click("tab-settings-close");
    r.press("cmd-0");
    r.shot("tabs, two starred");

    // Opened again after a restart, in another order: the stars are as they were.
    let written = |r: &mut Rig, name: &str| session_named(r, name).read_with(&r.cx, |v, _| v.session().launch.session_id.clone());
    let ids: Vec<(&str, String)> = ["K1-First", "K2-Second", "K3-Third"].iter().map(|n| (*n, written(&mut r, n))).collect();
    let again = |ids: &[(&str, String)]| {
        desk_rig(
            ids.iter()
                .map(|(name, id)| {
                    let mut one = opening(std::env::temp_dir(), None, Conversation::new(Mode::Plan), true, name);
                    one.launch.session_id = id.clone();
                    one
                })
                .collect(),
        )
    };
    let mut later = again(&ids);
    assert_eq!(tab_titles(&mut later), ["K3-Third", "K2-Second", "K1-First"]);

    // Taken away: among the others again, and the next one moves up.
    r.press("cmd-1");
    r.click("tab-star");
    r.press("cmd-1");
    assert_eq!(page(&mut r), id(&mut r, "K2-Second"));
    assert_eq!(tab_titles(&mut r), ["K2-Second", "K4-Fourth", "K1-First", "K3-Third"]);
    let mut later = again(&ids);
    assert_eq!(tab_titles(&mut later)[0], "K2-Second");
    assert_eq!(later.cx.update(|cx| cx.windows().len()), 1);
    // A tab closed loses its star.
    let second = session_named(&mut r, "K2-Second");
    r.on(|w, cx| second.update(cx, |v, cx| v.close_quietly(w, cx, |_| {})));
    wait_for(&mut r, "closed", |r| tab_titles(r).len() == 3);
    assert!(r.cx.update(|cx| d.read(cx).starred().is_empty()));
    assert!(!k0_desk::memory::starred().contains(&ids[1].1), "not written down any more");
    assert_eq!(page(&mut r), id(&mut r, "K4-Fourth"), "the one that needs the person most comes in front");
}

/// k0 closed and opened again: the tabs with a star come back in their places, asleep, behind
/// what is in front; the others do not.
fn the_starred_tabs_come_back() {
    let scratch = std::env::temp_dir().join(format!("k0-stars-{}", std::process::id()));
    let claude_home = scratch.join("claude");
    std::fs::create_dir_all(claude_home.join("projects/tmp")).unwrap();
    let one = |name: &str| k0_desk::memory::Remembered {
        session_id: uuid::Uuid::new_v4().to_string(),
        cwd: std::env::temp_dir(),
        name: name.into(),
        mode: "plan".into(),
        story: None,
        model: None,
        effort: None,
        stopped: false,
    };
    let (first, second, third) = (one("K31-First"), one("K32-Second"), one("K33-Third"));
    // Written down in one order, starred in another.
    for r in [&first, &second, &third] {
        let line = r#"{"type":"user","message":{"role":"user","content":"before k0 was closed"}}"#;
        std::fs::write(claude_home.join(format!("projects/tmp/{}.jsonl", r.session_id)), format!("{line}\n")).unwrap();
        k0_desk::memory::keep(r.clone()).unwrap();
    }
    unsafe { std::env::set_var("CLAUDE_CONFIG_DIR", &claude_home) };
    let never = uuid::Uuid::new_v4().to_string();
    k0_desk::memory::keep_starred([third.session_id.as_str(), never.as_str(), first.session_id.as_str(), second.session_id.as_str()].into_iter()).unwrap();

    let mut r = desk_rig(vec![opening(std::env::temp_dir(), None, Conversation::new(Mode::Plan), true, "K30-Open")]);
    let d = desk_of(&mut r);
    let front = page(&mut r);
    r.cx.update(desk::reopen_starred);
    wait_for(&mut r, "the stars back", |r| tab_titles(r).len() == 4);
    assert_eq!(tab_titles(&mut r), ["K33-Third", "K31-First", "K32-Second", "K30-Open"], "in their places, the others after");
    assert_eq!(page(&mut r), front, "what was in front stays in front");
    let asleep = r.cx.update(|cx| d.read(cx).starred().iter().all(|s| s.read(cx).session().talk.phase == Phase::Off));
    assert!(asleep, "asleep until somebody writes");
    r.press("cmd-1");
    assert_eq!(page(&mut r), Page::Session(session_named(&mut r, "K33-Third").entity_id()));
    // Asked again, nothing doubles.
    r.cx.update(desk::reopen_starred);
    r.settle();
    assert_eq!(tab_titles(&mut r).len(), 4);
    assert!(k0_desk::memory::starred().contains(&never), "a star with nothing behind it is left as it is");
    r.shot("tabs, the stars back after a restart");
    unsafe { std::env::remove_var("CLAUDE_CONFIG_DIR") };
    let _ = std::fs::remove_dir_all(&scratch);
}

/// The tabs with a star stay in sight while the others scroll, and leave them room.
fn the_starred_tabs_stay_in_sight() {
    let name = |n: usize| format!("K{n}-A-Name-Long-Enough-To-Be-Read-Whole");
    let mut r = desk_rig((1..=12).map(|n| opening(std::env::temp_dir(), None, Conversation::new(Mode::Plan), true, &name(n))).collect());
    let d = desk_of(&mut r);
    let star = |r: &mut Rig, ix: usize| r.on(|_, cx| {
        d.update(cx, |d, cx| {
            let id = d.tabs(cx)[ix].entity_id();
            d.toggle_star(id, cx)
        })
    });
    let spans = |r: &mut Rig| {
        r.settle();
        r.on(|w, cx| w.render_frame(cx));
        r.on(|w, cx| {
            w.render_frame(cx);
            let tabs = (1..=12usize).map(|ix| w.find(("tab", ix)).bounds()).collect::<Vec<_>>();
            (w.find("tab-starred").bounds(), w.find("tab-strip").bounds(), tabs, w.viewport_size().width)
        })
    };
    let whole = |strip: &Bounds<Pixels>, tab: &Bounds<Pixels>| tab.left() >= strip.left() - px(1.) && tab.right() <= strip.right() + px(1.);
    star(&mut r, 5);
    // The first of the others in front: the strip is at its start, with room to scroll.
    go_to_tab(&mut r, 1);
    let (_, _, tabs, _) = spans(&mut r);
    r.on(|w, cx| w.scroll("tab-strip", ScrollDelta::Pixels(point(px(0.), px(-300.))), cx));
    let (stars, strip, after, _) = spans(&mut r);
    assert_eq!(tabs[0].left(), after[0].left(), "the one with a star stays");
    assert!(after[1].left() < tabs[1].left(), "the others scroll");
    assert!(whole(&stars, &after[0]) && stars.right() <= strip.left(), "{stars:?} {strip:?}");
    // Many of them: never more than their share, and the last one gone to is in sight.
    for ix in 1..8 {
        star(&mut r, ix);
    }
    r.press("cmd-8");
    let (stars, strip, tabs, width) = spans(&mut r);
    assert!(stars.size.width <= width * 0.6 + px(1.), "{stars:?} of {width:?}");
    assert!(strip.size.width > px(100.), "room for the others: {strip:?}");
    assert!(whole(&stars, &tabs[7]), "{stars:?} {tabs:?}");
    let hidden = tabs[..8].iter().filter(|t| !whole(&stars, t)).count() + tabs[8..].iter().filter(|t| !whole(&strip, t)).count();
    assert!(hidden > 0);
    assert_eq!(r.cx.update(|cx| d.read(cx).strip_shown().hidden), hidden, "\"+N more\" counts both");
    r.shot("tabs, many starred");
}

static QUITS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Every tab as wide as its name; the wheel scrolls them, and going to one brings it into sight.
fn the_tabs_scroll() {
    let name = |n: usize| if n % 2 == 1 { format!("K{n}-Short") } else { format!("K{n}-A-Name-Long-Enough-To-Be-Read-Whole") };
    let mut r = desk_rig((1..=12).map(|n| opening(std::env::temp_dir(), None, Conversation::new(Mode::Plan), true, &name(n))).collect());
    let desk = desk_of(&mut r);
    // Counted by the window on its own, with no frame asked for from here.
    r.settle();
    assert!(r.cx.update(|cx| desk.read(cx).strip_shown()).overflows);
    go_to_tab(&mut r, 0);
    let spans = |r: &mut Rig| {
        r.settle();
        r.on(|w, cx| w.render_frame(cx));
        r.on(|w, cx| {
            w.render_frame(cx);
            let strip = w.find("tab-strip").bounds();
            (strip, (1..=12usize).map(|ix| w.find(("tab", ix)).bounds()).collect::<Vec<_>>())
        })
    };
    let whole = |strip: &Bounds<Pixels>, tab: &Bounds<Pixels>| tab.left() >= strip.left() - px(1.) && tab.right() <= strip.right() + px(1.);
    let (strip, tabs) = spans(&mut r);
    let titles = r.cx.update(|cx| desk.read(cx).tab_looks(cx));
    let (short, long) = (titles[1..].iter().position(|t| t.0.ends_with("Short")).unwrap(), titles[1..].iter().position(|t| t.0.ends_with("Whole")).unwrap());
    assert!(tabs[long].size.width > tabs[short].size.width + px(100.), "as wide as their names: {tabs:?}");
    assert!(whole(&strip, &tabs[0]) && !whole(&strip, &tabs[11]), "{strip:?} {tabs:?}");
    r.shot("tabs, more than fit");
    // A plain wheel, which only goes up and down, moves them sideways; the next frames leave them.
    r.on(|w, cx| w.scroll("tab-strip", ScrollDelta::Pixels(point(px(0.), px(-300.))), cx));
    let (_, after) = spans(&mut r);
    assert!((f32::from(tabs[0].left() - after[0].left()) - 300.).abs() < 2., "{tabs:?} then {after:?}");
    let (_, later) = spans(&mut r);
    assert_eq!(after[0].left(), later[0].left(), "a redraw does not undo it");
    r.shot("tabs, scrolled with the wheel");
    // The session in front gone to again, then the last one, and back to it.
    go_to_tab(&mut r, 0);
    let (strip, tabs) = spans(&mut r);
    assert!(whole(&strip, &tabs[0]), "{strip:?} {tabs:?}");
    let last = r.cx.update(|cx| desk.read(cx).tabs(cx)[11].entity_id());
    r.on(|_, cx| desk.update(cx, |d, cx| d.show(Page::Session(last), cx)));
    r.press("cmd-alt-left");
    let (strip, tabs) = spans(&mut r);
    assert!(whole(&strip, &tabs[0]), "back, and in sight: {strip:?} {tabs:?}");
    r.press("cmd-alt-right");
    let (strip, tabs) = spans(&mut r);
    assert!(whole(&strip, &tabs[11]), "{strip:?} {tabs:?}");
    // "+N more" beside them, inside the window, counting exactly those not whole.
    let (board, more, width) = r.on(|w, cx| {
        w.render_frame(cx);
        (w.find("tab-board").bounds(), w.find("tab-more").bounds(), w.viewport_size().width)
    });
    assert!(board.right() <= strip.left() && more.left() >= strip.right() - px(1.) && more.right() <= width, "{board:?} {strip:?} {more:?}");
    let hidden = tabs.iter().filter(|t| !whole(&strip, t)).count();
    assert!(hidden > 0);
    assert_eq!(r.cx.update(|cx| desk.read(cx).strip_shown().hidden), hidden);
    r.shot("tabs, the last one in front");
    // The narrowest window: the one in front still whole, "+N more" still inside.
    r.on(|w, _| w.resize(size(px(640.), px(420.))));
    // The window learns its new size when the platform says something changed.
    for scale in [1., 2.] {
        r.cx.simulate_window_scale_factor_change(r.window, scale);
    }
    let (strip, tabs) = spans(&mut r);
    let (more, width) = r.on(|w, cx| {
        w.render_frame(cx);
        (w.find("tab-more").bounds(), w.viewport_size().width)
    });
    assert_eq!(width, px(640.));
    assert!(whole(&strip, &tabs[11]) && more.right() <= width, "{strip:?} {more:?} {tabs:?}");
    let bug = r.on(|w, _| w.find("report-problem").bounds());
    assert!(bug.left() >= more.right() && bug.right() <= width, "the bug stays: {more:?} {bug:?}");
    r.shot("tabs, the narrowest window");
}

/// The machine, for the updater: every bundle verifies, starting one is written down.
struct FakeMachine(std::sync::Mutex<Vec<(PathBuf, Vec<String>)>>);
impl k0_desk::update::Effects for FakeMachine {
    fn get(&self, _: &str) -> k0_desk::update::Fetched {
        k0_desk::update::Fetched::Failed("no network in the tests".into())
    }
    fn unzip(&self, _: &std::path::Path, _: &std::path::Path) -> Result<(), String> {
        Ok(())
    }
    fn verify(&self, bundle: &std::path::Path) -> Result<(), String> {
        if bundle.is_dir() { Ok(()) } else { Err("not there".into()) }
    }
    fn launch(&self, bundle: &std::path::Path, args: &[&str]) -> Result<(), String> {
        self.0.lock().unwrap().push((bundle.to_path_buf(), args.iter().map(|a| a.to_string()).collect()));
        Ok(())
    }
    fn platform(&self) -> k0_desk::update::Platform {
        k0_desk::update::Platform::Mac
    }
}

/// The same for Windows: the installer starts, or — `false` — something blocks it.
struct FakeWindows(bool);
impl k0_desk::update::Effects for FakeWindows {
    fn get(&self, _: &str) -> k0_desk::update::Fetched {
        k0_desk::update::Fetched::Failed("no network in the tests".into())
    }
    fn unzip(&self, _: &std::path::Path, _: &std::path::Path) -> Result<(), String> {
        panic!("the Mac's way")
    }
    fn verify(&self, _: &std::path::Path) -> Result<(), String> {
        panic!("the Mac's way")
    }
    fn launch(&self, _: &std::path::Path, _: &[&str]) -> Result<(), String> {
        panic!("the installer starts it")
    }
    fn platform(&self) -> k0_desk::update::Platform {
        k0_desk::update::Platform::Windows
    }
    fn install(&self, _: &std::path::Path) -> Result<(), String> {
        if self.0 { Ok(()) } else { Err("blocked".into()) }
    }
}

/// An app bundle named as `scripts/mac-app.sh --install` names it: `k0.app`.
fn fake_bundle(at: &std::path::Path, marker: &str) -> PathBuf {
    let app = at.join("k0.app");
    std::fs::create_dir_all(app.join("Contents")).unwrap();
    std::fs::write(app.join("Contents/marker"), marker).unwrap();
    app
}

fn updating_and_restarting() {
    use k0_desk::update::{self, State};
    let scratch = k0_desk::memory::folder().join("update-test");
    let _ = std::fs::remove_dir_all(&scratch);
    let installed = fake_bundle(&scratch.join("Applications"), "0.15.0");
    let fresh = fake_bundle(&scratch.join("updates/99.0.0"), "99.0.0");
    let one = opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false, "K21-Asks");
    let two = opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false, "K22-Quiet");
    let mut r = desk_rig(vec![one, two]);
    let machine = Arc::new(FakeMachine(std::sync::Mutex::new(Vec::new())));
    let fx: Arc<dyn update::Effects> = machine.clone();
    r.cx.update(|cx| {
        update::stand_in(fx, Some(installed.clone()), |_| {
            QUITS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }, cx);
        update::set(State::Ready { version: "99.0.0".into(), bundle: fresh.clone() }, cx);
    });
    assert!(shown(&mut r, "update-k0"), "one button: Update k0");
    let (update, bug, wide) = r.on(|w, _| (w.find("update-notice").bounds(), w.find("report-problem").bounds(), w.viewport_size().width));
    // On Windows its three buttons are in that corner, 34 each.
    let wide = if cfg!(windows) { wide - px(102.) } else { wide };
    assert!(update.right() <= bug.left() && bug.right() <= wide && wide - bug.right() < px(20.), "the bug in the corner, the update at its left: {update:?} {bug:?}");
    r.view = session_named(&mut r, "K21-Asks");
    let view = r.view.clone();
    r.until("ready", |v| v.session().talk.phase == Phase::Idle);
    r.shot("update ready");
    // A session at work (a question waiting counts): Restart waits, and says for how many.
    r.on(|w, cx| view.update(cx, |v, cx| v.say("question", &[], w, cx)));
    r.until("asking", |v| v.session().talk.phase == Phase::Waiting);
    r.click("update-k0");
    assert_eq!(r.cx.update(|cx| update::state(cx)), State::Asking { version: "99.0.0".into(), bundle: fresh.clone(), busy: 1 }, "a session at work: asked");
    r.shot("update asking");
    r.click("update-wait");
    assert_eq!(r.cx.update(|cx| update::state(cx)), State::Waiting { version: "99.0.0".into(), bundle: fresh.clone(), busy: 1 });
    let said = r.on(|w, cx| {
        w.render_frame(cx);
        w.find("update-said").bounds()
    });
    assert!(said.size.width > px(10.));
    r.shot("restart waiting for a session");
    assert_eq!(QUITS.load(std::sync::atomic::Ordering::SeqCst), 0, "nothing restarted while Claude works");
    // The question answered, the session at rest: the restart happens by itself.
    r.on(|w, cx| {
        view.update(cx, |v, cx| {
            v.pick("q1", 0, 0, false, w, cx);
            v.answer("q1", w, cx);
        })
    });
    r.until("answered", |v| v.session().talk.phase == Phase::Idle);
    let end = Instant::now() + Duration::from_secs(20);
    while QUITS.load(std::sync::atomic::Ordering::SeqCst) == 0 {
        assert!(Instant::now() < end, "never restarted: {:?}", r.cx.update(|cx| update::state(cx)));
        r.settle();
        r.cx.advance_clock(Duration::from_millis(600));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(std::fs::read_to_string(installed.join("Contents/marker")).unwrap(), "99.0.0", "the new one where the old one was");
    assert_eq!(std::fs::read_to_string(update::previous().join("k0.app/Contents/marker")).unwrap(), "0.15.0", "and the old one kept");
    assert_eq!(machine.0.lock().unwrap().last().cloned(), Some((installed.clone(), vec![update::RESTORE.to_string()])), "started again, to reopen the tabs");
    let tabs = update::take_tabs();
    let names: Vec<&str> = tabs.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"K21-Asks") && names.contains(&"K22-Quiet"), "{names:?}");

    // Force restart does not wait.
    let newer = fake_bundle(&scratch.join("updates/99.1.0"), "99.1.0");
    r.cx.update(|cx| update::set(State::Ready { version: "99.1.0".into(), bundle: newer }, cx));
    r.on(|w, cx| view.update(cx, |v, cx| v.say("question", &[], w, cx)));
    r.until("asking", |v| v.session().talk.phase == Phase::Waiting);
    r.click("update-k0");
    r.click("update-now");
    assert_eq!(QUITS.load(std::sync::atomic::Ordering::SeqCst), 2, "now, with a session at work");
    assert_eq!(std::fs::read_to_string(installed.join("Contents/marker")).unwrap(), "99.1.0");
    // On Windows the same button, and the installer does the rest: k0 only has to go. One that does not start leaves
    // k0 open, and k0 says so.
    let setup = scratch.join("updates/99.2.0/k0-99.2.0-windows-setup.exe");
    std::fs::create_dir_all(setup.parent().unwrap()).unwrap();
    std::fs::write(&setup, "").unwrap();
    // The SHA-256 of nothing.
    std::fs::write(setup.with_extension("sha256"), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855").unwrap();
    let program = scratch.join("k0-desk.exe");
    std::fs::write(&program, "99.1.0").unwrap();
    for (starts, quits) in [(false, 2), (true, 3)] {
        r.cx.update(|cx| {
            update::stand_in(Arc::new(FakeWindows(starts)), Some(program.clone()), |_| {
                QUITS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }, cx);
            update::set(State::Ready { version: "99.2.0".into(), bundle: setup.clone() }, cx);
        });
        r.click("update-k0");
        r.click("update-now");
        assert_eq!(QUITS.load(std::sync::atomic::Ordering::SeqCst), quits, "started: {starts}");
        let says = r.cx.update(|cx| matches!(update::state(cx), State::Note(why) if why.contains("99.2.0") && why.contains("blocked")));
        assert_eq!(says, !starts, "started: {starts}");
        assert!(starts || shown(&mut r, "update-said"), "said in the bar");
    }
    assert_eq!(std::fs::read_to_string(update::previous().join("k0-desk.exe")).unwrap(), "99.1.0", "the one before kept");
    let _ = std::fs::remove_file(update::folder().join("expected"));
    // The new instance: the tabs written down come back, each on its conversation.
    update::keep_tabs(&update::take_tabs()).unwrap();
    let mut written = update::take_tabs();
    assert_eq!(written.len(), 2);
    written[0].stopped = true;
    update::keep_tabs(&written).unwrap();
    // Their conversations are on disk, where Claude Code keeps them (a scratch copy of its folder).
    let claude_home = scratch.join("claude");
    std::fs::create_dir_all(claude_home.join("projects/tmp")).unwrap();
    for t in &written {
        let line = r#"{"type":"user","message":{"role":"user","content":"before the restart"}}"#;
        std::fs::write(claude_home.join(format!("projects/tmp/{}.jsonl", t.session_id)), format!("{line}\n")).unwrap();
    }
    unsafe { std::env::set_var("CLAUDE_CONFIG_DIR", &claude_home) };
    let other = opening(std::env::temp_dir(), None, Conversation::new(Mode::Plan), false, "K23-Fresh");
    let mut again = desk_rig(vec![other]);
    let reopened = again.cx.update(update::reopen_tabs);
    assert_eq!(reopened, 2);
    wait_for(&mut again, "the tabs back", |r| tab_titles(r).len() >= 3);
    let titles = tab_titles(&mut again);
    assert!(titles.iter().any(|t| t == "K21-Asks") && titles.iter().any(|t| t == "K22-Quiet"), "{titles:?}");
    let ids: Vec<String> = again.cx.update(|cx| desk::open_ids(cx));
    for t in &written {
        assert!(ids.contains(&t.session_id), "the same conversation: {}", t.session_id);
    }
    for t in &written {
        let view = session_named(&mut again, &t.name);
        let stand = view.read_with(&again.cx, |v, _| k0_desk::look::Stand::of(&v.session().talk));
        assert_eq!(stand == k0_desk::look::Stand::Stopped, t.stopped, "{} stays as it was", t.name);
        assert!(!again.cx.update(|cx| view.update(cx, |v, _| v.take_stop())), "nothing new to tell the Mac");
    }
    again.shot("the tabs back after a restart");
    unsafe { std::env::remove_var("CLAUDE_CONFIG_DIR") };
    let _ = std::fs::remove_dir_all(&scratch);
    let _ = std::fs::remove_dir_all(update::previous());
}

fn input(r: &mut Rig) -> String {
    let view = r.view.clone();
    r.cx.update(|cx| view.read(cx).input_text(cx))
}

fn listed(r: &mut Rig) -> bool {
    r.on(|w, cx| {
        w.render_frame(cx);
        w.try_find(("suggestion", 0usize)).is_some()
    })
}

fn the_list_under_a_slash() {
    let folder = std::env::temp_dir().join(format!("k0-desk-names-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("src/totals.js"), "").unwrap();
    let mut r = rig(folder.clone(), stand_in(), Conversation::new(Mode::Plan), false);
    r.until("ready", |v| v.session().talk.phase == Phase::Idle && !v.session().talk.commands.is_empty());

    r.write("/k0");
    assert!(listed(&mut r), "a slash opens the list");
    r.press("tab");
    assert_eq!(input(&mut r), "/k0-work ", "Tab takes the line, and waits for what goes after it");
    assert!(shown(&mut r, "command-hint") && !listed(&mut r), "what it waits for stays in sight");
    r.shot("what a command waits for");
    r.write("K42");
    assert!(!listed(&mut r) && !shown(&mut r, "command-hint"), "the list goes once the arguments start");
    r.press("enter");
    r.until("sent", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() == 2);
    assert_eq!(said(&r.items()), "new 1: /k0-work K42");

    r.press("up");
    assert_eq!(input(&mut r), "/k0-work K42", "↑ in an empty box brings the last message back");
    r.on(|w, cx| {
        w.render_frame(cx);
    });
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.clear_input(w, cx)));

    r.write("/model ");
    assert!(listed(&mut r), "after /model, the models");
    r.press("down");
    r.shot("the list under a slash, the arrows on its second line");
    r.press("enter");
    r.until("model", |v| v.session().talk.model.contains("haiku") && v.session().talk.context_window.is_some());
    assert_eq!((input(&mut r).as_str(), r.items().len()), ("", 2), "↓ then Enter applies the one picked, and says nothing to Claude");

    // Each opens on the value in use: Enter by itself changes nothing.
    r.write("/eff");
    r.press("tab");
    assert_eq!(input(&mut r), "/effort ");
    assert!(listed(&mut r), "picked, its values are there at once");
    r.shot("the efforts, the one in use ticked");
    r.press("enter");
    r.settle();
    assert_eq!(r.view.read_with(&r.cx, |v, _| v.session().talk.effort.clone()), "medium");
    r.write("/effort hi");
    r.press("enter");
    r.until("effort", |v| v.session().talk.effort == "high");
    assert_eq!(r.items().len(), 2);

    // Where Claude compacts: its own command, then asked what is in force.
    r.write("/autocompact ");
    r.shot("where Claude can compact");
    r.write("500");
    r.press("enter");
    r.until("compact", |v| v.session().talk.context_window == Some(500_000) && v.session().talk.phase == Phase::Idle);
    r.write("/autocompact 300k");
    assert!(listed(&mut r), "any size, written by hand");
    r.press("enter");
    r.until("by hand", |v| v.session().talk.context_window == Some(300_000) && v.session().talk.phase == Phase::Idle);
    r.write("tell me about /effort ");
    assert!(!listed(&mut r), "in the middle of a message it is only words");
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.clear_input(w, cx)));

    r.write("/co");
    r.press("escape");
    assert!(!listed(&mut r), "Esc puts the list away");
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.clear_input(w, cx)));

    r.write("look at @tot");
    assert!(!listed(&mut r), "@ opens no list of files");
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.clear_input(w, cx)));

    // In the middle of a message: the list opens on the `/`, and what is picked goes there.
    let said_before = r.items().len();
    r.write("perché non va? ");
    r.write("/k0");
    assert!(listed(&mut r), "a slash opens the list wherever it is written");
    let (list, boxed) = r.on(|w, cx| {
        w.render_frame(cx);
        (w.find("suggestions").bounds(), w.find("composer-box").bounds())
    });
    assert!(list.left() > boxed.left() + px(60.), "on the slash, not at the start of the box: {list:?} in {boxed:?}");
    assert!(list.bottom() <= boxed.top() + px(20.), "above the line being written: {list:?} over {boxed:?}");
    r.shot("the list in the middle of a message");
    // A window made smaller moves the box up: the list goes with it, at once.
    r.on(|w, _| w.resize(size(px(900.), px(600.))));
    r.cx.simulate_window_scale_factor_change(r.window, 2.);
    let (list, moved) = r.on(|w, cx| {
        w.render_frame(cx);
        (w.find("suggestions").bounds(), w.find("composer-box").bounds())
    });
    assert!(moved.top() < boxed.top() - px(200.), "{moved:?} was {boxed:?}");
    assert!((list.bottom() - moved.top()).abs() <= px(20.), "still on the line: {list:?} over {moved:?}");
    r.on(|w, _| w.resize(size(px(1440.), px(900.))));
    r.cx.simulate_window_scale_factor_change(r.window, 2.);
    r.press("enter");
    assert_eq!(input(&mut r), "perché non va? /k0-work ", "put where it was being written");
    assert!(!listed(&mut r));
    assert_eq!(r.items().len(), said_before, "and nothing is sent");
    r.write("K42 and then /login");
    assert!(!listed(&mut r), "what k0 does itself is only for the start of a message");
    r.write(" 15/12 /Users/me");
    assert!(!listed(&mut r), "nor is a date or a path a command");
    // Written before what is already there: the rest stays as it was.
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.clear_input(w, cx)));
    r.write("use  now");
    for _ in 0..4 {
        r.press("left");
    }
    r.write("/k0");
    r.press("tab");
    assert_eq!(input(&mut r), "use /k0-work now");
    r.press("left");
    assert!(!listed(&mut r), "going by a command opens nothing");
    let _ = std::fs::remove_dir_all(folder);
}

/// An `@` lists the other sessions, looked for by scattered letters; what one writes to another
/// arrives as its own, waits behind a plan, and wakes one asleep without changing the tab in front.
fn sessions_write_to_each_other() {
    use k0_engine::between::{Peer, message};
    use k0_engine::relay::Op;
    let one = |name: &str| opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false, name);
    let mut r = desk_rig(vec![one("K51-Asks"), one("K52-Fix-Login"), one("notes of today")]);
    let asks = session_named(&mut r, "K51-Asks");
    let login = session_named(&mut r, "K52-Fix-Login");
    r.view = asks.clone();
    let id = asks.entity_id();
    let desk = desk_of(&mut r);
    r.on(|w, cx| desk.update(cx, |d, cx| d.go_to(id, w, cx)));
    r.until("ready", |v| v.session().talk.phase == Phase::Idle);

    r.write("ask @");
    assert!(listed(&mut r), "an @ opens the list of the other sessions");
    assert!(shown(&mut r, ("suggestion", 1usize)), "every other one");
    r.shot("the sessions under an at sign");
    r.write("k5");
    assert!(listed(&mut r) && !shown(&mut r, ("suggestion", 1usize)), "by its number, and never itself");
    r.write("fxlog");
    assert!(listed(&mut r), "looked for by scattered letters");
    let before = r.items().len();
    r.press("enter");
    assert_eq!(input(&mut r), "ask @K52-Fix-Login ", "the whole name, and nothing sent");
    assert_eq!(r.items().len(), before);
    r.write("which port");
    r.press("enter");
    r.until("sent", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() > 1);
    assert!(r.items().contains(&Item::You { text: "ask @K52-Fix-Login which port".into(), pictures: 0 }), "{:?}", r.items());
    assert!(said(&r.items()).contains("/api/session/tell?pid=$$&to="), "and Claude was told how: {}", said(&r.items()));
    let count = r.items().len();
    r.write("ask @K99 too");
    r.press("enter");
    assert_eq!(input(&mut r), "ask @K99 too", "a story nobody is on: not sent");
    assert!(!r.items()[count..].iter().any(|i| matches!(i, Item::You { .. })));

    // To one with a plan waiting for the person: the plan goes on waiting, and so does the message.
    let from = Peer { id: "x".into(), name: "K51-Asks".into(), cwd: "/r".into(), story: None };
    let hear = |text: &str| Op::Hear { text: message(&from, text, "ask @K52", true, 9) };
    r.view = login.clone();
    r.on(|w, cx| login.update(cx, |v, cx| v.say("plan", &[], w, cx)));
    r.until("a plan", |v| v.session().talk.phase == Phase::Waiting);
    let heard = hear("Which port?");
    r.on(|w, cx| login.update(cx, |v, cx| v.obey(heard, w, cx))).unwrap();
    let (waiting, queued) = r.cx.update(|cx| (login.read(cx).session().talk.open_ask().is_some(), login.read(cx).queued()));
    assert!(waiting, "no answer to the plan");
    assert_eq!(queued, ["Which port?"]);
    let front = r.cx.update(|cx| desk.read(cx).current().map(|v| v.entity_id()));
    assert_eq!(front, Some(id), "and the tab in front is still the one it was");
    let plan = r.items().iter().find_map(|i| match i { Item::Ask(a) => Some(a.request_id.clone()), _ => None }).unwrap();
    r.on(|w, cx| login.update(cx, |v, cx| v.approve_plan(&plan, Mode::Free, w, cx)));
    let from_asks = Item::Session { name: "K51-Asks".into(), text: "Which port?".into() };
    let wanted = from_asks.clone();
    r.until("passed on", move |v| v.session().talk.items.contains(&wanted) && v.session().talk.phase == Phase::Idle);

    // At work: it gets there at once, in the middle of the turn.
    r.on(|w, cx| login.update(cx, |v, cx| v.say("slow", &[], w, cx)));
    let heard = hear("Still there?");
    r.on(|w, cx| login.update(cx, |v, cx| v.obey(heard, w, cx))).unwrap();
    r.cx.update(|cx| {
        let v = login.read(cx);
        assert!(v.is_busy() && v.queued().is_empty(), "nothing waits for the turn to end");
        let there = Item::Session { name: "K51-Asks".into(), text: "Still there?".into() };
        assert!(v.session().talk.items.contains(&there));
    });
    r.until("done with both", |v| v.session().talk.phase == Phase::Idle);
    // A name written whole on the phone, which has no list: k0 knows it all the same.
    let phone = Op::Say { text: "ask @K51-Asks from afar".into(), pictures: vec![] };
    r.on(|w, cx| login.update(cx, |v, cx| v.obey(phone, w, cx))).unwrap();
    r.until("from the phone", |v| v.session().talk.phase == Phase::Idle);
    assert!(said(&r.items()).contains("/api/session/tell?pid=$$&to="), "{}", said(&r.items()));

    // Asleep: it wakes by itself.
    r.on(|w, cx| desk.update(cx, |d, cx| d.go_to(login.entity_id(), w, cx)));
    r.shot("a message from another session");
    let notes = session_named(&mut r, "notes of today");
    r.view = notes.clone();
    let heard = hear("And you?");
    r.on(|w, cx| notes.update(cx, |v, cx| v.obey(heard, w, cx))).unwrap();
    r.until("woken", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.iter().any(|i| matches!(i, Item::Session { .. })));
    // One with no tab at all gets one, behind.
    let far = k0_desk::desk::Wanted { name: "K53-Far".into(), ..k0_desk::desk::Wanted::fresh(std::env::temp_dir()) };
    let front = r.cx.update(|cx| desk.read(cx).current().map(|v| v.entity_id()));
    r.cx.update(|cx| k0_desk::desk::open_behind(far, cx, |done, _| done.unwrap()));
    let end = Instant::now() + Duration::from_secs(30);
    while r.cx.update(|cx| desk.read(cx).sessions().len()) < 4 {
        assert!(Instant::now() < end, "never opened");
        r.settle();
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(r.cx.update(|cx| desk.read(cx).current().map(|v| v.entity_id())), front, "the person stays where they were");
}

/// The bar says the repository and the branch, and follows a branch changed elsewhere.
fn the_repository_and_the_branch() {
    let scratch = std::env::temp_dir().join(format!("k0-desk-branch-{}", std::process::id()));
    let repo = scratch.join("shop");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(args).status().unwrap().success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    let mut r = desk_rig(vec![opening(repo.clone(), stand_in(), Conversation::new(Mode::Plan), false, "K1-Shop")]);
    r.until("the branch", |v| v.working_on() == "shop/main");
    let drawn = r.on(|w, cx| {
        w.render_frame(cx);
        w.find("working-on").bounds().size.width
    });
    assert!(drawn > px(0.), "in the bar");
    r.shot("the repository and the branch in the bar");
    git(&["checkout", "-q", "-b", "fix/totals"]);
    r.until("the branch it moved to", |v| v.working_on() == "shop/fix/totals");
    assert_eq!(r.on(|w, _| w.try_find("worktree").is_some()), false, "it is in no copy");
    let _ = std::fs::remove_dir_all(scratch);
}

/// Claude works on a copy of the repository made by hand, from outside of it: the bar says that
/// branch, and the one of the folder it was opened in once the copy is gone.
fn the_branch_of_a_copy_made_by_hand() {
    let scratch = std::env::temp_dir().join(format!("k0-desk-copy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let (repo, copy) = (scratch.join("shop"), scratch.join("shop-refunds"));
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(args).status().unwrap().success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "one"]);
    git(&["worktree", "add", "-q", "-b", "refunds", copy.to_str().unwrap()]);
    let mut past = Conversation::new(Mode::Plan);
    past.apply(&serde_json::json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "id": "1", "name": "Write", "input": {"file_path": copy.join("src/refunds.ts"), "content": "x"}}]}}));
    let mut r = desk_rig(vec![opening(repo.clone(), stand_in(), past, false, "K1-Shop")]);
    r.until("the branch of the copy", |v| v.working_on() == "shop/refunds");
    assert_eq!(r.view.clone().read_with(&r.cx, |v, _| v.worktree()).as_deref(), Some("shop-refunds"));
    let drawn = r.on(|w, cx| {
        w.render_frame(cx);
        w.find("worktree").bounds().size.width
    });
    assert!(drawn > px(0.), "the copy is named in the bar");
    r.shot("the copy it works in, in the bar");
    git(&["worktree", "remove", "--force", copy.to_str().unwrap()]);
    r.until("the copy is gone", |v| v.working_on() == "shop/main" && v.worktree().is_none());
    let _ = std::fs::remove_dir_all(scratch);
}

fn signing_in_again() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.turn("signed out");
    let view = r.view.clone();
    assert!(r.cx.update(|cx| view.read(cx).session().talk.needs_login));
    let shown = r.on(|w, cx| {
        w.render_frame(cx);
        w.try_find("sign-in").is_some()
    });
    assert!(shown, "a Sign in button where the error was");
}

/// ⌘K, a repository pressed: only its lines, and the box goes on being written in.
fn the_search_by_repository() {
    let scratch = std::env::temp_dir().join(format!("k0-desk-repos-{}", std::process::id()));
    let (shop, api) = (scratch.join("shop"), scratch.join("api"));
    std::fs::create_dir_all(&shop).unwrap();
    std::fs::create_dir_all(&api).unwrap();
    let opened = |dir: &PathBuf, name: &str| opening(dir.clone(), None, Conversation::new(Mode::Plan), false, name);
    let mut r = desk_rig(vec![opened(&shop, "Cart"), opened(&api, "Login"), opened(&shop, "Totals")]);
    let d = desk_of(&mut r);
    r.press("cmd-k");
    let search = r.cx.update(|cx| d.read(cx).search_view().unwrap());
    let labels = |r: &mut Rig| r.cx.update(|cx| search.read(cx).repositories(cx).into_iter().map(|(_, l)| l).collect::<Vec<_>>());
    let tabs = |r: &mut Rig| {
        r.cx.update(|cx| {
            let all = search.read(cx).entries(cx).into_iter();
            all.filter_map(|e| match e { k0_desk::launcher::Entry::Open(_, name, ..) => Some(name), _ => None }).collect::<Vec<_>>()
        })
    };
    assert_eq!(labels(&mut r), ["shop (2)", "api (1)"], "the one with the most first");
    assert_eq!(tabs(&mut r).len(), 3);
    r.click(("search-repo", 0usize));
    assert_eq!(tabs(&mut r), ["Cart", "Totals"]);
    r.shot("search, one repository");
    r.write("tot");
    assert_eq!(tabs(&mut r), ["Totals"], "the keyboard is still in the box");
    assert_eq!(labels(&mut r), ["shop (2)", "api (1)"], "and the numbers stay");
    r.click(("search-repo", 1usize));
    assert!(tabs(&mut r).is_empty(), "one repository at a time");
    r.click(("search-repo", 1usize));
    assert_eq!(tabs(&mut r), ["Totals"], "pressed again, all of them");
    let _ = std::fs::remove_dir_all(scratch);
}

fn no_claude_here() {
    let mut r = rig(std::env::temp_dir(), None, Conversation::new(Mode::Plan), false);
    r.settle();
    assert!(matches!(&r.items()[..], [Item::Notice { bad: true, text }] if text.contains("not on this computer")));
}


fn desk_of(r: &mut Rig) -> Entity<DeskView> {
    r.cx.update(|cx| desk::desk(cx).expect("the window").1)
}

fn page(r: &mut Rig) -> Page {
    let d = desk_of(r);
    r.cx.update(|cx| d.read(cx).page())
}

fn tab_titles(r: &mut Rig) -> Vec<String> {
    let d = desk_of(r);
    r.cx.update(|cx| d.read(cx).tabs(cx).iter().map(|s| s.read(cx).title()).collect())
}

fn session_named(r: &mut Rig, name: &str) -> Entity<SessionView> {
    let d = desk_of(r);
    r.cx.update(|cx| d.read(cx).sessions().iter().find(|s| s.read(cx).title() == name).cloned()).expect(name)
}

/// The tab at that place gone to, as a click on it does, in sight or not.
fn go_to_tab(r: &mut Rig, ix: usize) {
    let d = desk_of(r);
    r.on(|w, cx| {
        d.update(cx, |d, cx| {
            let id = d.tabs(cx)[ix].entity_id();
            d.go_to(id, w, cx)
        })
    });
}

fn shown(r: &mut Rig, id: impl Into<ElementId>) -> bool {
    let id = id.into();
    r.on(|w, cx| {
        w.render_frame(cx);
        w.try_find(id).is_some()
    })
}

fn tabs_and_keys() {
    let dir = std::env::temp_dir();
    let names = ["K1-First", "K2-Second", "K3-Third"];
    let all = names.iter().map(|n| opening(dir.clone(), stand_in(), Conversation::new(Mode::Plan), false, n)).collect();
    let mut r = desk_rig(all);
    let d = desk_of(&mut r);
    let end = Instant::now() + Duration::from_secs(60);
    while !r.cx.update(|cx| d.read(cx).sessions().iter().all(|s| s.read(cx).session().talk.phase == Phase::Idle)) {
        assert!(Instant::now() < end, "never all ready");
        r.settle();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(tab_titles(&mut r).len(), 3);
    assert!(shown(&mut r, "tab-board"));

    r.press("cmd-0");
    assert_eq!(page(&mut r), Page::Board, "⌘0 is the board");
    r.shot("the board");
    let second = r.cx.update(|cx| d.read(cx).tabs(cx)[1].entity_id());
    r.press("cmd-2");
    assert_eq!(page(&mut r), Page::Board, "with no star, a number goes nowhere");
    go_to_tab(&mut r, 1);
    assert_eq!(page(&mut r), Page::Session(second));
    assert_eq!(tab_titles(&mut r), names, "the tabs stay in the order they were opened");

    // A session that asks something goes next to the board; answered, it goes back.
    let asking = session_named(&mut r, "K3-Third");
    r.on(|w, cx| asking.update(cx, |v, cx| v.say("question", &[], w, cx)));
    r.view = asking.clone();
    r.until("the question", |v| v.session().talk.phase == Phase::Waiting);
    assert_eq!(tab_titles(&mut r), ["K3-Third", "K1-First", "K2-Second"]);
    go_to_tab(&mut r, 0);
    assert_eq!(page(&mut r), Page::Session(asking.entity_id()));
    r.shot("tabs, the one asking first");

    // ⌘⌥← goes back to what was in front before and ⌘⌥→ forward again; ⌘⇧ and an arrow stay the box's.
    r.press("cmd-shift-left");
    assert_eq!(page(&mut r), Page::Session(asking.entity_id()), "⌘⇧← selects, and goes nowhere");
    r.press("cmd-alt-left");
    assert_eq!(page(&mut r), Page::Session(second), "back to the one that was in front before");
    r.press("cmd-alt-right");
    assert_eq!(page(&mut r), Page::Session(asking.entity_id()), "and forward again");

    // Answered: back in its place.
    r.press("enter");
    r.until("answered", |v| v.session().talk.phase == Phase::Idle);
    assert_eq!(tab_titles(&mut r), names, "back in the order they were opened");

    r.press("cmd-k");
    assert!(r.cx.update(|cx| d.read(cx).searching()), "⌘K opens the search in the window");
    assert_eq!(r.cx.update(|cx| cx.windows().len()), 1, "and no other window");
    r.shot("search");
    r.press("escape");
    assert!(!r.cx.update(|cx| d.read(cx).searching()), "Esc puts it away");

    r.press("cmd-,");
    assert_eq!(page(&mut r), Page::Settings, "⌘, is the settings");
    r.shot("settings");
    assert!(r.cx.update(|cx| d.read(cx).settings_open()), "Settings is a tab");
    go_to_tab(&mut r, 0);
    let first = page(&mut r);
    assert!(r.cx.update(|cx| d.read(cx).settings_open()), "which stays while another is in front");
    r.press("cmd-,");
    r.click("tab-settings-close");
    assert!(!r.cx.update(|cx| d.read(cx).settings_open()), "until its × is pressed");
    assert_eq!(page(&mut r), first, "and the tab in front before comes back");

    let third = r.cx.update(|cx| d.read(cx).tabs(cx)[2].entity_id());
    r.press("cmd-0");
    r.click(("tab", 3usize));
    assert_eq!(page(&mut r), Page::Session(third));
    // The keyboard is in its box: what is typed next is written there.
    r.view = session_named(&mut r, "K3-Third");
    r.write("going on");
    assert_eq!(input(&mut r), "going on");
    go_to_tab(&mut r, 0);
    r.view = session_named(&mut r, "K1-First");
    r.write("here too");
    assert_eq!(input(&mut r), "here too");

    // Six sessions: all of them have a tab, in the order they came.
    for n in ["K4-Four", "K5-Five", "K6-Six"] {
        let one = opening(dir.clone(), stand_in(), Conversation::new(Mode::Plan), false, n);
        r.cx.update(|cx| desk::open_gathered(one, cx));
    }
    let end = Instant::now() + Duration::from_secs(30);
    // Six, all of them ready — one colour — in the order they were opened.
    while r.cx.update(|cx| d.read(cx).sessions().len() < 6 || !d.read(cx).sessions().iter().all(|s| s.read(cx).session().talk.phase == Phase::Idle)) {
        assert!(Instant::now() < end, "never six");
        r.settle();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(tab_titles(&mut r), ["K1-First", "K2-Second", "K3-Third", "K4-Four", "K5-Five", "K6-Six"]);

    // /exit closes the tab, not the window.
    let six = session_named(&mut r, "K6-Six");
    r.view = six.clone();
    r.until("six ready", |v| v.session().talk.phase == Phase::Idle);
    r.on(|w, cx| six.update(cx, |v, cx| v.focus_input(w, cx)));
    r.write("/exit");
    r.press("enter");
    let end = Instant::now() + Duration::from_secs(30);
    while r.cx.update(|cx| d.read(cx).sessions().len()) != 5 {
        assert!(Instant::now() < end, "/exit never closed the tab");
        r.settle();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(r.cx.update(|cx| cx.windows().len()), 1);
}

/// A double click on a tab changes its name, and only its name.
fn a_tab_is_renamed() {
    use serde_json::{Value, json};
    let base = std::env::temp_dir().join(format!("k0-desk-rename-{}", std::process::id()));
    let repo = base.join("home/shop");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    let server = k0_server::start_with(k0_server::Config::scratch(&base), k0_server::services::run::Fake::new()).unwrap();
    unsafe { std::env::set_var("K0_PORT", server.port().to_string()) };
    let client = k0_board_view::api::Client { port: server.port() };
    let story = client.call("POST", "/api/backlog/story", Some(&json!({ "project_path": repo, "title": "Shop" }))).unwrap_or_else(|e| panic!("{}", e.said));
    let (id, key) = (story["id"].as_i64().unwrap(), story["key"].as_str().unwrap().to_string());
    let title = |client: &k0_board_view::api::Client| -> Value {
        client.call("GET", &format!("/api/backlog/story/{id}"), None).unwrap_or_else(|e| panic!("{}", e.said))["story"]["title"].clone()
    };
    let mut of_story = opening(repo.clone(), stand_in(), Conversation::new(Mode::Plan), true, &format!("{key}-Shop"));
    (of_story.story, of_story.attached) = (Some(id), true);
    let alone = opening(repo, stand_in(), Conversation::new(Mode::Plan), true, "Just looking");
    let mut r = desk_rig(vec![of_story, alone]);
    let d = desk_of(&mut r);
    let boxed = |r: &mut Rig| r.cx.update(|cx| d.read(cx).renaming(cx));
    let twice = |r: &mut Rig, name: &str| {
        let view = session_named(r, name);
        r.on(|w, cx| d.update(cx, |d, cx| d.go_to(view.entity_id(), w, cx)));
        let ix = tab_titles(r).iter().position(|t| t == name).unwrap() + 1;
        r.on(|w, cx| {
            w.render_frame(cx);
            w.click_with_options(("tab", ix), gpui_kit::test::ClickOptions::new().with_count(2), cx);
        });
    };

    // The key stays out of the box; what is written takes its place, dashes and capitals by themselves.
    let was = format!("{key}-Shop");
    twice(&mut r, &was);
    assert_eq!(boxed(&mut r), Some((format!("{key}-"), "Shop".into(), None)));
    r.shot("a tab being renamed");
    r.write("new shop front");
    assert_eq!(boxed(&mut r).unwrap().1, "New-Shop-Front", "all of it was selected");
    r.press("escape");
    assert_eq!((boxed(&mut r), tab_titles(&mut r).contains(&was)), (None, true), "Esc leaves it as it was");

    twice(&mut r, &was);
    r.write("new shop front");
    r.press("enter");
    let now = format!("{key}-New-Shop-Front");
    wait_for(&mut r, "the new name", |r| tab_titles(r).contains(&now));
    assert_eq!((boxed(&mut r), title(&client)), (None, json!("New-Shop-Front")), "and on the board");

    // A click somewhere else keeps it too; nothing written changes nothing.
    twice(&mut r, &now);
    r.write("window");
    let away = r.on(|w, cx| {
        w.render_frame(cx);
        w.find("session-body").bounds().center()
    });
    r.on(|w, cx| w.click_at("session-body", away - w.find("session-body").bounds().origin, cx));
    let last = format!("{key}-Window");
    wait_for(&mut r, "kept by a click away", |r| tab_titles(r).contains(&last));
    twice(&mut r, &last);
    r.press("backspace");
    r.press("enter");
    assert_eq!((boxed(&mut r), title(&client)), (None, json!("Window")));

    // With no story there is no key, and the name is written as one likes.
    twice(&mut r, "Just looking");
    assert_eq!(boxed(&mut r), Some((String::new(), "Just looking".into(), None)));
    r.write("Looking again");
    r.press("enter");
    assert!(tab_titles(&mut r).contains(&"Looking again".to_string()));

    // k0 away: the words stay, with why.
    unsafe { std::env::set_var("K0_PORT", "1") };
    twice(&mut r, &last);
    r.write("lost");
    r.press("enter");
    wait_for(&mut r, "why not", |r| shown(r, "tab-name-trouble"));
    assert_eq!(boxed(&mut r).unwrap().1, "Lost");
    r.press("escape");
    assert!(tab_titles(&mut r).contains(&last));
    server.shutdown();
    let _ = std::fs::remove_dir_all(base);
}

fn the_header_and_its_buttons() {
    let one = opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false, "K7-Header");
    let mut r = desk_rig(vec![one]);
    r.until("effort known", |v| v.session().talk.phase == Phase::Idle && !v.session().talk.effort.is_empty());
    assert_eq!(r.view.read_with(&r.cx, |v, _| v.session().talk.effort.clone()), "medium");
    for id in ["effort", "model", "mode", "send"] {
        assert!(shown(&mut r, id), "{id} in the window");
    }
    // The bottom: Send then Mode on the left, Effort and Model on the right.
    let x = |r: &mut Rig, id: &'static str| r.on(|w, cx| {
        w.render_frame(cx);
        f32::from(w.find(id).bounds().origin.x)
    });
    let (send, mode, effort, model) = (x(&mut r, "send"), x(&mut r, "mode"), x(&mut r, "effort"), x(&mut r, "model"));
    assert!(send < mode && mode < effort && effort < model, "{send} {mode} {effort} {model}");
    assert!(Mode::ALL.iter().all(|m| !m.about().is_empty() && !m.about().contains('\n')), "a line each");
    r.click("effort");
    assert_eq!(r.view.read_with(&r.cx, |v, _| v.menu()), Some(k0_desk::session_view::Menu::Effort));
    r.shot("effort");
    r.click(("effort-option", 3usize));
    r.until("xhigh", |v| v.session().talk.effort == "xhigh" && v.session().launch.effort.as_deref() == Some("xhigh"));
    r.click("model");
    r.click(("model-option", 1usize));
    r.until("haiku, as Claude Code says it", |v| v.session().talk.model == "claude-haiku-5-5");
    // A click on Mode goes between Plan and Don't ask, the two in use; no list opens.
    for (mode, name) in [(Mode::Free, "don't ask"), (Mode::Plan, "plan")] {
        r.click("mode");
        r.until("mode", move |v| v.session().talk.mode == mode);
        assert_eq!(r.view.read_with(&r.cx, |v, _| v.menu()), None);
        r.shot(&format!("the composer, mode {name}"));
    }
}

fn alive_while_working() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.until("ready", |v| v.session().talk.phase == Phase::Idle);
    r.write("slow");
    r.press("enter");
    r.until("reading", |v| v.liveness().is_some_and(|l| l.starts_with("Reading session_view.rs · ")));
    assert!(shown(&mut r, "liveness"));
    r.shot("working");
    r.until("quiet", |v| v.liveness().is_some_and(|l| l.starts_with("No news for 1s")));
    r.until("done", |v| v.session().talk.phase == Phase::Idle);
    assert_eq!(r.view.read_with(&r.cx, |v, _| v.liveness()), None);
}

/// A skill named in the answer to a question: the list under `/` opens there as in the message box.
fn the_list_under_a_slash_in_own_words() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.turn("questions");
    r.until("the commands", |v| !v.session().talk.commands.is_empty());
    let ix = last_ask(&r.items());
    let at = |r: &mut Rig| r.view.read_with(&r.cx, |v, _| v.question_at("q2"));
    let words = |r: &mut Rig| r.view.read_with(&r.cx, |v, cx| v.words_text("q2", 1, cx));
    r.click(SharedString::from(format!("choice-{ix}-0-1")));
    assert_eq!(at(&mut r), Some(1), "the keyboard is in the own words of the second question");

    // What k0 does by itself, or a setting, does nothing in an answer: not offered there.
    r.write("/login");
    assert!(!listed(&mut r), "no command of k0's in an answer");
    for _ in 0.."/login".len() {
        r.press("backspace");
    }
    assert_eq!(words(&mut r), Some(String::new()));

    r.write("only the large ones, then /k0");
    assert!(listed(&mut r), "a slash in one's own words opens the list");
    let (list, boxed) = r.on(|w, cx| {
        w.render_frame(cx);
        (w.find("suggestions").bounds(), w.find(("own-words", 1usize)).bounds())
    });
    assert!(list.left() > boxed.left() + px(60.), "on the slash, not at the start of the box: {list:?} in {boxed:?}");
    assert!(list.bottom() <= boxed.top() + px(20.), "above the line being written: {list:?} over {boxed:?}");
    r.shot("the list in one's own words");
    r.press("down");
    r.press("up");
    r.press("enter");
    assert_eq!(words(&mut r).as_deref(), Some("only the large ones, then /k0-work "), "put where it was being written");
    assert!(!listed(&mut r));
    assert_eq!(at(&mut r), Some(1), "Enter took the line: the question is still open");
    assert_eq!(r.phase(), Phase::Waiting, "and nothing was sent");
    assert_eq!(input(&mut r), "", "nor written in the message box");

    // Esc puts it away, and Tab takes a line as well.
    r.write("or /k0");
    assert!(listed(&mut r));
    r.press("escape");
    assert!(!listed(&mut r), "Esc puts the list away");
    r.write("-w");
    assert!(listed(&mut r), "and it comes back with what is typed next");
    r.press("tab");
    assert_eq!(words(&mut r).as_deref(), Some("only the large ones, then /k0-work or /k0-work "));
}

/// The same things done in every box one writes to Claude in come out the same.
fn every_box_is_the_same() {
    let one = |name: &str| opening(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Ask), false, name);
    let mut r = desk_rig(vec![one("K61-Asks"), one("K62-Fix-Login"), one("K62-Twice"), one("K62-Twice")]);
    let asks = session_named(&mut r, "K61-Asks");
    r.view = asks.clone();
    let (id, desk) = (asks.entity_id(), desk_of(&mut r));
    r.on(|w, cx| desk.update(cx, |d, cx| d.go_to(id, w, cx)));
    r.until("ready", |v| v.session().talk.phase == Phase::Idle && !v.session().talk.commands.is_empty());
    let (dir, pdf, _) = files_to_drop("every-box");
    let note = "/api/session/tell?pid=$$&to=";
    for turn in ["", "question", "permission"] {
        let card = !turn.is_empty();
        if card {
            r.turn(turn);
        }
        let ix = if card { last_ask(&r.items()) } else { 0 };
        let asked = match r.items().get(ix) { Some(Item::Ask(a)) => a.request_id.clone(), _ => String::new() };
        let text = |r: &mut Rig| if card { r.view.read_with(&r.cx, |v, cx| v.words_text(&asked, 0, cx)).unwrap_or_default() } else { input(r) };
        let place: ElementId = if card { ("own-words", 0usize).into() } else { "composer-box".into() };
        let picture: ElementId = if card { "own-picture-1".into() } else { ("picture", 1usize).into() };

        drop_on(&mut r, place, std::slice::from_ref(&pdf));
        assert_eq!(text(&mut r), format!("[File: {}] ", pdf.display()), "{turn}: a file");
        r.press("backspace");
        r.press("backspace");
        assert_eq!(text(&mut r), "", "{turn}");
        r.cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&a_screenshot())));
        r.press(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
        assert!(shown(&mut r, picture.clone()), "{turn}: a picture and its thumbnail");
        r.press("backspace");
        r.press("backspace");
        assert!(!shown(&mut r, picture), "{turn}: gone with its name");
        r.write("use /k0-w");
        assert!(listed(&mut r), "{turn}: the list under a slash");
        r.press("tab");
        assert_eq!(text(&mut r), "use /k0-work ", "{turn}");
        r.write("ask @fxlog");
        assert!(listed(&mut r), "{turn}: the list under an at sign");
        if turn == "question" {
            r.shot("the sessions under an at sign in an answer");
        }
        r.press("enter");
        assert_eq!(text(&mut r), "use /k0-work ask @K62-Fix-Login ", "{turn}: the whole name, and nothing sent");

        // A name that could be two sessions: nothing goes and nothing is lost.
        r.write("@K62-Twice");
        r.press("escape");
        let send = |r: &mut Rig| match turn {
            "" => r.click("send"),
            "question" => r.click(("answer", ix)),
            _ => r.click(("no", ix)),
        };
        send(&mut r);
        assert_eq!(text(&mut r), "use /k0-work ask @K62-Fix-Login @K62-Twice", "{turn}: still there");
        assert!(r.items().iter().any(|i| matches!(i, Item::Notice { text, .. } if text.contains("More than one session"))), "{turn}: and why is said");
        for _ in 0.."@K62-Twice".len() {
            r.press("backspace");
        }
        // Nobody answers for k0 here, and that is said after the answer.
        let before = r.items().iter().filter(|i| matches!(i, Item::Claude { .. })).count();
        send(&mut r);
        r.until("sent", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.iter().filter(|i| matches!(i, Item::Claude { .. })).count() > before);
        assert!(said(&r.items()).contains(note), "{turn}: Claude is told how to write to it: {}", said(&r.items()));
        if let Some(Item::Ask(a)) = r.items().get(ix) {
            assert!(!a.answered.as_deref().unwrap_or_default().contains("k0-note"), "the card does not show it: {:?}", a.answered);
        }
    }

    // From the phone, where a name can be written by hand.
    r.turn("question");
    let ix = last_ask(&r.items());
    let Item::Ask(ask) = &r.items()[ix] else { panic!() };
    let AskKind::Questions(questions) = &ask.kind else { panic!() };
    let answers = vec![(questions[0].text.clone(), format!("{} — ask @K62-Fix-Login", questions[0].choices[0].label))];
    let op = k0_engine::relay::Op::Answer { id: ask.request_id.clone(), answers };
    r.on(|w, cx| asks.update(cx, |v, cx| v.obey(op, w, cx))).unwrap();
    r.until("answered", |v| v.session().talk.phase == Phase::Idle);
    assert!(said(&r.items()).contains(note), "{}", said(&r.items()));
    let _ = std::fs::remove_dir_all(dir);
}

fn one_question_after_another() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.turn("questions");
    let ix = last_ask(&r.items());
    let at = |r: &mut Rig| r.view.read_with(&r.cx, |v, _| v.question_at("q2"));
    assert_eq!(at(&mut r), Some(0));
    r.click(SharedString::from(format!("choice-{ix}-0-1")));
    assert_eq!(at(&mut r), Some(1), "the next question comes up by itself");
    assert!(!shown(&mut r, ("answer", ix)) && !shown(&mut r, ("pinned-answer", ix)), "one answer of two: no Answer");
    r.shot("one answer of two, no Answer");
    assert!(shown(&mut r, SharedString::from(format!("choice-{ix}-1-0"))));
    assert!(!shown(&mut r, SharedString::from(format!("choice-{ix}-0-0"))), "the one answered folds");
    assert!(!r.cx.update(|cx| r.view.read(cx).outlined("q2", cx)));
    // The keyboard went with it: what is typed is that question's own words.
    r.write("only the large ones, please");
    assert!(r.cx.update(|cx| r.view.read(cx).outlined("q2", cx)), "own words: the yellow outline");
    assert!(shown(&mut r, ("answer", ix)) && shown(&mut r, ("pinned-answer", ix)), "words alone are an answer");
    for _ in 0.."only the large ones, please".len() {
        r.press("backspace");
    }
    assert!(!shown(&mut r, ("answer", ix)) && !shown(&mut r, ("pinned-answer", ix)), "taken back, Answer goes");
    r.write("only the large ones, please");
    r.click(SharedString::from(format!("choice-{ix}-1-1")));
    r.shot("questions");
    r.click(("answer", ix));
    r.until("answered", |v| v.session().talk.phase == Phase::Idle);
    assert_eq!(
        said(&r.items()),
        r#"yes {"Which colour?":"Blue","Which sizes?":"Large — only the large ones, please"}"#,
        "the choice and the words, both"
    );
}

/// Enter goes to the question left without an answer, also one that was skipped, and sends only
/// when none is.
fn enter_finds_the_question_left() {
    let mut r = rig(std::env::temp_dir(), stand_in(), Conversation::new(Mode::Plan), false);
    r.turn("questions");
    let ix = last_ask(&r.items());
    let view = r.view.clone();
    let at = |r: &mut Rig| r.view.read_with(&r.cx, |v, _| v.question_at("q2"));
    r.on(|w, cx| view.update(cx, |v, cx| v.go_to_question("q2", 1, w, cx)));
    r.write("any");
    r.press("enter");
    assert_eq!(at(&mut r), Some(0), "back to the one skipped");
    assert_eq!(r.phase(), Phase::Waiting);
    // Past its two choices, which Enter would pick, to the box for one's own words.
    r.press("down");
    r.press("down");
    r.press("enter");
    assert_eq!(at(&mut r), Some(0), "the only one missing: Enter on it, empty, stays");
    assert_eq!(r.phase(), Phase::Waiting, "and sends nothing");
    assert!(!shown(&mut r, ("answer", ix)));
    r.write("green");
    r.press("enter");
    r.until("answered", |v| v.session().talk.phase == Phase::Idle);
    assert_eq!(said(&r.items()), r#"yes {"Which colour?":"green","Which sizes?":"any"}"#);
}

fn reading_a_file() {
    // A repository k0's server knows, under the scratch home of a server of our own.
    let base = std::env::temp_dir().join(format!("k0-desk-viewer-{}", std::process::id()));
    let dir = base.join("home/notes");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let notes = dir.join("NOTES.md");
    std::fs::write(&notes, "# Notes\n\nThe total is **right** now.\n\n| Case | Before | After |\n|---|---|---|\n| 10% off | 96.00 | 108.00 |\n\n```js\nexport const total = (a, b) => a + b\n```\n").unwrap();
    let code = dir.join("src/main.rs");
    std::fs::write(&code, "/// Adds.\nfn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n\nfn main() {\n    println!(\"{}\", add(2, 3));\n}\n").unwrap();
    let mut past = Conversation::new(Mode::Edits);
    past.say("Write the notes and fix main.", 0);
    past.items.push(Item::Claude { live: false, text: "Done: `NOTES.md` and `src/main.rs`.".into() });
    for path in [&code, &notes] {
        past.files.push(Touched { target: path.display().to_string(), is_link: false, created: true });
    }
    past.phase = Phase::Idle;
    let mut r = rig(dir.clone(), stand_in(), past, true);
    show_files(&mut r);
    r.click(("file", 0usize));
    let viewer = |r: &mut Rig| r.view.read_with(&r.cx, |v, cx| v.viewer().map(|(v, wide)| (v.read(cx).name(), v.read(cx).is_ready(), wide)));
    r.until("the file", |v| v.viewer().is_some());
    let end = Instant::now() + Duration::from_secs(10);
    while !viewer(&mut r).is_some_and(|v| v.1) {
        assert!(Instant::now() < end);
        r.settle();
    }
    assert_eq!(viewer(&mut r).map(|v| (v.0, v.2)), Some(("NOTES.md".to_string(), false)), "half the width");
    r.shot("a file beside");
    r.click("viewer-wide");
    assert_eq!(viewer(&mut r).map(|v| v.2), Some(true), "the whole width");
    r.shot("a file wide");
    r.click("viewer-wide");
    assert_eq!(viewer(&mut r).map(|v| v.2), Some(false), "and back");

    // Export PDF: k0's server prints it (a fake browser, writing down the page it was handed),
    // the PDF lands in Downloads (a scratch one here), and the viewer says where.
    let fake = k0_server::services::run::Fake::new();
    let printed = Arc::new(std::sync::Mutex::new(String::new()));
    let seen = printed.clone();
    fake.on_run(move |c| {
        let out = c.args.iter().find_map(|a| a.strip_prefix("--print-to-pdf="))?;
        *seen.lock().unwrap() = c.args.last().unwrap().clone();
        std::fs::write(out, b"%PDF-1.4 notes").unwrap();
        std::fs::write(format!("{out}.log"), "14 bytes written to file\n").unwrap();
        Some(k0_server::services::run::Output::success(""))
    });
    let server = k0_server::start_with(k0_server::Config::scratch(&base), fake).unwrap();
    *server.app.svc.pdf.browser.lock().unwrap() = Some("fake-chrome".into());
    let downloads = base.join("Downloads");
    unsafe {
        std::env::set_var("K0_PORT", server.port().to_string());
        std::env::set_var("K0_DESK_DOWNLOADS", &downloads);
    }
    let export = |r: &mut Rig| r.view.read_with(&r.cx, |v, cx| v.viewer().map(|(v, _)| v.read(cx).export().clone()));
    r.click("viewer-export");
    let end = Instant::now() + Duration::from_secs(20);
    while !matches!(export(&mut r), Some(k0_desk::viewer::Export::Saved(_))) {
        assert!(Instant::now() < end, "no PDF: {:?}", export(&mut r));
        r.settle();
    }
    assert_eq!(std::fs::read(downloads.join("NOTES.pdf")).unwrap(), b"%PDF-1.4 notes", "named after the file");
    assert!(printed.lock().unwrap().contains("/files.html?repo="), "{}", printed.lock().unwrap());
    assert!(shown(&mut r, "viewer-pdf-reveal") && shown(&mut r, "viewer-pdf-open"));
    r.shot("a file exported");
    // A second export never overwrites the first.
    r.click("viewer-pdf-dismiss");
    r.click("viewer-export");
    let end = Instant::now() + Duration::from_secs(20);
    while !matches!(export(&mut r), Some(k0_desk::viewer::Export::Saved(_))) {
        assert!(Instant::now() < end);
        r.settle();
    }
    assert!(std::fs::read_dir(&downloads).unwrap().any(|e| e.unwrap().file_name() == "NOTES (2).pdf"));
    server.shutdown();
    unsafe {
        std::env::set_var("K0_PORT", "1");
        std::env::remove_var("K0_DESK_DOWNLOADS");
    }
    r.click(("file", 1usize));
    r.until("the code", |v| v.viewer().is_some());
    let end = Instant::now() + Duration::from_secs(10);
    while !viewer(&mut r).is_some_and(|v| v.1 && v.0 == "main.rs") {
        assert!(Instant::now() < end);
        r.settle();
    }
    r.shot("code beside");
    r.click("viewer-close");
    assert!(viewer(&mut r).is_none());
    let _ = std::fs::remove_dir_all(base);
}

fn settings_and_sizes() {
    use k0_desk::settings::{self, ThemeChoice};
    let one = opening(std::env::temp_dir(), None, Conversation::new(Mode::Plan), false, "K8-Settings");
    let mut r = desk_rig(vec![one]);
    let size = |r: &mut Rig| r.cx.update(|cx| (settings::get(cx).font_size, f32::from(Theme::global(cx).font_size)));
    let start = size(&mut r).0;
    r.press("cmd-=");
    assert_eq!(size(&mut r), (start + 1., start + 1.), "⌘+ grows everything");
    assert!(settings::read().0.font_size == start + 1., "and is kept");
    r.press("cmd--");
    r.press("cmd--");
    assert_eq!(size(&mut r), (start - 1., start - 1.), "⌘− shrinks it");

    r.press("cmd-,");
    r.click("theme-dark");
    assert_eq!(r.cx.update(|cx| Theme::global(cx).mode), ThemeMode::Dark);
    assert_eq!(settings::read().0.theme, ThemeChoice::Dark, "the page writes the file");
    r.click("notifications-off");
    assert!(!settings::read().0.notifications, "notifications are switched off from the page");
    r.click("notifications-on");
    assert!(!settings::read().0.handover_autostart, "handovers wait for a click unless switched on");
    // Further down the page: scrolled to, as a person would.
    r.on(|w, cx| {
        w.render_frame(cx);
        w.scroll("notifications-on", ScrollDelta::Pixels(point(px(0.), px(-200.))), cx);
    });
    r.click("handover-autostart-on");
    assert!(settings::read().0.handover_autostart, "handovers start by themselves once switched on");
    r.click("handover-autostart-off");
    assert!(!settings::read().0.handover_autostart);
    assert!(settings::read().0.closing_summary, "the closing summary is on until switched off");
    r.on(|w, cx| {
        w.render_frame(cx);
        w.scroll("handover-autostart-on", ScrollDelta::Pixels(point(px(0.), px(-300.))), cx);
    });
    r.shot("settings, the closing summary");
    r.click("closing-summary-off");
    assert!(!settings::read().0.closing_summary);
    r.click("closing-summary-on");
    assert!(settings::read().0.notifications);
    r.shot("settings dark");

    // What Claude does: it edits the file, and the window follows.
    std::fs::write(settings::file(), r#"{ "theme": "light", "font_family": "System", "font_size": 20 }"#).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        r.settle();
        r.cx.advance_clock(Duration::from_millis(500));
        let now = r.cx.update(|cx| (f32::from(Theme::global(cx).font_size), Theme::global(cx).mode));
        if now == (20., ThemeMode::Light) {
            break;
        }
        assert!(Instant::now() < end, "the change on disk never showed: {now:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
    r.shot("settings from the file");
    r.cx.update(|cx| settings::change(cx, |s| *s = settings::Settings::default()));
}

/// A made-up conversation with one of everything, for the pictures.
fn the_gallery() {
    if std::env::var_os("K0_DESK_SHOTS").is_none() {
        return;
    }
    let mut past = Conversation::new(Mode::Edits);
    past.model = "claude-opus-5-5".into();
    past.context_used = Some(330_000);
    past.context_window = Some(1_000_000);
    past.say("The sum is wrong in the totals page. Find out why and fix it.", 0);
    for (name, about, state) in [
        ("Grep", "fn total", ToolState::Done),
        ("Read", "src/totals.js", ToolState::Done),
        ("Edit", "src/totals.js", ToolState::Done),
        ("Bash", "Run the tests", ToolState::Running),
    ] {
        past.items.push(Item::Tool {
            id: name.into(),
            name: name.into(),
            about: about.into(),
            output: String::new(),
            state,
            steps: 0,
        });
    }
    past.items
        .insert(1, Item::Claude { live: false, text: "I'll look at how the total is put together first.".into() });
    past.items.push(Item::Claude { live: false, text: include_str!("gallery.md").into() });
    for (target, is_link, created) in [
        ("src/totals.js", false, false),
        ("test/totals.test.js", false, true),
        ("https://claude.ai/code/artifact/1", true, true),
    ] {
        past.files.push(Touched { target: target.into(), is_link, created });
    }
    past.phase = Phase::Idle;
    let mut other = Conversation::new(Mode::Plan);
    other.phase = Phase::Off;
    let mut r = desk_rig(vec![
        opening(std::env::temp_dir(), None, other, true, "K12-Asleep-Elsewhere"),
        opening(std::env::temp_dir(), stand_in(), past, true, "K42-Fix-The-Totals"),
    ]);
    r.shot("gallery");
}

/// The tour with the real one: a question, a plan, an edit, the file that came out of it.
fn the_real_thing(folder: PathBuf) {
    let mut r = rig(folder, find_claude(), Conversation::new(Mode::Plan), false);
    r.until("ready", |v| v.session().talk.phase == Phase::Idle);
    r.turn(
        "Ask me with AskUserQuestion which name I prefer for the function in sum.js, add or plus. \
         Then plan, in a few lines with a small table, how to rename it to that and make it really add, \
         plus a NOTES.md with one line. Present the plan.",
    );
    r.shot("question");
    let ix = last_ask(&r.items());
    r.click(SharedString::from(format!("choice-{ix}-0-1")));
    r.shot("picked");
    r.click(("answer", ix));
    r.until("plan", |v| v.session().talk.phase == Phase::Waiting);
    r.shot("plan");
    let ix = last_ask(&r.items());
    r.click(("go-edits", ix));
    let mut asked = 0;
    loop {
        r.until("the work", |v| matches!(v.session().talk.phase, Phase::Waiting | Phase::Idle));
        if r.phase() == Phase::Idle {
            break;
        }
        asked += 1;
        if asked == 1 {
            r.shot("permission");
        }
        let ix = last_ask(&r.items());
        r.click(("allow", ix));
    }
    r.shot("finished");
    let view = r.view.clone();
    let files = r.cx.update(|cx| view.read(cx).session().talk.files.clone());
    assert!(files.iter().any(|f| f.target.ends_with("NOTES.md") && f.created), "{files:?}");
    println!("the real Claude Code: done, {asked} permissions asked");
}

/// Two real Claudes, in `K0_DESK_TALK=<folder>`, with a k0 of their own in it: one asks the other
/// what only it can read, then has it do something because the person's words say so.
fn two_real_claudes(folder: PathBuf) {
    use k0_server::services::run::{Child, Cmd, HttpReq, HttpResp, Output, Real, Runner, SpawnOpts};
    /// The real processes to look at, and nothing started, stopped or fetched.
    struct Looks;
    impl Runner for Looks {
        fn run(&self, cmd: &Cmd) -> Output {
            if cmd.program.ends_with("/ps") { Real.run(cmd) } else { Output::failure(1, "not in a trial") }
        }
        fn spawn(&self, _: &Cmd, _: &SpawnOpts) -> Result<Child, String> {
            Err("not in a trial".into())
        }
        fn signal(&self, pid: i32, sig: i32) -> Result<(), i32> {
            if sig == 0 { Real.signal(pid, 0) } else { Err(1) }
        }
        fn http(&self, _: &HttpReq) -> Result<HttpResp, String> {
            Err("not in a trial".into())
        }
    }
    let port = 46000 + (std::process::id() % 900) as u16;
    let (one, two) = (folder.join("one"), folder.join("two"));
    for dir in [&one, &two, &folder.join("k0")] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(two.join("colour.txt"), "teal\n").unwrap();
    std::fs::write(folder.join("k0/config.json"), r#"{"terminal": "k0-desk"}"#).unwrap();
    let server = k0_server::start_with(
        k0_server::Config {
            port,
            k0_home: folder.join("k0"),
            db: folder.join("k0/k0.db"),
            config: folder.join("k0/config.json"),
            // Where Claude Code says which sessions are running.
            home: k0_engine::launch::home(),
            root: folder.clone(),
            cloud: false,
            installed: false,
        },
        Arc::new(Looks),
    )
    .unwrap();
    unsafe { std::env::set_var("K0_PORT", port.to_string()) };
    let asks = opening(one, find_claude(), Conversation::new(Mode::Plan), false, "K91-Asks");
    let mut knows = opening(two.clone(), find_claude(), Conversation::new(Mode::Free), false, "K1-Knows");
    knows.launch.mode = Mode::Free;
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&two).status().unwrap().success());
    let made = k0_server::testing::call(&server.app, "POST", "/api/backlog/story", Some(serde_json::json!({"project_path": two, "title": "Knows"}))).1;
    let story = made["id"].as_i64().expect("a story");
    server.app.db.lock().unwrap().attach_session(story, &knows.launch.session_id, None).unwrap();
    server.app.db.lock().unwrap().set_terminal_window(story, Some(&format!("desk:{}", knows.launch.session_id))).unwrap();
    knows.story = Some(story);
    knows.attached = true;
    let mut r = desk_rig(vec![asks, knows]);
    r.cx.update(k0_desk::link::start);
    let (a, b) = (session_named(&mut r, "K91-Asks"), session_named(&mut r, "K1-Knows"));
    let show = |r: &mut Rig| {
        for (who, v) in [("K91", &a), ("K1", &b)] {
            let items = r.cx.update(|cx| v.read(cx).session().talk.items.clone());
            items.iter().for_each(|i| println!("{who} {i:?}"));
        }
    };
    let id = a.entity_id();
    let desk = desk_of(&mut r);
    r.on(|w, cx| desk.update(cx, |d, cx| d.go_to(id, w, cx)));
    r.view = a.clone();
    r.until("ready", |v| v.session().talk.phase == Phase::Idle);
    // k0 has to know both tabs: the app tells it every couple of seconds.
    for _ in 0..60 {
        r.settle();
        std::thread::sleep(Duration::from_millis(50));
    }
    let heard = |n: usize| move |v: &SessionView| {
        v.session().talk.phase == Phase::Idle && v.session().talk.items.iter().filter(|i| matches!(i, Item::Session { .. })).count() >= n
    };
    r.write("Ask @K1-Knows which colour is written in the file colour.txt of its folder, then tell me the colour. ");
    r.press("enter");
    r.until("an answer from the other", heard(1));
    show(&mut r);
    assert!(said(&r.items()).to_lowercase().contains("teal"), "{}", said(&r.items()));
    r.write("Have @K1-Knows create a file done.txt in its folder with the word yes in it, and tell me when it is there. ");
    r.press("enter");
    r.until("the work done", heard(2));
    show(&mut r);
    assert_eq!(std::fs::read_to_string(two.join("done.txt")).unwrap().trim(), "yes");
    println!("two real Claudes: they talked, and one worked for the other");
    let state = || k0_server::testing::call(&server.app, "GET", &format!("/api/backlog/story/{story}"), None).1["story"]["state"].clone();
    assert_ne!(state(), "Done");
    r.write("Now close @K1-Knows: its story is finished. ");
    r.press("enter");
    let end = Instant::now() + Duration::from_secs(300);
    while state() != "Done" || r.cx.update(|cx| desk.read(cx).sessions().len()) > 1 {
        if Instant::now() > end {
            show(&mut r);
            panic!("never closed: {}", state());
        }
        r.settle();
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("and the other closed its story, and its tab, by itself");
    server.shutdown();
}

/// There and back with a real board and a real terminal: `K0_DESK_BOARD=<port>` of a k0 made for
/// the purpose, with one story in it. A terminal window opens on the screen, and is closed again.
fn the_board(port: u16) {
    let board = k0_engine::board::Board::at(port);
    let story = |r: &mut Rig, what: &str, ok: &dyn Fn(&k0_engine::board::Story) -> bool| {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            r.settle();
            let story = board.stories().unwrap().remove(0);
            if ok(&story) {
                println!("  board: {what} — {} {:?} alive {}", story.key, story.session_id, story.alive);
                return story;
            }
            assert!(Instant::now() < end, "the board never said: {what}: {story:?}");
            std::thread::sleep(Duration::from_millis(250));
        }
    };
    let mut r = rig(std::env::temp_dir(), None, Conversation::new(Mode::Plan), false);
    // The one window, with the board on k0's port and the search over it.
    r.cx.update(desk::open_window);
    let launcher = loop {
        r.settle();
        if let Some((window, _)) = r.cx.update(|cx| desk::desk(cx)) {
            break window;
        }
    };
    let wait = |r: &mut Rig, what: &str, ok: &dyn Fn(&mut Rig) -> bool| {
        let end = Instant::now() + Duration::from_secs(90);
        while !ok(r) {
            assert!(Instant::now() < end, "never: {what}");
            r.settle();
            std::thread::sleep(Duration::from_millis(30));
        }
    };
    let ready = |r: &mut Rig| {
        wait(r, "a session window", &|r| !r.cx.update(|cx| desk::windows(cx)).is_empty());
        let (window, view) = r.cx.update(|cx| desk::windows(cx)).remove(0);
        (r.window, r.view) = (window, view);
    };
    let press = |r: &mut Rig, id: (&'static str, usize)| {
        r.window = launcher;
        r.press("cmd-0");
        r.press("cmd-k");
        wait(r, "the stories", &|r| {
            r.on(|w, cx| {
                w.render_frame(cx);
                w.try_find(id).is_some()
            })
        });
        r.shot("stories");
        r.click(id);
    };

    press(&mut r, ("found-go", 0));
    ready(&mut r);
    r.until("awake", |v| v.session().talk.phase == Phase::Idle);
    story(&mut r, "the window's session is the story's", &|s| s.alive && s.session_id.is_some());
    r.turn("Remember the word TANGERINE. Reply only: ok");
    r.write("/terminal");
    r.press("enter");
    wait(&mut r, "the window gone", &|r| r.cx.update(|cx| desk::windows(cx)).is_empty());
    let there = story(&mut r, "the terminal has it", &|s| s.alive && !s.busy);
    let id = there.session_id.clone().unwrap();
    assert!(k0_engine::launch::open_elsewhere(&id, None).is_some());

    press(&mut r, ("found-go", 0));
    ready(&mut r);
    assert_eq!(r.items().len(), 2, "the past came along: {:?}", r.items());
    r.turn("Which word? Only the word.");
    assert!(said(&r.items()).contains("TANGERINE"), "{}", said(&r.items()));
    story(&mut r, "the window has it back", &|s| s.alive && s.session_id.as_ref() == Some(&id));
    println!("ok: window, terminal, window, one conversation");
}

// ── The board in the window, k0's pages, and which k0 serves ─────────────────────────────

const BOARD_FIXTURE: &str = include_str!("../../board/tests/fixtures/board.json");

/// A stand-in for a k0 on a port of its own: the board from the board's fixture (its repositories
/// moved under `root`), k0's pages answering 501 until the test gives them an answer, and every
/// write kept. It sends no `Server` header, as the old k0's Node server does not.
struct OldK0 {
    port: u16,
    asked: Arc<std::sync::Mutex<Vec<(String, String, serde_json::Value)>>>,
    pages: Arc<std::sync::Mutex<std::collections::HashMap<String, serde_json::Value>>>,
}

/// Text as it goes between the quotes of a JSON string: a Windows path's backslashes escaped.
fn json_inner(text: &str) -> String {
    let quoted = serde_json::to_string(text).unwrap();
    quoted[1..quoted.len() - 1].to_string()
}

fn old_k0(root: &std::path::Path) -> OldK0 {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(port >= 47000);
    let board: serde_json::Value =
        serde_json::from_str(&BOARD_FIXTURE.replace("/tmp/k0-board-fixture/", &json_inner(&format!("{}/", root.display())))).unwrap();
    for c in board["columns"].as_array().unwrap() {
        std::fs::create_dir_all(c["path"].as_str().unwrap()).unwrap();
    }
    let asked = Arc::new(std::sync::Mutex::new(Vec::<(String, String, serde_json::Value)>::new()));
    let pages = Arc::new(std::sync::Mutex::new(std::collections::HashMap::<String, serde_json::Value>::new()));
    let (kept, given) = (asked.clone(), pages.clone());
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
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let plain = path.split('?').next().unwrap_or("").to_string();
            let page = plain.trim_start_matches("/api/").to_string();
            let (code, answer) = match (method.as_str(), plain.as_str()) {
                ("GET", "/api/board") => (200, given.lock().unwrap().get("board").unwrap_or(&board).clone()),
                ("GET", "/api/status") => (200, serde_json::json!({ "urgent": null, "waiting": [], "mode": null })),
                ("GET", "/api/projects") => (200, board["projects"].clone()),
                ("GET", "/api/changelog" | "/api/usage" | "/api/whatsnew" | "/api/files") => match given.lock().unwrap().get(&page) {
                    Some(v) => (200, v.clone()),
                    None => (501, serde_json::json!({ "error": "not yet" })),
                },
                ("GET", p) if p.ends_with("/whereabouts") => (200, given.lock().unwrap().get(&page).cloned().unwrap_or_default()),
                _ => {
                    kept.lock().unwrap().push((method.clone(), path.clone(), body.clone()));
                    (200, serde_json::json!({ "ok": true }))
                }
            };
            let text = answer.to_string();
            let _ = write!(stream, "HTTP/1.0 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{text}", text.len());
        }
    });
    OldK0 { port, asked, pages }
}

/// The one window, on the board, reading k0 from `port`, with no session yet.
fn board_rig(port: u16, dark: bool) -> Rig {
    unsafe { std::env::set_var("K0_PORT", port.to_string()) };
    let mut cx = app();
    cx.update(|cx| {
        k0_desk::settings::init(cx);
        k0_desk::settings::change(cx, |s| {
            *s = k0_desk::settings::Settings::default();
            s.theme = if dark { k0_desk::settings::ThemeChoice::Dark } else { k0_desk::settings::ThemeChoice::Light };
        });
        if dark {
            Theme::change(ThemeMode::Dark, None, cx);
            k0_desk::look::paint(cx);
        }
        desk::open_window(cx);
    });
    let end = Instant::now() + Duration::from_secs(30);
    let window = loop {
        cx.run_until_parked();
        if let Some((window, _)) = cx.update(|cx| desk::desk(cx)) {
            break window;
        }
        assert!(Instant::now() < end, "the window never opened");
        std::thread::sleep(Duration::from_millis(10));
    };
    cx.simulate_window_scale_factor_change(window, 2.);
    // `view` is a placeholder until a session opens: the board has none.
    let view = placeholder(&mut cx);
    let mut r = Rig { cx, window, view, shots: 0 };
    let d = desk_of(&mut r);
    wait_for(&mut r, "the board read", |r| {
        let d = d.clone();
        r.cx.update(|cx| d.read(cx).board_view().read(cx).board().is_some())
    });
    r
}

/// `Rig::view` is a session; the board has none yet. A session window that is put away at once
/// stands in until one opens.
fn placeholder(cx: &mut HeadlessAppContext) -> Entity<SessionView> {
    let opening = opening(std::env::temp_dir(), None, Conversation::new(Mode::Plan), false, "placeholder");
    let mut made = None;
    let window = cx
        .open_window(size(px(400.), px(300.)), |window, cx| {
            let view = cx.new(|cx| SessionView::new(opening, window, cx));
            made = Some(view.clone());
            cx.new(|cx| base::Root::new(view, window, cx))
        })
        .unwrap();
    let _ = window.update(cx, |_, window, _| window.remove_window());
    made.unwrap()
}

fn wait_for(r: &mut Rig, what: &str, ok: impl Fn(&mut Rig) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !ok(r) {
        assert!(Instant::now() < end, "never: {what}");
        r.settle();
        r.on(|w, cx| w.render_frame(cx));
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn emit(r: &mut Rig, event: k0_board_view::BoardEvent) {
    let d = desk_of(r);
    let board = r.cx.update(|cx| d.read(cx).board_view().clone());
    r.on(|_, cx| board.update(cx, |_, cx| cx.emit(event)));
}

fn first_said(r: &mut Rig, view: &Entity<SessionView>) -> String {
    r.cx.update(|cx| {
        view.read(cx)
            .session()
            .talk
            .items
            .iter()
            .find_map(|i| match i {
                Item::You { text, .. } => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default()
    })
}

fn the_board_in_the_window(dark: bool) {
    let root = std::env::temp_dir().join(format!("k0-desk-board-{}-{dark}", std::process::id()));
    let k0 = old_k0(&root);
    let mut r = board_rig(k0.port, dark);
    let d = desk_of(&mut r);
    assert_eq!(page(&mut r), Page::Board);
    r.shot(if dark { "board dark" } else { "board" });

    // Under an `@`, the stories somebody can be asked about: with a session, and not over.
    r.cx.update(|cx| {
        let near = k0_desk::peers::all(d.entity_id(), "", cx);
        let stories = d.read(cx).board_view().read(cx).board().unwrap().stories().to_vec();
        let mut expected = 0;
        for s in &stories {
            let over = matches!(s.state.as_str(), "Done" | "Postponed" | "Discarded");
            let offered = near.iter().find(|n| n.peer.story == Some(s.id));
            assert_eq!(offered.is_some(), s.session_id.is_some() && !over, "{} {} {:?}", s.key, s.state, s.session_id);
            if let Some(n) = offered {
                assert!(n.peer.name.starts_with(&format!("{}-", s.key)), "{}", n.peer.name);
                expected += 1;
            }
        }
        assert!(expected > 0 && expected < stories.len(), "{expected} of {}", stories.len());
    });

    // ⌘K on the board is the window's one search, not the board's own finder.
    r.press("cmd-k");
    assert!(r.cx.update(|cx| d.read(cx).searching()), "⌘K on the board opens the one search");
    assert!(!shown(&mut r, "finder"), "and not the board's finder beside it");
    r.write("menubar");
    assert!(shown(&mut r, ("found-go", 0usize)), "the board's finder ranks the stories in it");
    r.shot(if dark { "search dark" } else { "search" });
    // Enter goes to work on the first story found: a tab, on that story.
    r.press("enter");
    wait_for(&mut r, "a tab for K17", |r| r.cx.update(|cx| d.read(cx).sessions().len() == 1));
    let k17 = r.cx.update(|cx| d.read(cx).sessions()[0].clone());
    assert_eq!(r.cx.update(|cx| k17.read(cx).story()), Some(5));
    assert_eq!(page(&mut r), Page::Session(k17.entity_id()));
    r.view = k17.clone();
    r.until("K17 ready", |v| v.session().talk.phase == Phase::Idle);
    r.shot(if dark { "session dark" } else { "session" });

    // ⌘0 is the board, from anywhere; ⌘= is the text, not the board's zoom.
    r.press("cmd-0");
    assert_eq!(page(&mut r), Page::Board);
    let (size, zoom) = r.cx.update(|cx| (k0_desk::settings::get(cx).font_size, d.read(cx).board_view().read(cx).zoom()));
    r.on(|w, cx| {
        let board = desk::desk(cx).unwrap().1.read(cx).board_view().clone();
        let focus = board.read(cx).focus_handle(cx);
        focus.focus(w, cx);
    });
    r.press("cmd-=");
    let (size2, zoom2) = r.cx.update(|cx| (k0_desk::settings::get(cx).font_size, d.read(cx).board_view().read(cx).zoom()));
    assert!(size2 > size, "⌘= on the board makes the text bigger: {size} → {size2}");
    assert_eq!(zoom, zoom2, "and leaves the board's zoom alone");
    r.press("cmd--");
    r.press("cmd-0");
    assert_eq!(page(&mut r), Page::Board, "⌘0 on the board is still the board");

    // A next-step button: a session that opens by sending its line, tied to its story.
    let k18 = root.join("k0-desk");
    emit(
        &mut r,
        k0_board_view::BoardEvent::RunCommand { story_id: Some(6), project: k18.clone(), command: "k0-plan".into(), line: "/k0-plan K18".into() },
    );
    wait_for(&mut r, "a tab for K18", |r| r.cx.update(|cx| d.read(cx).sessions().len() == 2));
    let plan = r.cx.update(|cx| d.read(cx).sessions().iter().find(|s| s.read(cx).story() == Some(6)).cloned()).expect("K18's tab");
    assert_eq!(r.cx.update(|cx| plan.read(cx).title()), "K18-Search-Everything");
    r.view = plan.clone();
    r.until("the line sent", |v| v.session().talk.phase == Phase::Idle && v.session().talk.items.len() >= 2);
    assert_eq!(first_said(&mut r, &plan), "/k0-plan K18");
    let asked = k0.asked.clone();
    wait_for(&mut r, "k0 told", |_| {
        asked.lock().unwrap().iter().any(|(m, p, b)| m == "POST" && p == "/api/backlog/story/6/attach" && b["command"] == "k0-plan")
    });
    // Pressed again on a story with a tab: the line goes to that tab.
    emit(
        &mut r,
        k0_board_view::BoardEvent::RunCommand { story_id: Some(6), project: k18.clone(), command: "k0-plan".into(), line: "/k0-plan K18".into() },
    );
    assert_eq!(r.cx.update(|cx| d.read(cx).sessions().len()), 2, "no second tab for the same story");
    assert_eq!(page(&mut r), Page::Session(plan.entity_id()));

    // OpenStory of a story with a tab brings that tab forward.
    let k17_session = r.cx.update(|cx| k17.read(cx).session().launch.session_id.clone());
    emit(&mut r, k0_board_view::BoardEvent::OpenStory { story_id: 5, session_id: Some(k17_session), project: k18.clone() });
    assert_eq!(page(&mut r), Page::Session(k17.entity_id()));

    // The files of a repository: all of them, the changed ones first, whatever their kind.
    let repo = root.join("files-repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| std::process::Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap();
    git(&["init", "-q"]);
    std::fs::write(repo.join("same.rs"), "fn same() {}\n").unwrap();
    std::fs::write(repo.join("gone.rs"), "fn gone() {}\n").unwrap();
    git(&["add", "-A"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "commit", "-qm", "first"]);
    std::fs::remove_file(repo.join("gone.rs")).unwrap();
    std::fs::create_dir_all(repo.join("new folder")).unwrap();
    std::fs::write(repo.join("new folder/caffè.rs"), "fn caffe() {}\n").unwrap();
    std::fs::write(repo.join("new folder/NOTES.md"), "# Notes\n\nWritten by the test.\n").unwrap();
    emit(&mut r, k0_board_view::BoardEvent::OpenFiles { project: repo.clone() });
    assert_eq!(page(&mut r), Page::Other);
    wait_for(&mut r, "the files", |r| shown(r, ("page-file", 3usize)));
    assert!(!shown(&mut r, ("page-file", 4usize)), "each file once");
    let extra = r.cx.update(|cx| d.read(cx).extra().cloned()).unwrap();
    let listed = r.cx.update(|cx| match extra.read(cx).loaded() {
        k0_desk::pages::Loaded::Files(list) => list.iter().map(|f| (f.path.clone(), f.state)).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    });
    use k0_desk::pages::FileState;
    for one in [("gone.rs", FileState::Deleted), ("new folder/caffè.rs", FileState::New), ("new folder/NOTES.md", FileState::New)] {
        assert!(listed[..3].contains(&(one.0.to_string(), one.1)), "{one:?} in {listed:?}");
    }
    assert_eq!(listed[3], ("same.rs".to_string(), FileState::Same));
    r.shot(if dark { "every file dark" } else { "every file" });
    r.click("page-only-modified");
    assert!(shown(&mut r, ("page-file", 2usize)) && !shown(&mut r, ("page-file", 3usize)), "the changed ones alone");
    r.click("page-only-modified");
    // One that is there: the notes.
    let notes = listed.iter().position(|f| f.0.ends_with("NOTES.md")).unwrap();
    r.click(("page-file", notes));
    wait_for(&mut r, "the file beside", |r| r.cx.update(|cx| extra.read(cx).file().is_some_and(|f| f.read(cx).is_ready())));
    r.shot(if dark { "files dark" } else { "files" });

    // k0's pages: a calm "not yet" while the server answers 501, then the real thing.
    for (page_name, fixture) in [
        ("changelog", include_str!("fixtures/changelog.json")),
        ("usage", include_str!("fixtures/usage.json")),
        ("whatsnew", include_str!("fixtures/whatsnew.json")),
    ] {
        k0.pages.lock().unwrap().remove(page_name);
        emit(&mut r, k0_board_view::BoardEvent::OpenPage { page: page_name.into() });
        assert_eq!(page(&mut r), Page::Other);
        let extra = r.cx.update(|cx| d.read(cx).extra().cloned()).unwrap();
        wait_for(&mut r, "not yet", |r| r.cx.update(|cx| *extra.read(cx).loaded() == k0_desk::pages::Loaded::NotYet));
        assert!(shown(&mut r, "page-empty"));
        r.shot(&format!("{page_name} not yet{}", if dark { " dark" } else { "" }));
        k0.pages.lock().unwrap().insert(page_name.into(), serde_json::from_str(fixture).unwrap());
        emit(&mut r, k0_board_view::BoardEvent::OpenPage { page: page_name.into() });
        let extra = r.cx.update(|cx| d.read(cx).extra().cloned()).unwrap();
        wait_for(&mut r, page_name, |r| r.cx.update(|cx| matches!(extra.read(cx).loaded(), k0_desk::pages::Loaded::Data(_))));
        assert!(!shown(&mut r, "page-empty"), "{page_name} has something to show");
        r.shot(&format!("{page_name}{}", if dark { " dark" } else { "" }));
    }
    assert!(
        k0.asked.lock().unwrap().iter().any(|(m, p, _)| m == "POST" && p == "/api/whatsnew/seen"),
        "What's New read is What's New seen"
    );
    r.click("tab-page-close");
    assert_eq!(page(&mut r), Page::Board);
    assert!(r.cx.update(|cx| d.read(cx).extra().is_none()));
    assert_eq!(r.cx.update(|cx| cx.windows().len()), 1, "never a second window");

    r.press("cmd-,");
    r.shot(if dark { "settings dark" } else { "settings" });
    r.press("cmd-,");
    let _ = std::fs::remove_dir_all(root);
}

/// `K0_DESK_LIVE=<port>`: the window against a live Rust k0-server the person started on scratch
/// paths (sandboxed, see docs/mac.md). The board, a note open with its arrows, the list, a file
/// from the board, k0's pages, the settings — and a story started in a tab with the stand-in,
/// which k0 then ties to its story. `K0_DESK_LIVE_FILE` is a document to open from the board,
/// `K0_DESK_LIVE_NOTE` the id of a note with arrows, `K0_DESK_LIVE_START` `<story id>:<folder>`
/// of a story with no session.
fn the_live_board(port: u16, dark: bool) {
    let sfx = if dark { " dark" } else { "" };
    let mut r = board_rig(port, dark);
    let d = desk_of(&mut r);
    assert!(r.cx.update(|cx| d.read(cx).board_view().read(cx).notice().is_none()), "no notice: the board is ours");
    r.shot(&format!("live board{sfx}"));

    if let Ok(id) = std::env::var("K0_DESK_LIVE_NOTE") {
        let note = SharedString::from(format!("note-{id}"));
        wait_for(&mut r, "the note", |r| shown(r, note.clone()));
        r.on(|w, cx| {
            w.render_frame(cx);
            w.hover(note.clone(), cx);
        });
        for _ in 0..8 {
            r.cx.advance_clock(Duration::from_millis(50));
            r.settle();
        }
        assert!(shown(&mut r, SharedString::from(format!("done-{id}"))), "the note opens with its buttons");
        r.shot(&format!("live note open with its arrows{sfx}"));
        r.click("list");
        r.shot(&format!("live list{sfx}"));
        r.click(SharedString::from(format!("story-{id}")));
        r.shot(&format!("live list story panel{sfx}"));
        r.click("kanban");
    }

    if let Some(file) = std::env::var_os("K0_DESK_LIVE_FILE") {
        emit(&mut r, k0_board_view::BoardEvent::OpenFile { path: PathBuf::from(file) });
        wait_for(&mut r, "the file over the board", |r| shown(r, "board-file-export"));
        for _ in 0..6 {
            r.settle();
        }
        r.shot(&format!("live file from the board{sfx}"));
        r.click("board-file-close");
    }

    for page_name in ["usage", "changelog", "whatsnew"] {
        emit(&mut r, k0_board_view::BoardEvent::OpenPage { page: page_name.into() });
        assert_eq!(page(&mut r), Page::Other);
        let extra = r.cx.update(|cx| d.read(cx).extra().cloned()).unwrap();
        wait_for(&mut r, page_name, |r| r.cx.update(|cx| *extra.read(cx).loaded() != k0_desk::pages::Loaded::Loading));
        let got = r.cx.update(|cx| extra.read(cx).loaded().clone());
        assert!(matches!(got, k0_desk::pages::Loaded::Data(_)), "{page_name} from the Rust server: {got:?}");
        r.shot(&format!("live {page_name}{sfx}"));
        r.click("tab-page-close");
    }
    r.press("cmd-,");
    r.shot(&format!("live settings{sfx}"));
    r.press("cmd-,");

    if let Some((id, folder)) = std::env::var("K0_DESK_LIVE_START").ok().and_then(|v| v.split_once(':').map(|(a, b)| (a.to_string(), b.to_string()))) {
        let id: i64 = id.parse().unwrap();
        emit(&mut r, k0_board_view::BoardEvent::OpenStory { story_id: id, session_id: None, project: PathBuf::from(&folder) });
        wait_for(&mut r, "a tab for the story", |r| r.cx.update(|cx| d.read(cx).sessions().len() == 1));
        let tab = r.cx.update(|cx| d.read(cx).sessions()[0].clone());
        assert_eq!(r.cx.update(|cx| tab.read(cx).story()), Some(id));
        r.view = tab.clone();
        r.until("the stand-in awake", |v| v.session().talk.phase == Phase::Idle);
        r.shot(&format!("live session{sfx}"));
        // k0 knows the story has this session now.
        let sid = r.cx.update(|cx| tab.read(cx).session().launch.session_id.clone());
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let a = k0_desk::serving::get(port, &format!("/api/backlog/story/{id}")).unwrap();
            let v = a.json();
            if v.to_string().contains(&sid) {
                println!("  k0 ties {sid} to story {id}");
                break;
            }
            assert!(Instant::now() < end, "k0 never tied the session to its story: {v}");
            r.settle();
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// Which k0 serves: ours on a free port, the old one left alone with a Switch beside it.
fn the_embedded_server() {
    use k0_desk::serving::{self, ServerRole};
    // A free port: ours starts there, on scratch paths, and the board reads from it.
    let home = std::env::temp_dir().join(format!("k0-desk-serve-{}", std::process::id()));
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert!(port >= 47000);
    let mut r = board_rig_starting(port, &home);
    let d = desk_of(&mut r);
    wait_for(&mut r, "ours serving", |r| r.cx.update(|cx| serving::role(cx) == ServerRole::Serving));
    assert_eq!(serving::probe(port), serving::Listener::Rust);
    assert!(home.join("k0/k0.db").is_file(), "on the scratch home, never ~/.k0");
    let board = r.cx.update(|cx| d.read(cx).board_view().clone());
    wait_for(&mut r, "the board from ours", |r| r.cx.update(|cx| board.read(cx).board().is_some()));
    assert!(r.cx.update(|cx| board.read(cx).notice().is_none()), "no notice when the board is ours");
    r.cx.update(|cx| serving::stop(cx));
    drop(r);

    // The old k0 on the port: nothing of ours starts, the board says so, the switch asks first.
    let root = std::env::temp_dir().join(format!("k0-desk-old-{}", std::process::id()));
    let k0 = old_k0(&root);
    let mut r = board_rig_starting(k0.port, &home);
    let d = desk_of(&mut r);
    wait_for(&mut r, "client of the old k0", |r| r.cx.update(|cx| serving::role(cx) == ServerRole::ClientOfOld));
    let board = r.cx.update(|cx| d.read(cx).board_view().clone());
    wait_for(&mut r, "the notice", |r| r.cx.update(|cx| board.read(cx).notice().is_some()));
    let notice = r.cx.update(|cx| board.read(cx).notice().cloned()).unwrap();
    assert_eq!(notice.text, "Running on the old k0");
    assert_eq!(notice.action.as_deref(), Some("Switch"));
    assert!(shown(&mut r, "board-notice"));
    r.shot("the old k0's notice");

    // A runner that writes down what it was asked, and never runs anything.
    let ran = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let kept = ran.clone();
    r.cx.update(|cx| {
        cx.global_mut::<serving::Serving>().make_runner = Box::new(move |_| Box::new(Recorder(kept.clone())));
    });
    r.click("board-notice-action");
    assert!(r.cx.update(|cx| d.read(cx).confirming_switch()), "Switch asks first");
    r.shot("the switch asks");
    r.click("switch-cancel");
    assert!(!r.cx.update(|cx| d.read(cx).confirming_switch()));
    assert!(ran.lock().unwrap().is_empty(), "Not now does nothing");
    r.click("board-notice-action");
    r.click("switch-confirm");
    wait_for(&mut r, "switched", |r| r.cx.update(|cx| serving::role(cx) == ServerRole::Serving));
    let said = ran.lock().unwrap().clone();
    assert!(said[0].ends_with("/com.k0.server") && said[1].ends_with("/com.k0.menubar"), "{said:?}");
    assert!(said.contains(&"start".to_string()));
    wait_for(&mut r, "the notice gone", |r| r.cx.update(|cx| board.read(cx).notice().is_none()));
    r.shot("switched to k0's own server");
    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(home);
}

/// k0 Cloud on this computer, as far as an account and a report need it.
struct LittleCloud {
    up: std::sync::atomic::AtomicBool,
    approved: std::sync::atomic::AtomicBool,
    /// The notes, and the files, as they arrived.
    notes: std::sync::Mutex<Vec<String>>,
    files: std::sync::Mutex<Vec<String>>,
}

fn little_cloud() -> (Arc<LittleCloud>, String) {
    use std::io::{BufRead as _, Read as _, Write as _};
    use std::sync::atomic::Ordering::SeqCst;
    let cloud = Arc::new(LittleCloud { up: true.into(), approved: false.into(), notes: Default::default(), files: Default::default() });
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let served = cloud.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut from = std::io::BufReader::new(stream.try_clone().unwrap());
            let (mut head, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                if from.read_line(&mut line).unwrap_or(0) < 3 {
                    break;
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap_or(0);
                }
                head.push_str(&line);
            }
            let mut body = vec![0; length];
            let _ = from.read_exact(&mut body);
            if !served.up.load(SeqCst) {
                continue; // closed with no answer, as when the network is gone
            }
            let path = head.split(' ').nth(1).unwrap_or_default().to_string();
            let json: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let (code, said) = if path.ends_with("/k0_me") {
                (200, serde_json::json!({"id": "u1", "email": "anna@example.com", "name": "Anna", "approved": served.approved.load(SeqCst), "workspace": "ws1"}))
            } else if path.ends_with("/k0_report_problem") {
                let mut notes = served.notes.lock().unwrap();
                notes.push(json["note"].as_str().unwrap_or_default().to_string());
                (200, serde_json::json!({"space": "sp1", "ticket": json["request"], "key": format!("T{}", 11 + notes.len()), "path": "ws1/a/b"}))
            } else if path.contains("/storage/v1/object/") {
                served.files.lock().unwrap().push(String::from_utf8_lossy(&body).into_owned());
                (200, serde_json::json!({}))
            } else if path.ends_with("/k0_client_attach") {
                (200, serde_json::json!({}))
            } else if path.starts_with("/rest/v1/records") {
                (200, serde_json::json!([]))
            } else {
                (404, serde_json::json!({"message": "nothing here"}))
            };
            let said = said.to_string();
            let _ = write!(stream, "HTTP/1.1 {code} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{said}", said.len());
        }
    });
    (cloud, url)
}

/// As if the browser had come back with the sign-in.
fn signed_in_to_cloud(k0_home: &std::path::Path) {
    std::fs::create_dir_all(k0_home).unwrap();
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + 86_400;
    let said = serde_json::json!({"machine": "m1", "session": {"access_token": "a", "refresh_token": "r", "expires_at": at}});
    std::fs::write(k0_home.join("cloud.json"), said.to_string()).unwrap();
}

fn label_of(r: &mut Rig, id: &'static str) -> String {
    r.on(|w, cx| {
        w.render_frame(cx);
        w.try_find(id).and_then(|e| e.label().map(|l| l.to_string())).unwrap_or_default()
    })
}

/// The account first, then a problem sent from the corner: with its note and the text that was shown,
/// and one with no network, that leaves by itself.
fn a_problem_reported() {
    use std::sync::atomic::Ordering::SeqCst;
    let Some(claude) = stand_in() else { return };
    let base = std::env::temp_dir().join(format!("k0-desk-report-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("home")).unwrap();
    std::fs::create_dir_all(base.join("work/shop")).unwrap();
    let (cloud, url) = little_cloud();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let cfg = k0_server::Config { cloud: true, installed: true, ..k0_desk::serving::scratch_config(port, &base) };
    let k0_home = cfg.k0_home.clone();
    std::fs::create_dir_all(&k0_home).unwrap();
    std::fs::write(&cfg.config, serde_json::json!({"projectsRoot": base.join("work")}).to_string()).unwrap();
    let before = std::env::var_os("K0_DESK_CLAUDE");
    unsafe {
        std::env::set_var("K0_CONFIG", &cfg.config);
        std::env::set_var("K0_CLOUD_URL", &url);
        std::env::set_var("K0_DESK_CLAUDE", &claude);
    }
    k0_core::journal::note_in(&k0_home, "Something of ours stumbled", "code 7");
    let mut r = rig_starting(port, cfg, true);

    // Somebody who used k0 without an account is stopped at the first page.
    wait_for(&mut r, "the account asked for", |r| shown(r, "account-github") && shown(r, "account-google"));
    assert!(shown(&mut r, "setup") && !shown(&mut r, "setup-folder-choose"));
    r.shot("the first page, the k0 account");
    // The bug is there already, and without an account it says why.
    r.click("report-problem");
    wait_for(&mut r, "the page", |r| shown(r, "report-sign-in"));
    assert!(!shown(&mut r, "report-send"), "nothing is sent without an account");
    // A session does not get round it: the same page is in its place.
    let one = opening(base.join("work/shop"), stand_in(), Conversation::new(Mode::Plan), false, "K1-Before");
    r.cx.update(|cx| desk::open_gathered(one, cx));
    wait_for(&mut r, "its tab in front", |r| {
        let d = desk_of(r);
        r.cx.update(|cx| matches!(d.read(cx).page(), Page::Session(_)))
    });
    assert!(shown(&mut r, "setup-account"), "no session before the account");

    signed_in_to_cloud(&k0_home);
    r.press("cmd-0");
    wait_for(&mut r, "waiting to be let in", |r| label_of(r, "setup-account").contains("yours is waiting"));
    assert!(shown(&mut r, "setup") && !shown(&mut r, "account-github"));
    r.shot("the first page, an account not open yet");
    cloud.approved.store(true, SeqCst);
    wait_for(&mut r, "the board, by itself", |r| !shown(r, "setup"));
    r.press("cmd-alt-left");
    let d = desk_of(&mut r);
    assert!(matches!(r.cx.update(|cx| d.read(cx).page()), Page::Session(_)) && !shown(&mut r, "setup"), "and the session is there");

    r.click("report-problem");
    wait_for(&mut r, "Send", |r| shown(r, "report-send"));
    let page = |r: &mut Rig| {
        let d = desk_of(r);
        r.cx.update(|cx| d.read(cx).extra().unwrap().read(cx).report().cloned().unwrap())
    };
    let view = page(&mut r);
    wait_for(&mut r, "the text", |r| r.cx.update(|cx| view.read(cx).said().account == "in" && view.read(cx).said().text.is_some()));
    assert!(!shown(&mut r, "report-text"), "only for whoever asks");
    r.click("report-show");
    let text = label_of(&mut r, "report-text");
    assert!(text.contains("Something of ours stumbled (code 7)") && text.contains("Account: signed in"), "{text}");
    for private in ["anna@", &base.to_string_lossy() as &str, "shop"] {
        assert!(!text.contains(private), "{private} is in {text}");
    }
    assert!(cloud.notes.lock().unwrap().is_empty(), "nothing leaves before Send");
    let v = view.clone();
    r.on(move |w, cx| v.update(cx, |v, cx| v.write("The map is empty since this morning.", w, cx)));
    r.shot("report a problem");
    r.click("report-send");
    wait_for(&mut r, "its number", |r| label_of(r, "report-done").contains("T12"));
    assert_eq!(*cloud.notes.lock().unwrap(), ["The map is empty since this morning."]);
    assert_eq!(*cloud.files.lock().unwrap(), [text], "what was shown, word for word");
    assert!(shown(&mut r, "report-follow"));
    r.shot("a problem sent");

    // Another, with no network.
    cloud.up.store(false, SeqCst);
    r.click("report-again");
    let v = view.clone();
    wait_for(&mut r, "the text again", |r| r.cx.update(|cx| v.read(cx).said().text.is_some()));
    r.click("report-send");
    wait_for(&mut r, "kept for later", |r| label_of(r, "report-done").contains("leaves as soon as it can"));
    r.shot("a problem that waits for the network");
    cloud.up.store(true, SeqCst);
    let end = Instant::now() + Duration::from_secs(60);
    while cloud.notes.lock().unwrap().len() < 2 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(cloud.notes.lock().unwrap()[1..], [""], "it left by itself, once, with no note");

    // The two other ways to the same page, and what was begun is still there.
    r.press("cmd-,");
    r.click("settings-report");
    assert!(shown(&mut r, "report"));
    assert_eq!(page(&mut r).entity_id(), view.entity_id());
    r.cx.update(|cx| k0_desk::serving::stop(cx));
    unsafe {
        std::env::remove_var("K0_CONFIG");
        std::env::remove_var("K0_CLOUD_URL");
        match before {
            Some(was) => std::env::set_var("K0_DESK_CLAUDE", was),
            None => std::env::remove_var("K0_DESK_CLAUDE"),
        }
    }
    let _ = std::fs::remove_dir_all(base);
}

/// Somebody whose account is open, with no network: k0 opens on the board as always.
fn signed_in_with_no_network() {
    let Some(claude) = stand_in() else { return };
    let base = std::env::temp_dir().join(format!("k0-desk-offline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("home")).unwrap();
    std::fs::create_dir_all(base.join("work/shop")).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let cfg = k0_server::Config { cloud: true, installed: true, ..k0_desk::serving::scratch_config(port, &base) };
    signed_in_to_cloud(&cfg.k0_home);
    let file = cfg.k0_home.join("cloud.json");
    let mut said: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    said["me"] = serde_json::json!({"id": "u1", "email": "anna@example.com", "approved": true, "workspace": "ws1"});
    std::fs::write(&file, said.to_string()).unwrap();
    std::fs::write(&cfg.config, serde_json::json!({"projectsRoot": base.join("work")}).to_string()).unwrap();
    let before = std::env::var_os("K0_DESK_CLAUDE");
    unsafe {
        std::env::set_var("K0_CONFIG", &cfg.config);
        // Nobody answers there.
        std::env::set_var("K0_CLOUD_URL", "http://127.0.0.1:9");
        std::env::set_var("K0_DESK_CLAUDE", &claude);
    }
    let mut r = rig_starting(port, cfg, true);
    let d = desk_of(&mut r);
    wait_for(&mut r, "how the account stands", |r| r.cx.update(|cx| d.read(cx).setup().unwrap().read(cx).found().account.is_some()));
    assert_eq!(r.cx.update(|cx| d.read(cx).setup().unwrap().read(cx).found().account.clone()).as_deref(), Some("in"));
    assert!(!shown(&mut r, "setup"), "nobody who is in is stopped by the network");
    r.cx.update(|cx| k0_desk::serving::stop(cx));
    unsafe {
        std::env::remove_var("K0_CONFIG");
        std::env::remove_var("K0_CLOUD_URL");
        match before {
            Some(was) => std::env::set_var("K0_DESK_CLAUDE", was),
            None => std::env::remove_var("K0_DESK_CLAUDE"),
        }
    }
    let _ = std::fs::remove_dir_all(base);
}

/// A k0 nobody has used: what is missing, one thing at a time, and then the board with the folders
/// of the one that was chosen, and nothing else of the computer.
fn the_first_page() {
    let Some(claude) = stand_in() else { return };
    let base = std::env::temp_dir().join(format!("k0-desk-first-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for d in ["home/Contacts", "home/Saved Games", "work/shop", "work/notes"] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    let signed_out = base.join("signed-out");
    std::fs::write(&signed_out, "").unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let cfg = k0_server::Config { installed: true, ..k0_desk::serving::scratch_config(port, &base) };
    let before = std::env::var_os("K0_DESK_CLAUDE");
    unsafe {
        std::env::set_var("K0_CONFIG", &cfg.config);
        std::env::set_var("K0_FAKE_SIGNED_OUT", &signed_out);
        std::env::set_var("K0_DESK_CLAUDE", base.join("no-claude"));
    }
    let mut r = rig_starting(port, cfg, true);
    let d = desk_of(&mut r);
    let found = |r: &mut Rig| r.cx.update(|cx| d.read(cx).setup().unwrap().read(cx).found().clone());
    assert!(shown(&mut r, "setup"), "from the first frame, never the board before it");
    wait_for(&mut r, "no Claude Code", |r| found(r).claude == Some(false));
    assert!(shown(&mut r, "setup-claude-how"));
    assert!(!shown(&mut r, "setup-folder-choose"), "it stops there");
    r.shot("the first page, no Claude Code");

    // It is installed meanwhile: seen by itself.
    unsafe { std::env::set_var("K0_DESK_CLAUDE", &claude) };
    wait_for(&mut r, "the sign-in", |r| shown(r, "setup-sign-in-go"));
    r.shot("the first page, the sign-in");
    std::fs::remove_file(&signed_out).unwrap();
    wait_for(&mut r, "signed in", |r| found(r).signed_in == Some(true));
    if found(&mut r).git != Some(true) && !cfg!(windows) {
        r.click("setup-git-without");
    }
    wait_for(&mut r, "the folder", |r| shown(r, "setup-folder-choose"));
    r.shot("the first page, the folder");
    let choose = |r: &mut Rig, dir: PathBuf| {
        r.cx.update(|cx| d.read(cx).setup().cloned().unwrap().update(cx, |v, cx| v.choose(dir, cx)));
    };
    choose(&mut r, base.join("nowhere"));
    wait_for(&mut r, "why not that one", |r| shown(r, "setup-trouble"));
    choose(&mut r, base.join("work"));
    wait_for(&mut r, "the board", |r| !shown(r, "setup"));
    let board = r.cx.update(|cx| d.read(cx).board_view().clone());
    let names = |r: &mut Rig| {
        r.cx.update(|cx| {
            let mut all: Vec<String> = board.read(cx).board().map(|b| b.settled.projects.iter().map(|p| p.name.clone()).collect()).unwrap_or_default();
            all.sort();
            all
        })
    };
    wait_for(&mut r, "its projects", |r| names(r) == ["notes", "shop"]);
    r.shot("the board after the first page");
    assert!(base.join("home/.claude/skills/k0-plan/SKILL.md").is_file(), "Plan has a command to send");

    r.press("cmd-,");
    wait_for(&mut r, "the folder in the settings", |r| shown(r, "settings-projects"));
    r.shot("settings, the folder of the projects");
    r.cx.update(|cx| k0_desk::serving::stop(cx));
    unsafe {
        std::env::remove_var("K0_CONFIG");
        std::env::remove_var("K0_FAKE_SIGNED_OUT");
        match before {
            Some(was) => std::env::set_var("K0_DESK_CLAUDE", was),
            None => std::env::remove_var("K0_DESK_CLAUDE"),
        }
    }
    let _ = std::fs::remove_dir_all(base);
}

struct Recorder(Arc<std::sync::Mutex<Vec<String>>>);

impl k0_desk::serving::Runner for Recorder {
    fn run(&mut self, cmd: &k0_mac::cmd::Cmd) -> Result<String, String> {
        self.0.lock().unwrap().push(cmd.to_string());
        Ok(String::new())
    }
    fn port_free(&mut self, _: u16) -> bool {
        true
    }
    fn pause(&mut self, _: u64) {}
    fn start_ours(&mut self) -> Result<Option<k0_desk::serving::Handle>, String> {
        self.0.lock().unwrap().push("start".into());
        Ok(None)
    }
    fn dictate(&mut self) -> Result<(), String> {
        self.0.lock().unwrap().push("dictate".into());
        Ok(())
    }
}

/// The window as the program opens it: it looks at the port and starts ours when it is free.
fn board_rig_starting(port: u16, home: &std::path::Path) -> Rig {
    rig_starting(port, k0_desk::serving::scratch_config(port, home), false)
}

/// `first`: a k0 nobody has used, that opens on its first page.
fn rig_starting(port: u16, cfg: k0_server::Config, first: bool) -> Rig {
    unsafe { std::env::set_var("K0_PORT", port.to_string()) };
    let mut cx = app();
    cx.update(|cx| {
        k0_desk::settings::init(cx);
        k0_desk::settings::change(cx, |s| *s = k0_desk::settings::Settings::default());
        k0_desk::serving::start(cfg, cx);
        if first {
            k0_desk::setup::init(cx);
        }
        desk::open_window(cx);
    });
    let end = Instant::now() + Duration::from_secs(30);
    let window = loop {
        cx.run_until_parked();
        if let Some((window, _)) = cx.update(|cx| desk::desk(cx)) {
            break window;
        }
        assert!(Instant::now() < end, "the window never opened");
        std::thread::sleep(Duration::from_millis(10));
    };
    cx.simulate_window_scale_factor_change(window, 2.);
    let view = placeholder(&mut cx);
    Rig { cx, window, view, shots: 0 }
}

/// A window connected to k0 (k0 Dev) beside the one that runs the session: one conversation, one
/// Claude, whichever window is used — and read only while k0 is away.
/// Picked in a session, the model and the effort are still there when it is opened again, and no
/// other session in the folder has them.
fn a_session_remembers_its_model_and_effort() {
    let base = std::env::temp_dir().join(format!("k0-desk-picks-{}", std::process::id()));
    let (claude, work) = (base.join("claude"), base.join("work"));
    std::fs::create_dir_all(claude.join("projects/p")).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    unsafe { std::env::set_var("CLAUDE_CONFIG_DIR", &claude) };
    // What Claude Code leaves on disk, with the effort each answer was given on.
    let on_disk = |id: &str, effort: &str| {
        let lines = [
            serde_json::json!({"type": "user", "uuid": "u1", "message": {"role": "user", "content": "hello"}}),
            serde_json::json!({"type": "assistant", "uuid": "a1", "effort": effort, "message": {"role": "assistant", "content": [{"type": "text", "text": "hi"}]}}),
        ];
        std::fs::write(claude.join(format!("projects/p/{id}.jsonl")), lines.map(|l| l.to_string()).join("\n")).unwrap();
    };
    let again = |id: &str| {
        Opening::gather(desk::Wanted { session_id: Some(id.into()), ..desk::Wanted::fresh(work.clone()) })
    };

    let first = opening(work.clone(), stand_in(), Conversation::new(Mode::Plan), false, "K42-Trial");
    let id = first.launch.session_id.clone();
    let mut r = desk_rig(vec![first]);
    r.until("ready", |v| v.session().talk.phase == Phase::Idle && !v.session().talk.effort.is_empty());
    r.turn("hello");
    on_disk(&id, "medium");
    r.click("effort");
    r.click(("effort-option", 3usize));
    r.click("model");
    r.click(("model-option", 1usize));
    r.until("haiku on xhigh", |v| v.session().talk.model == "claude-haiku-5-5" && v.session().talk.effort == "xhigh");
    let end = Instant::now() + Duration::from_secs(10);
    while k0_desk::memory::picks_for(&id) != (Some("haiku".into()), Some("xhigh".into())) {
        assert!(Instant::now() < end, "never written down: {:?}", k0_desk::memory::picks_for(&id));
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(r);

    // Opened again: the same, in sight before Claude starts and in what Claude is started with.
    let mut r = desk_rig(vec![again(&id)]);
    let said = |v: &SessionView| (v.session().talk.model.clone(), v.session().talk.effort.clone());
    assert_eq!(r.view.read_with(&r.cx, |v, _| said(v)), ("haiku".to_string(), "xhigh".to_string()));
    r.shot("opened again, its own effort and model");
    r.turn("and now?");
    r.until("what Claude says it runs on", |v| said(v) == ("claude-haiku-5-5".into(), "xhigh".into()));
    drop(r);

    // Another session, new, in the same folder: Claude Code's defaults.
    let other = opening(work.clone(), stand_in(), Conversation::new(Mode::Plan), false, "K43-Other");
    let mut r = desk_rig(vec![other]);
    assert_ne!(r.view.read_with(&r.cx, |v, _| said(v).1), "xhigh", "another session's pick is not shown here");
    r.until("the defaults", |v| said(v) == ("claude-opus-5-5".into(), "medium".into()));
    drop(r);

    // One from before picks were written down: the effort of its last answer.
    let old = uuid::Uuid::new_v4().to_string();
    on_disk(&old, "high");
    let opened = again(&old);
    assert_eq!((opened.launch.model, opened.launch.effort.as_deref(), opened.past.effort.as_str()), (None, Some("high"), "high"));

    unsafe { std::env::remove_var("CLAUDE_CONFIG_DIR") };
    let _ = std::fs::remove_dir_all(base);
}

/// A bare `/` opens on what is used most in the repository, in whatever session it was used.
fn a_slash_opens_on_the_most_used() {
    let base = std::env::temp_dir().join(format!("k0-desk-recent-{}", std::process::id()));
    let (claude, shop, site) = (base.join("home/.claude"), base.join("home/shop"), base.join("home/site"));
    for repo in [&shop, &site] {
        std::fs::create_dir_all(repo.join(".git")).unwrap();
    }
    std::fs::create_dir_all(claude.join("projects/p")).unwrap();
    let now = k0_core::js::iso(k0_core::js::now());
    let used = |repo: &PathBuf, name: &str| serde_json::json!({"type": "user", "cwd": repo, "timestamp": now, "message": {"role": "user", "content": name}}).to_string() + "\n";
    let before = [used(&shop, "/compact"), used(&shop, "all good, /compact"), used(&shop, "/k0-work K1"), used(&site, "/effort high")];
    std::fs::write(claude.join("projects/p/before.jsonl"), before.concat()).unwrap();
    let config = k0_server::Config::scratch(&base);
    std::fs::create_dir_all(config.config.parent().unwrap()).unwrap();
    std::fs::write(&config.config, r#"{"terminal": "k0-desk"}"#).unwrap();
    let server = k0_server::start_with(config, k0_server::services::run::Fake::new()).unwrap();
    unsafe { std::env::set_var("K0_PORT", server.port().to_string()) };

    let open = |repo: &PathBuf, name: &str| opening(repo.clone(), stand_in(), Conversation::new(Mode::Plan), false, name);
    let mut r = desk_rig(vec![open(&shop, "K61-One"), open(&shop, "K62-Two"), open(&site, "K63-Site")]);
    for (name, wanted) in [("K61-One", vec!["compact", "k0-work"]), ("K62-Two", vec!["compact", "k0-work"]), ("K63-Site", vec!["effort"])] {
        r.view = session_named(&mut r, name);
        r.until(name, |v| v.recent() == wanted && v.session().talk.phase == Phase::Idle && !v.session().talk.commands.is_empty());
    }
    let line = |r: &mut Rig, ix: usize| {
        r.on(|w, cx| {
            w.render_frame(cx);
            w.try_find(("suggestion", ix)).and_then(|l| l.label().map(|l| l.to_string())).unwrap_or_default()
        })
    };
    r.view = session_named(&mut r, "K61-One");
    let d = desk_of(&mut r);
    let one = r.view.entity_id();
    r.on(|w, cx| d.update(cx, |d, cx| d.go_to(one, w, cx)));
    r.write("/");
    assert_eq!((line(&mut r, 0), line(&mut r, 1)), ("/compact".into(), "/k0-work".into()));
    r.shot("a bare slash, the most used first");
    // A letter, and the list is by name as ever.
    r.write("m");
    assert_eq!(line(&mut r, 0), "/model");
    r.press("backspace");
    // The arrows reach the second; what it waits for is still to be written.
    r.press("down");
    r.press("enter");
    assert_eq!(input(&mut r), "/k0-work ");
    let view = r.view.clone();
    r.on(|w, cx| view.update(cx, |v, cx| v.clear_input(w, cx)));
    // `/` and Enter: the first goes at once.
    r.write("/");
    r.press("enter");
    r.until("sent", |v| v.session().talk.items.iter().any(|i| matches!(i, Item::You { text, .. } if text == "/compact")));
    assert_eq!(input(&mut r), "");
    drop(r);
    server.shutdown();
    let _ = std::fs::remove_dir_all(base);
}

fn a_connected_window_is_the_same_conversation() {
    let base = std::env::temp_dir().join(format!("k0-desk-connected-{}", std::process::id()));
    let (claude, work) = (base.join("claude"), base.join("work"));
    std::fs::create_dir_all(claude.join("projects/p")).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut config = k0_server::Config::scratch(&base);
    std::fs::create_dir_all(config.config.parent().unwrap()).unwrap();
    std::fs::write(&config.config, r#"{"terminal": "k0-desk"}"#).unwrap();
    let server = k0_server::start_with(config.clone(), k0_server::services::run::Fake::new()).unwrap();
    config.port = server.port();
    unsafe {
        std::env::set_var("K0_PORT", server.port().to_string());
        std::env::set_var("CLAUDE_CONFIG_DIR", &claude);
    }

    let runs = opening(work.clone(), stand_in(), Conversation::new(Mode::Plan), false, "K42-Trial");
    let id = runs.launch.session_id.clone();
    // What was said before the other window came is on disk, as Claude Code leaves it.
    let before = [
        serde_json::json!({"type": "user", "uuid": "u1", "message": {"role": "user", "content": "said before"}}),
        serde_json::json!({"type": "assistant", "uuid": "a1", "message": {"role": "assistant", "content": [{"type": "text", "text": "answered before"}]}}),
    ];
    std::fs::write(claude.join(format!("projects/p/{id}.jsonl")), before.map(|l| l.to_string()).join("\n")).unwrap();

    let mut k0 = desk_rig(vec![runs]);
    k0.until("ready", |v| v.session().talk.phase == Phase::Idle);
    k0.cx.update(k0_desk::link::start);
    let owner = k0.view.clone();

    let mut other = opening(work, stand_in(), Conversation::new(Mode::Plan), false, "K42-Trial");
    other.launch.session_id = id;
    other.watching = true;
    let mut made = None;
    let window = k0
        .cx
        .open_window(size(px(1440.), px(900.)), |window, cx| {
            let view = cx.new(|cx| SessionView::new(other, window, cx));
            made = Some(view.clone());
            cx.new(|cx| base::Root::new(view, window, cx))
        })
        .unwrap();
    // From here on the hands are on the connected window.
    let mut dev = Rig { cx: k0.cx, window: window.into(), view: made.unwrap(), shots: 0 };
    let has = |v: &SessionView, words: &str| format!("{:?}", v.session().talk.items).contains(words);
    dev.until("the past, read from disk", |v| has(v, "said before") && has(v, "answered before"));

    let running = owner.clone();
    let there = |dev: &mut Rig, what: &str, ok: &dyn Fn(&SessionView) -> bool| {
        let end = Instant::now() + Duration::from_secs(60);
        while !dev.cx.update(|cx| ok(running.read(cx))) {
            assert!(Instant::now() < end, "never in k0: {what}");
            dev.settle();
            std::thread::sleep(Duration::from_millis(15));
        }
    };

    dev.write("hello from the other window");
    dev.press("enter");
    there(&mut dev, "the message", &|v| has(v, "hello from the other window") && v.session().talk.phase == Phase::Idle);
    dev.until("the answer, live", |v| has(v, "hello from the other window") && v.session().talk.phase == Phase::Idle);
    assert_eq!(said(&dev.items()), said(&dev.cx.update(|cx| owner.read(cx).session().talk.items.clone())), "the same words in both");

    dev.write("question");
    dev.press("enter");
    dev.until("the question", |v| v.session().talk.phase == Phase::Waiting);
    let ix = last_ask(&dev.items());
    dev.click(SharedString::from(format!("choice-{ix}-0-1")));
    dev.click(("answer", ix));
    dev.until("answered here", |v| v.session().talk.phase == Phase::Idle);
    there(&mut dev, "the card answered", &|v| v.session().talk.open_ask().is_none() && v.session().talk.phase == Phase::Idle);
    assert_eq!(said(&dev.items()), r#"yes {"Which colour?":"Blue"}"#);

    dev.click("mode");
    there(&mut dev, "the mode", &|v| v.session().talk.mode == Mode::Free);
    dev.until("the mode here", |v| v.session().talk.mode == Mode::Free);
    dev.view.read_with(&dev.cx, |v, _| assert!(!v.session().is_running(), "no Claude of its own"));

    // k0 goes: read only, and said. What is written stays in the box.
    server.shutdown();
    dev.until("k0 is away", |v| has(v, "open k0 to write to this session"));
    dev.write("nobody hears this");
    dev.press("enter");
    assert_eq!(input(&mut dev), "nobody hears this", "kept in the box");
    dev.view.read_with(&dev.cx, |v, _| assert!(!v.session().is_running(), "and still no Claude of its own"));

    // k0 comes back on its port: connected again without being asked.
    let server = k0_server::start_with(config, k0_server::services::run::Fake::new()).unwrap();
    // Sent too early, k0 refuses it and it is back in the box: sent again, it gets there.
    let end = Instant::now() + Duration::from_secs(60);
    while !dev.cx.update(|cx| has(owner.read(cx), "nobody hears this")) {
        assert!(Instant::now() < end, "never connected again");
        dev.press("enter");
        for _ in 0..20 {
            dev.settle();
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    server.shutdown();
    unsafe { std::env::remove_var("CLAUDE_CONFIG_DIR") };
    let _ = std::fs::remove_dir_all(base);
}

/// Settings → k0 Mobile: nothing of it until the config file has its line; then switched on, a code
/// for a device, the device on the list, and out again.
fn k0_mobile_in_the_settings() {
    let base = std::env::temp_dir().join(format!("k0-desk-mobile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("k0")).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    unsafe { std::env::set_var("K0_MOBILE_ALONE", "1") };
    let mut r = board_rig_starting(port, &base);
    let ask = move |port: u16, method: &str, path: &str, body: serde_json::Value| {
        k0_desk::serving::request(port, method, path, Some(&body), Duration::from_secs(10)).map(|a| a.json()).unwrap_or_default()
    };
    let none = serde_json::json!({});
    wait_for(&mut r, "the server", |_| ask(port, "GET", "/api/mobile", serde_json::json!({}))["shown"] == false);
    let there = |r: &mut Rig, id: &'static str| r.on(|w, cx| { w.render_frame(cx); w.try_find(id).is_some() });
    r.press("cmd-,");
    for _ in 0..10 {
        r.settle();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!there(&mut r, "mobile"), "k0 does not speak of it");

    std::fs::write(base.join("k0/config.json"), r#"{"mobile": false}"#).unwrap();
    wait_for(&mut r, "k0 Mobile in the settings", |r| there(r, "mobile"));
    let down = |r: &mut Rig| r.on(|w, cx| {
        w.render_frame(cx);
        w.scroll("theme-dark", ScrollDelta::Pixels(point(px(0.), px(-840.))), cx);
    });
    down(&mut r);
    r.click("mobile-on");
    wait_for(&mut r, "the door open", |_| ask(port, "GET", "/api/mobile", serde_json::json!({}))["address"].is_string());
    wait_for(&mut r, "the button for a device", |r| there(r, "mobile-new-code"));
    r.click("mobile-new-code");
    wait_for(&mut r, "the code", |r| there(r, "mobile-code"));
    r.shot("settings, k0 Mobile");
    // The code on the screen is for a person: the test asks for one of its own, which takes its place.
    let code = ask(port, "POST", "/api/mobile/code", none.clone());
    let paired = ask(port + 1, "POST", "/api/pair", serde_json::json!({"code": code["code"], "name": "iPhone", "kind": "iphone"}));
    assert!(paired["secret"].is_string(), "{paired}");
    wait_for(&mut r, "the device on the list", |r| there(r, "mobile-device"));
    assert!(!there(&mut r, "mobile-code"), "the code is spent");
    r.shot("settings, k0 Mobile, a device");
    r.click(("mobile-forget", 0usize));
    wait_for(&mut r, "the device out", |_| ask(port, "GET", "/api/mobile", serde_json::json!({}))["devices"] == serde_json::json!([]));
    r.click("mobile-off");
    wait_for(&mut r, "the door closed", |_| ask(port, "GET", "/api/mobile", serde_json::json!({}))["address"].is_null());
    unsafe { std::env::remove_var("K0_MOBILE_ALONE") };
    drop(r);
    let _ = std::fs::remove_dir_all(base);
}

fn main() {
    // Nothing here may touch the real list of conversations.
    let home = std::env::temp_dir().join(format!("k0-desk-test-{}", std::process::id()));
    unsafe {
        std::env::set_var("K0_DESK_HOME", &home);
        // Nor the real readings of the week.
        std::env::set_var("K0_HOME", home.join("k0"));
        std::env::set_var("K0_DESK_NEWS_SECONDS", "1");
        std::env::set_var("K0_DESK_SETTINGS_POLL_MS", "200");
        // A server the window starts keeps every process, signal and request inside.
        std::env::set_var("K0_RUNNER", "sandbox");
        std::env::set_var("K0_CLOUD", "off");
        std::env::set_var("K0_PORT", std::env::var("K0_DESK_BOARD").unwrap_or("1".into()));
    }
    let talk = std::env::var_os("K0_DESK_TALK");
    if talk.is_none() && std::env::var_os("K0_DESK_REAL").is_none() && std::env::var_os("K0_DESK_BOARD").is_none() {
        // A session the window opens by itself starts the stand-in, never Claude Code.
        unsafe { std::env::set_var("K0_DESK_CLAUDE", stand_in().unwrap()) };
    }
    if let Ok(port) = std::env::var("K0_DESK_LIVE") {
        let port: u16 = port.parse().unwrap();
        assert!(port != 4319, "never the real k0");
        the_live_board(port, false);
        println!("ok: the live board");
        the_live_board(port, true);
        println!("ok: the live board, dark");
    } else if let Ok(port) = std::env::var("K0_DESK_BOARD") {
        the_board(port.parse().unwrap());
    } else if let Some(folder) = talk {
        two_real_claudes(folder.into());
    } else if let Some(folder) = std::env::var_os("K0_DESK_REAL") {
        the_real_thing(folder.into());
    } else {
        let mut ran = 0;
        for (name, test) in [
            ("writing and sending", writing_and_sending as fn()),
            ("tabs and keys", tabs_and_keys),
            ("a tab is renamed", a_tab_is_renamed),
            ("the header and its buttons", the_header_and_its_buttons),
            ("a session stopped halfway", a_session_stopped_halfway),
            ("alive while working", alive_while_working),
            ("one question after another", one_question_after_another),
            ("Enter finds the question left", enter_finds_the_question_left),
            ("reading a file", reading_a_file),
            ("settings and sizes", settings_and_sizes),
            ("answering with clicks", answering_with_clicks),
            ("a window reopened sleeps until somebody writes", a_window_reopened_sleeps_until_somebody_writes),
            ("answering with keys", answering_with_keys),
            ("a picture is pasted", a_picture_is_pasted),
            ("a picture is drawn on", a_picture_is_drawn_on),
            ("a long answer stays in sight", a_long_answer_stays_in_sight),
            ("a file is dropped", a_file_is_dropped),
            ("a file dropped in own words", a_file_dropped_in_own_words),
            ("lists write themselves", lists_write_themselves),
            ("a picture in own words", a_picture_in_own_words),
            ("a picture of an answer is drawn on", a_picture_of_an_answer_is_drawn_on),
            ("every box is the same", every_box_is_the_same),
            ("a message waits for the question", a_message_waits_for_the_question),
            ("the clock runs from the send", the_clock_runs_from_the_send),
            ("the files panel is dragged", the_files_panel_is_dragged),
            ("where it sits", where_it_sits),
            ("a handover is a click away", a_handover_is_a_click_away),
            ("linked sessions under their root", linked_sessions_under_their_root),
            ("one colour for a story", one_colour_for_a_story),
            ("an epic is named like a story", an_epic_is_named_like_a_story),
            ("back and forward", back_and_forward),
            ("context and the next step", context_and_the_next_step),
            ("the uat beside the conversation", the_uat_beside_the_conversation),
            ("your messages on the right", your_messages_on_the_right),
            ("a line is quoted with a click", a_line_is_quoted_with_a_click),
            ("a selection is copied with its formatting", a_selection_is_copied_with_its_formatting),
            ("a story named in a message follows the board", a_story_named_in_a_message_follows_the_board),
            ("a change on the board reaches a conversation", a_change_on_the_board_reaches_a_conversation),
            ("an address is a link wherever it is written", an_address_is_a_link_wherever_it_is_written),
            ("a file named alone is a link", a_file_named_alone_is_a_link),
            ("one face and one size", one_face_and_one_size),
            ("the tabs are tabs", the_tabs_are_tabs),
            ("the tabs scroll", the_tabs_scroll),
            ("the tabs with a star", the_tabs_with_a_star),
            ("the starred tabs stay in sight", the_starred_tabs_stay_in_sight),
            ("the starred tabs come back", the_starred_tabs_come_back),
            ("updating and restarting", updating_and_restarting),
            ("the list under a slash", the_list_under_a_slash),
            ("the list under a slash in one's own words", the_list_under_a_slash_in_own_words),
            ("sessions write to each other", sessions_write_to_each_other),
            ("the repository and the branch", the_repository_and_the_branch),
            ("the branch of a copy made by hand", the_branch_of_a_copy_made_by_hand),
            ("signing in again", signing_in_again),
            ("the search by repository", the_search_by_repository),
            ("no claude here", no_claude_here),
            ("the gallery", the_gallery),
            ("the board in the window", || {
                the_board_in_the_window(false);
                // The same tour in the dark, for the pictures. Here and not at the end: once a test
                // has started `link`, a story's session is asked of k0 instead of opened.
                if std::env::var_os("K0_DESK_SHOTS").is_some() {
                    the_board_in_the_window(true);
                }
            }),
            ("the embedded server", the_embedded_server),
            ("the first page", the_first_page),
            ("a problem reported", a_problem_reported),
            ("signed in with no network", signed_in_with_no_network),
            ("k0 mobile in the settings", k0_mobile_in_the_settings),
            ("a session remembers its model and effort", a_session_remembers_its_model_and_effort),
            ("a slash opens on the most used", a_slash_opens_on_the_most_used),
            ("a connected window is the same conversation", a_connected_window_is_the_same_conversation),
        ] {
            // `K0_DESK_ONLY=<words>`: only the tests whose name holds them.
            if std::env::var("K0_DESK_ONLY").is_ok_and(|only| !name.contains(only.as_str())) {
                continue;
            }
            // k0 Mobile is not yet on Windows: a device forgotten there stays on the list. Its own
            // story makes it work, and takes this line away.
            if cfg!(windows) && name == "k0 mobile in the settings" {
                println!("not on Windows yet: {name}");
                continue;
            }
            test();
            println!("ok: {name}");
            ran += 1;
            unsafe { std::env::set_var("K0_PORT", "1") };
        }
        println!("window: {ran} passed");
    }
    let _ = std::fs::remove_dir_all(home);
}

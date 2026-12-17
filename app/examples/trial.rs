//! k0 tried without a window: the same window k0 Dev opens, drawn in memory, over the k0 that is
//! running, driven by a file that says what to do and what has to be seen — all of it in one
//! command, with a picture of every step.
//!
//! ```text
//! cargo run --release -p k0-desk --example trial -- steps.json
//! ```
//!
//! Nothing comes up on the screen, no permission is needed, and nobody has to take their hands off
//! the keyboard. It is connected as k0 Dev is and changes nothing (`K0_ONLY_LOOKS`): no message, no
//! tick, no state. What a trial has to send or change is tried on a k0 of its own
//! (`scripts/mobile-trial/run.sh start` makes one), named by `port`, with `"sends": true`; run it with that
//! k0's `HOME` and `CLAUDE_CONFIG_DIR`, so that it reads the same conversations.
//!
//! ```json
//! { "story": "K42", "out": "/tmp/pictures", "uat": 1697, "dark": false, "size": [1440, 900], "port": 4319,
//!   "steps": [ { "label": "1.1", "do": [ { "click": "weekend-out" }, { "press": "cmd-1" }, { "write": "hello" },
//!                                        { "wait": "week" }, { "settings": { "weekends": false } } ],
//!                "see": [ { "id": "weekend-out", "says": "without it" } ], "not": [ "week-day-9" ],
//!                "shot": "week", "note": "The other count is in force." } ] }
//! ```
//!
//! An id is written as it is in the source; one with a number is `["week-day", 3]`. A click goes in the
//! middle of it, or where `at` says from its corner (`"at": [60, 10]`): a link in a line of text. `says` is looked
//! for in what a screen reader would be told. `shot` is the element to cut the picture around, or
//! `true` for the whole window. With `uat`, each step is written down on that story's UAT: its
//! state, its note and its picture (`uat_port` when it is on another k0 than the one tried). One line for each step comes out, and the exit code is how many
//! went wrong.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::test::{ElementSnapshot, TestWindowExt as _};
use gpui_kit::*;
use k0_desk::desk;
use k0_desk::settings;
use serde_json::{Value, json};

/// How long something is waited for before it is said not to be there.
const PATIENCE: Duration = Duration::from_secs(15);
/// The room left round an element in its picture, in points.
const ROOM: f32 = 26.;
/// No picture is wider than this.
const WIDEST: u32 = 1400;

struct Trial {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
}

fn id_of(v: &Value) -> ElementId {
    match v {
        Value::Array(parts) => {
            let name: &'static str = Box::leak(parts[0].as_str().expect("an id begins with a name").to_string().into_boxed_str());
            ElementId::from((name, parts[1].as_u64().expect("and ends with a number") as usize))
        }
        _ => ElementId::from(SharedString::from(v.as_str().expect("an id is a name").to_string())),
    }
}

impl Trial {
    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.advance_clock(Duration::from_millis(50));
        self.cx.run_until_parked();
    }

    fn on<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let out = self.cx.update_window(self.window, |_, window, cx| f(window, cx)).expect("the window is there");
        self.settle();
        out
    }

    fn find(&mut self, id: &Value) -> Option<ElementSnapshot> {
        let id = id_of(id);
        self.on(|w, cx| {
            w.render_frame(cx);
            w.try_find(id).filter(|e| e.visible())
        })
    }

    /// Waits for an element, and for what it has to say.
    fn wait(&mut self, id: &Value, says: &str) -> Result<(), String> {
        let end = Instant::now() + PATIENCE;
        let mut last = "it was not on the screen".to_string();
        loop {
            if let Some(e) = self.find(id) {
                let said = [e.label(), e.value(), e.description()].into_iter().flatten().collect::<Vec<_>>().join(" ");
                if said.contains(says) {
                    return Ok(());
                }
                last = format!("it says “{said}”, not “{says}”");
            }
            if Instant::now() > end {
                return Err(format!("{id}: {last}"));
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn act(&mut self, what: &Value) -> Result<(), String> {
        if let Some(id) = what.get("click") {
            self.wait(id, "")?;
            let id = id_of(id);
            match what["at"].as_array().map(Vec::as_slice) {
                Some([x, y]) => {
                    let at = point(px(x.as_f64().unwrap_or_default() as f32), px(y.as_f64().unwrap_or_default() as f32));
                    self.on(|w, cx| w.click_at(id, at, cx));
                }
                _ => self.on(|w, cx| w.click(id, cx)),
            }
        } else if let Some(key) = what["press"].as_str() {
            self.on(|w, cx| w.press(key, cx));
        } else if let Some(text) = what["write"].as_str() {
            self.on(|w, cx| {
                w.render_frame(cx);
                w.input(text, cx);
            });
        } else if let Some(id) = what.get("wait") {
            self.wait(id, what["says"].as_str().unwrap_or_default())?;
        } else if let Some(seconds) = what["sleep"].as_f64() {
            let end = Instant::now() + Duration::from_secs_f64(seconds);
            while Instant::now() < end {
                self.settle();
                std::thread::sleep(Duration::from_millis(50));
            }
        } else if let Some(story) = what["open"].as_str() {
            self.open(story)?;
        } else if let Some(wanted) = what.get("settings") {
            let wanted = wanted.clone();
            self.cx.update(|cx| {
                let mut now: Value = serde_json::from_str(&settings::get(cx).to_text()).expect("settings are JSON");
                for (k, v) in wanted.as_object().into_iter().flatten() {
                    now[k] = v.clone();
                }
                settings::change(cx, |s| *s = settings::Settings::parse(&now.to_string()));
            });
        } else {
            return Err(format!("nothing to do with {what}"));
        }
        self.settle();
        Ok(())
    }

    /// A story's session, as a click on its name in a conversation opens it.
    fn open(&mut self, key: &str) -> Result<(), String> {
        let end = Instant::now() + PATIENCE;
        let wanted = format!("{key}-");
        while !self.cx.update(|cx| desk::story_name(key, cx).is_some()) {
            if Instant::now() > end {
                return Err(format!("{key} is not on the board"));
            }
            self.settle();
            std::thread::sleep(Duration::from_millis(25));
        }
        let asked = key.to_string();
        self.cx.update(|cx| desk::open_story_key(asked, cx));
        loop {
            self.settle();
            let there = self.cx.update(|cx| {
                desk::desk(cx).and_then(|(_, d)| d.read(cx).current()).is_some_and(|v| v.read(cx).title().starts_with(&wanted))
            });
            if there {
                return Ok(());
            }
            if Instant::now() > end {
                return Err(format!("the session of {key} never opened"));
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn picture(&mut self, of: &Value, file: &PathBuf) -> Result<(), String> {
        let around = if of == &Value::Bool(true) { None } else { Some(self.find(of).ok_or(format!("{of} is not there to be photographed"))?.bounds()) };
        // What moves or comes in slowly has settled by then.
        for _ in 0..6 {
            self.on(|w, cx| w.render_frame(cx));
            std::thread::sleep(Duration::from_millis(60));
        }
        let whole = self.cx.capture_screenshot(self.window).map_err(|e| e.to_string())?;
        let scale = self.on(|w, _| w.scale_factor());
        let cut = match around {
            None => whole,
            Some(b) => {
                let edge = |v: f32, most: u32| ((v * scale).max(0.) as u32).min(most);
                let (x, y) = (edge(f32::from(b.left()) - ROOM, whole.width() - 1), edge(f32::from(b.top()) - ROOM, whole.height() - 1));
                let (r, d) = (edge(f32::from(b.right()) + ROOM, whole.width()), edge(f32::from(b.bottom()) + ROOM, whole.height()));
                image::imageops::crop_imm(&whole, x, y, (r - x).max(1), (d - y).max(1)).to_image()
            }
        };
        let cut = if cut.width() > WIDEST {
            let tall = (cut.height() as u64 * WIDEST as u64 / cut.width() as u64) as u32;
            image::imageops::resize(&cut, WIDEST, tall.max(1), image::imageops::FilterType::Triangle)
        } else {
            cut
        };
        cut.save(file).map_err(|e| e.to_string())
    }

    fn step(&mut self, step: &Value) -> Result<(), String> {
        for what in step["do"].as_array().into_iter().flatten() {
            self.act(what)?;
        }
        for seen in step["see"].as_array().into_iter().flatten() {
            self.wait(&seen["id"], seen["says"].as_str().unwrap_or_default())?;
        }
        for gone in step["not"].as_array().into_iter().flatten() {
            if self.find(gone).is_some() {
                return Err(format!("{gone} is on the screen, and should not be"));
            }
        }
        Ok(())
    }
}

/// The trial's own line to k0, the only thing it writes: how the steps went.
fn k0(port: u16, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let ask = ureq::request(method, &format!("http://127.0.0.1:{port}{path}")).timeout(Duration::from_secs(20));
    let answer = match body {
        Some(b) => ask.set("content-type", "application/json").send_string(&b.to_string()),
        None => ask.call(),
    };
    let text = match answer {
        Ok(a) => a.into_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(_, a)) => return Err(a.into_string().unwrap_or_default()),
        Err(e) => return Err(e.to_string()),
    };
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn main() {
    let file = std::env::args().nth(1).expect("the file with the steps");
    let spec: Value = serde_json::from_slice(&std::fs::read(&file).expect("the file is there")).expect("the steps are JSON");
    let port = spec["port"].as_u64().map_or_else(k0_desk::serving::port, |p| p as u16);
    // Only on a k0 made for the trial, named by its port: never the one somebody is working in.
    let sends = spec["sends"] == true;
    assert!(!sends || (spec["port"].is_u64() && port != 4319), "`sends` is for a k0 of the trial's own: say its `port`, not 4319");
    let home = std::env::temp_dir().join(format!("k0-trial-{}", std::process::id()));
    // SAFETY: nothing else runs yet.
    unsafe {
        std::env::set_var("K0_PORT", port.to_string());
        std::env::set_var("K0_DEV", "1");
        std::env::set_var("K0_ONLY_LOOKS", if sends { "0" } else { "1" });
        std::env::set_var("K0_UPDATE_OFF", "1");
        std::env::set_var("K0_DESK_HOME", &home);
    }
    // The k0 the UAT is on, when what is tried is another one's.
    let book = spec["uat_port"].as_u64().map_or(port, |p| p as u16);
    // Where the story's UAT keeps its pictures, and the number each step is known by.
    let uat = spec["uat"].as_i64().map(|story| k0(book, "GET", &format!("/api/backlog/story/{story}/uat"), None).expect("the story has a UAT"));
    let out = PathBuf::from(
        uat.as_ref().and_then(|u| u["pictures"].as_str()).or(spec["out"].as_str()).expect("`out` or `uat` says where the pictures go"),
    );
    std::fs::create_dir_all(&out).expect("the folder of the pictures");
    let known = |label: &str| {
        uat.iter()
            .flat_map(|u| u["parts"].as_array().into_iter().flatten())
            .flat_map(|p| p["steps"].as_array().into_iter().flatten())
            .find(|s| s["label"] == label)
            .and_then(|s| s["id"].as_i64())
    };

    let mut cx = HeadlessAppContext::with_platform(
        platform::current_platform(true).text_system(),
        Arc::new(assets::Assets),
        platform::current_headless_renderer,
    );
    cx.allow_parking();
    let dark = spec["dark"] == true;
    cx.update(|cx| {
        gpui_kit::init(cx);
        settings::init(cx);
        desk::init(cx);
        // What is copied in a trial stays in the trial.
        k0_desk::copying::init(cx, |copied, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.plain)));
        settings::change(cx, |s| s.theme = if dark { settings::ThemeChoice::Dark } else { settings::ThemeChoice::Light });
        desk::open_window(cx);
    });
    let end = Instant::now() + PATIENCE;
    let window = loop {
        cx.run_until_parked();
        if let Some((window, _)) = cx.update(|cx| desk::desk(cx)) {
            break window;
        }
        assert!(Instant::now() < end, "the window never opened");
        std::thread::sleep(Duration::from_millis(10));
    };
    cx.simulate_window_scale_factor_change(window, 2.);
    let mut trial = Trial { cx, window };
    if let Some([w, h]) = spec["size"].as_array().map(Vec::as_slice) {
        let wanted = size(px(w.as_f64().unwrap_or(1440.) as f32), px(h.as_f64().unwrap_or(900.) as f32));
        trial.on(|window, cx| {
            window.resize(wanted);
            window.bounds_changed(cx);
        });
    }
    if let Some(story) = spec["story"].as_str()
        && let Err(why) = trial.open(story)
    {
        eprintln!("{why}");
        std::process::exit(1);
    }

    let stamp = k0_desk::week::now();
    let mut wrong = 0;
    for step in spec["steps"].as_array().expect("`steps` is a list") {
        let label = step["label"].as_str().unwrap_or("?");
        let went = trial.step(step);
        // A step that went wrong is photographed whole: what is there instead is what matters.
        let of = if went.is_ok() { step["shot"].clone() } else { Value::Bool(true) };
        let mut shot = None;
        if !of.is_null() && of != Value::Bool(false) {
            // A name of its own at every run: a window that has the old one open shows the new one.
            let name = format!("{label}-{stamp}.png");
            for old in std::fs::read_dir(&out).into_iter().flatten().flatten() {
                let old_name = old.file_name().to_string_lossy().into_owned();
                if old_name == format!("{label}.png") || old_name.strip_prefix(&format!("{label}-")).is_some_and(|r| r.trim_end_matches(".png").bytes().all(|b| b.is_ascii_digit())) {
                    let _ = std::fs::remove_file(old.path());
                }
            }
            match trial.picture(&of, &out.join(&name)) {
                Ok(()) => shot = Some(name),
                Err(why) => println!("{label}  no picture: {why}"),
            }
        }
        let note = match &went {
            Ok(()) => step["note"].as_str().unwrap_or_default().to_string(),
            Err(why) => why.clone(),
        };
        println!("{label}  {}  {note}", if went.is_ok() { "pass" } else { "FAIL" });
        wrong += i32::from(went.is_err());
        if let Some(id) = known(label) {
            let mut body = json!({ "state": if went.is_ok() { "pass" } else { "fail" }, "note": note });
            if let Some(shot) = shot {
                body["shot"] = shot.into();
            }
            if let Err(why) = k0(book, "PATCH", &format!("/api/backlog/uat/step/{id}"), Some(body)) {
                println!("{label}  not written down: {why}");
            }
        }
    }
    println!("{} pictures in {}", std::fs::read_dir(&out).map_or(0, |d| d.count()), out.display());
    let _ = std::fs::remove_dir_all(home);
    std::process::exit(wrong);
}

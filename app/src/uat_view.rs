//! The UAT of a story beside the conversation: what to do and what has to be seen, step by step,
//! ticked by whoever tried it. It reads k0 every two seconds while it is in sight and changes only
//! what changed: where one is reading, and what is open, stay as they are.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::look;

const EVERY: Duration = Duration::from_secs(2);

/// No more than this many things to look at in one picture: past it, nobody knows where to begin.
const MARKS: usize = 3;

/// Something to look at in a picture: where it is, in the picture's own pixels, and what to see there.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    says: String,
}

/// The picture of a step. The file is clean: what to look at is written beside it, in a file of the
/// same name ending in `.json`, and drawn over it here.
#[derive(Clone, Debug, PartialEq)]
struct Picture {
    step: Value,
    path: PathBuf,
    /// As many pixels as the file says; nothing for a kind of file whose beginning is not known.
    size: Option<(u32, u32)>,
    marks: Vec<Mark>,
}

impl Picture {
    fn of(step: &Value) -> Option<Picture> {
        let path = PathBuf::from(step["shot"].as_str().filter(|p| !p.is_empty())?);
        if !path.is_file() {
            return None;
        }
        let size = png_size(&path);
        let marks = std::fs::read_to_string(path.with_extension("json")).map(|t| marks(&t, size)).unwrap_or_default();
        Some(Picture { step: step.clone(), path, size, marks })
    }
}

/// How large a PNG is, from its first bytes.
fn png_size(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read as _;
    let mut head = [0u8; 24];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    let n = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    (head.starts_with(b"\x89PNG\r\n\x1a\n") && n(16) > 0 && n(20) > 0).then(|| (n(16), n(20)))
}

/// What to look at, as it was written beside the picture. What makes no sense, or is not in the
/// picture, is left out: a mark on nothing is worse than none.
fn marks(written: &str, size: Option<(u32, u32)>) -> Vec<Mark> {
    let Some((wide, tall)) = size else { return Vec::new() };
    let all: Value = serde_json::from_str(written).unwrap_or_default();
    list(&all["look"])
        .iter()
        .filter_map(|m| {
            let n = |k: &str| m[k].as_f64().map(|v| v as f32);
            let (x, y, w, h) = (n("x")?, n("y")?, n("w")?, n("h")?);
            let inside = w > 0. && h > 0. && x + w > 0. && y + h > 0. && x < wide as f32 && y < tall as f32;
            inside.then(|| Mark { x, y, w, h, says: text(&m["says"]) })
        })
        .take(MARKS)
        .collect()
}

/// Where a mark falls once the picture is fitted in the room it has: never larger than it is, whole,
/// in the middle.
fn placed(mark: &Mark, size: (u32, u32), room: Bounds<Pixels>) -> Bounds<Pixels> {
    let fitted = fitted(size, room);
    let scale = f32::from(fitted.size.width) / size.0 as f32;
    Bounds::new(
        fitted.origin + point(px(mark.x * scale), px(mark.y * scale)),
        gpui_kit::size(px(mark.w * scale), px(mark.h * scale)),
    )
}

/// Where a picture of this size is drawn in the room it has.
pub(crate) fn fitted(size: (u32, u32), room: Bounds<Pixels>) -> Bounds<Pixels> {
    ObjectFit::ScaleDown.get_bounds(room, gpui_kit::size(DevicePixels(size.0 as i32), DevicePixels(size.1 as i32)))
}

/// A picture with its marks over it, filling the room it is given. `small` is the one under a step:
/// only the dots, since a line round something an inch wide hides it.
fn marked(picture: &Picture, small: bool, edge: Hsla) -> impl IntoElement + use<> {
    let (size, marks) = (picture.size, picture.marks.clone());
    div()
        .relative()
        .size_full()
        .child(img(picture.path.clone()).absolute().inset_0().size_full().object_fit(ObjectFit::ScaleDown))
        .child(
            canvas(
                |_, _, _| {},
                move |room, _, window, cx| {
                    let Some(size) = size else { return };
                    let line = |b: Bounds<Pixels>, round: f32, wide: f32, colour: Hsla| {
                        quad(b, px(round), transparent_black(), px(wide), colour, BorderStyle::default())
                    };
                    if !small {
                        window.paint_quad(line(fitted(size, room), 4., 1., edge));
                    }
                    for (n, mark) in marks.iter().enumerate() {
                        // A little air round the thing, so the line touches none of its words.
                        let zone = placed(mark, size, room).dilate(px(4.));
                        if !small {
                            window.paint_quad(line(zone, 6., 2., look::over()));
                        }
                        let across = if small { 14. } else { 20. };
                        let dot = Bounds::centered_at(zone.origin - point(px(4.), px(4.)), gpui_kit::size(px(across), px(across)));
                        // Near an edge it comes in: a dot cut in half has no number.
                        let held = |at: Pixels, from: Pixels, to: Pixels| at.max(from).min((to - px(across)).max(from));
                        let dot = Bounds::new(
                            point(held(dot.origin.x, room.left(), room.right()), held(dot.origin.y, room.top(), room.bottom())),
                            dot.size,
                        );
                        window.paint_quad(quad(dot, px(across / 2.), look::over(), px(1.5), rgb(0xffffff), BorderStyle::default()));
                        let font_size = px(across * 0.6);
                        let run = TextRun {
                            len: 1,
                            font: Font { weight: FontWeight::BOLD, ..window.text_style().font() },
                            color: rgb(0xffffff).into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let number = window.text_system().shape_line((n + 1).to_string().into(), font_size, &[run], None);
                        let at = point(dot.center().x - number.width / 2., dot.origin.y);
                        let _ = number.paint(at, px(across), TextAlign::Left, None, window, cx);
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
}

/// The same dot in the words under a picture.
fn number(n: usize) -> impl IntoElement {
    div()
        .flex_none()
        .size(px(20.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(look::over())
        .text_color(rgb(0xffffff))
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .child(n.to_string())
}

/// What is done here that the session has to see to.
#[derive(Clone, Debug, PartialEq)]
pub enum UatEvent {
    /// A step to write about, quoted in the box.
    Quote(String),
    /// Claude is to go on with it.
    Start,
}

pub struct UatView {
    story: i64,
    cwd: PathBuf,
    /// The answer as k0 gave it; nothing until the first.
    uat: Option<Result<Value, String>>,
    /// What went wrong with the last thing done here.
    trouble: Option<String>,
    /// The words of each step, kept while they are the same: a selection in them stays too.
    texts: HashMap<String, (String, Entity<TextViewState>)>,
    /// The parts opened or closed by hand; the others are closed once they are done.
    folds: HashMap<i64, bool>,
    scroll: ScrollHandle,
    /// It has gone to the first step left: only the first time.
    placed: bool,
    reading: Option<Task<()>>,
    /// The steps that have a picture, in their order, with where it is.
    pictures: Vec<Picture>,
    /// The one being looked at.
    show: Option<usize>,
    /// Asked for before the pictures were read.
    wants_show: bool,
    focus: FocusHandle,
}

impl EventEmitter<UatEvent> for UatView {}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn client() -> k0_board_view::api::Client {
    k0_board_view::api::Client { port: crate::serving::port() }
}

/// How far a UAT has got, in a few words: "12 of 40 · 1 failed · 2 for you".
pub use k0_board_view::model::uat_progress as progress;

/// The step as it is quoted in the box: its number, which Claude knows it by, and its words.
pub fn quoted(step: &Value) -> String {
    k0_engine::links::quote(&text(&step["action"]), Some(&text(&step["label"])))
}

/// What a click on the box of a step makes of it.
pub fn ticked(state: &str) -> &'static str {
    if state == "pass" { "todo" } else { "pass" }
}

impl UatView {
    pub fn new(story: i64, cwd: PathBuf, cx: &mut Context<Self>) -> Self {
        let mut this = UatView {
            story,
            cwd,
            uat: None,
            trouble: None,
            texts: HashMap::new(),
            folds: HashMap::new(),
            scroll: ScrollHandle::new(),
            placed: false,
            reading: None,
            pictures: Vec::new(),
            show: None,
            wants_show: false,
            focus: cx.focus_handle(),
        };
        this.watch(cx);
        this
    }

    /// Reads it over and over, from now until [`Self::rest`].
    pub fn watch(&mut self, cx: &mut Context<Self>) {
        let story = self.story;
        self.reading = Some(cx.spawn(async move |this, cx| {
            loop {
                let answer = cx
                    .background_executor()
                    .spawn(async move { client().call("GET", &format!("/api/backlog/story/{story}/uat"), None).map_err(|e| e.said) })
                    .await;
                if this.update(cx, |this, cx| this.heard(answer, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(EVERY).await;
            }
        }));
    }

    /// Out of sight: nothing is asked of k0. Where it was is kept.
    pub fn rest(&mut self) {
        self.reading = None;
        self.show = None;
    }

    /// The pictures, from the first one. They change only when somebody turns them: a click on one of
    /// the two arrows, or the arrow keys. Esc goes back to the steps.
    pub fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wants_show = self.pictures.is_empty();
        self.look_at(0, window, cx);
    }

    fn look_at(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.turn_to(at, cx);
    }

    /// The picture on screen, counted from one, and how many there are.
    pub fn looking(&self) -> Option<(usize, usize)> {
        self.show.map(|at| (at + 1, self.pictures.len()))
    }

    fn turn_to(&mut self, at: usize, cx: &mut Context<Self>) {
        if at < self.pictures.len() {
            self.show = Some(at);
            cx.notify();
        }
    }

    fn page(&mut self, forward: bool, cx: &mut Context<Self>) {
        match self.show {
            Some(at) if forward => self.turn_to(at + 1, cx),
            Some(at) if at > 0 => self.turn_to(at - 1, cx),
            _ => {}
        }
    }

    fn stop_show(&mut self, cx: &mut Context<Self>) {
        self.show = None;
        cx.notify();
    }

    fn keys(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        if self.show.is_none() || e.keystroke.modifiers.modified() {
            return;
        }
        match e.keystroke.key.as_str() {
            "right" => self.page(true, cx),
            "left" => self.page(false, cx),
            "escape" => self.stop_show(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The picture that is up, what to look at in it, the step and how it went.
    fn slide(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, of) = self.looking()?;
        let picture = self.pictures.get(at - 1)?;
        let step = &picture.step;
        let (muted, border) = (cx.theme().muted_foreground, cx.theme().border);
        let failed = step["state"] == "fail";
        let id = &step["id"];
        let arrow = |id: &'static str, icon: IconName, tip: &'static str, off: bool| Button::new(id).icon(icon).small().tooltip(tip).disabled(off);
        // As wide as its widest, so that the arrows stay under the pointer all the way through.
        let count = format!("{at}/{of}");
        let widest = 2 * of.to_string().len() + 1;
        Some(
            div()
                .id("uat-show")
                .test_support()
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|this, e, _, cx| this.keys(e, cx)))
                .size_full()
                .flex()
                .flex_col()
                .bg(cx.theme().background)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_6()
                        .py_2()
                        .border_b_1()
                        .border_color(border)
                        .child(arrow("show-back", IconName::ChevronLeft, "The one before (←)", at == 1).on_click(cx.listener(|this, _, _, cx| this.page(false, cx))))
                        .child(
                            div()
                                .id("show-at")
                                .role(Role::Group)
                                .aria_label(count.clone())
                                .test_support()
                                .flex_none()
                                .min_w(px(widest as f32 * 9. + 8.))
                                .flex()
                                .justify_center()
                                .font_weight(FontWeight::MEDIUM)
                                .child(count),
                        )
                        .child(arrow("show-next", IconName::ChevronRight, "The next one (→)", at == of).on_click(cx.listener(|this, _, _, cx| this.page(true, cx))))
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("show-list")
                                .role(Role::Button)
                                .aria_label("All the steps")
                                .test_support()
                                .text_sm()
                                .text_color(muted)
                                .cursor_pointer()
                                .hover(|s| s.underline())
                                .child("All the steps")
                                .on_click(cx.listener(|this, _, _, cx| this.stop_show(cx))),
                        ),
                )
                // As tall as the picture comes out: its words are right under it, where the eye already is.
                .child(
                    div().min_h_0().flex().flex_col().px_6().py_5().map(|d| match picture.size {
                        None => d.flex_1().child(div().flex_1().min_h_0().child(marked(picture, false, border))),
                        Some((wide, tall)) => {
                            let room = div().w_full().min_h_0().max_h(px(tall as f32)).aspect_ratio(wide as f32 / tall as f32);
                            d.child(room.child(marked(picture, false, border)))
                        }
                    }),
                )
                .child(
                    div()
                        .px_6()
                        .pb_5()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .children(picture.marks.iter().enumerate().filter(|(_, m)| !m.says.is_empty()).map(|(n, m)| {
                            div()
                                .id(("show-mark", n))
                                .role(Role::Group)
                                .aria_label(format!("{}: {}", n + 1, m.says))
                                .test_support()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(number(n + 1))
                                .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(m.says.clone()))
                        }))
                        .child(
                            div().flex().gap_2().text_color(muted).child(div().flex_none().child(text(&step["label"]))).child(
                                div().flex_1().min_w_0().children(self.words(format!("do-{id}"))),
                            ),
                        )
                        // What had to be seen is what the numbers say already, unless it was not there.
                        .children(
                            self.words(format!("see-{id}")).filter(|_| failed || picture.marks.is_empty()).map(|t| div().text_color(muted).child(t)),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_none()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if failed { look::over() } else { look::under() })
                                        .child(match step["state"].as_str() {
                                            Some("pass") => "✓ It works",
                                            Some("fail") => "✕ It doesn't",
                                            Some("blocked") => "For you",
                                            _ => "To be tried again",
                                        }),
                                )
                                .child(div().flex_1().min_w_0().children(self.words(format!("note-{id}")))),
                        ),
                )
                .into_any_element(),
        )
    }

    pub fn uat(&self) -> Option<&Value> {
        self.uat.as_ref()?.as_ref().ok().filter(|v| v["parts"].is_array())
    }

    pub fn title(&self) -> String {
        self.uat().map(|u| text(&u["title"])).filter(|t| !t.is_empty()).unwrap_or_else(|| "UAT".into())
    }

    /// How far down it has been scrolled.
    pub fn scrolled(&self) -> f32 {
        f32::from(self.scroll.offset().y)
    }

    fn heard(&mut self, answer: Result<Value, String>, cx: &mut Context<Self>) {
        if self.uat.as_ref() == Some(&answer) {
            return;
        }
        // k0 restarting for a moment does not take away what is being read.
        if answer.is_err() && self.uat().is_some() {
            return;
        }
        self.uat = Some(answer);
        self.write_texts(cx);
        self.pictures = self
            .uat()
            .map(|u| list(&u["parts"]).iter().flat_map(|p| list(&p["steps"])).filter_map(Picture::of).collect())
            .unwrap_or_default();
        if self.pictures.is_empty() {
            self.show = None;
        } else if std::mem::take(&mut self.wants_show) {
            self.turn_to(0, cx);
        } else if let Some(at) = &mut self.show {
            *at = (*at).min(self.pictures.len() - 1);
        }
        if !self.placed
            && let Some(row) = self.row_of_next()
        {
            self.placed = true;
            if row > 0 {
                self.scroll.scroll_to_top_of_item(row);
            }
        }
        cx.notify();
    }

    fn write_texts(&mut self, cx: &mut Context<Self>) {
        let Some(uat) = self.uat().cloned() else { return };
        let mut wanted: Vec<(String, String)> =
            vec![("intro".into(), text(&uat["intro"])), ("risks".into(), text(&uat["risks"])), ("restore".into(), text(&uat["restore"]))];
        for p in list(&uat["parts"]) {
            wanted.push((format!("about-{}", p["id"]), text(&p["about"])));
            wanted.push((format!("restore-{}", p["id"]), text(&p["restore"])));
            for s in list(&p["steps"]) {
                wanted.push((format!("do-{}", s["id"]), text(&s["action"])));
                wanted.push((format!("see-{}", s["id"]), format!("→ {}", text(&s["expect"]))));
                wanted.push((format!("note-{}", s["id"]), text(&s["note"])));
            }
        }
        self.texts.retain(|k, _| wanted.iter().any(|(w, _)| w == k));
        for (key, said) in wanted {
            if said.is_empty() {
                self.texts.remove(&key);
            } else if self.texts.get(&key).is_none_or(|(was, _)| *was != said) {
                let drawn = {
                    let repo = crate::places::of(&self.cwd, cx);
                    k0_engine::links::linkify(&said, k0_engine::links::Places { repo: repo.as_deref(), ..self.cwd.as_path().into() })
                };
                self.texts.insert(key, (said, cx.new(|cx| TextViewState::markdown(&drawn, cx))));
            }
        }
    }

    fn words(&self, key: String) -> Option<AnyElement> {
        let (_, state) = self.texts.get(&key)?;
        Some(TextView::new(state).selectable(true).on_link_click(crate::session_view::follow(self.cwd.clone())).into_any_element())
    }

    pub fn is_open(&self, part: &Value) -> bool {
        let done = part["done"] == true;
        self.folds.get(&part["id"].as_i64().unwrap_or(0)).copied().unwrap_or(!done)
    }

    fn fold(&mut self, id: i64, open: bool, cx: &mut Context<Self>) {
        self.folds.insert(id, open);
        cx.notify();
    }

    /// The line of the list the first step left is on: the children are drawn in the same order.
    fn row_of_next(&self) -> Option<usize> {
        let uat = self.uat()?;
        let next = uat["counts"]["next"].as_str()?;
        let mut row = 1; // what stands before the parts is one line
        for p in list(&uat["parts"]) {
            if list(&p["steps"]).first().is_some_and(|s| s["label"] == next) {
                // The first of its part: from the part's own title, and from the top for the very first.
                return Some(if row == 1 { 0 } else { row });
            }
            row += 1;
            if !self.is_open(p) {
                continue;
            }
            for s in list(&p["steps"]) {
                if s["label"] == next {
                    return Some(row);
                }
                row += 1;
            }
            row += 1; // what closes the part
        }
        None
    }

    /// To the step Claude is on, or the first left.
    fn go_to_next(&mut self, cx: &mut Context<Self>) {
        let next = self.uat().map(|u| text(&u["counts"]["next"]));
        let part = self.uat().and_then(|u| list(&u["parts"]).iter().find(|p| list(&p["steps"]).iter().any(|s| Some(text(&s["label"])) == next))).and_then(|p| p["id"].as_i64());
        if let Some(part) = part {
            self.folds.insert(part, true);
        }
        if let Some(row) = self.row_of_next() {
            self.scroll.scroll_to_top_of_item(row);
        }
        cx.notify();
    }

    /// Something done here, told to k0, and the whole read again at once.
    fn tell(&mut self, method: &'static str, path: String, body: Value, cx: &mut Context<Self>) {
        self.trouble = None;
        let asking = cx.background_executor().spawn(async move { client().call(method, &path, Some(&body)).map_err(|e| e.said) });
        cx.spawn(async move |this, cx| {
            let answer = asking.await;
            let _ = this.update(cx, |this, cx| {
                this.trouble = answer.err();
                this.watch(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_step(&mut self, id: i64, state: &'static str, cx: &mut Context<Self>) {
        self.tell("PATCH", format!("/api/backlog/uat/step/{id}"), json!({ "state": state, "by": "user" }), cx);
    }

    pub fn accept(&mut self, cx: &mut Context<Self>) {
        self.tell("POST", format!("/api/backlog/story/{}/uat/accept", self.story), json!({ "accepted": true }), cx);
    }

    /// What stands before the parts: what it is, the risks and the yes they wait for.
    fn lead(&self, uat: &Value, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let risks = self.words("risks".into());
        let accepted = uat["risks_accepted_at"].is_number();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .pb_2()
            .children(self.words("intro".into()))
            .when_some(risks, |d, risks| {
                d.child(
                    div()
                        .id("uat-risks")
                        .test_support()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(if accepted { cx.theme().border } else { look::state(look::Stand::Approval, cx) })
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("Risks"))
                        .child(risks)
                        .when(accepted, |d| d.child(div().text_sm().text_color(muted).child("✓ Accepted")))
                        .when(!accepted, |d| {
                            d.child(
                                div().flex().child(
                                    Button::new("uat-accept").label("Accept the risks").primary().small().on_click(cx.listener(|this, _, _, cx| this.accept(cx))),
                                ),
                            )
                        }),
                )
            })
            .into_any_element()
    }

    fn part_title(&self, part: &Value, cx: &mut Context<Self>) -> AnyElement {
        let id = part["id"].as_i64().unwrap_or(0);
        let open = self.is_open(part);
        let steps = list(&part["steps"]);
        let over = steps.iter().filter(|s| matches!(s["state"].as_str(), Some("pass" | "skip"))).count();
        let done = part["done"] == true;
        let title = format!("{}. {}", part["n"], text(&part["title"]));
        let muted = cx.theme().muted_foreground;
        div()
            .id(("uat-part", id as usize))
            .role(Role::Button)
            .aria_label(title.clone())
            .test_support()
            .mt_4()
            .py_1()
            .flex()
            .items_baseline()
            .gap_2()
            .cursor_pointer()
            .border_t_1()
            .border_color(cx.theme().border)
            .hover(|s| s.bg(cx.theme().accent))
            .child(div().flex_none().w(px(14.)).text_color(muted).child(if open { "▾" } else { "▸" }))
            .child(div().min_w_0().flex_1().text_lg().font_weight(FontWeight::SEMIBOLD).when(done, |d| d.text_color(muted)).child(title))
            .child(div().flex_none().text_sm().text_color(if done { look::under() } else { muted }).child(if done {
                format!("✓ {over}")
            } else {
                format!("{over} of {}", steps.len())
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.fold(id, !open, cx)))
            .into_any_element()
    }

    fn step(&self, step: &Value, cx: &mut Context<Self>) -> AnyElement {
        let id = step["id"].as_i64().unwrap_or(0);
        let ix = id as usize;
        let state = text(&step["state"]);
        let (muted, accent, edge) = (cx.theme().muted_foreground, cx.theme().accent, cx.theme().border);
        let white: Hsla = rgb(0xffffff).into();
        let (mark, fill) = match state.as_str() {
            "pass" => ("✓", Some(look::under())),
            "fail" => ("✗", Some(look::over())),
            "blocked" => ("?", Some(look::near())),
            "skip" => ("–", None),
            _ => ("", None),
        };
        let doing = state == "doing";
        let quote = quoted(step);
        let wrong = quote.clone();
        let label = text(&step["label"]);
        let who = if step["by"] == "user" { "You" } else { "Claude" };
        let how = match state.as_str() {
            "pass" => Some(who.to_string()),
            "fail" => Some(format!("{who}: doesn't work")),
            "blocked" => Some("For you".to_string()),
            "skip" => Some(format!("{who}: skipped")),
            "doing" => Some("Claude is on it".to_string()),
            _ => None,
        };
        let shot = self.pictures.iter().enumerate().find(|(_, p)| p.step["id"] == step["id"]).map(|(at, p)| (at, p.clone()));
        let touches = match step["touches"].as_str() {
            Some("test") => Some("writes on test data"),
            Some("real") => Some("writes on real data"),
            _ => None,
        };
        let real = step["touches"] == "real";
        let actor = text(&step["actor"]);
        let next = ticked(&state);
        div()
            .id(("uat-step", ix))
            .test_support()
            .flex()
            .items_start()
            .gap_2()
            .py_2()
            .px_1()
            .rounded_md()
            .when(doing, |d| d.bg(look::state(look::Stand::Working, cx).opacity(0.35)))
            .child(
                div()
                    .id(("uat-tick", ix))
                    .role(Role::CheckBox)
                    .aria_label(format!("{label} works"))
                    .test_support()
                    .flex_none()
                    .mt(px(2.))
                    .size(px(18.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(fill.unwrap_or(muted))
                    .when_some(fill, |d, fill| d.bg(fill).text_color(if state == "blocked" { look::ink() } else { white }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .cursor_pointer()
                    .tooltip(move |window, cx| Tooltip::new(if next == "todo" { "Put it back: to be tried" } else { "It works" }).build(window, cx))
                    .child(mark)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_step(id, next, cx))),
            )
            .child(
                div()
                    .id(("uat-number", ix))
                    .role(Role::Button)
                    .aria_label(format!("Write about {label}"))
                    .test_support()
                    .flex_none()
                    .px_1()
                    .rounded_md()
                    .text_color(muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(accent))
                    .tooltip(|window, cx| Tooltip::new("Quote in your reply").build(window, cx))
                    .child(label)
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(UatEvent::Quote(quote.clone())))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(self.words(format!("do-{id}")))
                    .children(self.words(format!("see-{id}")).map(|t| div().text_color(muted).child(t)))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x_3()
                            .text_sm()
                            .text_color(muted)
                            .when(!actor.is_empty(), |d| d.child(actor))
                            .when_some(touches, |d, t| d.child(div().when(real, |d| d.text_color(look::over())).child(t)))
                            .when_some(how, |d, how| d.child(div().font_weight(FontWeight::MEDIUM).child(how)))
                            .when(state != "fail", |d| {
                                d.child(
                                    div()
                                        .id(("uat-wrong", ix))
                                        .role(Role::Button)
                                        .aria_label("Doesn't work")
                                        .test_support()
                                        .px_1p5()
                                        .rounded_md()
                                        .bg(cx.theme().secondary)
                                        .text_color(cx.theme().foreground)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(edge))
                                        .child("Doesn't work")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_step(id, "fail", cx);
                                            cx.emit(UatEvent::Quote(wrong.clone()));
                                        })),
                                )
                            }),
                    )
                    .children(self.words(format!("note-{id}")).map(|t| div().pl_2().border_l_2().border_color(edge).child(t)))
                    .children(shot.map(|(at, picture)| {
                        // Small here; a click shows it whole, and the others after it.
                        let wide = picture.size.map_or(160., |(w, h)| (96. * w as f32 / h as f32).clamp(60., 240.));
                        div().mt_1().flex().child(
                            div()
                                .id(("uat-shot", ix))
                                .role(Role::Button)
                                .aria_label("Picture")
                                .test_support()
                                .h(px(96.))
                                .w(px(wide))
                                .rounded_md()
                                .overflow_hidden()
                                .border_1()
                                .border_color(edge)
                                .cursor_pointer()
                                .child(marked(&picture, true, edge))
                                .on_click(cx.listener(move |this, _, window, cx| this.look_at(at, window, cx))),
                        )
                    })),
            )
            .into_any_element()
    }
}

impl Render for UatView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let quiet = |said: String| div().size_full().px_6().py_4().text_color(muted).child(said);
        let uat = match &self.uat {
            None => return quiet("Reading the UAT…".into()).into_any_element(),
            Some(Err(said)) => return quiet(said.clone()).into_any_element(),
            Some(Ok(v)) if !v["parts"].is_array() => {
                return quiet("This story has no UAT yet. Claude writes it, then tries the product step by step, and comes to you for what it cannot do.".into())
                    .id("uat-none")
                    .test_support()
                    .child(
                        div().mt_3().flex().child(Button::new("uat-start").label("Claude writes it").primary().on_click(cx.listener(|_, _, _, cx| cx.emit(UatEvent::Start)))),
                    )
                    .into_any_element();
            }
            Some(Ok(v)) => v.clone(),
        };
        if let Some(slide) = self.slide(cx) {
            return slide;
        }
        let pictures = self.pictures.len();
        let counts = uat["counts"].clone();
        let doing = counts["doing"].as_i64().unwrap_or(0) > 0;
        let next = counts["next"].as_str().map(str::to_string);
        // Every child of the list is a line `row_of_next` counts: keep the two the same.
        let mut lines: Vec<AnyElement> = vec![self.lead(&uat, cx)];
        for p in list(&uat["parts"]) {
            let open = self.is_open(p);
            let about = self.words(format!("about-{}", p["id"])).filter(|_| open);
            lines.push(div().child(self.part_title(p, cx)).children(about.map(|t| div().px_1().py_1().text_color(muted).child(t))).into_any_element());
            if !open {
                continue;
            }
            lines.extend(list(&p["steps"]).iter().map(|s| self.step(s, cx)));
            lines.push(
                div()
                    .children(self.words(format!("restore-{}", p["id"])).map(|t| div().pt_1().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("To put it back")).child(t)))
                    .into_any_element(),
            );
        }
        lines.push(
            div()
                .children(self.words("restore".into()).map(|t| {
                    div().mt_4().pt_2().border_t_1().border_color(cx.theme().border).child(div().font_weight(FontWeight::SEMIBOLD).child("At the end")).child(t)
                }))
                .into_any_element(),
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x_3()
                    .gap_y_1()
                    .px_6()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(div().id("uat-progress").test_support().text_sm().text_color(muted).child(progress(&counts)))
                    .when_some(next, |d, next| {
                        d.child(
                            div()
                                .id("uat-next")
                                .role(Role::Button)
                                .aria_label("Go to the next step")
                                .test_support()
                                .text_sm()
                                .cursor_pointer()
                                .underline()
                                .child(if doing { format!("Claude is at {next}") } else { format!("Next: {next}") })
                                .on_click(cx.listener(|this, _, _, cx| this.go_to_next(cx))),
                        )
                    })
                    .child(div().flex_1())
                    .when(pictures > 0, |d| {
                        d.child(
                            Button::new("uat-pictures")
                                .label("Pictures")
                                .small()
                                .tooltip("What was tried, a picture for each step, with what to look at")
                                .on_click(cx.listener(|this, _, window, cx| this.look(window, cx))),
                        )
                    })
                    .when(!doing && counts["todo"].as_i64().unwrap_or(0) > 0, |d| {
                        d.child(
                            Button::new("uat-start")
                                .label("Claude does it")
                                .primary()
                                .small()
                                .tooltip("Claude tries every step it can, and comes to you for the rest")
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(UatEvent::Start))),
                        )
                    }),
            )
            .when_some(self.trouble.clone(), |d, said| d.child(div().px_6().py_1().text_sm().text_color(cx.theme().danger).child(said)))
            .child(
                div()
                    .id("uat-body")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px_6()
                    .py_4()
                    .children(lines),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn said_in_a_few_words() {
        assert_eq!(progress(&json!({ "total": 40, "passed": 11, "skipped": 1, "failed": 0, "blocked": 0 })), "12 of 40");
        assert_eq!(progress(&json!({ "total": 4, "passed": 1, "failed": 1, "blocked": 2 })), "1 of 4 · 1 failed · 2 for you");
        assert_eq!(quoted(&json!({ "label": "1.3", "action": "Press Buy" })), "> 1.3 Press Buy");
        assert_eq!((ticked("todo"), ticked("fail"), ticked("pass")), ("pass", "pass", "todo"));
    }

    fn mark(x: f32, y: f32, w: f32, h: f32) -> Mark {
        Mark { x, y, w, h, says: "here".into() }
    }

    fn room(w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(100.), px(50.)), gpui_kit::size(px(w), px(h)))
    }

    #[::core::prelude::v1::test]
    fn a_mark_falls_on_its_thing_whatever_the_room() {
        // Smaller than the room: as large as it is, in the middle.
        let at = placed(&mark(10., 20., 40., 30.), (200, 100), room(400., 300.));
        assert_eq!(at, Bounds::new(point(px(100. + 100. + 10.), px(50. + 100. + 20.)), gpui_kit::size(px(40.), px(30.))));
        // Wide, then tall: half as large, against the side that holds it.
        let at = placed(&mark(100., 40., 80., 20.), (800, 200), room(400., 300.));
        assert_eq!(at, Bounds::new(point(px(150.), px(50. + 100. + 20.)), gpui_kit::size(px(40.), px(10.))));
        let at = placed(&mark(0., 600., 100., 100.), (200, 600), room(400., 300.));
        assert_eq!(at.origin, point(px(100. + 150.), px(350.)));
    }

    #[::core::prelude::v1::test]
    fn what_to_look_at_is_read_leniently() {
        let one = r#"{"x": 1, "y": 2, "w": 30, "h": 10, "says": "Here"}"#;
        let many = |n: usize| format!("{{\"look\": [{}]}}", vec![one; n].join(","));
        assert_eq!(marks(&many(1), Some((100, 100))), [Mark { x: 1., y: 2., w: 30., h: 10., says: "Here".into() }]);
        assert_eq!(marks(&many(5), Some((100, 100))).len(), MARKS);
        assert!(marks(&many(1), None).is_empty(), "nowhere to put it");
        for wrong in ["", "not json", "{}", r#"{"look": [{"x": 1}]}"#, r#"{"look": [{"x": 200, "y": 0, "w": 5, "h": 5}]}"#, r#"{"look": [{"x": 1, "y": 1, "w": 0, "h": 5}]}"#] {
            assert!(marks(wrong, Some((100, 100))).is_empty(), "{wrong}");
        }
    }
}

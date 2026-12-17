//! The UAT of a story beside the conversation: what to do and what has to be seen, step by step,
//! ticked by whoever tried it. It reads k0 every two seconds while it is in sight and changes only
//! what changed: where one is reading, and what is open, stay as they are.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::look;

const EVERY: Duration = Duration::from_secs(2);

/// How long each picture stays when they are played.
const LOOK: Duration = Duration::from_secs(4);

/// The pictures being played: which one is up, and whether the next comes by itself.
struct Show {
    at: usize,
    running: bool,
    /// Turns the page; a page turned by hand starts it again.
    _clock: Option<Task<()>>,
}

/// What is done here that the session has to see to.
#[derive(Clone, Debug, PartialEq)]
pub enum UatEvent {
    /// A step to write about, quoted in the box.
    Quote(String),
    /// Claude is to go on with it.
    Start,
    /// A picture to look at.
    Open(PathBuf),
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
    pictures: Vec<(Value, PathBuf)>,
    show: Option<Show>,
    /// Asked to play before the pictures were read.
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

/// The steps that have a picture, in their order.
fn pictured(uat: &Value) -> Vec<(Value, PathBuf)> {
    list(&uat["parts"])
        .iter()
        .flat_map(|p| list(&p["steps"]))
        .filter(|s| s["shot"].as_str().is_some_and(|p| !p.is_empty()))
        .map(|s| (s.clone(), PathBuf::from(text(&s["shot"]))))
        .collect()
}

fn wrong(step: &Value) -> bool {
    step["state"] == "fail"
}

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

    /// The pictures from the first one. Space stops and goes on, the arrows turn the page, Esc goes
    /// back to the list.
    pub fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wants_show = self.pictures.is_empty();
        self.focus.focus(window, cx);
        if !self.pictures.is_empty() {
            self.turn_to(0, true, cx);
        }
    }

    /// The picture on screen, counted from one, and how many there are.
    pub fn playing(&self) -> Option<(usize, usize, bool)> {
        self.show.as_ref().map(|s| (s.at + 1, self.pictures.len(), s.running))
    }

    fn turn_to(&mut self, at: usize, running: bool, cx: &mut Context<Self>) {
        if at >= self.pictures.len() {
            return;
        }
        // The last one stays up: the end is not a list that comes back by itself.
        let running = running && at + 1 < self.pictures.len();
        let clock = running.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOOK).await;
                let _ = this.update(cx, |this, cx| this.turn_to(at + 1, true, cx));
            })
        });
        self.show = Some(Show { at, running, _clock: clock });
        cx.notify();
    }

    fn page(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some((at, _, running)) = self.playing() else { return };
        // `at` is counted from one: going back from the first stays there.
        self.turn_to(if forward { at } else { at.saturating_sub(2) }, running, cx);
    }

    fn pause(&mut self, cx: &mut Context<Self>) {
        let Some((at, of, running)) = self.playing() else { return };
        // From the end it starts over.
        self.turn_to(if !running && at == of { 0 } else { at - 1 }, !running, cx);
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
            "space" => self.pause(cx),
            "right" => self.page(true, cx),
            "left" => self.page(false, cx),
            "escape" => self.stop_show(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The picture that is up, with what was done, what had to be seen and how it went.
    fn slide(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, of, running) = self.playing()?;
        let (step, picture) = self.pictures.get(at - 1)?;
        let muted = cx.theme().muted_foreground;
        let failed = step["state"] == "fail";
        let id = &step["id"];
        let button = |id: &'static str, label: &'static str, tip: &'static str| Button::new(id).label(label).small().tooltip(tip);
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
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .px_6()
                        .py_2()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(button("show-back", "◀", "The one before (←)").on_click(cx.listener(|this, _, _, cx| this.page(false, cx))))
                        .child(
                            button("show-pause", if running { "❚❚" } else { "▶" }, if running { "Stop here (space)" } else { "Go on (space)" })
                                .on_click(cx.listener(|this, _, _, cx| this.pause(cx))),
                        )
                        .child(button("show-next", "▶▶", "The next one (→)").on_click(cx.listener(|this, _, _, cx| this.page(true, cx))))
                        .child(div().id("show-at").role(Role::Group).aria_label(format!("{at} of {of}")).test_support().text_sm().text_color(muted).child(format!("{at} of {of}")))
                        .child(div().flex_1())
                        .child(Button::new("show-list").label("All the steps").small().on_click(cx.listener(|this, _, _, cx| this.stop_show(cx)))),
                )
                // How far along, a piece for each picture.
                .child(div().flex().gap_1().px_6().pt_3().children((0..of).map(|i| {
                    let gone = wrong(&self.pictures[i].0);
                    div().h(px(4.)).flex_1().rounded_full().bg(if i >= at { cx.theme().border } else if gone { look::over() } else { look::under() })
                })))
                .child(
                    div().flex_1().min_h_0().px_6().py_4().flex().items_center().justify_center().child(
                        img(picture.clone()).max_w_full().max_h_full().object_fit(ObjectFit::Contain).rounded_md().border_1().border_color(cx.theme().border),
                    ),
                )
                .child(
                    div()
                        .px_6()
                        .pb_4()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div().flex().gap_2().child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(text(&step["label"]))).child(
                                div().flex_1().min_w_0().children(self.words(format!("do-{id}"))),
                            ),
                        )
                        .children(self.words(format!("see-{id}")).map(|t| div().text_color(muted).child(t)))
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
            .map(|u| pictured(u).into_iter().filter(|(_, p)| p.is_file()).collect())
            .unwrap_or_default();
        if self.pictures.is_empty() {
            self.show = None;
        } else if std::mem::take(&mut self.wants_show) {
            self.turn_to(0, true, cx);
        } else if let Some(show) = &mut self.show {
            show.at = show.at.min(self.pictures.len() - 1);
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
                let drawn = k0_engine::links::linkify(&said, &self.cwd);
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
        let shot = self.pictures.iter().find(|(s, _)| s["id"] == step["id"]).map(|(_, p)| p.clone());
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
                    .children(shot.map(|path| {
                        // Small here; a click shows it whole.
                        let open = path.clone();
                        div().mt_1().flex().child(
                            div()
                                .id(("uat-shot", ix))
                                .role(Role::Button)
                                .aria_label("Picture")
                                .test_support()
                                .h(px(96.))
                                .max_w(px(240.))
                                .rounded_md()
                                .overflow_hidden()
                                .border_1()
                                .border_color(edge)
                                .cursor_pointer()
                                .child(img(path).h_full().max_w(px(240.)).object_fit(ObjectFit::Contain))
                                .on_click(cx.listener(move |_, _, _, cx| cx.emit(UatEvent::Open(open.clone())))),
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
                            Button::new("uat-play")
                                .label("▶  Play")
                                .small()
                                .tooltip(if pictures == 1 { "The one picture taken".to_string() } else { format!("The {pictures} pictures taken, one after the other") })
                                .on_click(cx.listener(|this, _, window, cx| this.play(window, cx))),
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
}

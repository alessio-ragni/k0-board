//! The board's third shape: one repository's road, read from `GET /api/backlog/roadmap`. Its
//! open epics in order, as a strip of stages as long as their stories, then one band per epic
//! with its stories as bricks in the colour of their state, what the epic decided to leave out
//! and the three themes every epic is asked about; at the bottom, everything postponed or
//! discarded with its reason. Pointing at a brick lights the arrows to what it waits on and what
//! waits on it; a click opens the story's panel beside, where its session is one more click.
//! Nothing is edited from here: it is for seeing how the pieces fit.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;

use crate::chrome::state_pill;
use crate::look::Look;
use crate::{BoardView, Side, logic};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brick {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub tldr: String,
    pub state: String,
    /// The keys of the stories this one waits on.
    pub deps: Vec<String>,
    pub blocked: bool,
    pub session_status: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Left {
    pub label: String,
    pub text: String,
    pub later_key: Option<String>,
    pub later_state: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Theme {
    pub theme: String,
    /// `(label, text)` of the decisions taken about it; empty when it was never gone through.
    pub decisions: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub why: String,
    pub done: i64,
    pub total: i64,
    pub stories: Vec<Brick>,
    pub out: Vec<Left>,
    pub themes: Vec<Theme>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelved {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub state: String,
    pub reason: String,
    pub epic_key: Option<String>,
    pub is_epic: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Roadmap {
    pub repo: String,
    pub repo_name: String,
    pub stages: Vec<Stage>,
    pub shelved: Vec<Shelved>,
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn opt(v: &Value) -> Option<String> {
    v.as_str().filter(|t| !t.is_empty()).map(str::to_string)
}

fn n(v: &Value) -> i64 {
    v.as_i64().unwrap_or_default()
}

fn each<T>(v: &Value, f: impl Fn(&Value) -> T) -> Vec<T> {
    v.as_array().map(|a| a.iter().map(f).collect()).unwrap_or_default()
}

/// The names the themes are shown by, in the order every epic is asked about them.
pub const THEMES: [(&str, &str); 3] =
    [("costs", "Costs"), ("alarms", "Alarms and monitoring"), ("privacy", "Privacy and personal data")];

impl Roadmap {
    pub fn read(v: &Value) -> Roadmap {
        let stages = each(&v["epics"], |e| Stage {
            id: n(&e["id"]),
            key: s(&e["key"]),
            title: s(&e["title"]),
            why: s(&e["why"]),
            done: n(&e["progress"]["done"]),
            total: n(&e["progress"]["total"]),
            stories: each(&e["stories"], |b| Brick {
                id: n(&b["id"]),
                key: s(&b["key"]),
                title: s(&b["title"]),
                tldr: s(&b["tldr"]),
                state: s(&b["state"]),
                deps: each(&b["deps"], |d| d.as_str().map(str::to_string).unwrap_or_else(|| s(&d["key"]))),
                blocked: b["blocked"].as_bool().unwrap_or(false),
                session_status: opt(&b["session_status"]),
            }),
            out: each(&e["out"], |d| Left {
                label: s(&d["label"]),
                text: s(&d["text"]),
                later_key: opt(&d["later_key"]),
                later_state: opt(&d["later_state"]),
            }),
            themes: THEMES
                .iter()
                .map(|(name, _)| Theme {
                    theme: name.to_string(),
                    decisions: e["themes"]
                        .as_array()
                        .and_then(|a| a.iter().find(|t| t["theme"] == *name))
                        .map(|t| each(&t["decisions"], |d| (s(&d["label"]), s(&d["text"]))))
                        .unwrap_or_default(),
                })
                .collect(),
        });
        let shelf = |x: &Value, is_epic: bool| Shelved {
            id: n(&x["id"]),
            key: s(&x["key"]),
            title: s(&x["title"]),
            state: s(&x["state"]),
            reason: s(&x["reason"]),
            epic_key: opt(&x["epic_key"]),
            is_epic,
        };
        let mut shelved = each(&v["out"]["epics"], |x| shelf(x, true));
        shelved.extend(each(&v["out"]["stories"], |x| shelf(x, false)));
        Roadmap { repo: s(&v["repo"]), repo_name: s(&v["repo_name"]), stages, shelved }
    }

    /// The arrows among the bricks: `(waits, on)` by story id, for keys this road knows.
    pub fn edges(&self) -> Vec<(i64, i64)> {
        let ids: HashMap<&str, i64> =
            self.stages.iter().flat_map(|e| &e.stories).map(|b| (b.key.as_str(), b.id)).collect();
        self.stages
            .iter()
            .flat_map(|e| &e.stories)
            .flat_map(|b| b.deps.iter().filter_map(|k| ids.get(k.as_str()).map(|on| (b.id, *on))))
            .collect()
    }

    /// The bricks joined to `id` by one arrow, either way, and `id` itself.
    pub fn near(&self, id: i64) -> Vec<(i64, i64)> {
        self.edges().into_iter().filter(|(a, b)| *a == id || *b == id).collect()
    }
}

/// Where each brick was drawn in the last frame, for the arrows over them.
pub(crate) type Places = Rc<RefCell<HashMap<i64, Bounds<Pixels>>>>;

impl BoardView {
    /// Roadmap on the bar's switch, or back to Kanban or List.
    pub fn set_roadmap(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.roadmap = on;
        self.prefs.save();
        if on {
            self.load_roadmap(cx);
        }
        cx.notify();
    }

    pub fn is_roadmap(&self) -> bool {
        self.backlog() && self.prefs.roadmap
    }

    /// The window's "Open roadmap": this repository's road, wherever the board was.
    pub fn show_roadmap(&mut self, repo: &str, cx: &mut Context<Self>) {
        self.prefs.lane = None;
        self.prefs.repo = repo.to_string();
        self.set_roadmap(true, cx);
    }

    /// Asks for the road of the repository the board is filtered to, unless a question is out.
    pub(crate) fn load_roadmap(&mut self, cx: &mut Context<Self>) {
        let repo = self.prefs.repo.clone();
        if repo.is_empty() || self.road_asking {
            return;
        }
        self.road_asking = true;
        let client = self.client.clone();
        let asked = repo.clone();
        let reading = cx.background_executor().spawn(async move { client.roadmap(&asked) });
        cx.spawn(async move |this, cx| {
            let answer = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.road_asking = false;
                match answer {
                    Ok(v) => {
                        this.road = Some(Roadmap::read(&v));
                        this.road_trouble = None;
                    }
                    Err(e) => this.road_trouble = Some(e.said),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn render_roadmap(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = Look::of(cx);
        let page = div().id("roadmap").test_support().size_full().overflow_y_scroll().px(px(28.)).pt(px(22.)).pb(px(60.));
        if self.prefs.repo.is_empty() {
            let columns = self.board.as_ref().map(|b| b.settled.columns.clone()).unwrap_or_default();
            return page
                .child(div().font_family(l.hand()).text_size(l.t(crate::look::HAND_COLUMN + 4.)).text_color(l.heading).child("Roadmap"))
                .child(div().mt(px(6.)).text_color(l.muted).child("A roadmap is one repository's road. Which one?"))
                .child(div().mt(px(14.)).flex().flex_wrap().gap(px(8.)).children(columns.into_iter().enumerate().map(|(i, c)| {
                    let path = c.path.clone();
                    div()
                        .id(("road-repo", i))
                        .test_support()
                        .px(px(12.))
                        .py(px(6.))
                        .rounded_full()
                        .border_1()
                        .border_color(l.line)
                        .bg(l.paper)
                        .cursor_pointer()
                        .hover(|d| d.bg(l.hover))
                        .child(c.name.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choose_repo(path.clone(), cx);
                            this.load_roadmap(cx);
                        }))
                })))
                .into_any_element();
        }
        let Some(road) = self.road.clone().filter(|r| r.repo == self.prefs.repo) else {
            if !self.road_asking && self.road_trouble.is_none() {
                self.load_roadmap(cx);
            }
            let said = self.road_trouble.clone().unwrap_or_else(|| "Reading the road…".into());
            return page.child(div().text_color(l.muted).child(said)).into_any_element();
        };
        let open_id = match self.side {
            Some(Side::Story(id)) => Some(id),
            _ => None,
        };
        let lit = self.road_hover.or(open_id);
        let places: Places = self.road_places.clone();
        places.borrow_mut().clear();
        let near = lit.map(|id| road.near(id)).unwrap_or_default();
        let ink = l.ink;
        let arrows = canvas(|_, _, _| {}, move |_, _, window, _| {
            let at = places.borrow();
            for (waits, on) in &near {
                if let (Some(a), Some(b)) = (at.get(on), at.get(waits)) {
                    let c = logic::route(crate::rect(a), crate::rect(b));
                    crate::kanban::paint_arrow(&c, ink, false, 1.0, window);
                }
            }
        })
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let total: i64 = road.stages.iter().map(|e| e.stories.len().max(1) as i64).sum();
        let strip = div().mt(px(16.)).flex().gap(px(4.)).children(road.stages.iter().enumerate().map(|(i, e)| {
            let (chip, text, _, bar) = l.epic(logic::epic_hue(&e.key));
            let share = e.stories.len().max(1) as f32 / total.max(1) as f32;
            let done = e.stories.iter().filter(|b| b.state == "Done").count();
            let filled = if e.stories.is_empty() { 0. } else { done as f32 / e.stories.len() as f32 };
            div()
                .id(("road-stage", i))
                .test_support()
                .w(relative(share))
                .min_w(px(70.))
                .relative()
                .overflow_hidden()
                .rounded(px(7.))
                .bg(chip)
                .px(px(10.))
                .pt(px(8.))
                .pb(px(12.))
                .child(div().absolute().bottom_0().left_0().h(px(5.)).w(relative(filled)).bg(bar))
                .child(div().text_size(l.t(13.)).font_weight(FontWeight::SEMIBOLD).text_color(text).truncate().child(format!("{}. {}", i + 1, e.title)))
                .child(div().text_size(l.t(12.)).text_color(text).opacity(0.8).child(format!("{done} of {} done", e.stories.len())))
        }));

        let mut body: Vec<AnyElement> = Vec::new();
        body.push(
            div()
                .flex()
                .items_baseline()
                .gap(px(12.))
                .child(div().font_family(l.hand()).text_size(l.t(crate::look::HAND_COLUMN + 4.)).text_color(l.heading).child(format!("{} — the road", road.repo_name)))
                .child(div().ml_auto().text_size(l.t(13.)).text_color(l.muted).child(format!(
                    "{} {} in order, {} {}",
                    road.stages.len(),
                    if road.stages.len() == 1 { "epic" } else { "epics" },
                    road.stages.iter().map(|e| e.stories.len()).sum::<usize>(),
                    "stories",
                )))
                .into_any_element(),
        );
        if road.stages.is_empty() {
            body.push(div().mt(px(14.)).text_color(l.muted).child("No open epic in this repository. /k0-epic is where one starts.").into_any_element());
        } else {
            body.push(strip.into_any_element());
        }
        for (i, e) in road.stages.iter().enumerate() {
            body.push(self.road_stage(i, e, lit, &l, cx).into_any_element());
        }
        if !road.shelved.is_empty() {
            body.push(self.road_shelf(&road.shelved, &l, cx).into_any_element());
        }
        page.child(div().relative().children(body).child(arrows)).into_any_element()
    }

    fn road_stage(&self, i: usize, e: &Stage, lit: Option<i64>, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let (chip, text, _, bar) = l.epic(logic::epic_hue(&e.key));
        let epic_id = e.id;
        let heading = div()
            .flex()
            .gap(px(14.))
            .items_start()
            .child(
                div()
                    .flex_none()
                    .size(px(36.))
                    .rounded(px(8.))
                    .bg(bar)
                    .text_color(l.paper)
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_weight(FontWeight::BOLD)
                    .child(format!("{}", i + 1)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(8.))
                            .child(div().text_size(l.t(18.)).font_weight(FontWeight::SEMIBOLD).child(e.title.clone()))
                            .child(
                                div()
                                    .id(("road-epic", i))
                                    .test_support()
                                    .px(px(7.))
                                    .rounded(px(5.))
                                    .bg(chip)
                                    .text_color(text)
                                    .font_family(l.mono())
                                    .text_size(l.t(12.))
                                    .cursor_pointer()
                                    .child(e.key.clone())
                                    .on_click(cx.listener(move |this, _, _, cx| this.open_side_epic(epic_id, cx))),
                            )
                            .child(div().ml_auto().text_size(l.t(13.)).text_color(l.muted).child(format!("{} of {} done", e.done, e.total))),
                    )
                    .when(!e.why.is_empty(), |d| d.child(div().mt(px(4.)).text_size(l.t(14.)).text_color(l.muted).child(first_lines(&e.why, 3)))),
            );
        let bricks = div().mt(px(12.)).flex().flex_wrap().gap(px(10.)).children(e.stories.iter().map(|b| self.road_brick(b, bar, lit, l, cx)));
        let out = (!e.out.is_empty()).then(|| {
            div()
                .mt(px(12.))
                .child(div().text_size(l.t(12.)).font_weight(FontWeight::SEMIBOLD).text_color(l.muted).child("NOT DOING"))
                .children(e.out.iter().enumerate().map(|(j, d)| {
                    let later = d.later_key.clone();
                    div()
                        .id(SharedString::from(format!("road-out-{}-{j}", e.key)))
                        .mt(px(4.))
                        .flex()
                        .gap(px(8.))
                        .text_size(l.t(14.))
                        .child(div().flex_none().font_family(l.mono()).text_size(l.t(12.)).text_color(l.muted).child(d.label.clone()))
                        .child(div().flex_1().min_w_0().line_through().text_color(l.muted).child(d.text.clone()))
                        .when_some(later, |row, key| {
                            let k = key.clone();
                            row.child(
                                div()
                                    .flex_none()
                                    .text_size(l.t(12.))
                                    .text_color(l.keep)
                                    .cursor_pointer()
                                    .child(format!("later → {key}"))
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| this.open_side_key(&k, cx))),
                            )
                        })
                }))
        });
        let themes = div().mt(px(12.)).flex().flex_wrap().gap(px(8.)).children(e.themes.iter().map(|t| {
            let name = crate::roadmap::THEMES.iter().find(|(k, _)| *k == t.theme).map(|(_, v)| *v).unwrap_or("");
            let missing = t.decisions.is_empty();
            let said = t.decisions.iter().map(|(_, text)| text.clone()).collect::<Vec<_>>().join(" · ");
            div()
                .max_w(px(420.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(7.))
                .border_1()
                .border_color(if missing { l.warn } else { l.line })
                .bg(l.paper)
                .text_size(l.t(13.))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(if missing { l.warn } else { l.ink }).child(name))
                .child(div().text_color(l.muted).child(if missing { "Not gone through yet".to_string() } else { said }))
        }));
        div()
            .id(("road-band", i))
            .test_support()
            .mt(px(26.))
            .pt(px(18.))
            .border_t_1()
            .border_color(l.line)
            .child(heading)
            .child(bricks)
            .when_some(out, |d, o| d.child(o))
            .child(themes)
    }

    fn road_brick(&self, b: &Brick, edge: Hsla, lit: Option<i64>, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let id = b.id;
        let places = self.road_places.clone();
        let on = lit == Some(id);
        let done = b.state == "Done";
        div()
            .id(("brick", id as usize))
            .test_support()
            .w(px(232.))
            .relative()
            .p(px(10.))
            .rounded(px(8.))
            .bg(l.paper)
            .border_2()
            .border_color(if on { l.ink } else { edge })
            .when(done, |d| d.opacity(0.62))
            .cursor_pointer()
            .hover(|d| d.shadow_md())
            .child(canvas(move |bounds, _, _| { places.borrow_mut().insert(id, bounds); }, |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().font_family(l.mono()).text_size(l.t(12.)).text_color(l.muted).child(b.key.clone()))
                    .child(div().ml_auto().child(state_pill(&b.state, l))),
            )
            .child(div().mt(px(4.)).font_weight(FontWeight::SEMIBOLD).text_size(l.t(15.)).child(b.title.clone()))
            .when(!b.tldr.is_empty(), |d| d.child(div().mt(px(3.)).text_size(l.t(13.)).text_color(l.muted).child(first_lines(&b.tldr, 3))))
            .when(!b.deps.is_empty(), |d| {
                d.child(div().mt(px(6.)).text_size(l.t(12.)).text_color(if b.blocked { l.warn } else { l.muted }).child(format!("after {}", b.deps.join(", "))))
            })
            .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                let now = if *on { Some(id) } else { None };
                if this.road_hover != now && (*on || this.road_hover == Some(id)) {
                    this.road_hover = now;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.open_side_story(id, cx)))
    }

    fn road_shelf(&self, shelved: &[Shelved], l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("road-shelf")
            .test_support()
            .mt(px(30.))
            .pt(px(18.))
            .border_t_1()
            .border_color(l.line)
            .child(div().text_size(l.t(18.)).font_weight(FontWeight::SEMIBOLD).child("Out"))
            .child(div().mt(px(2.)).text_size(l.t(13.)).text_color(l.muted).child("Postponed or discarded, each with the reason it was given."))
            .child(div().mt(px(10.)).flex().flex_wrap().gap(px(10.)).children(shelved.iter().map(|x| {
                let (id, is_epic) = (x.id, x.is_epic);
                div()
                    .id(SharedString::from(format!("shelved-{}", x.key)))
                    .test_support()
                    .w(px(232.))
                    .p(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_dashed()
                    .border_color(l.line)
                    .bg(l.bg)
                    .cursor_pointer()
                    .hover(|d| d.bg(l.hover))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(div().font_family(l.mono()).text_size(l.t(12.)).text_color(l.muted).child(x.key.clone()))
                            .when(is_epic, |d| d.child(div().text_size(l.t(12.)).text_color(l.muted).child("epic")))
                            .child(div().ml_auto().child(state_pill(&x.state, l))),
                    )
                    .child(div().mt(px(4.)).font_weight(FontWeight::SEMIBOLD).text_size(l.t(15.)).child(x.title.clone()))
                    .when(!x.reason.is_empty(), |d| d.child(div().mt(px(3.)).text_size(l.t(13.)).text_color(l.muted).child(x.reason.clone())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if is_epic { this.open_side_epic(id, cx) } else { this.open_side_story(id, cx) }
                    }))
            })))
    }

    /// A key named on the road (`later → K42`): its panel, when the board knows it.
    fn open_side_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let found = self.board.as_ref().and_then(|b| b.stories().iter().find(|s| s.key.eq_ignore_ascii_case(key)).map(|s| s.id));
        if let Some(id) = found {
            self.open_side_story(id, cx);
        }
    }
}

/// At most `n` lines of a text, as one paragraph.
fn first_lines(text: &str, n: usize) -> String {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).take(n).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_road_is_read_with_its_three_themes_and_its_shelf() {
        let v = json!({
            "repo": "/r", "repo_name": "r",
            "epics": [{
                "id": 1, "key": "K1", "title": "First", "why": "Because", "progress": {"done": 1, "total": 2},
                "stories": [
                    {"id": 10, "key": "K10", "title": "A", "tldr": "a", "state": "Done", "deps": []},
                    {"id": 11, "key": "K11", "title": "B", "tldr": "b", "state": "Backlog", "deps": ["K10", "K99"]}
                ],
                "out": [{"label": "K1·D2", "text": "No Aircall.", "later_key": null}],
                "themes": [{"theme": "privacy", "decisions": [{"label": "K1·D3", "text": "Nothing is kept."}]}]
            }],
            "out": {"epics": [{"id": 2, "key": "K2", "title": "Later", "state": "Postponed", "reason": "After the MVP"}],
                    "stories": [{"id": 12, "key": "K12", "title": "C", "state": "Discarded", "reason": "No", "epic_key": "K1"}]}
        });
        let r = Roadmap::read(&v);
        assert_eq!(r.stages.len(), 1);
        assert_eq!(r.stages[0].themes.iter().map(|t| t.theme.as_str()).collect::<Vec<_>>(), ["costs", "alarms", "privacy"]);
        assert!(r.stages[0].themes[0].decisions.is_empty());
        assert_eq!(r.stages[0].themes[2].decisions.len(), 1);
        assert_eq!(r.shelved.len(), 2);
        assert!(r.shelved[0].is_epic && !r.shelved[1].is_epic);
        // An arrow to a story the road does not hold is not drawn.
        assert_eq!(r.edges(), vec![(11, 10)]);
        assert_eq!(r.near(10), vec![(11, 10)]);
        assert_eq!(first_lines("one\n\n two \nthree\nfour", 2), "one two");
    }
}

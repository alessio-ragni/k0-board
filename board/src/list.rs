//! The board's other shape: the same stories as rows — repository, epic, story, tasks indented —
//! with what has been decided and checked counted on the row, and the one thing to do next at
//! the end of it. A row opens the story's panel beside the rows; dragging one changes its place
//! in the order or the epic it belongs to.

use std::collections::HashMap;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;


use crate::chrome::{story_pill, tip};
use crate::glyph::{Glyph, glyph};
use crate::look::Look;
use crate::model::Story;
use crate::{BoardView, Side, logic};

/// What is carried while a row is dragged.
#[derive(Clone)]
pub(crate) struct Carried {
    pub id: i64,
    pub repo: String,
    pub label: SharedString,
}

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = Look::of(cx);
        div()
            .px(px(10.))
            .py(px(4.))
            .rounded(px(7.))
            .bg(l.paper)
            .border_1()
            .border_color(l.line)
            .shadow_md()
            .font_family(l.mono())
            .text_size(l.t(13.))
            .child(self.label.clone())
    }
}

impl BoardView {
    pub(crate) fn render_list(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = Look::of(cx);
        let (_, visible) = self.pool();
        let Some(b) = self.board.clone() else { return div().into_any_element() };
        let lane = self.lane_epic();
        let epics: Vec<_> = b
            .settled
            .epics
            .iter()
            .filter(|e| lane.as_ref().is_none_or(|x| x.key == e.key && x.project_path == e.project_path))
            .cloned()
            .collect();
        let tree = logic::grouped(&visible, &epics);
        let parents: HashMap<i64, Option<i64>> = b.stories().iter().map(|s| (s.id, s.parent_story_id)).collect();
        let open_id = match self.side {
            Some(Side::Story(id)) => id,
            _ => 0,
        };
        let by_id: HashMap<i64, Story> = visible.iter().map(|s| (s.id, s.clone())).collect();
        let mut rows: Vec<AnyElement> = Vec::new();
        if tree.is_empty() {
            rows.push(div().ml(px(30.)).text_size(l.t(14.5)).text_color(l.muted).child("Nothing here — or the filters have put it all away.").into_any_element());
        }
        for (ri, r) in tree.iter().enumerate() {
            let live = r.groups.iter().flat_map(|g| &g.stories).chain(&r.loose).filter(|id| by_id.get(id).is_some_and(|s| s.state != "Done")).count();
            rows.push(
                div()
                    .mt(px(if ri == 0 { 0. } else { 22. }))
                    .mb(px(6.))
                    .pb(px(5.))
                    .flex()
                    .items_baseline()
                    .gap(px(10.))
                    .border_b_1()
                    .border_color(l.line)
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(l.t(crate::look::COLUMN_NAME)).text_color(l.heading).child(r.name.clone()))
                    .child(div().ml_auto().text_size(l.t(13.)).text_color(l.muted).child(format!("{live} open")))
                    .into_any_element(),
            );
            for g in &r.groups {
                let key = format!("{}|{}", r.path, g.key);
                let on = !self.prefs.list_folded.contains(&key);
                rows.push(self.epic_row(g, &r.path, on, &l, cx).into_any_element());
                if on {
                    for id in &g.stories {
                        if let Some(s) = by_id.get(id) {
                            rows.push(self.story_row(s, logic::depth(s, &parents), s.id == open_id, &l, cx).into_any_element());
                        }
                    }
                }
            }
            if !r.loose.is_empty() {
                let key = format!("{}|", r.path);
                let on = !self.prefs.list_folded.contains(&key);
                let loose = logic::Group { key: String::new(), epic: None, title: "No epic".into(), stories: r.loose.clone() };
                rows.push(self.epic_row(&loose, &r.path, on, &l, cx).into_any_element());
                if on {
                    for id in &r.loose {
                        if let Some(s) = by_id.get(id) {
                            rows.push(self.story_row(s, logic::depth(s, &parents), s.id == open_id, &l, cx).into_any_element());
                        }
                    }
                }
            }
        }
        div()
            .id("list").test_support()
            .size_full()
            .overflow_y_scroll()
            .px(px(26.))
            .pt(px(22.))
            .pb(px(60.))
            .children(rows)
            .into_any_element()
    }

    fn epic_row(&self, g: &logic::Group, repo: &str, on: bool, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let key = format!("{repo}|{}", g.key);
        let loose = g.key.is_empty();
        let hue = logic::epic_hue(&g.key);
        let (_, text, track, fill) = l.epic(hue);
        let epic_id = g.epic.as_ref().map(|e| e.id);
        let over = self.list_drag_over.as_deref() == Some(key.as_str());
        let (target_repo, target_key) = (repo.to_string(), g.key.clone());
        let fold_key = key.clone();
        let title = if loose {
            "Stories with no epic — drop one here to take it out of its epic".to_string()
        } else {
            format!("{} — click to open it, or drop a story on it to move it here", g.key)
        };
        div()
            .id(SharedString::from(format!("epic-row-{key}"))).test_support()
            .w_full()
            .mt(px(8.))
            .px(px(8.))
            .py(px(5.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|d| d.bg(l.hover))
            .when(over, |d| d.bg(l.hover).border_1().border_color(fill))
            .tooltip(tip(title))
            .child(div().flex_none().w(px(12.)).text_color(l.muted).text_size(l.t(13.)).child(if on { "⌄" } else { "›" }))
            .when(!loose, |d| d.child(div().flex_none().font_family(l.mono()).font_weight(FontWeight::BOLD).text_size(l.t(13.)).text_color(text).child(g.key.clone())))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(l.t(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(loose, |d| d.text_color(l.muted))
                    .child(if loose { "No epic".to_string() } else { g.title.clone() }),
            )
            .map(|d| match g.epic.as_ref().and_then(|e| e.progress) {
                Some((done, total)) => {
                    let pct = if total > 0 { done as f32 / total as f32 } else { 0. };
                    d.child(div().flex_none().ml_auto().w(px(88.)).h(px(5.)).rounded_full().bg(track).overflow_hidden().child(div().h_full().w(relative(pct)).bg(fill)))
                        .child(div().flex_none().text_size(l.t(13.)).text_color(l.muted).child(format!("{done}/{total}")))
                }
                None => d.child(div().flex_none().ml_auto().text_size(l.t(13.)).text_color(l.muted).child(g.stories.len().to_string())),
            })
            .when_some(g.epic.as_ref().and_then(|e| e.round.clone()), |d, r| d.child(div().flex_none().text_size(l.t(13.)).text_color(l.muted).child(r.said())))
            .on_click(cx.listener(move |this, _, _, cx| {
                // The group opens, and the epic itself opens beside it.
                if !this.prefs.list_folded.remove(&fold_key) {
                    this.prefs.list_folded.insert(fold_key.clone());
                }
                this.prefs.save();
                if let Some(id) = epic_id
                    && !this.prefs.list_folded.contains(&fold_key)
                {
                    this.open_side_epic(id, cx);
                }
                cx.notify();
            }))
            .on_drag_move(cx.listener({
                let key = key.clone();
                move |this, e: &DragMoveEvent<Carried>, _, cx| {
                    if e.bounds.contains(&e.event.position) && this.list_drag_over.as_deref() != Some(key.as_str()) {
                        this.list_drag_over = Some(key.clone());
                        cx.notify();
                    }
                }
            }))
            .on_drop(cx.listener(move |this, c: &Carried, _, cx| {
                this.list_drag_over = None;
                if c.repo == target_repo {
                    this.drop_in_list(c.id, target_key.clone(), 0, cx);
                }
            }))
    }

    fn story_row(&self, s: &Story, deep: usize, on: bool, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.counts.get(&s.id).cloned().unwrap_or_default();
        let broken = c.violations_open > 0;
        let decisions = if c.decisions_total > 0 { format!("{}/{}", c.decisions_open, c.decisions_total) } else { String::new() };
        let checks = if c.checks_total > 0 { format!("{}/{}", c.checks_passed, c.checks_total) } else { String::new() };
        let title = if broken {
            format!(
                "The last counter-check found {} broken: it cannot be finished until that is answered.",
                logic::plural(c.violations_open, "decision")
            )
        } else {
            s.title.clone()
        };
        let id = s.id;
        let story = s.clone();
        let step = s.next_step.clone();
        let carried = Carried { id: s.id, repo: s.project_path.clone(), label: s.named().into() };
        let key = format!("story-{id}");
        let over = self.list_drag_over.as_deref() == Some(key.as_str());
        let (target_repo, target_epic) = (s.project_path.clone(), s.epic_key.clone().unwrap_or_default());
        let me = s.clone();
        let row = div()
            .id(SharedString::from(key.clone())).test_support()
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(30.))
            .pr(px(8.))
            .py(px(4.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|d| d.bg(l.hover))
            .when(on, |d| d.bg(l.bg))
            .when(broken, |d| d.border_l_4().border_color(l.alert))
            .when(over, |d| d.border_t_2().border_color(l.ink))
            .tooltip(tip(title))
            .child(div().flex_none().w(px(58.)).font_family(l.mono()).font_weight(FontWeight::SEMIBOLD).text_size(l.t(13.5)).child(s.key.clone()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .pl(px(15. * deep as f32))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(l.t(14.))
                    .child(s.title.clone()),
            )
            .child(div().flex_none().w(px(120.)).flex().child(story_pill(s.shown(), l)))
            .child(
                div()
                    .id(SharedString::from(format!("labels-{id}"))).test_support()
                    .flex_none()
                    .w(px(150.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(l.t(13.))
                    .text_color(l.muted)
                    .tooltip(tip("Its type and its module"))
                    .when(!s.kind.is_empty(), |d| d.child(glyph(Glyph::of_type(&s.kind), px(14.), l.muted)))
                    .child(div().min_w_0().truncate().child(labels_of(s))),
            )
            .child(div().flex_none().w(px(20.)).when(s.starred, |d| d.child(glyph(Glyph::Flag, px(13.), l.warn))))
            .child(
                div()
                    .id(SharedString::from(format!("decisions-{id}"))).test_support()
                    .flex_none()
                    .w(px(58.))
                    .font_family(l.mono())
                    .text_size(l.t(13.))
                    .text_color(if broken { l.alert } else { l.muted })
                    .when(broken, |d| d.font_weight(FontWeight::BOLD))
                    .tooltip(tip("Decisions still standing, of all that were taken"))
                    .child(decisions),
            )
            .child(
                div()
                    .id(SharedString::from(format!("checks-{id}"))).test_support()
                    .flex_none()
                    .w(px(58.))
                    .font_family(l.mono())
                    .text_size(l.t(13.))
                    .text_color(l.muted)
                    .tooltip(tip("Checks passed, of the whole checklist"))
                    .child(checks),
            )
            .child(div().flex_none().w(px(92.)).flex().justify_end().when_some(step, |d, st| {
                d.child(
                    crate::chrome::button(SharedString::from(format!("go-{id}")), st.label.clone(), l)
                        .px(px(11.))
                        .py(px(3.))
                        .text_size(l.t(13.))
                        .tooltip(tip(st.why.clone()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.next_step(&story, window, cx)
                        })),
                )
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.open_side_story(id, cx)))
            .on_drag_move(cx.listener({
                let key = key.clone();
                move |this, e: &DragMoveEvent<Carried>, _, cx| {
                    if e.bounds.contains(&e.event.position) && this.list_drag_over.as_deref() != Some(key.as_str()) {
                        this.list_drag_over = Some(key.clone());
                        cx.notify();
                    }
                }
            }))
            .on_drop(cx.listener(move |this, c: &Carried, _, cx| {
                this.list_drag_over = None;
                // A task is not a place: it belongs under the story it came from.
                let parents: HashMap<i64, Option<i64>> =
                    this.board.as_ref().map(|b| b.stories().iter().map(|s| (s.id, s.parent_story_id)).collect()).unwrap_or_default();
                if c.repo != target_repo || c.id == me.id || logic::depth(&me, &parents) > 0 {
                    return;
                }
                let at = this
                    .board
                    .as_ref()
                    .map(|b| {
                        b.stories()
                            .iter()
                            .filter(|s| s.project_path == target_repo && s.epic_key.clone().unwrap_or_default() == target_epic && logic::depth(s, &parents) == 0)
                            .position(|s| s.id == me.id)
                            .unwrap_or(0)
                    })
                    .unwrap_or(0);
                this.drop_in_list(c.id, target_epic.clone(), at, cx);
            }));
        // Only a story is picked up: a task's place is under the story it was split out of.
        if deep == 0 {
            row.on_drag(carried, |c, _, _, cx| cx.new(|_| c.clone())).into_any_element()
        } else {
            row.into_any_element()
        }
    }
}

/// "Bug · Billing", "Bug", "Billing" or nothing: what the List says of a story's type and module.
fn labels_of(s: &Story) -> String {
    [s.kind.as_str(), s.module.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(" · ")
}

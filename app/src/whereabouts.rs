//! Story, the second tab of a session's side panel: the story this session works on,
//! seen from the road — who handed it over and what it handed over to other repositories, its epic
//! and how far that has come, the stories it waits on and the ones waiting on it, and what the epic
//! decided not to do. Every story named is a click away, its session opening on Story too, and
//! "Open roadmap" shows the whole road on the board. Read from
//! `GET /api/backlog/story/:id/whereabouts`; nothing is written from here.

use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;

use crate::{desk, look};

/// The tabs of the side panel, in their order. It always opens on Context.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PanelTab {
    #[default]
    Context,
    Story,
    Files,
}

/// Asks k0 where a story sits; the answer is the JSON as k0 gave it.
pub fn read(story: i64) -> Result<Value, String> {
    let client = k0_board_view::api::Client { port: crate::serving::port() };
    client.whereabouts(story).map_err(|e| e.said)
}

/// Whether a story has a plan stored on it, and whether its UAT is waiting to be done; nothing
/// while k0 does not answer.
pub fn has_plan(story: i64) -> Option<(bool, bool)> {
    let client = k0_board_view::api::Client { port: crate::serving::port() };
    let answer = client.call("GET", &format!("/api/backlog/story/{story}"), None).ok()?;
    let uat = matches!(answer["uat"]["state"].as_str(), Some("ready" | "running"));
    Some((answer["plan"].as_str().is_some_and(|p| !p.trim().is_empty()), uat))
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// A story's name as a link, the same as in a message: the whole name over a faint wavy line, taking
/// the colour of a link only with the pointer on `group`.
fn story_link(name: String, group: SharedString, cx: &App) -> Div {
    let hover = cx.theme().link_hover;
    div()
        .min_w_0()
        .truncate()
        .text_color(cx.theme().link)
        .underline()
        .text_decoration_wavy()
        .text_decoration_color(cx.theme().link.opacity(0.3))
        .group_hover(group, move |s| s.text_color(hover))
        .child(name)
}

/// A name in the panel: first its dot, which is what counts most, then the name as a link. Cut short,
/// the whole name is under the pointer. `says` is for who cannot see the colour.
fn named(id: (&'static str, usize), dot: Div, name: String, says: &str, cx: &App) -> Stateful<Div> {
    let whole: SharedString = name.clone().into();
    let group: SharedString = format!("{}-{}", id.0, id.1).into();
    div()
        .id(id)
        .group(group.clone())
        .aria_label(format!("{name}, {says}"))
        .p_2()
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
        .child(div().flex().items_center().gap_2().child(dot).child(story_link(name, group, cx)))
}

/// `K42-Fix-It`, for one the board does not have.
fn joined(key: &str, title: &str) -> String {
    format!("{key}-{}", title.split_whitespace().collect::<Vec<_>>().join("-"))
}

/// One story: its name with the dot in the colour of its note, and its repository when it is not
/// `here`. Opened with a click.
fn story_row(id: (&'static str, usize), v: &Value, here: &str, cx: &App) -> impl IntoElement + use<> {
    let key = text(&v["key"]);
    let elsewhere = if v["project_path"].as_str() == Some(here) { String::new() } else { text(&v["repo_name"]) };
    let story = v["id"].as_i64().unwrap_or(0);
    let status = desk::story_status(story, v["state"].as_str().unwrap_or_default(), cx);
    let name = desk::story_name(&key, cx).map_or_else(|| joined(&key, &text(&v["title"])), |s| s.name);
    named(id, look::dot(status, 9., cx), name, k0_board_view::logic::label(status), cx)
        .test_support()
        .when(!elsewhere.is_empty(), |d| d.child(div().text_sm().text_color(cx.theme().muted_foreground).child(elsewhere)))
        .on_click(move |_, _, cx| desk::open_story_beside(key.clone(), story, cx))
}

/// The epic, named as a story is, with the colour it has on the board, and how far it has come. Its
/// panel opens with a click.
fn epic_row(epic: &Value, cx: &App) -> impl IntoElement + use<> {
    let key = text(&epic["key"]);
    let done = epic["progress"]["done"].as_i64().unwrap_or(0);
    let total = epic["progress"]["total"].as_i64().unwrap_or(0);
    let pct = if total > 0 { done as f32 / total as f32 } else { 0. };
    let said = format!("{done} of {total} done");
    named(("where-epic", 0), look::epic_dot(&key, 9., cx), joined(&key, &text(&epic["title"])), &said, cx)
        .test_support()
        .child(div().mt_1().text_sm().text_color(cx.theme().muted_foreground).child(said))
        .child(div().mt_1().h(px(4.)).rounded_full().bg(cx.theme().border).overflow_hidden().child(div().h_full().w(relative(pct)).bg(cx.theme().success)))
        .on_click(move |_, _, cx| desk::open_story_key(key.clone(), cx))
}

/// The story something not done now was left to: named like the others when the board has it.
fn later_row(ix: usize, key: String, cx: &App) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let Some(story) = desk::story_name(&key, cx) else {
        return div().text_color(muted).child(format!("later in {key}")).into_any_element();
    };
    div()
        .flex()
        .items_center()
        .child(div().flex_none().text_color(muted).child("later in"))
        .child(
            named(("where-later", ix), look::dot(story.status, 9., cx), story.name, k0_board_view::logic::label(story.status), cx)
                .test_support()
                .min_w_0()
                .on_click(move |_, _, cx| desk::open_story_beside(key.clone(), story.id, cx)),
        )
        .into_any_element()
}

pub fn heading(label: &'static str, cx: &App) -> Div {
    div().pt_3().pb_1().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(cx.theme().muted_foreground).child(label)
}

/// The tab's body, from what k0 answered — or what to say while there is no answer.
pub fn body(answer: Option<&Result<Value, String>>, open_uat: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, look_at: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let Some(answer) = answer else {
        return div().text_sm().text_color(muted).child("Reading where it sits…").into_any_element();
    };
    let v = match answer {
        Ok(v) => v,
        Err(said) => return div().text_sm().text_color(muted).child(said.clone()).into_any_element(),
    };
    let repo = text(&v["story"]["project_path"]);
    let epic = &v["epic"];
    let list = |key: &str| v[key].as_array().cloned().unwrap_or_default();
    let (before, after, out) = (list("before"), list("after"), list("out"));
    let handed_by: Vec<Value> = v["handovers"]["from"].is_object().then(|| v["handovers"]["from"].clone()).into_iter().collect();
    let handed_to = v["handovers"]["to"].as_array().cloned().unwrap_or_default();
    // A handover is said once, at the top, and not again among what comes before and after.
    let rest = |all: &[Value]| -> Vec<Value> {
        all.iter().filter(|s| !handed_by.iter().chain(&handed_to).any(|h| h["id"] == s["id"])).cloned().collect()
    };
    let (other_before, other_after) = (rest(&before), rest(&after));
    let mut d = div().flex().flex_col();
    if v["uat"].is_object() {
        d = d.child(heading("UAT", cx)).child(
            div()
                .id("open-uat")
                .role(Role::Button)
                .aria_label("Open the UAT")
                .test_support()
                .p_2()
                .rounded_md()
                .cursor_pointer()
                .hover(|s| s.bg(cx.theme().accent))
                .child(crate::uat_view::progress(&v["uat"]))
                .child(div().text_sm().text_color(muted).child(match v["uat"]["state"].as_str() {
                    Some("finished") => "Finished",
                    Some("waiting") => "Waiting for you",
                    Some("running") => "Under way",
                    Some("ready") => "Ready to be done",
                    _ => "Being written",
                }))
                .on_click(open_uat),
        );
        let pictures = v["uat"]["pictures"].as_i64().unwrap_or(0);
        if pictures > 0 {
            d = d.child(div().px_2().flex().child(
                Button::new("uat-look")
                    .label(if pictures == 1 { "1 picture".to_string() } else { format!("{pictures} pictures") })
                    .small()
                    .tooltip("What was tried, a picture for each step, with what to look at")
                    .on_click(look_at),
            ));
        }
    }
    for (label, id, ends) in [("HANDED OVER BY", "where-handed-by", &handed_by), ("HANDED OVER TO", "where-handed-to", &handed_to)] {
        if !ends.is_empty() {
            d = d.child(heading(label, cx)).children(ends.iter().enumerate().map(|(i, s)| story_row((id, i), s, &repo, cx)));
        }
    }
    if epic.is_object() {
        d = d.child(heading("EPIC", cx)).child(epic_row(epic, cx));
    } else {
        d = d.child(div().pt_2().text_sm().text_color(muted).child("This story belongs to no epic."));
    }
    if before.is_empty() || !other_before.is_empty() {
        d = d.child(heading("BEFORE IT", cx));
    }
    if before.is_empty() {
        d = d.child(div().px_2().text_sm().text_color(muted).child("Nothing: it waits on no other story."));
    }
    d = d.children(other_before.iter().enumerate().map(|(i, s)| story_row(("where-before", i), s, &repo, cx)));
    if after.is_empty() || !other_after.is_empty() {
        d = d.child(heading("AFTER IT", cx));
    }
    if after.is_empty() {
        d = d.child(div().px_2().text_sm().text_color(muted).child("Nothing waits on it."));
    }
    d = d.children(other_after.iter().enumerate().map(|(i, s)| story_row(("where-after", i), s, &repo, cx)));
    if !out.is_empty() {
        d = d.child(heading("NOT DOING", cx)).children(out.iter().enumerate().map(|(ix, o)| {
            let later = o["later_key"].as_str().map(str::to_string);
            div()
                .px_2()
                .py_1()
                .text_sm()
                .child(div().text_color(muted).line_through().child(text(&o["text"])))
                .when_some(later, |d, key| d.child(later_row(ix, key, cx)))
        }));
    }
    if !repo.is_empty() {
        d = d.child(
            // As wide as its words, like every other button.
            div().mt_4().flex().child(
                Button::new("open-roadmap").label("Open roadmap").small().on_click(move |_, _, cx| desk::open_roadmap(repo.clone(), cx)),
            ),
        );
    }
    d.into_any_element()
}

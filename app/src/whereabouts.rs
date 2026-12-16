//! Story, the second tab of a session's side panel: the story this session works on,
//! seen from the road — its epic and how far that has come, the stories it waits on and the ones
//! waiting on it, and what the epic decided not to do. Every story named is a click away, and
//! "Open roadmap" shows the whole road on the board. Read from
//! `GET /api/backlog/story/:id/whereabouts`; nothing is written from here.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;

use crate::desk;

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

/// One story named in the panel: key, title and state, opened with a click.
fn story_row(id: (&'static str, usize), v: &Value, cx: &App) -> impl IntoElement + use<> {
    let key = text(&v["key"]);
    let state = text(&v["state"]);
    let open = key.clone();
    div()
        .id(id)
        .test_support()
        .p_2()
        .rounded_md()
        .cursor_pointer()
        .hover(|s| s.bg(cx.theme().accent))
        .child(
            div()
                .flex()
                .gap_2()
                .child(div().flex_none().text_sm().font_family("Menlo").text_color(cx.theme().muted_foreground).child(key))
                .child(div().min_w_0().truncate().child(text(&v["title"]))),
        )
        .when(!state.is_empty(), |d| d.child(div().text_sm().text_color(cx.theme().muted_foreground).child(state)))
        .on_click(move |_, _, cx| desk::open_story_key(open.clone(), cx))
}

pub fn heading(label: &'static str, cx: &App) -> Div {
    div().pt_3().pb_1().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(cx.theme().muted_foreground).child(label)
}

/// The tab's body, from what k0 answered — or what to say while there is no answer.
pub fn body(answer: Option<&Result<Value, String>>, open_uat: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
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
    }
    if epic.is_object() {
        let done = epic["progress"]["done"].as_i64().unwrap_or(0);
        let total = epic["progress"]["total"].as_i64().unwrap_or(0);
        let pct = if total > 0 { done as f32 / total as f32 } else { 0. };
        d = d.child(heading("EPIC", cx)).child(
            div()
                .p_2()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_none().text_sm().font_family("Menlo").text_color(muted).child(text(&epic["key"])))
                        .child(div().min_w_0().font_weight(FontWeight::SEMIBOLD).child(text(&epic["title"]))),
                )
                .child(div().mt_1().text_sm().text_color(muted).child(format!("{done} of {total} done")))
                .child(div().mt_1().h(px(4.)).rounded_full().bg(cx.theme().border).overflow_hidden().child(div().h_full().w(relative(pct)).bg(cx.theme().success))),
        );
    } else {
        d = d.child(div().pt_2().text_sm().text_color(muted).child("This story belongs to no epic."));
    }
    d = d.child(heading("BEFORE IT", cx));
    if before.is_empty() {
        d = d.child(div().px_2().text_sm().text_color(muted).child("Nothing: it waits on no other story."));
    }
    d = d.children(before.iter().enumerate().map(|(i, s)| story_row(("where-before", i), s, cx)));
    d = d.child(heading("AFTER IT", cx));
    if after.is_empty() {
        d = d.child(div().px_2().text_sm().text_color(muted).child("Nothing waits on it."));
    }
    d = d.children(after.iter().enumerate().map(|(i, s)| story_row(("where-after", i), s, cx)));
    if !out.is_empty() {
        d = d.child(heading("NOT DOING", cx)).children(out.iter().map(|o| {
            let later = o["later_key"].as_str().map(str::to_string);
            div()
                .px_2()
                .py_1()
                .text_sm()
                .child(div().text_color(muted).line_through().child(text(&o["text"])))
                .when_some(later, |d, key| d.child(div().text_color(muted).child(format!("later in {key}"))))
        }));
    }
    if !repo.is_empty() {
        d = d.child(
            div()
                .id("open-roadmap")
                .test_support()
                .mt_4()
                .px_3()
                .py_2()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .cursor_pointer()
                .bg(cx.theme().secondary)
                .hover(|s| s.bg(cx.theme().secondary_hover))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Open roadmap")
                .on_click(move |_, _, cx| desk::open_roadmap(repo.clone(), cx)),
        );
    }
    d.into_any_element()
}

//! Context, the first tab of a session's side panel: how full the conversation is, how the week's
//! allowance is going, day by day, and what Claude is doing now, from the list it keeps.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use k0_engine::conversation::{Conversation, Phase, TaskState};

use crate::look;
use crate::session_view::{CONTEXT_FULL, thousands};
use crate::week::{Day, Pace, Week, When, pace};
use crate::whereabouts::heading;

/// `compacts` is the line that says, and changes, where Claude compacts: the session's own.
pub fn body(talk: &Conversation, week: Option<&Result<Week, String>>, compacts: Option<AnyElement>, cx: &App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .child(heading("CONTEXT", cx))
        .child(context(talk, cx))
        .children(compacts)
        .child(heading("THIS WEEK", cx))
        .child(this_week(week, cx))
        .child(heading("TASKS", cx))
        .child(tasks(talk, cx))
        .into_any_element()
}

fn quiet(said: impl Into<SharedString>, cx: &App) -> Div {
    div().text_sm().text_color(cx.theme().muted_foreground).child(said.into())
}

/// A big number and the few words that say what it is.
fn headline(number: String, words: String, cx: &App) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x_2()
        .child(div().text_2xl().line_height(relative(1.2)).font_weight(FontWeight::SEMIBOLD).child(number))
        .child(quiet(words, cx))
}

fn context(talk: &Conversation, cx: &App) -> AnyElement {
    let Some(used) = talk.context_used else {
        return quiet("Nothing said yet", cx).into_any_element();
    };
    let (Some(share), Some(size)) = (talk.context_share(), talk.context_window) else {
        // How much it can hold is not known yet: no share of a size made up.
        return headline(thousands(used), "tokens".into(), cx)
            .id("context")
            .role(Role::Group)
            .aria_label(format!("Context: {} tokens", thousands(used)))
            .test_support()
            .into_any_element();
    };
    let full = share >= CONTEXT_FULL;
    let said = format!("of {} tokens · {:.0}%", thousands(size), (share * 100.).min(999.));
    let colour = if full { look::over() } else { cx.theme().foreground.opacity(0.6) };
    div()
        .id("context")
        .role(Role::Group)
        .aria_label(format!("Context: {} {said}", thousands(used)))
        .test_support()
        .child(
            headline(thousands(used), said, cx)
                .when(full, |d| d.text_color(look::over())),
        )
        .child(
            div().mt_1().h(px(6.)).rounded_full().bg(cx.theme().border).overflow_hidden().child(div().h_full().rounded_full().w(relative(share.min(1.) as f32)).bg(colour)),
        )
        .when(full, |d| d.child(quiet("Nearly full: a summary is coming", cx).mt_1()))
        .into_any_element()
}

fn this_week(answer: Option<&Result<Week, String>>, cx: &App) -> AnyElement {
    let week = match answer {
        None => return quiet("Reading…", cx).into_any_element(),
        Some(Err(said)) => return quiet(said.clone(), cx).into_any_element(),
        Some(Ok(week)) => week,
    };
    let reset = week.reset_said(crate::pages::offset_at);
    let left = week.used.map(|used| (format!("{:.0}%", (100. - used).max(0.)), format!("left · {used:.0}% used")));
    let unknown = "Not known yet";
    let spoken = left.as_ref().map_or(unknown.to_string(), |(n, words)| format!("{n} {words}"));
    let weekends = crate::settings::get(cx).weekends;
    let known = week.used.is_some();
    let today = week.today().filter(|_| known);
    div()
        .id("week")
        .role(Role::Group)
        .aria_label(format!("This week: {spoken}. {reset}"))
        .test_support()
        .child(match left {
            Some((number, words)) => headline(number, words, cx),
            None => quiet(unknown, cx),
        })
        .child(div().mt_2().flex().gap_1().children(week.days.iter().enumerate().map(|(ix, d)| day(ix, d, week.share(ix, weekends), weekends, known, cx))))
        .when_some(today, |d, ix| {
            d.child(
                quiet(format!("Today {:.0} of {:.0}%", week.days[ix].pct, week.share(ix, weekends)), cx)
                    .id("today-share")
                    .test_support()
                    .mt_2(),
            )
        })
        .child(quiet(reset, cx).when(today.is_none(), |d| d.mt_2()))
        .when_some(today.filter(|ix| !week.days[*ix].weekend()), |d, ix| {
            d.child(choice("weekend-in", format!("{:.0}% a day with the weekend", week.share(ix, true)), weekends, true, cx).mt_1())
                .child(choice("weekend-out", format!("{:.0}% a day without it", week.share(ix, false)), !weekends, false, cx))
        })
        .into_any_element()
}

/// One of the two ways of sharing the week out: the one in force is filled, the other a click away.
/// On a Saturday there is nothing to choose: the days left are the weekend.
fn choice(id: &'static str, said: String, on: bool, weekends: bool, cx: &App) -> Div {
    let hover = cx.theme().accent;
    let line = div()
        .id(id)
        .role(Role::Button)
        .aria_label(said.clone())
        .test_support()
        // The words stay in line with the ones above; the fill goes round them.
        .ml(px(-6.))
        .px(px(6.))
        .rounded_md()
        .text_sm()
        .cursor_pointer()
        .map(|d| if on { d.bg(cx.theme().secondary) } else { d.text_color(cx.theme().muted_foreground).hover(move |s| s.bg(hover)) })
        .child(said)
        .on_click(move |_, _, cx| crate::settings::change(cx, |s| s.weekends = weekends));
    div().child(line)
}

/// One square: green for a day well within its share of the week, yellow for one close to it, red
/// for one past it; paler when it is an estimate, as its tooltip says. Outlined for today. A day to
/// come is empty, with the share it will have in grey; a weekend that is not counted is grey, until
/// somebody works in it. While nothing is known of the week they are all empty.
/// The number is there so the colour is not all there is.
fn day(ix: usize, d: &Day, share: f64, weekends: bool, known: bool, cx: &App) -> impl IntoElement + use<> {
    let off = known && !weekends && d.weekend() && d.pct == 0.;
    let empty = !known || off || d.when == When::Ahead;
    let today = d.when == When::Today;
    let (fill, ink) = match pace(d.pct, share) {
        Pace::Within => (look::under(), rgb(0xffffff).into()),
        Pace::Close => (look::near(), look::ink()),
        Pace::Past => (look::over(), rgb(0xffffff).into()),
    };
    let about = match (d.when == When::Ahead, d.guessed) {
        _ if !known => format!("{}: not known yet", d.name),
        _ if off => format!("{}: not counted", d.name),
        (true, _) => format!("{}: still to come, {share:.0}% for it", d.name),
        (_, true) => format!("{}: ≈ {:.0}% of the week, of {share:.0}% for the day, worked out from what Claude did", d.name, d.pct),
        _ => format!("{}: {:.0}% of the week, of {share:.0}% for the day", d.name, d.pct),
    };
    div()
        .id(("week-day", ix))
        .role(Role::Group)
        .aria_label(about.clone())
        .test_support()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
        .child(
            div()
                .w_full()
                .h(px(34.))
                .rounded_md()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .border_2()
                .when(empty, |el| el.border_color(if today { cx.theme().foreground } else { cx.theme().border }))
                .when(off, |el| el.bg(cx.theme().border))
                .when(known && !off && d.when == When::Ahead, |el| {
                    el.font_weight(FontWeight::NORMAL).text_color(cx.theme().muted_foreground).child(format!("{share:.0}"))
                })
                .when(!empty, |el| {
                    let fill = if d.guessed { fill.opacity(0.6) } else { fill };
                    el.bg(fill)
                        .text_color(ink)
                        .border_color(if today { cx.theme().foreground } else { transparent_black() })
                        .child(format!("{:.0}", d.pct))
                }),
        )
        .child(
            div()
                .text_xs()
                .when(!today, |el| el.text_color(cx.theme().muted_foreground))
                .when(today, |el| el.font_weight(FontWeight::SEMIBOLD))
                // One letter: seven names do not fit in a narrow panel.
                .child(&d.name[..1]),
        )
}

fn tasks(talk: &Conversation, cx: &App) -> AnyElement {
    if talk.tasks.is_empty() {
        return quiet("No tasks yet", cx).into_any_element();
    }
    let muted = cx.theme().muted_foreground;
    let done = talk.tasks.iter().filter(|t| t.state == TaskState::Done).count();
    div()
        .id("tasks")
        .test_support()
        .child(quiet(format!("{done} of {} done", talk.tasks.len()), cx))
        .children(talk.tasks.iter().enumerate().map(|(ix, t)| {
            let (mark, colour) = match t.state {
                TaskState::Done => ("✓", cx.theme().success),
                TaskState::Doing => ("●", look::state(Phase::Working, cx)),
                TaskState::Todo => ("○", muted),
            };
            let said = if t.state == TaskState::Doing && !t.doing.is_empty() { &t.doing } else { &t.subject };
            div()
                .id(("task", ix))
                .role(Role::Group)
                .aria_label(format!("{}: {said}", match t.state { TaskState::Done => "Done", TaskState::Doing => "Now", TaskState::Todo => "To do" }))
                .test_support()
                .flex()
                .gap_2()
                .py_0p5()
                .text_sm()
                .child(div().flex_none().w(px(14.)).text_color(colour).child(mark))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(t.state == TaskState::Done, |d| d.text_color(muted))
                        .when(t.state == TaskState::Doing, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(said.clone()),
                )
        }))
        .into_any_element()
}

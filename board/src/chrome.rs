//! Everything around the board: the bar at the top, the strip of the epic you are in, and the
//! things the web board opened in dialogs — the story editor, the panel of a story or an epic,
//! the ⌘K finder, the house question, the menus, the toast. Here they are panels inside the
//! view: nothing opens a window of its own.


use gpui_kit::base::input::{MoveDown, MoveUp};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::text::TextView;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gpui_kit::base::ObservedElement;

use crate::glyph::{Glyph, glyph};
use crate::logic;
use crate::look::Look;
use crate::model::{Decision, Said};
use crate::{BoardEvent, BoardView, Choice, Dismiss, Find, Menu, Side, ZoomIn, ZoomOut, ZoomReset};

pub(crate) fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |w, cx| Tooltip::new(text.clone()).build(w, cx)
}

/// A plain button in the house style: paper, a hairline, rounded.
pub(crate) fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, l: &Look) -> ObservedElement<Stateful<Div>> {
    div()
        .id(id).test_support()
        .flex()
        .items_center()
        .justify_center()
        .px(px(13.))
        .py(px(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(l.line)
        .bg(l.paper)
        .text_color(l.ink)
        .text_size(l.t(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.border_color(l.muted))
        .child(label.into())
}

pub(crate) fn primary(id: impl Into<ElementId>, label: impl Into<SharedString>, l: &Look) -> ObservedElement<Stateful<Div>> {
    button(id, label, l).bg(l.ink).text_color(l.paper).border_color(l.ink)
}

pub(crate) fn destructive(id: impl Into<ElementId>, label: impl Into<SharedString>, l: &Look) -> ObservedElement<Stateful<Div>> {
    button(id, label, l).bg(l.alert).text_color(rgb(0xfffdf7)).border_color(l.alert)
}

fn round_icon(id: impl Into<ElementId>, g: Glyph, size: f32, l: &Look) -> ObservedElement<Stateful<Div>> {
    div()
        .id(id).test_support()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(l.line)
        .bg(l.paper)
        .cursor_pointer()
        .hover(|s| s.border_color(l.muted))
        .child(glyph(g, px(size * 0.5), l.ink))
}

/// How tall what is in the bar is: the bar is this and a little paper round it.
const BAR_BUTTON: f32 = 28.;

/// The mark of a button that opens a menu.
fn down(l: &Look) -> Div {
    div().flex_none().text_size(l.t(10.)).text_color(l.muted).child("▾")
}

/// A mode's icon, its fill, its edge and its ink.
fn mode_look(mode: &str) -> (Glyph, Hsla, Hsla, Hsla) {
    let c = |hex: u32| -> Hsla { rgb(hex).into() };
    match mode {
        "sleep" => (Glyph::Sleep, c(0xdfe3e8), c(0xb4bdc8), c(0x3d4854)),
        "away" => (Glyph::Away, c(0xb7e8c4), c(0x7fc99a), c(0x1d5233)),
        "nerd" => (Glyph::Nerd, c(0xfde68a), c(0xe8c766), c(0x6b5210)),
        _ => (Glyph::Driving, c(0xa9c9f5), c(0x7fa9e8), c(0x1c3d6e)),
    }
}

/// A section heading in the panel: small capitals, muted.
pub(crate) fn h3(text: impl Into<SharedString>, l: &Look) -> Div {
    div().mt(px(22.)).mb(px(10.)).text_size(l.t(12.)).font_weight(FontWeight::BOLD).text_color(l.muted).child(text.into())
}

pub(crate) fn state_pill(state: &str, l: &Look) -> Div {
    div()
        .flex_none()
        .px(px(9.))
        .py(px(1.))
        .rounded_full()
        .bg(l.state(state))
        .text_color(crate::look::ink_on(l.state(state)))
        .text_size(l.t(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(state.to_string())
}

/// Where a story stands, with the colour and the word of its note. One put aside is its dot alone.
pub(crate) fn story_pill(status: &str, l: &Look) -> AnyElement {
    if logic::put_away(status) {
        return crate::look::dot(status, 12. * l.scale, l.dark).into_any_element();
    }
    let colour = l.status(status);
    div()
        .flex_none()
        .px(px(9.))
        .py(px(1.))
        .rounded_full()
        .bg(colour)
        .text_color(crate::look::ink_on(colour))
        .text_size(l.t(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(logic::label(status))
        .into_any_element()
}

pub(crate) fn when(t: i64) -> String {
    if t == 0 {
        return String::new();
    }
    // Day and month and time, no seconds, in UTC-free plain arithmetic: the local zone is the
    // machine's, read from the system once.
    let secs = t / 1000 + local_offset();
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil(days);
    let _ = y;
    let rem = secs.rem_euclid(86_400);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{d} {}, {:02}:{:02}", MONTHS[(m - 1) as usize], rem / 3600, rem % 3600 / 60)
}

fn day(t: i64) -> String {
    when(t).split(',').next().unwrap_or_default().to_string()
}

fn local_offset() -> i64 {
    std::env::var("K0_BOARD_TZ_OFFSET").ok().and_then(|s| s.parse().ok()).unwrap_or_else(|| {
        // `date +%z` once, cached: +0100 → 3600.
        static OFFSET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
        *OFFSET.get_or_init(|| {
            if cfg!(windows) {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
                return k0_engine::launch::windows_offset(now);
            }
            // Mac only, and Linux.
            let out = std::process::Command::new("date").arg("+%z").output().ok();
            let s = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
            let sign = if s.starts_with('-') { -1 } else { 1 };
            let digits: String = s.chars().filter(char::is_ascii_digit).collect();
            let n: i64 = digits.parse().unwrap_or(0);
            sign * ((n / 100) * 3600 + (n % 100) * 60)
        })
    })
}

/// Days since 1970 to a date, Howard Hinnant's algorithm.
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

impl Render for BoardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = Look::of(cx);
        let body = if self.is_tickets() {
            self.render_tickets(window, cx).into_any_element()
        } else if self.is_roadmap() {
            self.render_roadmap(window, cx).into_any_element()
        } else if self.is_list() {
            self.render_list(window, cx).into_any_element()
        } else {
            self.render_kanban(window, cx).into_any_element()
        };
        div()
            .id("k0-board").test_support()
            .key_context("K0Board")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Find, window, cx| {
                if this.finder.is_some() {
                    this.finder = None;
                    this.focus.focus(window, cx);
                    cx.notify();
                } else if this.ask.is_none() {
                    this.open_finder(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.nudge(1, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.nudge(-1, cx)))
            .on_action(cx.listener(|this, _: &ZoomReset, _, cx| {
                let (w, h) = this.view_size_pub();
                this.zoom_to(1.0, w / 2.0, h / 2.0, cx)
            }))
            .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, _, cx| {
                if this.meta != e.modifiers.platform {
                    this.meta = e.modifiers.platform;
                    cx.notify();
                }
            }))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(l.bg)
            .text_color(l.ink)
            .font_family(l.sans.clone())
            .text_size(l.t(15.))
            .child(crate::kanban::record(self.geo.clone(), |g, b| g.root = Some(b)))
            .child(self.top_bar(&l, window, cx))
            .when_some(self.lane_epic(), |d, e| d.child(self.lane(&e, &l, cx)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(div().flex_1().min_w_0().h_full().relative().child(body))
                    .when_some(self.side.clone(), |d, side| d.child(self.side_panel(side, &l, window, cx))),
            )
            .when_some(self.menu, |d, menu| {
                d.child(match menu {
                    Menu::New => self.new_menu_card(&l, cx).into_any_element(),
                    Menu::States => self.states_menu_card(&l, cx).into_any_element(),
                    Menu::Types => self.types_menu_card(&l, cx).into_any_element(),
                    Menu::Module => self.module_menu_card(&l, cx).into_any_element(),
                    Menu::Mode => self.mode_menu_card(&l, cx).into_any_element(),
                    Menu::Repo => self.repo_menu_card(&l, cx).into_any_element(),
                })
            })
            .when_some(self.epic_dialog.clone(), |d, chosen| d.child(self.epic_card(&chosen, &l, cx)))
            .when(self.finder.is_some(), |d| d.child(self.finder_card(&l, window, cx)))
            .when_some(self.arrow_menu, |d, (from, to, at)| d.child(self.arrow_menu_card(from, to, at, &l, cx)))
            .when(self.ask.is_some(), |d| d.child(self.ask_card(&l, cx)))
            .when_some(self.toast.clone(), |d, said| {
                d.child(
                    div().absolute().bottom(px(22.)).left_0().right_0().flex().justify_center().child(
                        div()
                            .id("toast").test_support()
                            .max_w(px(760.))
                            .px(px(20.))
                            .py(px(12.))
                            .rounded(px(9.))
                            .bg(l.ink)
                            .text_color(l.paper)
                            .text_size(l.t(14.5))
                            .shadow_lg()
                            .child(said),
                    ),
                )
            })
    }
}

impl BoardView {
    pub(crate) fn view_size_pub(&self) -> (f32, f32) {
        self.geo.borrow().viewport.map(|b| (f32::from(b.size.width), f32::from(b.size.height))).unwrap_or((1200.0, 800.0))
    }

    // ── The bar at the top ───────────────────────────────────────────────

    /// A button of the bar that opens a menu under itself.
    fn opens(&self, id: &'static str, menu: Menu, l: &Look, cx: &mut Context<Self>) -> ObservedElement<Stateful<Div>> {
        let open = self.menu == Some(menu);
        div()
            .id(id).test_support()
            .relative()
            .child(crate::kanban::record(self.geo.clone(), move |g, b| {
                g.buttons.insert(menu, b);
            }))
            .flex_none()
            .h(px(BAR_BUTTON))
            .px(px(11.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded_full()
            .border_1()
            .border_color(if open { l.muted } else { l.line })
            .bg(if open { l.bg } else { l.paper })
            .text_size(l.t(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|d| d.border_color(l.muted))
            .on_click(cx.listener(move |this, _, window, cx| {
                // Or the bar, under it, would shut what this opens.
                cx.stop_propagation();
                this.toggle_menu(menu, window, cx)
            }))
    }

    /// One menu at a time: the one open goes when another comes.
    fn toggle_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) { None } else { Some(menu) };
        if self.menu == Some(Menu::Repo) {
            self.q_repo.update(cx, |s, cx| {
                s.set_value("", window, cx);
                s.focus(window, cx);
            });
        }
        cx.notify();
    }

    /// The title of a page about one repository, which is where the repository is picked.
    pub(crate) fn repo_title(&self, what: &'static str, l: &Look, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = if self.prefs.repo.is_empty() { "All repositories".to_string() } else { self.name_of(&self.prefs.repo) };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(l.t(crate::look::COLUMN_NAME + 4.))
            .text_color(l.heading)
            .child(self.opens("repo-filter", Menu::Repo, l, cx).text_size(l.t(crate::look::COLUMN_NAME + 2.)).child(name).child(down(l)))
            .child(format!("— {what}"))
    }

    /// The types the menu lists, with what each is called: `""` is the stories with none.
    fn type_rows(&self) -> Vec<(String, String)> {
        let mut types: Vec<String> = self.board.as_ref().map(|b| b.settled.types.clone()).unwrap_or_default();
        // One switched off and then dropped by its project keeps its line, or nothing would switch it on again.
        let mut gone: Vec<String> = self.prefs.hidden_types.iter().filter(|t| !t.is_empty() && !types.contains(t)).cloned().collect();
        gone.sort();
        types.extend(gone);
        types.into_iter().map(|t| (t.clone(), t)).chain(std::iter::once((String::new(), "None".to_string()))).collect()
    }

    fn top_bar(&mut self, l: &Look, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let backlog = self.backlog();
        let whats_new = self.board.as_ref().and_then(|b| b.settled.whats_new.clone());
        let mode = self.board.as_ref().map(|b| b.mode.clone()).unwrap_or_default();
        let reason = self.board.as_ref().map(|b| b.reason.clone()).unwrap_or_default();
        div()
            .id("top-bar").test_support()
            .relative()
            .child(crate::kanban::record(self.geo.clone(), |g, b| g.bar = Some(b)))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.menu.take().is_some() {
                    cx.notify();
                }
            }))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(22.))
            .py(px(7.))
            .bg(l.paper)
            .border_b_1()
            .border_color(l.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        round_icon("new-story", Glyph::Plus, BAR_BUTTON, l)
                            .relative()
                            .child(crate::kanban::record(self.geo.clone(), |g, b| {
                                g.buttons.insert(Menu::New, b);
                            }))
                            .tooltip(tip(if backlog { "New story or epic" } else { "New story" }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                if this.backlog() {
                                    this.toggle_menu(Menu::New, window, cx);
                                } else {
                                    this.open_editor(None, None, None, window, cx);
                                }
                            })),
                    )
                    .when(backlog, |d| {
                        let tickets = self.prefs.tickets;
                        let road = self.prefs.roadmap && !tickets;
                        let list = self.prefs.list && !road && !tickets;
                        let half = |id: &'static str, label: &'static str, lit: bool| {
                            div()
                                .id(id).test_support()
                                .px(px(10.))
                                .h_full()
                                .flex()
                                .items_center()
                                .rounded_full()
                                .text_size(l.t(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .cursor_pointer()
                                .when(lit, |d| d.bg(l.ink).text_color(l.paper))
                                .when(!lit, |d| d.text_color(l.muted).hover(|d| d.bg(l.hover)))
                                .child(label)
                        };
                        d.child(
                            div()
                                .flex_none()
                                .h(px(BAR_BUTTON))
                                .flex()
                                .gap(px(2.))
                                .p(px(2.))
                                .rounded_full()
                                .border_1()
                                .border_color(l.line)
                                .bg(l.paper)
                                .child(half("kanban", "Board", !list && !road && !tickets).on_click(cx.listener(|this, _, _, cx| this.set_list(false, cx))))
                                .child(half("list", "List", list).on_click(cx.listener(|this, _, _, cx| this.set_list(true, cx))))
                                .child(half("roadmap", "Roadmap", road).on_click(cx.listener(|this, _, _, cx| this.set_roadmap(true, cx))))
                                .child(half("tickets-view", "Tickets", tickets).on_click(cx.listener(|this, _, _, cx| this.set_tickets(true, cx)))),
                        )
                    })
                    .child({
                        // The colours of what is on show say it without opening the menu.
                        let on = logic::ORDER.iter().filter(|s| !self.prefs.hidden.contains(**s)).map(|s| crate::look::dot(s, 9. * l.scale, l.dark));
                        self.opens("state-filter", Menu::States, l, cx).child(div().flex().items_center().gap(px(3.)).children(on)).child("States").child(down(l))
                    })
                    .when(backlog, |d| {
                        let rows = self.type_rows();
                        let on = rows.iter().filter(|(kind, _)| !self.prefs.hidden_types.contains(kind)).count();
                        let label = if on == rows.len() { "Types".to_string() } else { format!("Types · {on} of {}", rows.len()) };
                        d.child(self.opens("type-filter", Menu::Types, l, cx).child(label).child(down(l)))
                    })
                    .when(backlog && (self.prefs.module.is_some() || self.board.as_ref().is_some_and(|b| !b.settled.all_modules().is_empty())), |d| {
                        let label = match self.prefs.module.as_deref() {
                            None => "All modules".to_string(),
                            Some("") => "No module".to_string(),
                            Some(m) => m.to_string(),
                        };
                        d.child(self.opens("module-filter", Menu::Module, l, cx).max_w(px(180.)).child(div().min_w_0().truncate().child(label)).child(down(l)))
                    }),
            )
            .when_some(self.notice.clone(), |d, n| d.child(self.notice_pill(n, l, cx)))
            .when_some(whats_new, |d, why| {
                d.child(
                    div()
                        .id("whatsnew").test_support()
                        .flex_none()
                        .p(px(6.))
                        .cursor_pointer()
                        .tooltip(tip(why))
                        .on_click(cx.listener(|this, _, _, cx| this.emit(BoardEvent::OpenPage { page: "whatsnew".into() }, cx)))
                        .child(div().size(px(8.)).rounded_full().bg(l.warn)),
                )
            })
            .child(self.gauge(l, cx))
            .when(!mode.is_empty(), |d| {
                let (g, bg, border, ink) = mode_look(&mode);
                d.child(
                    self.opens("mode", Menu::Mode, l, cx)
                        .px(px(8.))
                        .gap(px(4.))
                        .bg(bg)
                        .border_color(border)
                        .text_color(ink)
                        .when(logic::partial(&reason), |d| d.border_2().border_color(rgb(0xe0a72e)))
                        .tooltip(tip(logic::mode_title(&mode, true, &reason)))
                        .child(glyph(g, px(17.), ink))
                        .child(div().text_size(l.t(10.)).child("▾")),
                )
            })
    }

    /// The window's line, quiet: muted words, and the action as a small outlined button.
    fn notice_pill(&self, n: crate::Notice, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("board-notice").test_support()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(14.))
            .pr(px(5.))
            .py(px(4.))
            .rounded_full()
            .border_1()
            .border_color(l.line)
            .bg(l.paper)
            .text_size(l.t(13.))
            .text_color(l.muted)
            .child(div().size(px(8.)).rounded_full().bg(l.warn))
            .child(n.text.clone())
            .when_some(n.action.clone(), |d, action| {
                let tip_text = n.tip.clone();
                d.child(
                    div()
                        .id("board-notice-action").test_support()
                        .px(px(10.))
                        .py(px(2.))
                        .rounded_full()
                        .border_1()
                        .border_color(l.line)
                        .text_color(l.ink)
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .hover(|d| d.bg(l.hover))
                        .when(!tip_text.is_empty(), |d| d.tooltip(tip(tip_text)))
                        .child(action)
                        .on_click(cx.listener(|this, _, _, cx| this.emit(BoardEvent::NoticeAction, cx))),
                )
            })
    }

    fn gauge(&self, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(b) = &self.board else { return div().into_any_element() };
        let Some(m) = &b.machine else { return div().into_any_element() };
        let ram = (m.mem_used / m.mem_total.max(1.0) * 100.0).round() as i64;
        let cpu = m.cpu.map(|c| format!("{}%", (c * 100.0).round() as i64)).unwrap_or("—".into());
        let hours = b.settled.close_idle_after_hours;
        let dot = match m.pressure.as_str() {
            "warn" => l.warn,
            "bad" => l.alert,
            _ => l.calm,
        };
        let mut lines = vec![
            format!("{} of {} in use · {} on swap", logic::gb(m.mem_used), logic::gb(m.mem_total), logic::gb(m.swap_used)),
            format!(
                "{} running{}",
                logic::plural(m.alive, "session"),
                if m.outside > 0 { format!(", {} not on the dashboard", m.outside) } else { String::new() }
            ),
        ];
        if let Some(top) = b.heaviest().and_then(|id| b.story(id))
            && let Some(load) = &top.load
        {
            lines.push(format!("heaviest: {} — {}", top.title, logic::weight(load.rss)));
        }
        if !m.others.is_empty() {
            let o: Vec<String> = m.others.iter().map(|(n, r)| format!("{n} {}", logic::gb(*r))).collect();
            lines.push(format!("outside k0: {}", o.join(" · ")));
        }
        if let Some(k) = &b.itself {
            let cpu = k.cpu.map(|c| format!("{}%", (c * 100.0).round() as i64)).unwrap_or("—".into());
            lines.push(format!(
                "k0 itself: {} · CPU {cpu} · git {}/min · {} queries kept · looking every {}s",
                logic::weight(k.rss),
                k.git,
                k.kept,
                (k.pace / 1000.0).round() as i64
            ));
        }
        lines.push(if hours > 0 {
            format!("a terminal nobody touches for {hours}h is closed and its memory given back — the story stays, Resume picks it up")
        } else {
            "closing forgotten terminals is switched off".into()
        });
        lines.push(if self.prefs.load { "click to hide the weight on each story" } else { "click to show the weight on each story" }.into());
        div()
            .id("gauge").test_support()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(7.))
            .h(px(BAR_BUTTON))
            .px(px(12.))
            .whitespace_nowrap()
            .rounded_full()
            .border_1()
            .border_color(if m.pressure == "bad" { l.alert } else { l.line })
            .bg(l.paper)
            .text_size(l.t(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if m.pressure == "bad" { l.alert } else { l.muted })
            .cursor_pointer()
            .tooltip(tip(lines.join("\n")))
            .on_click(cx.listener(|this, _, _, cx| {
                this.prefs.load = !this.prefs.load;
                this.prefs.save();
                cx.notify();
            }))
            .child(div().size(px(9.)).rounded_full().bg(dot))
            .child(format!("RAM {ram}% · CPU {cpu}"))
            .into_any_element()
    }

    fn lane(&self, e: &crate::model::Epic, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let (_, text, track, fill) = l.epic(logic::epic_hue(&e.key));
        let h = logic::epic_hue(&e.key) / 360.0;
        let (done, total) = e.done_total();
        let pct = if total > 0 { done as f32 / total as f32 } else { 0.0 };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(22.))
            .py(px(8.))
            .bg(if l.dark { hsla(h, 0.25, 0.17, 1.) } else { hsla(h, 0.48, 0.95, 1.) })
            .border_b_1()
            .border_color(if l.dark { hsla(h, 0.2, 0.28, 1.) } else { hsla(h, 0.34, 0.84, 1.) })
            .child(div().flex_none().font_family(l.mono()).font_weight(FontWeight::BOLD).text_size(l.t(13.5)).text_color(text).child(e.key.clone()))
            .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).text_size(l.t(crate::look::COLUMN_NAME)).child(e.title.clone()))
            .child(div().flex_none().text_size(l.t(13.5)).text_color(l.muted).child(e.project_name.clone()))
            .child(
                div()
                    .flex_none()
                    .w(px(160.))
                    .h(px(6.))
                    .rounded_full()
                    .bg(track)
                    .overflow_hidden()
                    .child(div().h_full().w(relative(pct)).bg(fill)),
            )
            .child(div().flex_none().text_size(l.t(13.5)).text_color(l.muted).child(format!("{done} of {total} done")))
            .child(div().flex_1())
            .child(button("epic-out", "Leave the epic", l).on_click(cx.listener(|this, _, _, cx| this.leave_epic(cx))))
    }

    // ── Menus ────────────────────────────────────────────────────────────

    fn card(l: &Look) -> Div {
        div().bg(l.paper).border_1().border_color(l.line).rounded(px(11.)).shadow_lg().p(px(5.))
    }

    /// What is behind an open menu: a click on it shuts the menu and reaches nothing else. The bar
    /// stays out of it, so that one click goes from a menu to another.
    fn behind(&self, id: &'static str, cx: &mut Context<Self>) -> Div {
        let geo = self.geo.borrow();
        let top = geo.bar.zip(geo.root).map_or(px(0.), |(bar, root)| bar.bottom() - root.top());
        div().absolute().inset_0().child(div().id(id).test_support().absolute().top(top).left_0().right_0().bottom_0().occlude().on_click(cx.listener(
            |this, _, _, cx| {
                this.menu = None;
                cx.notify();
            },
        )))
    }

    /// A line of a menu where more than one can be on: it stays open, to switch as many as one likes.
    fn switch_row(id: SharedString, on: bool, mark: AnyElement, label: String, l: &Look) -> ObservedElement<Stateful<Div>> {
        div()
            .id(id).test_support()
            .flex()
            .items_center()
            .gap(px(9.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(l.t(14.))
            .hover(|d| d.bg(l.hover))
            .child(div().flex_none().w(px(14.)).font_weight(FontWeight::BOLD).when(on, |d| d.child("✓")))
            .child(mark)
            .child(div().min_w_0().truncate().when(!on, |d| d.text_color(l.muted)).child(label))
    }

    fn states_menu_card(&self, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let (left, top) = self.under(Menu::States, 210.);
        self.behind("state-menu-scrim", cx).child(
            Self::card(l).id("state-menu").test_support().absolute().top(top).left(left).w(px(210.)).occlude().children(logic::ORDER.iter().map(|s| {
                let on = !self.prefs.hidden.contains(*s);
                let status = s.to_string();
                let mark = crate::look::dot(s, 11. * l.scale, l.dark).into_any_element();
                Self::switch_row(format!("filter-{s}").into(), on, mark, logic::label(s).to_string(), l)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_filter(&status, cx)))
            })),
        )
    }

    fn types_menu_card(&self, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let (left, top) = self.under(Menu::Types, 210.);
        self.behind("type-menu-scrim", cx).child(
            Self::card(l).id("type-menu").test_support().absolute().top(top).left(left).w(px(210.)).max_h(px(420.)).overflow_y_scroll().occlude().children(
                self.type_rows().into_iter().map(|(kind, label)| {
                    let on = !self.prefs.hidden_types.contains(&kind);
                    let id = if kind.is_empty() { "type-filter-none".to_string() } else { format!("type-filter-{kind}") };
                    let mark = if kind.is_empty() {
                        div().flex_none().w(px(16.)).into_any_element()
                    } else {
                        glyph(Glyph::of_type(&kind), px(16.), if on { l.ink } else { l.muted }).into_any_element()
                    };
                    Self::switch_row(id.into(), on, mark, label, l).on_click(cx.listener(move |this, _, _, cx| this.toggle_type(&kind, cx)))
                }),
            ),
        )
    }

    fn mode_menu_card(&self, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.board.as_ref().map(|b| b.mode.clone()).unwrap_or_default();
        let reason = self.board.as_ref().map(|b| b.reason.clone()).unwrap_or_default();
        let (left, top) = self.under(Menu::Mode, 330.);
        self.behind("mode-menu-scrim", cx).child(
            Self::card(l).id("mode-menu").test_support().absolute().top(top).left(left).w(px(330.)).occlude().children(
                [("sleep", "Sleep"), ("away", "Away"), ("nerd", "Nerd"), ("driving", "Driving")].map(|(m, name)| {
                    let lit = m == now;
                    let (g, bg, border, ink) = mode_look(m);
                    let said = logic::mode_title(m, lit, &reason);
                    let what = said.strip_prefix(name).and_then(|s| s.strip_prefix(" — ")).unwrap_or(&said).to_string();
                    div()
                        .id(SharedString::from(format!("mode-{m}"))).test_support()
                        .flex()
                        .items_center()
                        .gap(px(11.))
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(7.))
                        .cursor_pointer()
                        .when(lit, |d| d.bg(l.hover))
                        .hover(|d| d.bg(l.hover))
                        .child(
                            div()
                                .flex_none()
                                .size(px(28.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .border_1()
                                .border_color(if lit { border } else { l.line })
                                .when(lit, |d| d.bg(bg))
                                .child(glyph(g, px(17.), if lit { ink } else { l.ink })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_weight(FontWeight::SEMIBOLD).text_size(l.t(14.)).child(name))
                                .child(div().text_size(l.t(12.5)).text_color(l.muted).child(what)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.menu = None;
                            this.set_mode(m, cx);
                            cx.notify();
                        }))
                }),
            ),
        )
    }

    fn new_menu_card(&self, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let entry = |id: &'static str, word: &'static str, what: &'static str| {
            div()
                .id(id).test_support()
                .px(px(11.))
                .py(px(8.))
                .rounded(px(7.))
                .cursor_pointer()
                .hover(|d| d.bg(l.hover))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(word))
                .child(div().text_size(l.t(13.)).text_color(l.muted).child(what))
        };
        let (left, top) = self.under(Menu::New, 240.);
        self.behind("new-menu-scrim", cx).child(
                Self::card(l)
                    .id("new-menu").test_support()
                    .absolute()
                    .top(top)
                    .left(left)
                    .w(px(240.))
                    .occlude()
                    .child(entry("new-kind-story", "Story", "a post-it, written here").on_click(cx.listener(|this, _, window, cx| {
                        this.menu = None;
                        this.open_editor(None, None, None, window, cx);
                    })))
                    .child(entry("new-kind-epic", "Epic", "talked through in a terminal").on_click(cx.listener(|this, _, _, cx| {
                        this.menu = None;
                        let here = this
                            .prefs
                            .lane
                            .as_ref()
                            .map(|(_, p)| p.clone())
                            .or_else(|| ((this.is_roadmap() || this.is_tickets()) && !this.prefs.repo.is_empty()).then(|| this.prefs.repo.clone()))
                            .or_else(|| this.projects.first().map(|p| p.path.clone()))
                            .unwrap_or_default();
                        this.epic_dialog = Some(here);
                        cx.notify();
                    }))),
            )
    }

    /// Where a menu `width` wide goes: under its button, and never past the board's right edge.
    fn under(&self, menu: Menu, width: f32) -> (Pixels, Pixels) {
        let geo = self.geo.borrow();
        let (Some(b), Some(root)) = (geo.buttons.get(&menu), geo.root) else { return (px(22.), px(52.)) };
        let left = (b.left() - root.left()).min(root.size.width - px(width + 12.)).max(px(12.));
        (left, b.bottom() - root.top() + px(6.))
    }

    fn repo_menu_card(&self, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.repo_options(cx);
        let chosen = self.prefs.repo.clone();
        let (left, top) = self.under(Menu::Repo, 280.);
        self.behind("repo-menu-scrim", cx)
            .child(
                Self::card(l)
                    .id("repo-menu").test_support()
                    .absolute()
                    .top(top)
                    .left(left)
                    .w(px(280.))
                    .occlude()
                    .child(div().mb(px(5.)).child(Input::new(&self.q_repo).small().font_family(l.sans.clone()).text_size(l.t(15.))))
                    .child(
                        div().id("repo-rows").test_support().max_h(px(320.)).overflow_y_scroll().children(if rows.is_empty() {
                            vec![div().px(px(12.)).py(px(9.)).text_color(l.muted).child("no repository with that name").into_any_element()]
                        } else {
                            rows.into_iter()
                                .enumerate()
                                .map(|(i, (path, name))| {
                                    let on = path == chosen;
                                    div()
                                        .id(("repo-row", i)).test_support()
                                        .px(px(12.))
                                        .py(px(8.))
                                        .rounded(px(7.))
                                        .cursor_pointer()
                                        .when(on, |d| d.bg(l.hover))
                                        .hover(|d| d.bg(l.hover))
                                        .child(name)
                                        .on_click(cx.listener(move |this, _, _, cx| this.choose_repo(path.clone(), cx)))
                                        .into_any_element()
                                })
                                .collect()
                        }),
                    ),
            )
    }

    fn module_menu_card(&self, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows: Vec<(Option<String>, String)> = vec![(None, "All modules".into()), (Some(String::new()), "No module".into())];
        if let Some(b) = &self.board {
            rows.extend(b.settled.all_modules().into_iter().map(|m| (Some(m.clone()), m)));
        }
        let chosen = self.prefs.module.clone();
        let (left, top) = self.under(Menu::Module, 240.);
        self.behind("module-menu-scrim", cx)
            .child(
                Self::card(l)
                    .id("module-menu").test_support()
                    .absolute()
                    .top(top)
                    .left(left)
                    .w(px(240.))
                    .occlude()
                    .child(div().id("module-rows").test_support().max_h(px(320.)).overflow_y_scroll().children(
                        rows.into_iter().enumerate().map(|(i, (value, name))| {
                            let on = value == chosen;
                            div()
                                .id(("module-row", i)).test_support()
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(7.))
                                .cursor_pointer()
                                .when(on, |d| d.bg(l.hover))
                                .hover(|d| d.bg(l.hover))
                                .child(name)
                                .on_click(cx.listener(move |this, _, _, cx| this.choose_module(value.clone(), cx)))
                        }),
                    )),
            )
    }

    fn epic_card(&self, chosen: &str, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let mut projects = self.projects.clone();
        if projects.is_empty()
            && let Some(b) = &self.board
        {
            projects = b.settled.projects.clone();
        }
        let chosen = chosen.to_string();
        let go = chosen.clone();
        Self::scrim(l, "epic-scrim", cx, |this, cx| {
            this.epic_dialog = None;
            cx.notify();
        })
        .child(
            Self::sheet(l, 560.)
                .id("epic-new").test_support()
                .child(Self::head("New epic", "epic-close", l, cx, |this, cx| {
                    this.epic_dialog = None;
                    cx.notify();
                }))
                .child(div().text_size(l.t(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(l.muted).child("Repository"))
                .child(
                    div()
                        .id("epic-repos").test_support()
                        .mt(px(6.))
                        .mb(px(18.))
                        .max_h(px(240.))
                        .overflow_y_scroll()
                        .border_1()
                        .border_color(l.line)
                        .rounded(px(8.))
                        .p(px(4.))
                        .children(projects.into_iter().enumerate().map(|(i, p)| {
                            let on = p.path == chosen;
                            let path = p.path.clone();
                            div()
                                .id(("epic-repo", i)).test_support()
                                .px(px(10.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .when(on, |d| d.bg(l.hover).font_weight(FontWeight::SEMIBOLD))
                                .hover(|d| d.bg(l.hover))
                                .child(p.name)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.epic_dialog = Some(path.clone());
                                    cx.notify();
                                }))
                        })),
                )
                .child(div().mb(px(18.)).text_size(l.t(14.5)).text_color(l.muted).child(
                    "k0 opens a session and /k0-epic asks what this is, a round of questions at a time, until nothing is left that would change the work. It writes the epic down itself, and the stories under it, once it knows.",
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(div().flex_1())
                        .child(button("epic-cancel", "Cancel", l).on_click(cx.listener(|this, _, _, cx| {
                            this.epic_dialog = None;
                            cx.notify();
                        })))
                        .child(primary("epic-go", "Start the discussion", l).on_click(cx.listener(move |this, _, _, cx| {
                            if !go.is_empty() {
                                this.start_epic(go.clone(), cx)
                            }
                        }))),
                ),
        )
    }

    fn arrow_menu_card(&self, from: i64, to: i64, at: Point<Pixels>, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let origin = self.root_origin();
        Self::card(l)
            .id("arrow-menu").test_support()
            .absolute()
            .left(at.x - origin.x - px(70.))
            .top(at.y - origin.y - px(52.))
            .flex()
            .gap(px(4.))
            .occlude()
            .child(
                button("arrow-flip", "Flip", l)
                    .tooltip(tip("Turn the arrow round: the one that waited is now waited for"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.arrow_menu = None;
                        this.arrow(from, to, Some("flip"), cx);
                    })),
            )
            .child(
                button("arrow-remove", "Remove", l).tooltip(tip("Take the arrow away")).on_click(cx.listener(move |this, _, _, cx| {
                    this.arrow_menu = None;
                    this.arrow(from, to, Some("remove"), cx);
                })),
            )
    }

    pub(crate) fn root_origin(&self) -> Point<Pixels> {
        // The board view fills its tab; where the tab starts is where the top bar does.
        let geo = self.geo.borrow();
        geo.root.map(|b| b.origin).unwrap_or_default()
    }

    // ── The house question ───────────────────────────────────────────────

    fn scrim(l: &Look, id: &'static str, cx: &mut Context<Self>, on: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> ObservedElement<Stateful<Div>> {
        div()
            .id(id).test_support()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(110.))
            .bg(if l.dark { hsla(0., 0., 0., 0.5) } else { hsla(45. / 360., 0.11, 0.14, 0.42) })
            .occlude()
            .on_click(cx.listener(move |this, _, _, cx| on(this, cx)))
    }

    fn sheet(l: &Look, w: f32) -> Div {
        div()
            .w(px(w))
            .max_w(relative(0.93))
            .p(px(26.))
            .rounded(px(14.))
            .bg(l.paper)
            .border_1()
            .border_color(l.line)
            .shadow_2xl()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    fn head(
        title: impl Into<SharedString>,
        id: &'static str,
        l: &Look,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .mb(px(20.))
            .child(div().text_size(l.t(22.)).font_weight(FontWeight::BOLD).child(title.into()))
            .child(
                div()
                    .id(id).test_support()
                    .size(px(30.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|d| d.bg(l.hover))
                    .tooltip(tip("Close"))
                    .child(glyph(Glyph::Close, px(17.), l.muted))
                    .on_click(cx.listener(move |this, _, _, cx| on(this, cx))),
            )
    }

    fn ask_card(&self, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let ask = self.ask.clone().expect("asked");
        let yes_then = ask.then.clone();
        let alt_then = ask.then.clone();
        Self::scrim(l, "ask-scrim", cx, |this, cx| {
            this.ask = None;
            cx.notify();
        })
        .child(
            Self::sheet(l, 440.)
                .id("ask").test_support()
                .child(div().text_size(l.t(17.5)).font_weight(FontWeight::SEMIBOLD).line_height(l.t(24.)).child(ask.text.clone()))
                .when(!ask.detail.is_empty(), |d| d.child(div().mt(px(8.)).text_size(l.t(15.)).text_color(l.muted).child(ask.detail.clone())))
                .when(!ask.items.is_empty(), |d| {
                    d.child(
                        div()
                            .id("ask-items").test_support()
                            .mt(px(14.))
                            .py(px(6.))
                            .max_h(px(220.))
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(l.line)
                            .rounded(px(10.))
                            .bg(l.bg)
                            .children(ask.items.iter().map(|(k, t)| {
                                div()
                                    .flex()
                                    .gap(px(10.))
                                    .px(px(12.))
                                    .py(px(4.))
                                    .text_size(l.t(15.))
                                    .child(div().flex_none().font_family(l.mono()).text_size(l.t(13.5)).text_color(l.muted).child(k.clone()))
                                    .child(div().truncate().child(t.clone()))
                            })),
                    )
                })
                .child(
                    div()
                        .mt(px(20.))
                        .pt(px(16.))
                        .border_t_1()
                        .border_color(l.line)
                        .flex()
                        .gap(px(8.))
                        .child(div().flex_1())
                        .child(button("ask-no", "Cancel", l).min_w(px(92.)).on_click(cx.listener(|this, _, _, cx| {
                            this.ask = None;
                            cx.notify();
                        })))
                        .when_some(ask.alt.clone(), |d, alt| {
                            d.child(button("ask-alt", alt, l).min_w(px(92.)).on_click(cx.listener(move |this, _, window, cx| {
                                this.ask = None;
                                (alt_then)(this, Choice::Alt, window, cx);
                                cx.notify();
                            })))
                        })
                        .child({
                            let b = if ask.destructive { destructive("ask-yes", ask.yes.clone(), l) } else { primary("ask-yes", ask.yes.clone(), l) };
                            b.min_w(px(92.)).on_click(cx.listener(move |this, _, window, cx| {
                                this.ask = None;
                                (yes_then)(this, Choice::Yes, window, cx);
                                cx.notify();
                            }))
                        }),
                ),
        )
    }

    // ── ⌘K ───────────────────────────────────────────────────────────────

    fn finder_card(&self, l: &Look, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.finder_rows(cx);
        let f = self.finder.clone().unwrap_or_default();
        let at = f.at.min(rows.len().saturating_sub(1));
        let q = self.q_finder.read(cx).value().to_string();
        let board = self.board.clone();
        let count = rows.len();
        Self::scrim(l, "finder-scrim", cx, |this, cx| {
            this.finder = None;
            cx.notify();
        })
        .pt(px(90.))
        .child(
            Self::sheet(l, 720.)
                .id("finder").test_support()
                .p(px(12.))
                .capture_action(cx.listener(move |this, _: &MoveDown, _, cx| {
                    if let Some(f) = &mut this.finder
                        && count > 0
                    {
                        f.at = (f.at + 1) % count;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }))
                .capture_action(cx.listener(move |this, _: &MoveUp, _, cx| {
                    if let Some(f) = &mut this.finder
                        && count > 0
                    {
                        f.at = (f.at + count - 1) % count;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }))
                .child(div().mb(px(8.)).child(Input::new(&self.q_finder).font_family(l.sans.clone()).text_size(l.t(15.))))
                .child(div().id("finder-rows").test_support().max_h(px(460.)).overflow_y_scroll().children(if rows.is_empty() {
                    let none = if !q.trim().is_empty() {
                        "Nothing matches that."
                    } else if f.epics_of.is_some() {
                        "No unfinished epics."
                    } else {
                        "No open stories."
                    };
                    vec![div().m(px(14.)).text_color(l.muted).child(none).into_any_element()]
                } else {
                    rows.iter()
                        .enumerate()
                        .map(|(i, r)| self.finder_row(i, i == at, r, board.as_ref(), &q, l, cx).into_any_element())
                        .collect()
                }))
                .child(
                    div()
                        .mt(px(8.))
                        .mx(px(4.))
                        .flex()
                        .gap(px(14.))
                        .text_size(l.t(12.5))
                        .text_color(l.muted)
                        .when(f.epics_of.is_none(), |d| d.child(kbd("↵", "Terminal", l)))
                        .child(kbd(if f.epics_of.is_some() { "↵" } else { "⌘↵" }, "Open", l))
                        .child(kbd("↑↓", "move", l))
                        .child(kbd("esc", "close", l)),
                ),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finder_row(
        &self,
        i: usize,
        on: bool,
        r: &logic::Row,
        board: Option<&crate::model::Board>,
        q: &str,
        l: &Look,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title_with = |text: &str| {
            let chars: Vec<(usize, char)> = text.char_indices().collect();
            let ranges: Vec<std::ops::Range<usize>> = r
                .at
                .iter()
                .filter_map(|c| chars.get(*c).map(|(b, ch)| *b..*b + ch.len_utf8()))
                .collect();
            let style = HighlightStyle {
                underline: Some(UnderlineStyle { thickness: px(1.), color: None, wavy: false }),
                ..Default::default()
            };
            StyledText::new(text.to_string()).with_highlights(ranges.into_iter().map(|r| (r, style)))
        };
        let act = |id: &'static str, label: String, what: &'static str| {
            button((id, i), label, l).px(px(10.)).py(px(4.)).text_size(l.t(13.5)).on_click(cx.listener(move |this, _, window, cx| {
                this.act_finder(i, what, window, cx);
            }))
        };
        let row = div()
            .id(("finder-row", i)).test_support()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(8.))
            .when(on, |d| d.bg(l.bg))
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                if e.click_count() >= 2 {
                    return this.act_finder(i, "terminal", window, cx);
                }
                if let Some(f) = &mut this.finder {
                    f.at = i;
                }
                cx.notify();
            }));
        let what = |text: String, bg: Hsla, fg: Hsla, round: bool| {
            div()
                .flex_none()
                .min_w(px(52.))
                .flex()
                .justify_center()
                .px(px(6.))
                .py(px(5.))
                .rounded(if round { px(999.) } else { px(6.) })
                .bg(bg)
                .text_color(fg)
                .font_family(l.mono())
                .font_weight(FontWeight::BOLD)
                .text_size(l.t(12.))
                .child(text)
        };
        let body = |title: StyledText, meta: String, note: Option<String>| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(title))
                .child(div().text_size(l.t(13.5)).text_color(l.muted).child(meta))
                .when_some(note, |d, n| d.child(div().text_size(l.t(13.5)).text_color(l.muted).italic().truncate().child(n)))
        };
        match &r.found {
            logic::Found::Repo(path) => {
                let name = board.map(|b| b.name_of(path)).unwrap_or_default();
                row.child(what("repo".into(), l.paper, l.ink, false).border_1().border_color(l.line))
                    .child(body(title_with(&name), String::new(), None))
                    .child(act("finder-repo", "Filter the board".into(), "repo"))
                    .into_any_element()
            }
            logic::Found::Epic(id, _) => {
                let Some(e) = board.and_then(|b| b.settled.epics.iter().find(|e| e.id == *id)) else { return row.into_any_element() };
                let (bg, fg, _, _) = l.epic(logic::epic_hue(&e.key));
                let (done, total) = e.done_total();
                let meta = format!(
                    "{} · Epic · {}",
                    e.project_name,
                    if total > 0 { format!("{done} of {total} done") } else { "no stories yet".into() }
                );
                row.when(!logic::epic_open(e), |d| d.opacity(0.55))
                    .child(what(e.key.clone(), bg, fg, true))
                    .child(body(title_with(&e.title), meta, None))
                    .child(act("finder-open", "Open".into(), "open"))
                    .into_any_element()
            }
            logic::Found::Story(id) => {
                let Some(s) = board.and_then(|b| b.story(*id)) else { return row.into_any_element() };
                let done = s.done();
                let meta = format!(
                    "{} · {}{}",
                    s.project_name,
                    logic::label(s.shown()),
                    if s.session_alive && !done { " · terminal open" } else { "" }
                );
                let note = r.notes.then(|| logic::snippet(&s.description, q, 90)).filter(|n| !n.is_empty());
                row.when(done, |d| d.opacity(0.55))
                    .child(what(s.key.clone(), l.status(s.shown()), crate::look::ink_on(l.status(s.shown())), false))
                    .child(body(title_with(&s.title), meta, note))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .gap(px(6.))
                            .child(act("finder-open", "Open".into(), "open"))
                            .child(if done {
                                act("finder-reopen", if s.session_id.is_some() { "Resume" } else { "Start" }.into(), "reopen")
                                    .tooltip(tip("Reopens the story and its terminal"))
                            } else {
                                act("finder-terminal", "Terminal".into(), "terminal")
                            }),
                    )
                    .into_any_element()
            }
        }
    }

    // ── The panel beside the board ───────────────────────────────────────

    fn side_panel(&mut self, side: Side, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inner = match side {
            Side::Editor(ed) => self.editor_panel(ed, l, window, cx).into_any_element(),
            Side::Story(_) => self.story_panel(l, cx).into_any_element(),
            Side::Epic(_) => self.epic_panel(l, cx).into_any_element(),
            Side::Ticket(_) => self.ticket_panel(l, cx).into_any_element(),
        };
        div()
            .id("side").test_support()
            .flex_none()
            .w(px(560.))
            .max_w(relative(0.5))
            .h_full()
            .bg(l.paper)
            .border_l_1()
            .border_color(l.line)
            .overflow_y_scroll()
            .px(px(22.))
            .pt(px(20.))
            .pb(px(24.))
            .child(inner)
    }

    fn editor_panel(&mut self, ed: crate::Editor, l: &Look, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let story = ed.story.clone();
        let backlog = self.backlog();
        let waiter = ed.arrow_from.and_then(|id| self.story(id));
        let title = match (&story, ed.arrow_from) {
            (Some(_), _) => "Story".to_string(),
            (None, None) => "New story".to_string(),
            (None, Some(_)) => format!("New story — {} will wait on it", waiter.map(|w| w.key).unwrap_or("the note".into())),
        };
        let hits = self.editor_hits(cx);
        let label = |text: &'static str| div().mt(px(18.)).mb(px(6.)).text_size(l.t(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(l.muted).child(text);
        let epics: Vec<crate::model::Epic> = self
            .board
            .as_ref()
            .map(|b| b.settled.epics.iter().filter(|e| Some(&e.project_path) == ed.project.as_ref()).cloned().collect())
            .unwrap_or_default();
        let now = self.board.as_ref().map(|b| b.now).unwrap_or_default();
        let mut types: Vec<String> =
            self.board.as_ref().zip(ed.project.as_ref()).map(|(b, p)| b.settled.types_for(p)).unwrap_or_else(|| {
                crate::model::STORY_TYPES.iter().map(|t| t.to_string()).collect()
            });
        // As with a module below: the story's own type is never hidden.
        let kind = self.editor_kind(&ed);
        if !kind.is_empty() && !types.contains(&kind) {
            types.push(kind.clone());
        }
        let modules: Vec<String> =
            self.board.as_ref().zip(ed.project.as_ref()).map(|(b, p)| b.settled.modules_for(p)).unwrap_or_default();
        // A module the project dropped is still offered, so the story's own is never hidden.
        let mut modules = modules;
        let module = self.editor_module(&ed);
        if !module.is_empty() && !modules.contains(&module) {
            modules.push(module.clone());
        }
        let st_delete = story.clone();
        let session_alive = story.as_ref().is_some_and(|s| s.session_alive);
        let has_session = story.as_ref().is_some_and(|s| s.session_id.is_some());
        div()
            .id("editor").test_support()
            .capture_action(cx.listener(move |this, _: &MoveDown, _, cx| {
                let n = this.editor_hits(cx).len();
                if let Some(Side::Editor(ed)) = &mut this.side
                    && ed.picking
                {
                    if n > 0 {
                        ed.active = (ed.active + 1) % n;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .capture_action(cx.listener(move |this, _: &MoveUp, _, cx| {
                let n = this.editor_hits(cx).len();
                if let Some(Side::Editor(ed)) = &mut this.side
                    && ed.picking
                {
                    if n > 0 {
                        ed.active = (ed.active + n - 1) % n;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(Self::head(title, "editor-close", l, cx, |this, cx| this.shut_side(cx)))
            .child(label("Repository"))
            .child(
                div()
                    .id("editor-repo").test_support()
                    .rounded(px(8.))
                    .when(ed.bad, |d| d.border_1().border_color(l.alert))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(Side::Editor(ed)) = &mut this.side {
                            ed.picking = true;
                        }
                        cx.notify();
                    }))
                    .child(Input::new(&self.ed_repo).font_family(l.sans.clone()).text_size(l.t(15.)).disabled(has_session)),
            )
            .when(ed.picking && !has_session, |d| {
                d.child(
                    div()
                        .id("editor-repos").test_support()
                        .mt(px(4.))
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(l.line)
                        .bg(l.paper)
                        .shadow_md()
                        .p(px(5.))
                        .children(if hits.is_empty() {
                            vec![div().px(px(12.)).py(px(9.)).text_color(l.muted).child("no repository with that name").into_any_element()]
                        } else {
                            hits.iter()
                                .enumerate()
                                .map(|(i, p)| {
                                    let path = p.path.clone();
                                    let on = Some(&p.path) == ed.project.as_ref();
                                    div()
                                        .id(("editor-repo-row", i)).test_support()
                                        .flex()
                                        .items_center()
                                        .gap(px(9.))
                                        .px(px(12.))
                                        .py(px(8.))
                                        .rounded(px(7.))
                                        .cursor_pointer()
                                        .when(on, |d| d.bg(l.hover))
                                        .when(i == ed.active, |d| d.bg(l.line))
                                        .hover(|d| d.bg(l.hover))
                                        .child(div().font_weight(FontWeight::MEDIUM).child(p.name.clone()))
                                        .when(p.last_used > 0, |d| {
                                            d.child(div().ml_auto().text_size(l.t(12.5)).text_color(l.muted).child(logic::since(Some(p.last_used), now)))
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| this.choose_project(&path, window, cx)))
                                        .into_any_element()
                                })
                                .collect()
                        }),
                )
            })
            .child(
                div()
                    .mt(px(18.))
                    .mb(px(6.))
                    .flex()
                    .gap(px(4.))
                    .text_size(l.t(13.5))
                    .text_color(l.muted)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Title"))
                    .child("(this is also the session name)"),
            )
            .child(
                div()
                    .rounded(px(8.))
                    .when(ed.title_missing, |d| d.border_1().border_color(l.alert))
                    .child(Input::new(&self.ed_title).font_family(l.sans.clone()).text_size(l.t(15.))),
            )
            .when(ed.title_missing, |d| {
                d.child(div().id("editor-title-missing").test_support().mt(px(5.)).text_size(l.t(13.5)).text_color(l.alert).child("Write a title first"))
            })
            .when(story.is_some(), |d| {
                d.child(label("Notes"))
                    .child(Textarea::new(&self.ed_notes).font_family(l.sans.clone()).text_size(l.t(15.)))
                    .child(div().mt(px(5.)).text_size(l.t(13.)).text_color(l.muted).child(
                        "they sit on the post-it for you to read — they are never sent to Claude Code",
                    ))
            })
            .when(backlog, |d| {
                d.child(label("Epic")).child(Input::new(&self.ed_epic).font_family(l.sans.clone()).text_size(l.t(15.))).when(!epics.is_empty(), |d| {
                    d.child(div().mt(px(6.)).flex().flex_wrap().gap(px(6.)).children(epics.iter().enumerate().map(|(i, e)| {
                        let (bg, fg, _, _) = l.epic(logic::epic_hue(&e.key));
                        let title = e.title.clone();
                        div()
                            .id(("editor-epic", i)).test_support()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded_full()
                            .bg(bg)
                            .text_color(fg)
                            .text_size(l.t(12.5))
                            .font_weight(FontWeight::BOLD)
                            .cursor_pointer()
                            .child(format!("{} {}", e.key, e.title))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let t = title.clone();
                                this.ed_epic.update(cx, |s, cx| s.set_value(t, window, cx));
                                cx.notify();
                            }))
                    })))
                })
            })
            .when(backlog, |d| {
                let chip = |group: &'static str, i: usize, text: String, on: bool| {
                    div()
                        .id((group, i)).test_support()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .when(group == "editor-type", |d| d.child(glyph(Glyph::of_type(&text), px(13.), if on { l.bg } else { l.ink })))
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(if on { l.ink } else { l.line })
                        .when(on, |d| d.bg(l.ink).text_color(l.bg))
                        .text_size(l.t(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .child(text)
                };
                d.child(label("Type")).child(div().flex().flex_wrap().gap(px(6.)).children(types.iter().enumerate().map(|(i, t)| {
                    let t = t.clone();
                    let on = kind == t;
                    chip("editor-type", i, t.clone(), on).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Side::Editor(ed)) = &mut this.side {
                            ed.kind = if ed.kind == t { String::new() } else { t.clone() };
                        }
                        cx.notify();
                    }))
                })))
                .when(!modules.is_empty(), |d| {
                    d.child(label("Module")).child(div().flex().flex_wrap().gap(px(6.)).children(modules.iter().enumerate().map(|(i, m)| {
                        let m = m.clone();
                        let on = module == m;
                        chip("editor-module", i, m.clone(), on).on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Side::Editor(ed)) = &mut this.side {
                                ed.module = if ed.module == m { String::new() } else { m.clone() };
                            }
                            cx.notify();
                        }))
                    })))
                })
            })
            .child(
                div()
                    .mt(px(22.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when_some(st_delete, |d, s| {
                        d.child(
                            button("editor-delete", "Delete", l)
                                .text_color(l.alert)
                                .on_click(cx.listener(move |this, _, _, cx| this.remove(&s, true, cx))),
                        )
                    })
                    .child(div().flex_1())
                    .when(story.is_some() || !backlog, |d| {
                        d.child(button("editor-save", "Save", l).on_click(cx.listener(|this, _, window, cx| this.save(None, window, cx))))
                    })
                    .when(story.is_none() && backlog, |d| {
                        d.child(button("editor-discuss", "Discuss", l).on_click(cx.listener(|this, _, window, cx| this.save(Some("discuss"), window, cx))))
                    })
                    .when(!session_alive, |d| {
                        d.child(
                            primary("editor-start", format!("{} {}", if has_session { "Resume" } else { "Quick Start" }, if cfg!(target_os = "macos") { "⌘↵" } else { "Ctrl+Enter" }), l)
                                .on_click(cx.listener(|this, _, window, cx| this.save(Some("start"), window, cx))),
                        )
                    }),
            )
    }

    /// An epic's state, or the colour and the word of a story's note (`story` is its id).
    fn live_line(&self, story: Option<i64>, state: &str, round: Option<crate::model::Round>, session: Option<crate::model::Session>, l: &Look) -> Div {
        let (state, round, session) = match &self.live {
            Some(live) => (live.state.clone(), live.round.clone(), live.session.clone().or(session)),
            None => (state.to_string(), round, session),
        };
        div()
            .mt(px(10.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(9.))
            .text_size(l.t(14.))
            .when_some(round, |d, r| {
                let of = r.estimated_total.filter(|t| *t > 0).map(|t| format!(" of about {t}")).unwrap_or_default();
                d.child(div().font_weight(FontWeight::BOLD).child(format!("Round {}{of}", r.n)))
            })
            .child(match story {
                Some(id) => story_pill(self.status_of(id, &state), l),
                None => state_pill(&state, l).into_any_element(),
            })
            .when_some(session.filter(|s| story.is_none() && !s.status.is_empty()), |d, s| {
                d.child(
                    div()
                        .px(px(9.))
                        .py(px(1.))
                        .rounded_full()
                        .bg(l.status(&s.status))
                        .text_color(l.note_ink)
                        .font_family(l.mono())
                        .text_size(l.t(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{}{}", s.status, if s.alive { "" } else { " · ended" })),
                )
            })
    }

    /// The status a story's note shows; from its state, for one the board does not have.
    pub(crate) fn status_of(&self, id: i64, state: &str) -> &'static str {
        self.board.as_ref().and_then(|b| b.story(id)).map_or_else(|| logic::status_of_state(state), |s| s.shown())
    }

    fn rounds(&self, rounds: &[Said], dashed: bool, l: &Look, id: &str) -> Vec<AnyElement> {
        rounds
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let of = r.estimated_total.filter(|t| *t > 0).map(|t| format!(" of about {t}")).unwrap_or_default();
                let qa = |mark: &'static str, text: String, key: String| {
                    div()
                        .flex()
                        .gap(px(10.))
                        .text_size(l.t(15.))
                        .child(div().flex_none().w(px(18.)).font_family(l.mono()).font_weight(FontWeight::BOLD).text_size(l.t(13.)).text_color(l.muted).child(mark))
                        .child(div().flex_1().min_w_0().child(TextView::markdown(SharedString::from(key), text)))
                };
                div()
                    .mb(px(16.))
                    .pl(px(15.))
                    .border_l_2()
                    .border_color(l.line)
                    .when(dashed, |d| d.border_dashed())
                    .child(
                        div()
                            .mb(px(6.))
                            .flex()
                            .items_baseline()
                            .gap(px(10.))
                            .text_size(l.t(13.))
                            .font_weight(FontWeight::BOLD)
                            .child(format!("Round {}{of}", r.n))
                            .child(div().font_weight(FontWeight::NORMAL).text_size(l.t(12.)).text_color(l.muted).child(when(r.at))),
                    )
                    .child(qa("Q", r.question.clone(), format!("{id}-q-{i}")))
                    .child(if r.answer.is_empty() {
                        div().mt(px(4.)).pl(px(28.)).italic().text_color(l.muted).child("Asked. Nothing answered yet.").into_any_element()
                    } else {
                        qa("A", r.answer.clone(), format!("{id}-a-{i}")).into_any_element()
                    })
                    .into_any_element()
            })
            .collect()
    }

    fn decisions(&self, list: &[Decision], broken: &[i64], epic_key: Option<&str>, l: &Look) -> impl IntoElement {
        div().children(list.iter().map(|d| {
            let mut bits = Vec::new();
            if d.owner == "epic"
                && let Some(k) = epic_key
            {
                bits.push(format!("inherited from {k}"));
            }
            if !d.source.is_empty() && d.source != "discussion" {
                bits.push(d.source.clone());
            }
            if d.superseded {
                bits.push("superseded".into());
            }
            let bad = broken.contains(&d.id);
            let up = d.owner == "epic" && epic_key.is_some();
            div()
                .flex()
                .gap(px(8.))
                .py(px(8.))
                .pl(px(8.))
                .border_t_1()
                .border_color(l.line)
                .text_size(l.t(15.))
                .when(bad, |x| x.bg(if l.dark { hsla(0., 0.4, 0.18, 1.) } else { rgb(0xfff5f4).into() }).border_l_4().border_color(l.alert))
                .child(
                    div()
                        .flex_none()
                        .w(px(84.))
                        .font_family(l.mono())
                        .font_weight(FontWeight::BOLD)
                        .text_size(l.t(13.))
                        .text_color(if bad { l.alert } else if up { l.muted } else { l.ink })
                        .child(d.label.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().when(d.superseded, |x| x.line_through().text_color(l.muted)).child(d.text.clone()))
                        .when(!bits.is_empty(), |x| x.child(div().text_size(l.t(12.5)).text_color(l.muted).child(bits.join(" · ")))),
                )
        }))
    }

    fn story_panel(&mut self, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(v) = self.story_view.clone() else {
            return div()
                .child(Self::head("", "panel-close", l, cx, |this, cx| this.shut_side(cx)))
                .child(div().text_color(l.muted).child("Reading the story…"))
                .into_any_element();
        };
        let s = &v.story;
        let mut where_ = vec![s.project_name.clone()];
        if let Some(k) = &s.epic_key {
            where_.push(format!("{k} · {}", s.epic_title.clone().unwrap_or_default()));
        }
        if let Some(p) = &v.parent_key {
            where_.push(format!("under {p}"));
        }
        let dep = |i: usize, d: &crate::model::Dep, kind: &'static str| {
            let id = d.id;
            let out = d.state != "Done";
            div()
                .id((kind, i)).test_support()
                .px(px(7.))
                .py(px(1.))
                .rounded_full()
                .border_1()
                .border_color(if out { hsla(0., 0.5, 0.8, 1.) } else { l.line })
                .bg(if out && !l.dark { rgb(0xfff4f3).into() } else { l.bg })
                .text_color(if out { l.alert } else { l.muted })
                .font_family(l.mono())
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(l.t(12.))
                .cursor_pointer()
                .tooltip(tip(format!("{} · {} · {}", d.key, d.title, d.state)))
                .child(d.key.clone())
                .on_click(cx.listener(move |this, _, _, cx| this.open_side_story(id, cx)))
        };
        let broken: Vec<i64> = v.violations.iter().map(|x| x.decision_id).collect();
        let latest = v.runs.first().cloned();
        let runs_table = |l: &Look| {
            div().mt(px(12.)).text_size(l.t(13.)).children(
                std::iter::once(("Run".to_string(), "When".to_string(), "Kept".to_string(), "Broken".to_string(), "N/A".to_string(), false)).chain(
                    v.runs.iter().map(|r| (r.run.to_string(), when(r.at), r.kept.to_string(), r.violated.to_string(), r.na.to_string(), r.violated > 0)),
                ).enumerate().map(|(i, (a, b, c, d, e, bad))| {
                    let head = i == 0;
                    let cell = |t: String, w: f32| div().w(px(w)).when(head, |x| x.text_size(l.t(11.)).font_weight(FontWeight::BOLD)).child(t);
                    div()
                        .flex()
                        .text_color(l.muted)
                        .child(cell(a, 44.).when(!head, |x| x.text_color(l.ink).font_weight(FontWeight::SEMIBOLD)))
                        .child(cell(b, 130.))
                        .child(cell(c, 50.))
                        .child(cell(d, 60.).when(bad, |x| x.text_color(l.alert).font_weight(FontWeight::BOLD)))
                        .child(cell(e, 50.))
                }),
            )
        };
        let counter = if v.violations.is_empty() {
            div()
                .mt(px(18.))
                .p(px(14.))
                .rounded(px(12.))
                .border_1()
                .border_color(l.line)
                .bg(l.bg)
                .child(div().mb(px(10.)).text_size(l.t(12.)).font_weight(FontWeight::BOLD).text_color(l.muted).child("COUNTER-CHECK"))
                .child(div().text_size(l.t(15.)).child(match &latest {
                    Some(r) => format!("Run {} held every decision: {} kept, {} not applicable, none broken.", r.run, r.kept, r.na),
                    None => "Nobody has counter-checked this story yet.".into(),
                }))
                .when(!v.runs.is_empty(), |d| d.child(runs_table(l)))
        } else {
            div()
                .mt(px(18.))
                .p(px(14.))
                .rounded(px(12.))
                .border_1()
                .border_color(if l.dark { hsla(0., 0.4, 0.4, 1.) } else { rgb(0xe7bcbc).into() })
                .border_l_4()
                .bg(if l.dark { hsla(0., 0.35, 0.15, 1.) } else { rgb(0xfff5f4).into() })
                .child(
                    div()
                        .mb(px(10.))
                        .text_size(l.t(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(l.alert)
                        .child(format!("{} BROKEN", logic::plural(v.violations.len() as i64, "decision").to_uppercase())),
                )
                .children(v.violations.iter().map(|x| {
                    div()
                        .flex()
                        .gap(px(10.))
                        .py(px(9.))
                        .border_t_1()
                        .border_color(hsla(0., 0.4, 0.85, if l.dark { 0.2 } else { 1. }))
                        .text_size(l.t(14.5))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_family(l.mono()).font_weight(FontWeight::BOLD).text_size(l.t(13.)).child(x.label.clone()))
                                .child(x.text.clone()),
                        )
                        .child(div().flex_none().w(px(70.)).text_color(l.alert).font_weight(FontWeight::BOLD).text_size(l.t(12.)).child("VIOLATED"))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(l.mono())
                                .text_size(l.t(13.))
                                .text_color(l.muted)
                                .child(if x.evidence.is_empty() { "no evidence was written".to_string() } else { x.evidence.clone() }),
                        )
                }))
                .child(div().mt(px(12.)).text_size(l.t(14.)).text_color(if l.dark { l.alert } else { rgb(0x7a3b3b).into() }).child(
                    "Put it right and run the counter-check again, or supersede the decision if it is the decision that was wrong. Until then this story cannot be marked Done.",
                ))
                .when(!v.runs.is_empty(), |d| d.child(runs_table(l)))
        };
        let passed = v.checks.iter().filter(|c| c.state == "pass").count();
        let epic_key = v.epic.as_ref().map(|e| e.key.clone()).unwrap_or("the epic".into());
        let inherited_open = self.inherited_open;
        div()
            .child(
                div()
                    .relative()
                    .pr(px(40.))
                    .pb(px(14.))
                    .border_b_1()
                    .border_color(l.line)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_baseline()
                            .gap(px(10.))
                            .child(div().font_family(l.mono()).font_weight(FontWeight::BOLD).text_size(l.t(17.)).child(s.key.clone()))
                            .child(div().text_size(l.t(22.)).font_weight(FontWeight::SEMIBOLD).child(s.title.clone()))
                            .when(s.starred, |d| d.child(glyph(Glyph::Flag, px(15.), l.warn))),
                    )
                    .child(div().mt(px(6.)).text_size(l.t(14.)).text_color(l.muted).child(where_.join("  ·  ")))
                    .when(!s.deps.is_empty() || !v.blocks.is_empty(), |d| {
                        d.child(
                            div()
                                .mt(px(8.))
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.))
                                .when(!s.deps.is_empty(), |d| {
                                    d.child(div().text_size(l.t(13.)).text_color(l.muted).child("waits on"))
                                        .children(s.deps.iter().enumerate().map(|(i, x)| dep(i, x, "dep")))
                                })
                                .when(!v.blocks.is_empty(), |d| {
                                    d.child(div().text_size(l.t(13.)).text_color(l.muted).child("and is waited on by"))
                                        .children(v.blocks.iter().enumerate().map(|(i, x)| dep(i, x, "block")))
                                }),
                        )
                    })
                    .child(self.live_line(Some(s.id), &s.state, v.rounds.last().map(|r| crate::model::Round { n: r.n, estimated_total: r.estimated_total }), v.session.clone(), l))
                    .child(
                        div()
                            .id("panel-close").test_support()
                            .absolute()
                            .top(px(-4.))
                            .right(px(-6.))
                            .size(px(30.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|d| d.bg(l.bg))
                            .child(glyph(Glyph::Close, px(17.), l.muted))
                            .on_click(cx.listener(|this, _, _, cx| this.shut_side(cx))),
                    ),
            )
            .child(counter)
            .when(!v.tickets.is_empty(), |d| d.child(self.tickets_of_story(&v.tickets, l, cx)))
            .when(!v.body.is_empty(), |d| d.child(h3("WHY", l)).child(TextView::markdown("story-why", v.body.clone())))
            .when(!v.rounds.is_empty() || !v.epic_rounds.is_empty(), |d| {
                d.child(h3("DISCUSSION", l))
                    .when(!v.epic_rounds.is_empty(), |d| {
                        d.child(
                            div()
                                .id("inherited").test_support()
                                .mb(px(12.))
                                .text_size(l.t(13.5))
                                .text_color(l.muted)
                                .cursor_pointer()
                                .child(format!(
                                    "{} {} on {}, before this story existed",
                                    if inherited_open { "▾" } else { "▸" },
                                    logic::plural(v.epic_rounds.len() as i64, "round"),
                                    epic_key
                                ))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inherited_open = !this.inherited_open;
                                    cx.notify();
                                })),
                        )
                        .when(inherited_open, |d| d.children(self.rounds(&v.epic_rounds, true, l, "inherited")))
                    })
                    .children(self.rounds(&v.rounds, false, l, "round"))
                    .when(v.rounds.is_empty(), |d| d.child(div().text_color(l.muted).child("This story has not been discussed.")))
            })
            .when(!v.decisions.is_empty(), |d| {
                d.child(h3("DECISIONS", l)).child(self.decisions(&v.decisions, &broken, Some(&epic_key), l))
            })
            .when(!v.plan.is_empty(), |d| d.child(h3("PLAN", l)).child(TextView::markdown("story-plan", v.plan.clone())))
            .when(!v.checks.is_empty(), |d| {
                d.child(h3(format!("CHECKLIST   {passed}/{}", v.checks.len()), l)).children(v.checks.iter().enumerate().map(|(i, c)| {
                    let (id, pass) = (c.id, c.state == "pass");
                    let (mark, bg, fg) = match c.state.as_str() {
                        "pass" => ("✓", l.calm, rgb(0xffffff).into()),
                        "fail" => ("✗", l.alert, rgb(0xffffff).into()),
                        "skip" => ("–", l.paper, l.muted),
                        _ => ("", l.paper, l.muted),
                    };
                    div()
                        .flex()
                        .gap(px(8.))
                        .py(px(6.))
                        .border_t_1()
                        .border_color(l.line)
                        .text_size(l.t(15.))
                        .child(
                            div()
                                .id(("tick", i)).test_support()
                                .flex_none()
                                .size(px(19.))
                                .rounded(px(5.))
                                .border_1()
                                .border_color(if c.state == "todo" || c.state == "skip" { l.line } else { bg })
                                .bg(bg)
                                .text_color(fg)
                                .text_size(l.t(13.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .tooltip(tip(if pass { "Passed — click to put it back" } else { "Click when you have seen it work" }))
                                .child(mark)
                                .on_click(cx.listener(move |this, _, _, cx| this.tick_check(id, !pass, cx))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().when(pass, |d| d.text_color(l.muted)).child(c.text.clone()))
                                .when(!c.evidence.is_empty(), |d| {
                                    d.child(div().font_family(l.mono()).text_size(l.t(13.)).text_color(l.muted).child(c.evidence.clone()))
                                }),
                        )
                        .child(div().flex_none().text_size(l.t(11.5)).text_color(l.muted).child(c.by.to_uppercase()))
                }))
            })
            .when(!v.uat.is_empty(), |d| {
                d.child(h3("UAT", l)).child(div().id("story-uat").test_support().text_size(l.t(15.)).child(v.uat.clone())).child(
                    div().text_size(l.t(13.)).text_color(l.muted).child("It opens from the story's session: Story, in the side panel."),
                )
            })
            .when(!v.log.is_empty() || !v.sessions.is_empty(), |d| {
                d.child(h3("LOG", l))
                    .children(v.log.iter().enumerate().map(|(i, (at, sid, text))| {
                        div()
                            .py(px(8.))
                            .border_t_1()
                            .border_color(l.line)
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .text_size(l.t(13.))
                                    .text_color(l.muted)
                                    .child(when(*at))
                                    .when_some(sid.clone(), |d, s| d.child(div().font_family(l.mono()).child(s.chars().take(8).collect::<String>()))),
                            )
                            .child(div().mt(px(4.)).child(TextView::markdown(SharedString::from(format!("log-{i}")), text.clone())))
                    }))
                    .when(v.log.is_empty(), |d| d.child(div().text_color(l.muted).child("Nothing has been written down yet.")))
                    .when(!v.sessions.is_empty(), |d| {
                        let said: Vec<String> = v
                            .sessions
                            .iter()
                            .map(|(sid, start, end)| {
                                format!(
                                    "{} · {}{}",
                                    sid.clone().unwrap_or("—".into()).chars().take(8).collect::<String>(),
                                    day(*start),
                                    end.map(|e| format!(" → {}", day(e))).unwrap_or(" · still open".into())
                                )
                            })
                            .collect();
                        d.child(div().mt(px(12.)).font_family(l.mono()).text_size(l.t(12.5)).text_color(l.muted).child(said.join("  ·  ")))
                    })
            })
            .into_any_element()
    }

    fn epic_panel(&mut self, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(v) = self.epic_view.clone() else {
            return div()
                .child(Self::head("", "panel-close", l, cx, |this, cx| this.shut_side(cx)))
                .child(div().text_color(l.muted).child("Reading the epic…"))
                .into_any_element();
        };
        let e = v.epic.clone();
        let (done, total) = e.done_total();
        let pct = if total > 0 { done as f32 / total as f32 } else { 0.0 };
        let run = e.clone();
        let tops: Vec<_> = v.stories.iter().filter(|s| s.4).cloned().collect();
        div()
            .child(
                div()
                    .relative()
                    .pr(px(40.))
                    .pb(px(14.))
                    .border_b_1()
                    .border_color(l.line)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_baseline()
                            .gap(px(10.))
                            .child(div().font_family(l.mono()).font_weight(FontWeight::BOLD).text_size(l.t(17.)).child(e.key.clone()))
                            .child(div().text_size(l.t(22.)).font_weight(FontWeight::SEMIBOLD).child(e.title.clone())),
                    )
                    .child(div().mt(px(6.)).text_size(l.t(14.)).text_color(l.muted).child(format!("{}  ·  {done} of {total} done", e.project_name)))
                    .child(self.live_line(None, &e.state, e.round.clone(), None, l))
                    .child(
                        div()
                            .id("panel-close").test_support()
                            .absolute()
                            .top(px(-4.))
                            .right(px(-6.))
                            .size(px(30.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|d| d.bg(l.bg))
                            .child(glyph(Glyph::Close, px(17.), l.muted))
                            .on_click(cx.listener(|this, _, _, cx| this.shut_side(cx))),
                    ),
            )
            .child(div().mt(px(14.)).h(px(4.)).rounded(px(2.)).bg(l.bg).overflow_hidden().child(div().h_full().w(relative(pct)).bg(l.calm)))
            .child(h3("THE WHOLE THING AT ONCE", l))
            .child(div().text_size(l.t(14.)).text_color(l.muted).child(format!(
                "A session on /k0-ultrawork {}: a conductor that opens a window for every story, drives each from plan to merge in the order the arrows allow, and tests and counter-checks each one before it is called done.",
                e.key
            )))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(button("epic-ultrawork", "Ultrawork", l).mt(px(10.)).w(px(110.)).on_click(cx.listener(move |this, _, _, cx| {
                        this.epic_command(&run, "k0-ultrawork", cx);
                    })))
                    .when(!self.is_roadmap(), |d| {
                        let repo = e.project_path.clone();
                        // Where this epic sits among the others of its repository.
                        d.child(button("epic-roadmap", "Roadmap", l).mt(px(10.)).w(px(110.)).on_click(cx.listener(move |this, _, _, cx| {
                            this.show_roadmap(&repo, cx);
                        })))
                    }),
            )
            .when(!e.body.is_empty(), |d| d.child(h3("WHY", l)).child(TextView::markdown("epic-why", e.body.clone())))
            .child(h3("DISCUSSION", l))
            .children(self.rounds(&v.rounds, false, l, "epic-round"))
            .when(v.rounds.is_empty(), |d| d.child(div().text_color(l.muted).child("This epic has not been discussed yet.")))
            .when(!v.decisions.is_empty(), |d| {
                d.child(h3("DECISIONS", l)).child(self.decisions(&v.decisions, &[], None, l)).child(
                    div().mt(px(10.)).text_size(l.t(14.)).text_color(l.muted).child(
                        "Every story under this epic is held to these, and counter-checked against them one by one. Supersede one here and it changes for all of them at once.",
                    ),
                )
            })
            .child(h3(format!("STORIES   {done}/{total}"), l))
            .when(tops.is_empty(), |d| d.child(div().text_color(l.muted).child("Nothing under it yet.")))
            .children(tops.into_iter().enumerate().map(|(i, (id, key, title, state, _))| {
                div()
                    .id(("epic-story", i)).test_support()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .py(px(3.))
                    .cursor_pointer()
                    .child(div().flex_none().font_family(l.mono()).font_weight(FontWeight::SEMIBOLD).text_size(l.t(13.)).child(key))
                    .child(div().flex_1().min_w_0().truncate().text_size(l.t(15.)).hover(|d| d.underline()).child(title))
                    .child(story_pill(self.status_of(id, &state), l))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_side_story(id, cx)))
            }))
            .into_any_element()
    }
}

fn kbd(key: &'static str, what: &'static str, l: &Look) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(
            div()
                .px(px(5.))
                .py(px(2.))
                .rounded(px(4.))
                .border_1()
                .border_color(l.line)
                .bg(l.paper)
                .text_color(l.ink)
                .font_family(l.mono())
                .text_size(l.t(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child(key),
        )
        .child(what)
}

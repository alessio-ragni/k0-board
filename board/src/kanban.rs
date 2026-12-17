//! The board as it has always been: a column per repository, the notes in order of attention,
//! `Old` and `Others` on the right, the arrows over the notes, and a view that slides and zooms
//! under a fixed window with no scrollbars.

use std::collections::HashSet;
use std::path::PathBuf;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;


use crate::chrome::tip;
use crate::glyph::{Glyph, glyph};
use crate::look::{Look, u};
use crate::model::{Column, Git, Server, Story};
use crate::scaled::scaled;
use crate::{BoardEvent, BoardView, Drag, logic};

pub(crate) fn record(geo: std::rc::Rc<std::cell::RefCell<crate::Geo>>, what: impl Fn(&mut crate::Geo, Bounds<Pixels>) + 'static) -> impl IntoElement {
    canvas(move |b, _, _| what(&mut geo.borrow_mut(), b), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

impl BoardView {
    pub(crate) fn render_kanban(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = Look::of(cx);
        self.edge_step(window);
        let z = self.prefs.view.2;
        let base = if self.driving() { 22.0 } else { 17.0 };
        self.clamp();
        let (x, y) = (self.prefs.view.0, self.prefs.view.1);
        let content = self.board_content(&l, window, cx);
        let empty = content.1.clone();
        let geo = self.geo.clone();
        let geo2 = self.geo.clone();
        let geo3 = self.geo.clone();
        let edges = {
            let g = self.geo.borrow();
            match (g.viewport, g.content) {
                (Some(vp), Some(c)) => {
                    let k = z / g.drawn_z.max(0.01);
                    let (mx, my) = (f32::from(c.size.width) * k - f32::from(vp.size.width), f32::from(c.size.height) * k - f32::from(vp.size.height));
                    (x > 1.0, x < mx - 1.0, y > 1.0, y < my - 1.0)
                }
                _ => (false, false, false, false),
            }
        };

        let shadow = hsla(0., 0., 0., if l.dark { 0.35 } else { 0.09 });
        let clear = hsla(0., 0., 0., 0.);
        // What to draw is decided now; where, once this frame has put the notes in their places.
        let edges_now = self.edges();
        let shown_id = self.arrow_pinned.or(self.arrow_hover);
        let draft = self.drag.clone().filter(|d| d.live);
        let draft_drop = draft.as_ref().and_then(|d| self.drop_under(d.at, d.from));
        let geo_paint = self.geo.clone();
        let ink = l.ink;
        let this = cx.weak_entity();
        let dragging = self.drag.is_some();
        div()
            .id("viewport").test_support()
            .key_context("K0BoardCanvas")
            .relative()
            .size_full()
            .overflow_hidden()
            .on_scroll(cx.listener(|this, e: &ScrollEvent, window, cx| {
                let d = e.delta.pixel_delta(px(16.));
                if e.modifiers.control {
                    let Some(vp) = this.geo.borrow().viewport else { return };
                    let k = (f32::from(d.y) / 240.0).exp();
                    let (sx, sy) = (f32::from(e.position.x - vp.origin.x), f32::from(e.position.y - vp.origin.y));
                    let z = this.prefs.view.2 * k;
                    this.zoom_to(z, sx, sy, cx);
                } else {
                    this.pan(-f32::from(d.x), -f32::from(d.y), cx);
                }
                let _ = window;
            }))
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| {
                let Some(vp) = this.geo.borrow().viewport else { return };
                let (sx, sy) = (f32::from(e.position.x - vp.origin.x), f32::from(e.position.y - vp.origin.y));
                let z = this.prefs.view.2 * (1.0 + e.delta);
                this.zoom_to(z, sx, sy, cx);
            }))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| {
                this.pointer = Some(e.position);
                this.button_down = e.pressed_button.is_some();
                if this.arrow_hover.is_some() && this.arrow_at(e.position).is_some() {
                    this.show_arrows(this.arrow_hover.unwrap_or_default(), cx);
                }
                let _ = window;
                // Near an edge the board starts sliding: the next frame takes it from there.
                if let Some(vp) = this.geo.borrow().viewport {
                    let (x, y) = (f32::from(e.position.x - vp.origin.x), f32::from(e.position.y - vp.origin.y));
                    let (w, h) = (f32::from(vp.size.width), f32::from(vp.size.height));
                    if x < 96. || y < 96. || w - x < 96. || h - y < 96. {
                        cx.notify();
                    }
                }
            }))
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                if !*on {
                    this.pointer = None;
                    cx.notify();
                }
            }))
            .capture_any_mouse_down(cx.listener(|this, e: &MouseDownEvent, _, cx| {
                this.button_down = true;
                if let Some(edge) = this.arrow_at(e.position) {
                    this.arrow_menu = Some((edge.from, edge.to, e.position));
                    cx.stop_propagation();
                    cx.notify();
                } else if this.arrow_menu.is_some() {
                    this.arrow_menu = None;
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.button_down = false;
                // A click anywhere else lets the pinned arrows go.
                if this.drag.is_none() && this.arrow_pinned.is_some() && this.arrow_menu.is_none() {
                    this.arrow_pinned = None;
                    cx.notify();
                }
            }))
            .child(record(geo, move |g, b| {
                // The first thing laid out in a frame: what the last one recorded goes.
                g.notes.clear();
                g.repos.clear();
                g.viewport = Some(b);
                g.drawn_z = z;
            }))
            .child(
                div()
                    .absolute()
                    .left(px(-x))
                    .top(px(-y))
                    .child(scaled(px(base * z * l.scale), div().relative().child(content.0).child(record(geo2, |g, b| g.content = Some(b))))),
            )
            .when_some(empty, |d, said| {
                d.child(div().absolute().inset_0().flex().items_center().justify_center().text_color(l.muted).child(said))
            })
            .child(
                canvas(|_, _, _| {}, move |_, _, window, _| {
                    let g = geo_paint.borrow();
                    if let Some(shown) = shown_id {
                        let ids = logic::chain(shown, &edges_now);
                        for e in edges_now.iter().filter(|e| ids.contains(&e.from) && ids.contains(&e.to)) {
                            if let (Some(a), Some(b)) = (g.notes.get(&e.from), g.notes.get(&e.to)) {
                                let c = logic::route(crate::rect(a), crate::rect(b));
                                paint_arrow(&c, if e.faded { ink.opacity(0.28) } else { ink }, false, z, window);
                            }
                        }
                    }
                    if let Some(d) = &draft
                        && let Some(from) = g.notes.get(&d.from)
                    {
                        let target = match &draft_drop {
                            Some(logic::Drop::Link(to)) => g.notes.get(to).map(crate::rect),
                            Some(logic::Drop::New(p)) => g.repos.iter().find(|(r, _)| r == p).map(|(_, b)| crate::rect(b)),
                            None => None,
                        };
                        let to = target.unwrap_or(logic::Rect { x: f32::from(d.at.x), y: f32::from(d.at.y), w: 0.0, h: 0.0 });
                        paint_arrow(&logic::route(crate::rect(from), to), ink, true, z, window);
                    }
                })
                .absolute()
                .size_full(),
            )
            .when(dragging, |d| {
                // The pointer is followed wherever it goes while an arrow is in the air.
                d.child(
                    canvas(|_, _, _| {}, move |_, _, window, _| {
                        let t = this.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            let _ = t.update(cx, |this, cx| {
                                this.pointer = Some(e.position);
                                if let Some(d) = &mut this.drag {
                                    d.at = e.position;
                                    let (dx, dy) = (f32::from(d.at.x - d.start.x), f32::from(d.at.y - d.start.y));
                                    if !d.live && (dx * dx + dy * dy).sqrt() > 4.0 {
                                        d.live = true;
                                        this.arrow_pinned = None;
                                        this.arrow_hover = None;
                                        this.opened.clear();
                                    }
                                }
                                let _ = &window;
                                cx.notify();
                            });
                        });
                        let t = this.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            let _ = t.update(cx, |this, cx| {
                                this.button_down = false;
                                this.let_go(window, cx);
                            });
                        });
                    })
                    .absolute()
                    .size_full(),
                )
            })
            .child(div().absolute().top_0().bottom_0().left_0().w(px(38.)).when(edges.0, |d| d.bg(linear_gradient(90., linear_color_stop(shadow, 0.), linear_color_stop(clear, 1.)))))
            .child(div().absolute().top_0().bottom_0().right_0().w(px(38.)).when(edges.1, |d| d.bg(linear_gradient(270., linear_color_stop(shadow, 0.), linear_color_stop(clear, 1.)))))
            .child(div().absolute().left_0().right_0().top_0().h(px(38.)).when(edges.2, |d| d.bg(linear_gradient(180., linear_color_stop(shadow, 0.), linear_color_stop(clear, 1.)))))
            .child(div().absolute().left_0().right_0().bottom_0().h(px(38.)).when(edges.3, |d| d.bg(linear_gradient(0., linear_color_stop(shadow, 0.), linear_color_stop(clear, 1.)))))
            .child(self.zoom_control(&l, geo3, cx))
    }

    fn zoom_control(&self, l: &Look, geo: std::rc::Rc<std::cell::RefCell<crate::Geo>>, cx: &mut Context<Self>) -> impl IntoElement {
        let b = |id: &'static str, g: Glyph, tooltip: &'static str| {
            div()
                .id(id).test_support()
                .size(px(30.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|d| d.bg(l.hover))
                .tooltip(tip(tooltip))
                .child(glyph(g, px(16.), l.ink))
        };
        div()
            .absolute()
            .right(px(16.))
            .bottom(px(16.))
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(4.))
            .rounded_full()
            .bg(l.paper)
            .border_1()
            .border_color(l.line)
            .shadow_md()
            .child(record(geo, |g, b| g.zoom_box = Some(b)))
            .child(b("z-out", Glyph::Minus, "Zoom out, ten per cent at a time").on_click(cx.listener(|this, _, _, cx| this.nudge(-1, cx))))
            .child(
                div()
                    .id("z-level").test_support()
                    .px(px(9.))
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|d| d.bg(l.hover))
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(l.muted)
                    .tooltip(tip("Back to 100%"))
                    .child(format!("{}%", (self.prefs.view.2 * 100.0).round() as i32))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let (w, h) = this.view_size_pub();
                        this.zoom_to(1.0, w / 2.0, h / 2.0, cx)
                    })),
            )
            .child(b("z-in", Glyph::Plus, "Zoom in, ten per cent at a time").on_click(cx.listener(|this, _, _, cx| this.nudge(1, cx))))
            .child(b("z-fit", Glyph::Fit, "Fit the whole board on screen").on_click(cx.listener(|this, _, _, cx| this.fit(cx))))
    }

    /// The columns, and what the middle of an empty board says.
    fn board_content(&mut self, l: &Look, _window: &mut Window, cx: &mut Context<Self>) -> (AnyElement, Option<String>) {
        let Some(b) = self.board.clone() else {
            let said = self.trouble.clone().unwrap_or("Reading the board…".into());
            return (div().into_any_element(), Some(said));
        };
        let lane = self.lane_epic();
        let only = if lane.is_some() { String::new() } else { self.prefs.repo.clone() };
        let (pool, visible) = self.pool();
        let mut columns: Vec<(Column, Vec<Story>)> = b
            .settled
            .columns
            .iter()
            .filter(|c| lane.as_ref().is_none_or(|e| e.project_path == c.path))
            .map(|c| {
                let mut s: Vec<Story> = visible.iter().filter(|s| s.project_path == c.path).cloned().collect();
                s.sort_by(logic::by_attention);
                (c.clone(), s)
            })
            .filter(|(_, s)| !s.is_empty())
            .collect();
        // Only in driving mode do the columns queue up by their most urgent note.
        if b.mode == "driving" {
            columns.sort_by(|a, b| logic::by_attention(&a.1[0], &b.1[0]));
        }
        let split = if lane.is_some() || !only.is_empty() {
            logic::Split { open: columns.iter().map(|c| c.0.path.clone()).collect(), old: vec![], alive: HashSet::new() }
        } else {
            let paths: Vec<String> = columns.iter().map(|c| c.0.path.clone()).collect();
            let s = logic::split(&paths, &pool, &self.prefs.folded, &self.held);
            let mut forget = false;
            for p in &s.open {
                self.held.insert(p.clone());
                forget |= self.prefs.folded.remove(p);
            }
            if forget {
                self.prefs.save();
            }
            s
        };
        let open: HashSet<&String> = split.open.iter().collect();
        let card_w = if b.mode == "driving" { rems(340. / 22.) } else { u(268.) };
        let mut row = div().flex().items_start().gap(u(24.)).pt(u(26.)).px(u(40.)).pb(u(46.));
        let shown: Vec<&(Column, Vec<Story>)> = columns.iter().filter(|(c, _)| open.contains(&c.path)).collect();
        for (col, stories) in &shown {
            row = row.child(self.column(col, stories, lane.is_some(), split.alive.contains(&col.path), card_w, l, &b, cx));
        }
        if lane.is_none() && only.is_empty() {
            let old: Vec<&Column> = columns.iter().filter(|(c, _)| !open.contains(&c.path)).map(|(c, _)| c).collect();
            if !old.is_empty() {
                row = row.child(self.old_column(old, &split.alive, card_w, l, cx));
            }
            let have: HashSet<&str> = columns.iter().map(|(c, _)| c.path.as_str()).collect();
            let mut others: Vec<_> = b.settled.projects.iter().filter(|p| !have.contains(p.path.as_str())).cloned().collect();
            others.sort_by_key(|p| p.name.to_lowercase());
            if !others.is_empty() {
                row = row.child(self.repos_column("Others", others.into_iter().map(|p| (p.path, p.name, p.git, false)).collect(), false, card_w, l, cx));
            }
        }
        let empty = shown.is_empty().then(|| {
            let away = pool.iter().filter(|s| s.parent_story_id.is_none()).count();
            match (&lane, only.is_empty()) {
                (Some(e), _) if away > 0 => {
                    let many = if away == 1 { "1 story, hidden".to_string() } else { format!("{away} stories, all hidden") };
                    format!("{} has {many} by the filters.", e.key)
                }
                (Some(e), _) => format!("Nothing in {} yet.", e.key),
                (None, false) => format!("Nothing in {} — or the filters have put it all away.", self.name_of(&only)),
                (None, true) => "The dashboard is empty. Add your first story.".into(),
            }
        });
        (row.into_any_element(), empty)
    }

    #[allow(clippy::too_many_arguments)]
    fn column(
        &mut self,
        col: &Column,
        stories: &[Story],
        in_lane: bool,
        live: bool,
        card_w: Rems,
        l: &Look,
        b: &crate::model::Board,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let path = col.path.clone();
        let name = col.name.clone();
        let backlog = b.settled.backlog;
        let epics_left = if backlog && !in_lane {
            b.settled.epics.iter().filter(|e| e.project_path == col.path && logic::epic_open(e)).count()
        } else {
            0
        };
        let knife_n = logic::closable(b.stories(), &col.path, self.meta).len();
        let url = col.server.as_ref().filter(|s| s.state == "up" && !s.url.is_empty()).map(|s| s.url.clone());
        let heading = l.heading;
        let geo = self.geo.clone();
        let zone_path = path.clone();
        let hover_target = self.drag.as_ref().filter(|d| d.live).and_then(|d| self.drop_under(d.at, d.from));
        let lit = matches!(&hover_target, Some(logic::Drop::New(p)) if *p == col.path);
        let small = |id: SharedString, g: Glyph, tooltip: String| {
            div()
                .id(id).test_support()
                .flex_none()
                .size(u(19.))
                .mr(u(2.))
                .rounded(u(5.))
                .flex()
                .items_center()
                .justify_center()
                .opacity(0.32)
                .cursor_pointer()
                .hover(|d| d.opacity(1.).bg(hsla(0., 0., 0., 0.07)))
                .tooltip(tip(tooltip))
                .child(glyph(g, u(15.), heading))
        };
        let (p1, p2, p3, p4, n1) = (path.clone(), path.clone(), path.clone(), path.clone(), name.clone());
        let away = if live {
            format!("Put {name} away — a session is running in it: it waits in Old, in red")
        } else {
            format!("Put {name} away")
        };
        let knife_title = {
            let what = if self.meta { "every terminal not working" } else { "the terminals at your turn" };
            if knife_n > 0 {
                format!("Close {what} in {name}: {knife_n}{}", if self.meta { "" } else { " — hold ⌘ to include questions and plans waiting" })
            } else {
                format!("Nothing to close in {name}{}", if self.meta { "" } else { " at your turn — hold ⌘ to count the rest" })
            }
        };
        let meta = self.meta;
        let header = div()
            .relative()
            .flex()
            .items_center()
            .mb(u(14.))
            .ml(u(4.))
            .rounded(u(6.))
            .when(lit, |d| d.border_2().border_color(l.ink))
            .child(record(geo, move |g, b| g.repos.push((zone_path.clone(), b))))
            .child(small(format!("add-{path}").into(), Glyph::Plus, format!("New story in {name}")).on_click(cx.listener(
                move |this, _, window, cx| this.open_editor(None, Some(p1.clone()), None, window, cx),
            )))
            .when(!in_lane, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("knife-{path}"))).test_support()
                        .flex_none()
                        .h(u(19.))
                        .pl(u(2.))
                        .pr(u(3.))
                        .mr(u(2.))
                        .rounded(u(5.))
                        .flex()
                        .items_center()
                        .gap(u(2.))
                        .opacity(if knife_n == 0 { 0.12 } else if meta { 0.85 } else { 0.55 })
                        .when(knife_n > 0, |d| d.cursor_pointer().hover(|d| d.opacity(1.).bg(hsla(0., 0., 0., 0.07))))
                        .tooltip(tip(knife_title))
                        .child(glyph(Glyph::Knife, u(17.), if meta && knife_n > 0 { l.alert } else { heading }))
                        .when(knife_n > 0, |d| {
                            d.child(
                                div()
                                    .text_size(u(12.2))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if meta { l.alert } else { heading })
                                    .child(knife_n.to_string()),
                            )
                        })
                        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                            let all = e.modifiers().platform || this.meta;
                            this.knife(&p2, &n1, all, cx)
                        })),
                )
                .child(small(format!("fold-{path}").into(), Glyph::Fold, away).on_click(cx.listener(move |this, _, _, cx| this.put_away(&p3, cx))))
            })
            .child({
                // The whole name, always: one too long for the column goes on a second line.
                let n = div()
                    .id(SharedString::from(format!("name-{path}"))).test_support()
                    .min_w_0()
                    .text_size(u(crate::look::COLUMN_NAME))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(heading)
                    .child(name.clone());
                let n = match url {
                    Some(url) => n
                        .border_b_1()
                        .border_dashed()
                        .border_color(l.calm)
                        .cursor_pointer()
                        .tooltip(tip(url.clone()))
                        .on_click(move |_, _, cx| cx.open_url(&url))
                        .into_any_element(),
                    None => n.into_any_element(),
                };
                div().flex_1().min_w_0().flex().child(n)
            })
            .when(epics_left > 0, |d| {
                let n2 = name.clone();
                d.child(
                    div()
                        .id(SharedString::from(format!("epics-{path}"))).test_support()
                        .flex_none()
                        .ml(u(4.))
                        .px(u(6.))
                        .rounded_full()
                        .border_1()
                        .border_color(l.line)
                        .text_size(u(12.2))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(l.muted)
                        .cursor_pointer()
                        .hover(|d| d.bg(hsla(0., 0., 0., 0.07)).text_color(l.ink))
                        .tooltip(tip(format!("{epics_left} open {} in {name} — click to see them", if epics_left == 1 { "epic" } else { "epics" })))
                        .child(epics_left.to_string())
                        .on_click(cx.listener(move |this, _, window, cx| this.finder_for(Some((p4.clone(), n2.clone())), window, cx))),
                )
            })
            .child(div().ml(u(2.)).child(self.git_chip(col.git.as_ref(), PathBuf::from(&path), false, l, cx)))
            .when_some(col.server.clone(), |d, s| d.child(self.globe_mark(&s, &path, l, cx)));
        let column_path = path.clone();
        div()
            .id(SharedString::from(format!("column-{path}"))).test_support()
            .flex_none()
            .w(card_w)
            .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                let _ = &column_path;
                if !*on {
                    this.leave_column(cx);
                }
            }))
            .child(header)
            .children(stories.iter().map(|s| self.postit(s, &path, b, l, cx)))
    }

    fn globe_mark(&self, s: &Server, path: &str, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let state = if self.switching.contains(path) { "starting".to_string() } else { s.state.clone() };
        let title = logic::server_detail(s, &state);
        let color = match state.as_str() {
            "up" => l.calm,
            "failed" => l.alert,
            "starting" => l.muted,
            _ => hsla(0., 0., if l.dark { 1. } else { 0. }, 0.32),
        };
        let p = path.to_string();
        let can = s.can_run && state != "starting";
        let up = state == "up";
        div()
            .id(SharedString::from(format!("globe-{path}"))).test_support()
            .flex_none()
            .ml(u(3.))
            .size(u(19.))
            .rounded(u(5.))
            .flex()
            .items_center()
            .justify_center()
            .when(state == "starting", |d| d.opacity(0.5))
            .when(can, |d| d.cursor_pointer().hover(|d| d.bg(hsla(0., 0., 0., 0.07))))
            .tooltip(tip(title))
            .child(glyph(Glyph::Globe, u(14.), color))
            .when(can, |d| d.on_click(cx.listener(move |this, e: &ClickEvent, _, cx| this.globe(&p, up, e.click_count(), cx))))
    }

    /// The git mark, and the door to the files: a dot for changes, an arrow up for commits not
    /// pushed, or a tick; a lens without git. `count` says how many too: in the lists at the right,
    /// where nothing else tells one repository from another.
    pub(crate) fn git_chip(&self, g: Option<&Git>, folder: PathBuf, count: bool, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let (kind, n) = logic::git_kind(g);
        let (glyph_of, color) = match kind {
            logic::GitKind::Dirty => (Glyph::Dirty, l.alert),
            logic::GitKind::Push => (Glyph::Push, l.alert),
            logic::GitKind::Ok => (Glyph::Ok, l.calm),
            logic::GitKind::None => (Glyph::Files, hsla(0., 0., if l.dark { 1. } else { 0. }, 0.32)),
        };
        div()
            .id(SharedString::from(format!("git-{}", folder.display()))).test_support()
            .flex_none()
            .flex()
            .items_center()
            .gap(u(3.))
            .px(u(3.))
            .py(u(2.))
            .rounded(u(5.))
            .text_size(u(12.6))
            .font_weight(FontWeight::BOLD)
            .text_color(color)
            .cursor_pointer()
            .hover(|d| d.bg(hsla(0., 0., 0., 0.09)))
            .tooltip(tip(logic::git_detail(g)))
            .child(glyph(glyph_of, u(12.), color))
            .when_some(n.filter(|_| count), |d, n| d.child(n.to_string()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.emit(BoardEvent::OpenFiles { project: folder.clone() }, cx)
            }))
    }

    fn postit(&self, s: &Story, column: &str, b: &crate::model::Board, l: &Look, cx: &mut Context<Self>) -> AnyElement {
        let paper = l.on_paper();
        let l = &paper;
        let backlog = b.settled.backlog;
        let open = self.opened.contains(&s.id);
        let colour = l.status(s.shown());
        let ink = crate::look::ink_on(colour);
        let soft = if colour.l < 0.4 { ink.opacity(0.7) } else { l.note_soft };
        let dead = s.dead();
        let id = s.id;
        let group: SharedString = format!("note-{id}").into();
        let edges = self.edges();
        let (outs, ins) = logic::ties(id, &edges);
        let linked = self.arrow_pinned.or(self.arrow_hover).is_some_and(|shown| {
            let chain = logic::chain(shown, &edges);
            chain.len() > 1 && chain.contains(&id)
        });
        let target = self.drag.as_ref().filter(|d| d.live).map(|d| (d.from, self.drop_under(d.at, d.from)));
        let (lit, refused) = match &target {
            Some((from, Some(logic::Drop::Link(to)))) if *to == id => {
                let r = logic::hits_loop(*from, id, &edges);
                (!r, r)
            }
            _ => (false, false),
        };
        let flagged = backlog && s.starred;
        // A module its project no longer lists stays on the story, shown faded.
        let module_known = b.settled.modules_for(&s.project_path).contains(&s.module);
        let geo = self.geo.clone();
        let warn = l.warn;
        let keep = l.keep;
        let title = if s.alive() {
            "Double-click to bring its session up front"
        } else if s.done() {
            ""
        } else if s.session_id.is_some() {
            "Double-click to pick the conversation up where it was"
        } else {
            "Double-click to open a session on it"
        };
        let mark = |name: &str, right: f32, on: bool, color: Hsla| {
            div()
                .id(SharedString::from(format!("{name}-{id}"))).test_support()
                .absolute()
                .right(u(right))
                .bottom(u(6.))
                .h(u(24.))
                .min_w(u(24.))
                .px(u(3.))
                .flex()
                .items_center()
                .justify_center()
                .gap(u(1.))
                .rounded(u(6.))
                .text_color(if on { color } else { hsla(0., 0., 0., 0.35) })
                .when(!on, |d| d.opacity(0.).group_hover(group.clone(), |d| d.opacity(1.)))
                .hover(|d| d.bg(hsla(0., 0., 1., 0.72)))
                .cursor_pointer()
        };
        let story = s.clone();
        let (st1, st2, st3, st4) = (s.clone(), s.clone(), s.clone(), s.clone());
        let column_name = column.to_string();
        let since = logic::since(s.status_since, b.now);
        let since_title = format!("{} for {since}", logic::label(&s.status));
        let load = if self.prefs.load { s.load.clone() } else { None };
        let hot = b.machine.as_ref().is_some_and(|m| m.pressure != "ok") && b.heaviest() == Some(id);
        let epic_chip = backlog
            .then(|| s.epic_key.clone())
            .flatten()
            .filter(|k| self.prefs.lane.as_ref().is_none_or(|(lk, lp)| lk != k || *lp != s.project_path));
        let tie_icon = if !ins.is_empty() && !outs.is_empty() {
            Glyph::TieBoth
        } else if !ins.is_empty() {
            Glyph::TieIn
        } else {
            Glyph::Tie
        };
        let n_ties = outs.len() + ins.len();
        let tie_title = {
            let name = |id: &i64| b.story(*id).map(Story::named).unwrap_or("a story that is not on the board".into());
            let mut said = Vec::new();
            if !outs.is_empty() {
                said.push(format!("Waits on {}", outs.iter().map(name).collect::<Vec<_>>().join(", ")));
            }
            if !ins.is_empty() {
                said.push(format!("Waited on by {}", ins.iter().map(name).collect::<Vec<_>>().join(", ")));
            }
            let how = "Drag onto another note to draw an arrow: this one waits on that one";
            if n_ties > 0 {
                format!("{}. Click to keep the arrows showing, double-click to take them all away. {how}", said.join(" · "))
            } else {
                how.to_string()
            }
        };
        let waiting: Vec<_> = s.deps.iter().filter(|d| d.state != "Done").collect();
        let waits_title = format!(
            "Waiting on {}",
            waiting.iter().map(|d| format!("{} {} ({})", d.key, d.title, d.state)).collect::<Vec<_>>().join(" · ")
        );
        let shadow = if open || lit || linked { 14. } else { 8. };
        let k = self.prefs.view.2 * if self.driving() { 22. / 17. } else { 1. };
        div()
            .id(SharedString::from(format!("note-{id}"))).test_support()
            .group(group.clone())
            .relative()
            .mb(u(12.))
            .pt(u(9.))
            .px(u(12.))
            .pb(u(7.))
            .flex()
            .flex_col()
            .max_h(u(if self.driving() { 340. } else { 268. }))
            .overflow_hidden()
            .rounded(u(2.))
            .bg(colour)
            .text_color(ink)
            .when(s.status == "COMPLETED", |d| d.opacity(0.6))
            .shadow(vec![BoxShadow {
                color: l.shadow,
                offset: point(px(2. * k), px(3. * k)),
                blur_radius: px(shadow * k),
                spread_radius: px(0.),
                inset: false,
            }])
            .when(flagged, |d| d.border_2().border_color(warn))
            .when(s.keep_alive, |d| d.border_2().border_dashed().border_color(if flagged { warn } else { keep }))
            .when(lit || linked, |d| d.border_2().border_color(l.note_ink))
            .when(refused, |d| d.border_2().border_color(warn))
            .when(!title.is_empty(), |d| d.tooltip(tip(title)))
            .child(record(geo, move |g, b| {
                g.notes.insert(id, b);
            }))
            .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                this.hover_note(id, &column_name, *on, cx);
                if *on {
                    this.show_arrows(id, cx);
                } else {
                    this.hide_arrows_soon(cx);
                }
            }))
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                if e.click_count() == 2 && !story.done() {
                    this.go_to_work(&story, window, cx);
                }
            }))
            // The head: key, weight, age.
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(u(7.))
                    .min_h(u(16.))
                    .mb(u(3.))
                    .pr(u(26.))
                    .text_size(u(12.9))
                    .text_color(soft)
                    .when(backlog, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .font_family(l.mono())
                                .text_size(u(12.2))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if flagged { warn } else if colour.l < 0.4 { soft } else { hsla(0., 0., 0., 0.6) })
                                .child(s.key.clone()),
                        )
                    })
                    .when_some(load, |d, load| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("load-{id}"))).test_support()
                                .flex_none()
                                .text_size(u(12.2))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if hot { l.alert } else { hsla(0., 0., 0., 0.45) })
                                .tooltip(tip(logic::load_detail(&load)))
                                .child(logic::weight(load.rss)),
                        )
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("since-{id}"))).test_support()
                            .ml_auto()
                            .flex_none()
                            .whitespace_nowrap()
                            .tooltip(tip(since_title))
                            .child(since),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .pr(u(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(u(crate::look::NOTE_TITLE))
                    .text_color(if flagged { warn } else { ink })
                    .when(s.status == "COMPLETED", |d| d.line_through())
                    .child(s.title.clone()),
            )
            .when(open, |d| d.child(self.detail(s, epic_chip, l, cx)))
            // The foot: who closed the window, a close asked for, the conductor, what it waits on.
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .mt(u(4.))
                    .pr(u(84.))
                    .min_h(u(20.))
                    .text_size(u(12.9))
                    .text_color(soft)
                    .when(dead, |d| d.child(div().italic().child(if s.auto_closed { "closed automatically" } else { "session closed" })))
                    .when(s.close_asked && !s.done(), |d| {
                        let by = s.close_asked_by.clone().map(|b| format!(" (asked by {b})")).unwrap_or_default();
                        d.child(
                            div()
                                .id(SharedString::from(format!("closing-{id}"))).test_support()
                                .italic()
                                .opacity(0.8)
                                .tooltip(tip(format!("Closes by itself when its session has finished{by}. Done or Close here withdraws it.")))
                                .child("closes when finished"),
                        )
                    })
                    .when(backlog && matches!(s.opened_with.as_deref(), Some("k0-ultrawork" | "k0-ultracode")), |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("conductor-{id}"))).test_support()
                                .px(u(7.))
                                .py(u(1.))
                                .rounded_full()
                                .border_1()
                                .border_color(soft)
                                .text_size(u(11.6))
                                .font_weight(FontWeight::BOLD)
                                .tooltip(tip("Drives the sessions its arrows point to"))
                                .child("CONDUCTOR"),
                        )
                    })
                    .when(backlog && !s.kind.is_empty(), |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("type-{id}"))).test_support()
                                .px(u(6.))
                                .py(u(1.))
                                .rounded(u(4.))
                                .border_1()
                                .border_color(soft)
                                .text_size(u(11.6))
                                .tooltip(tip("Its type"))
                                .child(s.kind.clone()),
                        )
                    })
                    .when(backlog && !s.module.is_empty(), |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("module-{id}"))).test_support()
                                .px(u(6.))
                                .py(u(1.))
                                .rounded(u(4.))
                                .bg(hsla(0., 0., 0., 0.06))
                                .text_size(u(11.6))
                                .when(!module_known, |d| d.opacity(0.5))
                                .tooltip(tip(if module_known {
                                    "Its module"
                                } else {
                                    "Its module, which its project no longer lists"
                                }))
                                .child(s.module.clone()),
                        )
                    })
                    .when(backlog && !waiting.is_empty(), |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("waits-{id}"))).test_support()
                                .flex()
                                .items_center()
                                .gap(u(2.))
                                .text_color(l.alert)
                                .font_weight(FontWeight::BOLD)
                                .tooltip(tip(waits_title))
                                .child(glyph(Glyph::Dep, u(13.), l.alert))
                                .when(waiting.len() > 1, |d| d.child(waiting.len().to_string())),
                        )
                    }),
            )
            // The corner: the pencil, or the bin on a finished story.
            .child(
                div()
                    .id(SharedString::from(format!("corner-{id}"))).test_support()
                    .absolute()
                    .top(u(6.))
                    .right(u(6.))
                    .size(u(24.))
                    .rounded(u(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0., 0., 1., 0.72))
                    .border_1()
                    .border_color(hsla(0., 0., 0., 0.14))
                    .cursor_pointer()
                    .when(!self.driving(), |d| d.opacity(0.).group_hover(group.clone(), |d| d.opacity(1.)))
                    .tooltip(tip(if s.done() { "Delete" } else { "Edit" }))
                    .child(glyph(if s.done() { Glyph::Delete } else { Glyph::Edit }, u(14.), if s.done() { rgb(0xb91c1c).into() } else { hsla(0., 0., 0., 0.55) }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        if st1.done() {
                            this.remove(&st1, false, cx)
                        } else {
                            this.open_editor(Some(st1.clone()), None, None, window, cx)
                        }
                    })),
            )
            .when(backlog && !s.done(), |d| {
                d.child(
                    mark("tie", 58., n_ties > 0, ink)
                        .tooltip(tip(tie_title))
                        .child(glyph(tie_icon, u(16.), if n_ties > 0 { ink } else { hsla(0., 0., 0., 0.35) }))
                        .when(n_ties > 1, |d| d.child(div().font_family(l.mono()).text_size(u(11.6)).font_weight(FontWeight::SEMIBOLD).child(n_ties.to_string())))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.drag = Some(Drag { from: id, start: e.position, at: e.position, live: false });
                            cx.notify();
                        }))
                        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if e.click_count() == 2 {
                                this.clear_arrows(id, cx);
                            }
                        })),
                )
            })
            .child(
                mark("keep", if backlog { 32. } else { 6. }, s.keep_alive, keep)
                    .tooltip(tip(if s.keep_alive {
                        "Always active — k0 will not close this terminal for sitting idle. Click to take it off"
                    } else {
                        "Keep it always active: k0 will not close this terminal for sitting idle"
                    }))
                    .child(glyph(if s.keep_alive { Glyph::KeepOn } else { Glyph::Keep }, u(17.), if s.keep_alive { keep } else { hsla(0., 0., 0., 0.35) }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_keep(&st2, cx)
                    })),
            )
            .when(backlog, |d| {
                d.child(
                    mark("flag", 6., s.starred, warn)
                        .tooltip(tip(if s.starred {
                            "Flagged — click to take it off"
                        } else {
                            "Flag it: it stands out on the board, and comes first when k0 is asked what to do next"
                        }))
                        .child(glyph(Glyph::Flag, u(15.), if s.starred { warn } else { hsla(0., 0., 0., 0.35) }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.set_flag(&st3, cx)
                        })),
                )
            })
            .map(|d| {
                let _ = &st4;
                d
            })
            .into_any_element()
    }

    /// What comes out when the pointer stops on a note: its notes, its epic, the buttons.
    fn detail(&self, s: &Story, epic: Option<String>, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let backlog = self.backlog();
        let driving = self.driving();
        let id = s.id;
        let mut buttons: Vec<AnyElement> = Vec::new();
        let btn = |key: &'static str, label: String, link: bool, tooltip: Option<String>| {
            div()
                .id(SharedString::from(format!("{key}-{id}"))).test_support()
                .flex_none()
                .whitespace_nowrap()
                .px(if link { u(2.) } else { u(13.) })
                .py(u(6.))
                .rounded(u(8.))
                .text_size(u(14.3))
                .font_weight(if link { FontWeight::MEDIUM } else { FontWeight::SEMIBOLD })
                .cursor_pointer()
                .when(!link, |d| d.bg(hsla(0., 0., 1., 0.72)).border_1().border_color(hsla(0., 0., 0., 0.14)).hover(|d| d.bg(hsla(0., 0., 1., 0.95))))
                .when(link, |d| d.underline().opacity(0.55).hover(|d| d.opacity(1.)))
                .when_some(tooltip, |d, t| d.tooltip(tip(t)))
                .child(label)
        };
        let step = s.next_step.clone().filter(|st| st.action.is_some() || st.command.is_some());
        if s.done() {
            buttons.push(btn("reopen", "Reopen".into(), false, None).on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.set_completed(id, false, window, cx)
            })).into_any_element());
        } else if s.session_id.is_none() {
            let suggested = backlog && step.is_some();
            if let (true, Some(st)) = (suggested, &step) {
                let story = s.clone();
                buttons.push(btn("next", st.label.clone(), false, Some(st.why.clone())).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.next_step(&story, window, cx)
                })).into_any_element());
            } else {
                let story = s.clone();
                buttons.push(btn("quick", "Quick Start".into(), false, None).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.start_story(story.clone(), window, cx)
                })).into_any_element());
            }
            if suggested && step.as_ref().and_then(|s| s.command.as_deref()) == Some("k0-work") {
                let story = s.clone();
                buttons.push(
                    btn("ultrawork", "Ultrawork".into(), true, Some("hand it to a manager with agents under it".into()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.ultrawork(&story, window, cx)
                        }))
                        .into_any_element(),
                );
            }
            if backlog {
                buttons.push(btn("done", "Done".into(), false, Some("close this job".into())).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.set_completed(id, true, window, cx)
                })).into_any_element());
            }
            if suggested {
                let story = s.clone();
                buttons.push(
                    btn("quick", "Quick Start".into(), true, Some("open a session on it and type there yourself".into()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.start_story(story.clone(), window, cx)
                        }))
                        .into_any_element(),
                );
            }
        } else {
            let suggested = backlog && step.is_some();
            if let (true, Some(st)) = (suggested, &step) {
                let story = s.clone();
                buttons.push(btn("next", st.label.clone(), false, Some(st.why.clone())).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.next_step(&story, window, cx)
                })).into_any_element());
            }
            if s.dead() && !suggested {
                let story = s.clone();
                buttons.push(btn("resume", "Resume".into(), false, None).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.go_to_work(&story, window, cx)
                })).into_any_element());
            }
            buttons.push(btn("done", "Done".into(), false, Some("close this job and its terminal".into())).on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.set_completed(id, true, window, cx)
            })).into_any_element());
            if !s.dead() && !logic::busy(&s.status) {
                buttons.push(
                    btn("close", "Close".into(), true, Some("stop the session and its terminal, and leave the story where it is".into()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.close_session(id, cx)
                        }))
                        .into_any_element(),
                );
            }
        }
        let path = s.project_path.clone();
        // The text is what gives way when the note reaches its square, never the epic or the buttons.
        div()
            .flex_shrink(1.)
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .items_start()
            .when(!driving && !s.description.is_empty(), |d| {
                d.child(
                    div()
                        .flex_shrink(1.)
                        .min_h_0()
                        .overflow_hidden()
                        .mt(u(6.))
                        .italic()
                        .text_size(u(14.6))
                        .text_color(hsla(0., 0., 0., 0.56))
                        .line_clamp(3)
                        .child(s.description.clone()),
                )
            })
            .when_some(epic.filter(|_| !driving), |d, key| {
                let title = format!("{key} {}", s.epic_title.clone().unwrap_or_default()).trim().to_string();
                let (bg, fg, _, _) = Look { dark: false, ..l.clone() }.epic(logic::epic_hue(&key));
                d.child(
                    div()
                        .id(SharedString::from(format!("epic-{id}"))).test_support()
                        .mt(u(7.))
                        .max_w_full()
                        .px(u(8.))
                        .py(u(2.))
                        .rounded_full()
                        .bg(bg)
                        .text_color(fg)
                        .text_size(u(12.2))
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .cursor_pointer()
                        .tooltip(tip(format!("{title} — click to see only this epic")))
                        .child(title)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.enter_epic(&key, &path, cx)
                        })),
                )
            })
            .when(!buttons.is_empty(), |d| d.child(div().flex_none().mt(u(9.)).flex().flex_wrap().gap(u(7.)).children(buttons)))
    }

    /// `Old`: the repositories with work on the board, just not lately, and the ones put away.
    fn old_column(&mut self, cols: Vec<&Column>, alive: &HashSet<String>, card_w: Rems, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows: Vec<_> = cols.iter().map(|c| (c.path.clone(), c.name.clone(), c.git.clone(), alive.contains(&c.path))).collect();
        rows.sort_by_key(|r| r.1.to_lowercase());
        self.repos_column("Old", rows, true, card_w, l, cx)
    }

    fn repos_column(
        &mut self,
        title: &'static str,
        rows: Vec<(String, String, Option<Git>, bool)>,
        old: bool,
        card_w: Rems,
        l: &Look,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let n = rows.len();
        let hover_target = self.drag.as_ref().filter(|d| d.live).and_then(|d| self.drop_under(d.at, d.from));
        div()
            .id(title).test_support()
            .flex_none()
            .w(card_w)
            .child(
                div()
                    .flex()
                    .items_center()
                    .mb(u(14.))
                    .ml(u(4.))
                    .text_size(u(crate::look::COLUMN_NAME))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(l.heading)
                    .child(title)
                    .child(div().ml(u(7.)).text_size(u(12.2)).font_weight(FontWeight::SEMIBOLD).text_color(l.muted).child(n.to_string())),
            )
            .children(rows.into_iter().map(|(path, name, git, live)| {
                let geo = self.geo.clone();
                let zone = path.clone();
                let (p1, p2) = (path.clone(), path.clone());
                let lit = matches!(&hover_target, Some(logic::Drop::New(p)) if *p == path);
                let back = if live {
                    format!("A session is running in {name} — bring it back onto the board")
                } else {
                    format!("Bring {name} back onto the board")
                };
                div()
                    .id(SharedString::from(format!("{title}-{path}"))).test_support()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(u(4.))
                    .py(u(2.))
                    .rounded(u(6.))
                    .when(lit, |d| d.border_2().border_color(l.ink))
                    .child(record(geo, move |g, b| g.repos.push((zone.clone(), b))))
                    .child(
                        div()
                            .id(SharedString::from(format!("{title}-add-{path}"))).test_support()
                            .flex_none()
                            .size(u(19.))
                            .mr(u(5.))
                            .rounded(u(5.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(0.32)
                            .cursor_pointer()
                            .hover(|d| d.opacity(1.).bg(hsla(0., 0., 0., 0.07)))
                            .tooltip(tip(format!("New story in {name}")))
                            .child(glyph(Glyph::Plus, u(15.), l.heading))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.open_editor(None, Some(p1.clone()), None, window, cx)
                            })),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("{title}-name-{path}"))).test_support()
                            .flex_1()
                            .min_w_0()
                            .text_size(u(crate::look::REPO_ROW))
                            .text_color(if live { l.alert } else { l.muted })
                            .when(live, |d| d.font_weight(FontWeight::BOLD))
                            .hover(|d| d.text_color(l.ink))
                            .when(old, |d| d.cursor_pointer().tooltip(tip(back)))
                            .child(name),
                    )
                    .child(self.git_chip(git.as_ref(), PathBuf::from(&path), true, l, cx))
                    .when(old, |d| d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.bring_back(&p2, cx))))
            }))
    }
}

pub(crate) fn paint_arrow(c: &[(f32, f32); 4], color: Hsla, dashed: bool, z: f32, window: &mut Window) {
    let p = |(x, y): (f32, f32)| point(px(x), px(y));
    let width = 2.0 * z.max(0.5);
    let mut b = PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        miter_limit: 4.0,
    }));
    if dashed {
        b = b.dash_array(&[px(6. * z), px(6. * z)]);
    }
    b.move_to(p(c[0]));
    b.cubic_bezier_to(p(c[3]), p(c[1]), p(c[2]));
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
    // The head, where the curve arrives.
    let (ex, ey) = c[3];
    let (dx, dy) = {
        let near = logic::bezier(c, 0.97);
        (ex - near.0, ey - near.1)
    };
    let len = (dx * dx + dy * dy).sqrt().max(0.001);
    let (ux, uy) = (dx / len, dy / len);
    let size = 12.0 * z.max(0.5);
    let back = (ex - ux * size, ey - uy * size);
    let side = (-uy * size * 0.5, ux * size * 0.5);
    let mut h = PathBuilder::fill();
    h.move_to(p((ex, ey)));
    h.line_to(p((back.0 + side.0, back.1 + side.1)));
    h.line_to(p((back.0 - side.0, back.1 - side.1)));
    h.close();
    if let Ok(path) = h.build() {
        window.paint_path(path, color);
    }
}

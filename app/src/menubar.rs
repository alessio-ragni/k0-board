//! The Mac's side, wired: the icon in the menu bar, the notifications, and what their clicks do.
//! Started by the program only (`main.rs`), never by the tests, and only on a Mac. See docs/mac.md.
//!
//! Every two seconds it looks at the board (`/api/board?since=`, which answers short when
//! nothing settled changed), redraws the icon and its menu, and posts a notification for each
//! story that has just moved into Needs answer or Needs approval, unless that story's tab is the
//! one in front. The sessions that stopped halfway it asks the window itself: the board does not know.

use std::time::Duration;

use futures_channel::mpsc;
use futures_util::StreamExt as _;
use gpui_kit::*;
use k0_mac::notifications::Notifications;
use k0_mac::notify::{Rules, stopped};
use k0_mac::status_item::StatusItem;
use k0_mac::{Action, NotificationsSwitch, Snapshot};
use objc2::MainThreadMarker;

use crate::desk::{self, Page};
use crate::{serving, settings};

enum Said {
    Action(Action),
    Story(i64),
}

/// What lives as long as the program: dropping the item takes the icon away.
struct MenuBar {
    tray: StatusItem,
    notes: Option<Notifications>,
    rules: Rules,
    snapshot: Option<Snapshot>,
    stamp: String,
    /// False when the board could not be read on the last look.
    read: bool,
}

pub fn start(cx: &mut App) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let (tx, mut rx) = mpsc::unbounded::<Said>();
    let to_app = tx.clone();
    let tray = StatusItem::new(mtm, move |action| {
        let _ = to_app.unbounded_send(Said::Action(action));
    });
    let notes = Notifications::new(mtm, move |story| {
        let _ = tx.unbounded_send(Said::Story(story));
    });
    let bar = MenuBar { tray, notes, rules: Rules::new(), snapshot: None, stamp: String::new(), read: false };
    bar.draw(cx);
    let bar = std::rc::Rc::new(std::cell::RefCell::new(bar));

    // The clicks, on the main thread.
    cx.spawn(async move |cx| {
        while let Some(said) = rx.next().await {
            cx.update(|cx| match said {
                Said::Action(action) => act(action, cx),
                Said::Story(id) => open_story(id, cx),
            });
        }
    })
    .detach();

    // The looks at the board.
    cx.spawn(async move |cx| {
        loop {
            let (port, stamp) = cx.update(|cx| (port(cx), bar.borrow().stamp.clone()));
            let answer = cx
                .background_executor()
                .spawn(async move { serving::get(port, &format!("/api/board?since={}", k0_board_view::api::encode(&stamp))) })
                .await;
            cx.update(|cx| bar.borrow_mut().take(answer.ok().filter(|a| a.code == 200).map(|a| a.json()), cx));
            cx.background_executor().timer(Duration::from_secs(2)).await;
        }
    })
    .detach();
}

fn port(cx: &App) -> u16 {
    cx.try_global::<serving::Serving>().map_or_else(serving::port, |s| s.port)
}

impl MenuBar {
    fn take(&mut self, answer: Option<serde_json::Value>, cx: &mut App) {
        match answer {
            None => {
                self.read = false;
                self.stamp.clear();
            }
            Some(v) => {
                self.read = true;
                self.stamp = v["stamp"].as_str().unwrap_or_default().to_string();
                self.snapshot = match Snapshot::from_board(&v) {
                    Some(fresh) => Some(fresh),
                    // `same: true`: the stories did not change, the mode may have.
                    None => self.snapshot.take().map(|last| last.with_mode_from(&v)),
                };
            }
        }
        self.draw(cx);
        self.notify(cx);
        self.notify_stops(cx);
    }

    fn switch(&self, cx: &App) -> NotificationsSwitch {
        let on = settings::get(cx).notifications;
        self.notes.as_ref().map_or(NotificationsSwitch::Unavailable, |n| n.switch(on))
    }

    fn draw(&self, cx: &App) {
        if let Some(n) = &self.notes {
            n.refresh();
        }
        let snapshot = self.snapshot.as_ref().filter(|_| self.read);
        self.tray.draw(&k0_mac::tray::model(snapshot, self.switch(cx)));
    }

    /// The sessions that stopped halfway since the last look, in one notification however many.
    fn notify_stops(&mut self, cx: &mut App) {
        let mut fell = Vec::new();
        if let Some((window, view)) = desk::desk(cx) {
            let active = cx.active_window() == Some(window);
            let current = view.read(cx).current().map(|c| c.entity_id());
            for s in view.read(cx).sessions().to_vec() {
                let seen = active && current == Some(s.entity_id());
                if s.update(cx, |s, _| s.take_stop()) && !seen {
                    let s = s.read(cx);
                    fell.push((s.story(), s.title()));
                }
            }
        }
        if let (Some(notes), Some(notice), true) = (&self.notes, stopped(&fell), settings::get(cx).notifications) {
            notes.post(&notice);
        }
    }

    fn notify(&mut self, cx: &App) {
        let (Some(notes), Some(snapshot)) = (&self.notes, &self.snapshot) else { return };
        let on = settings::get(cx).notifications;
        let in_front = desk::desk(cx).and_then(|(window, view)| {
            let active = cx.active_window() == Some(window);
            let current = view.read(cx).current()?;
            active.then(|| current.read(cx).story()).flatten()
        });
        for notice in self.rules.pass(snapshot, on, |s| {
            in_front == Some(s.id)
                // A session still in Terminal.app, in front there: no need to tell.
                || s.window.as_deref().is_some_and(k0_mac::terminal::front_window_is)
        }) {
            notes.post(&notice);
        }
    }
}

fn act(action: Action, cx: &mut App) {
    match action {
        Action::OpenBoard => {
            cx.activate(true);
            desk::with_desk(cx, |handle, view, cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    view.update(cx, |d, cx| d.show(Page::Board, cx));
                    window.activate_window();
                });
            });
        }
        Action::Story(id) => open_story(id, cx),
        Action::Mode(mode) => {
            let port = port(cx);
            let body = serde_json::json!({ "mode": mode.key() });
            cx.background_executor()
                .spawn(async move { serving::request(port, "POST", "/api/mode", Some(&body), Duration::from_secs(10)) })
                .detach();
        }
        Action::ToggleNotifications => settings::change(cx, |s| s.notifications = !s.notifications),
        Action::OpenNotificationSettings => k0_mac::notifications::open_settings(),
        Action::Quit => desk::quit(cx),
    }
}

/// A story from the menu or a notification: its tab if it has one, else its session opened.
fn open_story(id: i64, cx: &mut App) {
    cx.activate(true);
    desk::with_desk(cx, move |handle, view, cx| {
        let tab = view.read(cx).sessions().iter().find(|s| s.read(cx).story() == Some(id)).map(|s| s.entity_id());
        match tab {
            Some(tab) => {
                let _ = handle.update(cx, |_, window, cx| {
                    view.update(cx, |d, cx| d.show(Page::Session(tab), cx));
                    window.activate_window();
                });
            }
            None => crate::launcher::bring_story(id, cx, |_, _| {}),
        }
    });
}

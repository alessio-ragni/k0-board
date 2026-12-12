//! k0, when K0 Desk is the terminal it opens sessions in.
//!
//! k0 never calls this program: it leaves orders, and a thread here waits for them on k0's own
//! address (see k0's `server/desk.js`), and carries them out on the tabs of the one window. Every
//! few seconds k0 is also told which sessions have a tab, because one asleep has no process for k0
//! to see.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures_channel::mpsc;
use futures_util::StreamExt as _;
use gpui_kit::*;
use k0_engine::board::{Held, Order};

use crate::desk::{self, Wanted};

/// k0 opens its sessions here. Until it says so, it is not told about windows either.
static ON: AtomicBool = AtomicBool::new(false);

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Starts listening. Does nothing visible until k0 says K0 Desk is its terminal.
pub fn start(cx: &mut App) {
    let (orders, mut incoming) = mpsc::unbounded::<Order>();
    std::thread::spawn(move || {
        let board = desk::board();
        loop {
            let enabled = board.desk_enabled();
            ON.store(enabled == Ok(true), Ordering::Relaxed);
            match enabled {
                Ok(true) => match board.orders(Duration::from_secs(25)) {
                    Ok(some) => {
                        for order in some {
                            if orders.unbounded_send(order).is_err() {
                                return;
                            }
                        }
                    }
                    Err(_) => std::thread::sleep(Duration::from_secs(3)),
                },
                // k0 not running, or opening its sessions in terminals: ask again in a while.
                _ => std::thread::sleep(Duration::from_secs(5)),
            }
        }
    });
    cx.spawn(async move |cx| {
        while let Some(order) = incoming.next().await {
            cx.update(|cx| carry_out(order, cx));
        }
    })
    .detach();
    report(cx);
}

fn reply(order: &Order, done: Result<(), String>) {
    let id = order.id;
    std::thread::spawn(move || {
        let _ = desk::board().answer(id, done.is_ok(), done.err().as_deref());
    });
}

fn carry_out(order: Order, cx: &mut App) {
    match order.kind.as_str() {
        "open" => {
            let wanted = Wanted::ordered(&order);
            // Asked for from the board, in another program: once the tab is there, the window comes forward.
            desk::open_then(wanted, cx, move |done, cx| {
                if done.is_ok() {
                    come_forward(cx);
                }
                reply(&order, done)
            });
        }
        "focus" => {
            if desk::show_session(&order.session, cx) {
                come_forward(cx);
                reply(&order, Ok(()));
            } else {
                reply(&order, Err("K0 Desk has no tab for it".into()));
            }
        }
        kind => {
            let Some((handle, view)) = desk::find(&order.session, cx) else {
                return reply(&order, Err("K0 Desk has no tab for it".into()));
            };
            let (text, name) = (order.text.clone(), order.name.clone());
            let kind = kind.to_string();
            let done = handle.update(cx, |_, window, cx| match kind.as_str() {
                "draft" => {
                    view.update(cx, |v, cx| v.ordered(&text, "", window, cx));
                    Ok(())
                }
                "send" => {
                    view.update(cx, |v, cx| v.ordered("", &text, window, cx));
                    Ok(())
                }
                "rename" => {
                    view.update(cx, |v, cx| v.rename(&name, window, cx));
                    Ok(())
                }
                "close" => {
                    let order = order.clone();
                    view.update(cx, |v, cx| v.close_quietly(window, cx, move |done| reply(&order, done)));
                    Err(String::new())
                }
                other => Err(format!("K0 Desk does not know “{other}”")),
            });
            match done {
                Ok(Err(why)) if why.is_empty() => {} // answered when the window has gone
                Ok(done) => reply(&order, done),
                Err(_) => reply(&order, Err("That window is gone".into())),
            }
        }
    }
}

/// Brings K0 Desk in front of the program the person is using — the board, in a browser.
///
/// macOS no longer lets an application put itself in front of the one the person is using, and
/// ignores it asking to. It does let another process ask: the same request k0 makes of Terminal.
fn come_forward(cx: &mut App) {
    cx.activate(true);
    #[cfg(target_os = "macos")]
    if std::env::current_exe().is_ok_and(|exe| exe.ancestors().any(|p| p.extension().is_some_and(|e| e == "app"))) {
        let _ = std::process::Command::new("osascript")
            .args(["-e", "tell application id \"com.k0-board.desk\" to activate"])
            .spawn();
    }
}

/// Tells k0 which windows are open whenever that changes, and every half minute anyway: a k0
/// that restarted has forgotten.
fn report(cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut said: Vec<Held> = Vec::new();
        let mut when = Instant::now() - Duration::from_secs(60);
        loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let now: Vec<Held> = cx.update(|cx| desk::windows(cx).iter().map(|(_, v)| v.read(cx).held()).collect());
            if on() && (now != said || when.elapsed() >= Duration::from_secs(30)) {
                let list = now.clone();
                let told = cx.background_executor().spawn(async move { desk::board().report(&list) }).await;
                if told.is_ok() {
                    said = now;
                    when = Instant::now();
                }
            }
        }
    })
    .detach();
}

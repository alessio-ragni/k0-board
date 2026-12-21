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
use k0_engine::relay::{Op, Tap};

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
    // An app that starts listening to a session here is told the cards still waiting in it.
    let (joined, mut joins) = mpsc::unbounded::<String>();
    k0_server::relay::on_join(move |session| drop(joined.unbounded_send(session.to_string())));
    cx.spawn(async move |cx| {
        while let Some(session) = joins.next().await {
            cx.update(|cx| {
                if let Some((_, view)) = desk::find(&session, cx) {
                    view.read(cx).session().catch_up();
                }
            });
        }
    })
    .detach();
}

/// The apps connected to k0 (k0 Dev, one day a phone), told what happens in the sessions run
/// here. With none connected, each line costs one look at a number.
pub struct ToListeners;

impl Tap for ToListeners {
    fn listened(&self, session: &str) -> bool {
        k0_server::relay::listened(session)
    }

    fn publish(&self, session: &str, event: serde_json::Value) {
        k0_server::relay::publish(session, &event);
    }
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
        // Done from another app to a session whose Claude runs here: on its tab, opened and woken
        // first when there is none.
        "relay" => {
            let Some(op) = Op::from_json(&order.op) else {
                return reply(&order, Err("k0 does not know what to do with that".into()));
            };
            if desk::find(&order.session, cx).is_some() {
                return reply(&order, obey(&order.session, op, cx));
            }
            if order.cwd.is_empty() {
                return reply(&order, Err("k0 has no tab for it, and was not told where it works".into()));
            }
            let session = order.session.clone();
            // Another session wrote to it: it wakes in a tab behind the one the person is on.
            if matches!(op, Op::Hear { .. }) {
                return desk::open_behind(Wanted::ordered(&order), cx, move |done, cx| {
                    reply(&order, done.and_then(|_| obey(&session, op, cx)));
                });
            }
            desk::open_then(Wanted::ordered(&order), cx, move |done, cx| {
                reply(&order, done.and_then(|_| obey(&session, op, cx)));
            });
        }
        "focus" => {
            if desk::show_session(&order.session, cx) {
                come_forward(cx);
                reply(&order, Ok(()));
            } else {
                reply(&order, Err("k0 has no tab for it".into()));
            }
        }
        kind => {
            let Some((handle, view)) = desk::find(&order.session, cx) else {
                return reply(&order, Err("k0 has no tab for it".into()));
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
                other => Err(format!("k0 does not know “{other}”")),
            });
            match done {
                Ok(Err(why)) if why.is_empty() => {} // answered when the window has gone
                Ok(done) => reply(&order, done),
                Err(_) => reply(&order, Err("That window is gone".into())),
            }
        }
    }
}

fn obey(session: &str, op: Op, cx: &mut App) -> Result<(), String> {
    let (handle, view) = desk::find(session, cx).ok_or("k0 has no tab for it")?;
    handle
        .update(cx, |_, window, cx| view.update(cx, |v, cx| v.obey(op, window, cx)))
        .map_err(|_| "That window is gone".to_string())?
}

/// Brings K0 Desk in front of the program the person is using — the board, in a browser.
///
/// macOS no longer lets an application put itself in front of the one the person is using, and
/// ignores it asking to. It does let another process ask: the same request k0 makes of Terminal.
fn come_forward(cx: &mut App) {
    cx.activate(true);
    #[cfg(target_os = "macos")]
    if std::env::current_exe().is_ok_and(|exe| exe.ancestors().any(|p| p.extension().is_some_and(|e| e == "app"))) {
        // Mac only.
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

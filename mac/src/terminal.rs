//! Watching Terminal.app, for the sessions still opened there. Main thread only.
//!
//! - [`watch_quit`] calls back when Terminal quits — the one moment the Shift+Enter binding
//!   survives being written ([`watch_shift_enter`] wires the two together).
//! - [`front_window_is`] says whether Terminal's front window is a session's own, so a
//!   notification is not posted for what the person is already looking at.

use std::path::PathBuf;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use block2::RcBlock;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey, NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_foundation::{NSNotification, NSString};

use crate::cmd::Cmd;
use crate::pasteboard::TERMINAL;
use crate::shift_enter::{self, Outcome};

pub fn terminal_running() -> bool {
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(TERMINAL)).count() > 0
}

/// True when Terminal is in front and its front window has this id (the story's
/// `terminal_window_id`). Asks Terminal over Apple Events: needs the Automation permission
/// (`NSAppleEventsUsageDescription` is already in K0 Desk's Info.plist). Blocking, ~50 ms.
pub fn front_window_is(window: &str) -> bool {
    let Ok(expected) = window.trim().parse::<i64>() else { return false };
    if !crate::pasteboard::terminal_in_front() {
        return false;
    }
    Cmd::new("/usr/bin/osascript", &["-e", "tell application \"Terminal\" to get id of front window"])
        .run()
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        == Some(expected)
}

/// Removes the observer when dropped.
pub struct Watch {
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: the token was returned by this very notification centre.
        unsafe {
            NSWorkspace::sharedWorkspace().notificationCenter().removeObserver(AsRef::<AnyObject>::as_ref(&*self.token))
        };
    }
}

/// Calls `on_quit` (on the main thread) every time Terminal.app quits.
pub fn watch_quit(on_quit: impl Fn() + 'static) -> Watch {
    let block = RcBlock::new(move |n: NonNull<NSNotification>| {
        // SAFETY: a valid notification for the duration of the call.
        let n = unsafe { n.as_ref() };
        let Some(info) = n.userInfo() else { return };
        // SAFETY: the key static is a valid NSString; the value is an NSRunningApplication.
        let app: Option<Retained<NSRunningApplication>> =
            unsafe { msg_send![&*info, objectForKey: NSWorkspaceApplicationKey] };
        if app.and_then(|a| a.bundleIdentifier()).is_some_and(|id| id.to_string() == TERMINAL) {
            on_quit();
        }
    });
    let centre = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: the name static is valid; the block is retained by the centre until removed.
    let token = unsafe {
        centre.addObserverForName_object_queue_usingBlock(
            Some(NSWorkspaceDidTerminateApplicationNotification),
            None::<&AnyObject>,
            None,
            &block,
        )
    };
    Watch { token }
}

/// Puts Shift+Enter back two seconds after Terminal quits (it is still flushing its preferences
/// as it dies), and once now if Terminal is not running. Runs on a background thread; one at a
/// time. Keep the returned [`Watch`] for as long as the setting is on.
pub fn watch_shift_enter(home: PathBuf) -> Watch {
    let busy = Arc::new(AtomicBool::new(false));
    let run = Rc::new({
        let busy = Arc::clone(&busy);
        move |after: Duration| {
            if busy.swap(true, Ordering::SeqCst) {
                return;
            }
            let busy = Arc::clone(&busy);
            let home = home.clone();
            std::thread::spawn(move || {
                std::thread::sleep(after);
                match shift_enter::apply(&home) {
                    Outcome::Done { wrote: true } => {
                        eprintln!("k0: Terminal quit, Shift+Enter put back in the profile")
                    }
                    Outcome::Failed(p) => eprintln!("k0: Shift+Enter not put back in {}", p.join(", ")),
                    _ => {}
                }
                busy.store(false, Ordering::SeqCst);
            });
        }
    });
    if !terminal_running() {
        run(Duration::ZERO);
    }
    let again = Rc::clone(&run);
    watch_quit(move || again(Duration::from_secs(2)))
}

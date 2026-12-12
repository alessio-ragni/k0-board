//! Signing in again, which Claude Code without a terminal cannot do by itself.
//!
//! `claude auth login` runs in a terminal window, where the browser can be sent to and a code
//! pasted back. Meanwhile `claude auth status` is asked every few seconds; once it says yes, the
//! sessions resting here are put to sleep, so the next message wakes them with the new sign-in.

use std::process::{Command, Stdio};
use std::time::Duration;

use gpui_kit::*;
use serde_json::Value;

struct Signing;
impl Global for Signing {}

/// Who is signed in, if anybody.
pub fn signed_in(claude: &std::path::Path) -> Option<String> {
    let mut ask = Command::new(claude);
    ask.args(["auth", "status", "--json"]).stdin(Stdio::null()).stderr(Stdio::null());
    ask.env("PATH", k0_engine::launch::search_path());
    k0_engine::launch::quiet(&mut ask);
    let out = ask.output().ok()?;
    let status: Value = serde_json::from_slice(&out.stdout).ok()?;
    (status["loggedIn"] == true).then(|| {
        let at = status["loginExpiresAt"].as_str().unwrap_or_default().to_string();
        format!("{}{at}", status["email"].as_str().unwrap_or_default())
    })
}

pub fn start(cx: &mut App) {
    if cx.has_global::<Signing>() {
        return;
    }
    let Some(claude) = k0_engine::launch::find_claude() else { return };
    if crate::terminal::run(&claude, &["auth", "login"]).is_err() {
        return;
    }
    cx.set_global(Signing);
    let watching = claude.clone();
    let before = cx.background_executor().spawn(async move { signed_in(&watching) });
    cx.spawn(async move |cx| {
        let before = before.await;
        // Ten minutes is long enough to find a password; after that, it is somebody else's turn.
        for _ in 0..200 {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let claude = claude.clone();
            let now = cx.background_executor().spawn(async move { signed_in(&claude) }).await;
            if now.is_some() && now != before {
                cx.update(|cx| {
                    for (handle, view) in crate::desk::windows(cx) {
                        let _ = handle.update(cx, |_, window, cx| view.update(cx, |v, cx| v.signed_in(window, cx)));
                    }
                });
                break;
            }
        }
        cx.update(|cx| cx.remove_global::<Signing>());
    })
    .detach();
}

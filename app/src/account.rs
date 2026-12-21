//! Signing in to k0 Cloud from the window: two buttons, and the browser does the rest. It comes back
//! to k0's own server, which is asked how it went (`account` in `/api/setup` and `/api/report`).

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use serde_json::json;

use crate::serving;

/// Asks where to send the browser. Not on the thread that draws.
fn address(port: u16, provider: &str) -> Result<String, String> {
    match serving::request(port, "POST", "/api/cloud/login", Some(&json!({"provider": provider})), Duration::from_secs(10)) {
        Ok(a) => {
            let said = a.json();
            said["url"].as_str().map(str::to_string).ok_or_else(|| said["error"].as_str().unwrap_or("k0 did not say where to sign in.").to_string())
        }
        Err(_) => Err("k0 is not running on this computer.".into()),
    }
}

/// The two ways in. `went` hears whether the browser was opened, or why not.
pub fn buttons<T: 'static>(port: u16, cx: &mut Context<T>, went: fn(&mut T, Result<(), String>, &mut Context<T>)) -> Vec<Button> {
    [("github", "account-github", "Sign in with GitHub"), ("google", "account-google", "Sign in with Google")]
        .into_iter()
        .map(|(provider, id, label)| {
            Button::new(id).label(label).primary().on_click(cx.listener(move |_, _, _, cx| {
                let asking = cx.background_executor().spawn(async move { address(port, provider) });
                cx.spawn(async move |this, cx| {
                    let said = asking.await;
                    let _ = this.update(cx, |this, cx| {
                        let said = said.map(|url| cx.open_url(&url));
                        went(this, said, cx);
                        cx.notify();
                    });
                })
                .detach();
            }))
        })
        .collect()
}

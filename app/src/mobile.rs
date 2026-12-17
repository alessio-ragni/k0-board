//! Settings → k0 Mobile: switched on and off, the code that lets a device in, and the devices that
//! may come in. Everything is done by k0's server (`/api/mobile`); this only shows it.
//!
//! It draws nothing while `"mobile"` is not in `~/.k0/config.json`: k0 Mobile is not announced yet.

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::serving;

/// How often it is looked at while Settings is open: a device just let in appears by itself.
const LOOK: Duration = Duration::from_secs(2);

pub struct MobileCard {
    port: u16,
    /// What `/api/mobile` says. Null until it has answered.
    state: Value,
    /// The code being shown: `{code, until, qr}`.
    code: Value,
    /// Something asked and not yet done.
    busy: bool,
    trouble: Option<String>,
    _looking: Task<()>,
}

impl MobileCard {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let port = cx.try_global::<serving::Serving>().map_or_else(serving::port, |s| s.port);
        let looking = cx.spawn(async move |this, cx| {
            loop {
                let said = cx.background_executor().spawn(async move { serving::get(port, "/api/mobile") }).await;
                let state = said.ok().filter(|a| a.code == 200).map(|a| a.json());
                let alive = this.update(cx, |this, cx| {
                    let over = this.code["until"].as_i64().is_some_and(|until| until < now());
                    if let Some(state) = state.filter(|_| !this.busy)
                        && (state != this.state || over)
                    {
                        // Somebody came in with the code: it is spent.
                        let count = |v: &Value| v["devices"].as_array().map_or(0, Vec::len);
                        if over || count(&state) > count(&this.state) && !this.state.is_null() {
                            this.code = Value::Null;
                        }
                        this.state = state;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    return;
                }
                cx.background_executor().timer(LOOK).await;
            }
        });
        MobileCard { port, state: Value::Null, code: Value::Null, busy: false, trouble: None, _looking: looking }
    }

    /// Asks the server, and shows what it answers. Tailscale may take a few seconds.
    fn ask(&mut self, method: &'static str, path: String, body: Value, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.trouble = None;
        cx.notify();
        let port = self.port;
        cx.spawn(async move |this, cx| {
            let said = cx
                .background_executor()
                .spawn(async move { serving::request(port, method, &path, Some(&body), Duration::from_secs(60)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match said.map(|a| (a.code, a.json())) {
                    Ok((200, v)) if v["code"].is_string() => this.code = v,
                    Ok((200, v)) => {
                        if v["on"] != true {
                            this.code = Value::Null;
                        }
                        this.state = v;
                    }
                    Ok((_, v)) => this.trouble = Some(v["error"].as_str().unwrap_or("k0 could not do it.").to_string()),
                    Err(_) => this.trouble = Some("k0’s server did not answer.".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// "now", "3 h ago": when a device was last heard.
fn ago(at: i64) -> String {
    match (now() - at) / 60_000 {
        ..2 => "here now".into(),
        m @ ..60 => format!("{m} min ago"),
        m @ ..1440 => format!("{} h ago", m / 60),
        m => format!("{} days ago", m / 1440),
    }
}

/// The code a phone reads, as dark squares on white whatever the theme: a camera wants it so.
fn picture(rows: &[Value]) -> Div {
    div().p_3().rounded_md().bg(white()).flex().flex_col().children(rows.iter().map(|row| {
        div().flex().children(
            row.as_str().unwrap_or_default().chars().map(|c| div().size(px(5.)).when(c == '#', |d| d.bg(black()))),
        )
    }))
}

impl Render for MobileCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.state["shown"] != true {
            return div().into_any_element();
        }
        let muted = cx.theme().muted_foreground;
        let on = self.state["on"] == true;
        let quiet = |text: String| div().text_sm().text_color(muted).child(text);
        let pick = |id: &'static str, label: &'static str, chosen: bool| {
            let b = Button::new(id).label(label).disabled(self.busy);
            if chosen { b.primary() } else { b.outline() }
        };
        let switch = div()
            .flex()
            .gap_2()
            .child(pick("mobile-on", "On", on).on_click(
                cx.listener(|this, _, _, cx| this.ask("POST", "/api/mobile".into(), json!({"on": true}), cx)),
            ))
            .child(pick("mobile-off", "Off", !on).on_click(
                cx.listener(|this, _, _, cx| this.ask("POST", "/api/mobile".into(), json!({"on": false}), cx)),
            ));
        let problem = self.trouble.clone().or_else(|| self.state["problem"].as_str().map(str::to_string)).filter(|_| on);
        let address = self.state["address"].as_str().map(str::to_string);
        let code = self.code["code"].as_str().map(|code| {
            div()
                .id("mobile-code")
                .test_support()
                .flex()
                .items_center()
                .gap_6()
                .child(picture(self.code["qr"].as_array().map_or(&[], Vec::as_slice)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(code.to_string()))
                        .child(quiet("Point the app at the square, or write the code. In a browser, open the address above and write it there. It is good once, for five minutes.".into())),
                )
        });
        let devices = self.state["devices"].as_array().cloned().unwrap_or_default();
        div()
            .id("mobile")
            .test_support()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("k0 Mobile"))
            .child(quiet("The sessions that wait for you, on your phone, your tablet and in a browser, through Tailscale. Only the devices connected here can come in.".into()))
            .child(switch)
            .children(self.busy.then(|| quiet("One moment…".into())))
            .children(problem.map(|p| div().id("mobile-problem").test_support().text_sm().text_color(cx.theme().danger).child(p)))
            .children(address.filter(|_| on).map(|address| {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().text_sm().child(address))
                    .child(Button::new("mobile-new-code").label("Connect a device").disabled(self.busy).on_click(
                        cx.listener(|this, _, _, cx| this.ask("POST", "/api/mobile/code".into(), json!({}), cx)),
                    ))
            }))
            .children(code)
            .children((on && self.state["voice"] == false).then(|| {
                quiet("This Mac has no Whisper, so what you say on a device cannot be written down: there you can only type.".into())
            }))
            .children(devices.into_iter().enumerate().map(|(ix, device)| {
                let text = |k: &str| device[k].as_str().unwrap_or_default().to_string();
                let id = text("id");
                div()
                    .id(if ix == 0 { "mobile-device".into() } else { ElementId::from(("mobile-device", ix)) })
                    .test_support()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().min_w(px(180.)).child(text("name")))
                    .child(quiet(ago(device["seen"].as_i64().unwrap_or(0))))
                    .child(Button::new(("mobile-forget", ix)).label("Disconnect").disabled(self.busy).on_click(cx.listener(
                        move |this, _, _, cx| this.ask("DELETE", format!("/api/mobile/device/{id}"), json!({}), cx),
                    )))
            }))
            .into_any_element()
    }
}

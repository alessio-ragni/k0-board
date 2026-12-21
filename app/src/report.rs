//! "Report a Problem": a note if one likes, what goes with it for whoever wants to read it, and
//! Send. Nothing leaves before Send is pressed. What is shown is what goes, word for word: the server
//! made the text (`services::report`), and it is handed back with the note.

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::serving::{self, Trouble};

/// How often the page looks at how things stand: the sign-in made in the browser, a report waiting.
const LOOK: Duration = Duration::from_secs(3);

/// A report made before, as the server tells it.
#[derive(Clone, Debug, PartialEq)]
pub struct Before {
    pub key: Option<String>,
    pub url: String,
    pub at: i64,
    pub why: String,
}

/// What the server says of reporting.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub text: Option<String>,
    pub account: String,
    pub before: Vec<Before>,
}

pub fn read(v: &Value) -> Said {
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let of = |r: &Value| Before {
        key: r["key"].as_str().map(str::to_string),
        url: r["url"].as_str().unwrap_or_default().to_string(),
        at: r["at"].as_i64().unwrap_or(0),
        why: r["why"].as_str().unwrap_or_default().to_string(),
    };
    Said {
        text: v["text"].as_str().map(str::to_string),
        account: v["account"].as_str().unwrap_or_default().to_string(),
        before: list("waiting").iter().chain(list("sent").iter()).map(of).collect(),
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Went {
    Writing,
    Sending,
    Sent { key: String, url: String },
    Waiting(String),
}

pub struct ReportView {
    port: u16,
    note: Entity<TextareaState>,
    said: Said,
    open: bool,
    went: Went,
    trouble: Option<String>,
    /// The browser was opened to sign in.
    signing: bool,
    _looking: Task<()>,
}

impl ReportView {
    pub fn new(port: u16, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let note = cx.new(|cx| TextareaState::new(window, cx).auto_grow(5, 14).placeholder("What happened, and what you were doing. You can leave it empty."));
        let looking = cx.spawn(async move |this, cx| {
            let mut whole = true;
            loop {
                let route = if whole { "/api/report" } else { "/api/report?text=no" };
                let got = cx.background_executor().spawn(async move { serving::get(port, route) }).await;
                let Ok(()) = this.update(cx, |this, cx| this.heard(got, cx)) else { return };
                whole = this.read_with(cx, |this, _| this.said.text.is_none()).unwrap_or(false);
                cx.background_executor().timer(LOOK).await;
            }
        });
        ReportView { port, note, said: Said::default(), open: false, went: Went::Writing, trouble: None, signing: false, _looking: looking }
    }

    fn heard(&mut self, got: Result<serving::Answer, Trouble>, cx: &mut Context<Self>) {
        let was = (self.said.clone(), self.trouble.clone());
        match got {
            Ok(a) if a.code == 200 => {
                let mut now = read(&a.json());
                // The text stays the one first shown: it must not change under who is reading it. Only
                // signing in, or being let in, has it made again: it says how the account stands.
                now.text = match self.said.text.take() {
                    Some(_) if now.account != self.said.account => None,
                    shown => shown.or(now.text),
                };
                self.said = now;
                if self.trouble.as_deref() == Some(NOBODY) {
                    self.trouble = None;
                }
            }
            Ok(a) if a.code == 404 => self.trouble = Some("The k0 that is running is older than this page: restart it.".into()),
            Ok(_) => {}
            Err(_) => self.trouble = Some(NOBODY.into()),
        }
        if was != (self.said.clone(), self.trouble.clone()) {
            cx.notify();
        }
    }

    /// What is written in the note.
    pub fn write(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.note.update(cx, |n, cx| n.set_value(text.to_string(), window, cx));
    }

    pub fn said(&self) -> &Said {
        &self.said
    }

    fn signed_in(&self) -> bool {
        matches!(self.said.account.as_str(), "in" | "waiting" | "unknown")
    }

    pub fn send(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.said.text.clone().filter(|_| self.signed_in() && self.went != Went::Sending) else { return };
        let body = json!({"note": self.note.read(cx).value().trim(), "text": text});
        self.went = Went::Sending;
        self.trouble = None;
        let port = self.port;
        let sending = cx
            .background_executor()
            // The log goes up on the way: longer than any other call.
            .spawn(async move { serving::request(port, "POST", "/api/report", Some(&body), Duration::from_secs(100)) });
        cx.spawn(async move |this, cx| {
            let got = sending.await;
            let _ = this.update(cx, |this, cx| {
                let word = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
                (this.went, this.trouble) = match got {
                    Ok(a) if a.code == 200 && a.json()["state"] == "sent" => {
                        (Went::Sent { key: word(&a.json(), "key"), url: word(&a.json(), "url") }, None)
                    }
                    Ok(a) if a.code == 200 => (Went::Waiting(word(&a.json(), "why")), None),
                    Ok(a) => (Went::Writing, Some(word(&a.json(), "error"))),
                    // k0 has it written down already: said again, it would be two.
                    Err(Trouble::Broken(_)) => (Went::Waiting("k0 is still sending it.".into()), None),
                    Err(Trouble::Nobody) => (Went::Writing, Some(NOBODY.into())),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Another one: the note empty, and the text made again.
    fn again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.write("", window, cx);
        self.said.text = None;
        self.went = Went::Writing;
        self.open = false;
        cx.notify();
    }

    fn line(&self, id: &'static str, text: String, colour: Hsla) -> AnyElement {
        div().id(id).test_support().aria_label(text.clone()).role(Role::Label).text_sm().text_color(colour).child(text).into_any_element()
    }

    fn link(id: impl Into<ElementId>, label: String, url: String) -> Button {
        Button::new(id).label(label).on_click(move |_, _, cx| cx.open_url(&url))
    }

    fn form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (muted, danger, border) = (cx.theme().muted_foreground, cx.theme().danger, cx.theme().border);
        let sending = self.went == Went::Sending;
        let ready = self.said.text.is_some();
        let out = self.said.account == "out";
        let off = self.said.account == "off";
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().id("report-note").test_support().child(Textarea::new(&self.note)))
            .child(self.line(
                "report-what",
                "With your note goes a technical record: the versions of k0, of the system and of Claude Code, how k0 stands with k0 Cloud, \
                 and what went wrong in the last 24 hours. No conversations, no code, no titles, no folders."
                    .into(),
                muted,
            ))
            .child(
                div().flex().child(
                    Button::new("report-show")
                        .label(if self.open { "Hide what is sent" } else { "Show what is sent" })
                        .small()
                        .disabled(!ready)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open = !this.open;
                            cx.notify();
                        })),
                ),
            )
            .when_some(self.said.text.clone().filter(|_| self.open), |d, text| {
                d.child(
                    div()
                        .id("report-text")
                        .test_support()
                        .role(Role::Label)
                        .aria_label(text.clone())
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .p_4()
                        .rounded_lg()
                        .border_1()
                        .border_color(border)
                        .bg(cx.theme().muted)
                        .text_sm()
                        .font_family(cx.theme().mono_font_family.clone())
                        .children(text.lines().map(|l| div().min_h(px(18.)).child(l.to_string()))),
                )
            })
            .when(out, |d| {
                let buttons = crate::account::buttons(self.port, cx, |this, went, _| {
                    this.signing = went.is_ok();
                    this.trouble = went.err();
                });
                d.child(self.line(
                    "report-sign-in",
                    if self.signing { "Finish in the browser: this page goes on by itself." } else { "Sign in to k0 to send it: it is how you get an answer." }.into(),
                    cx.theme().foreground,
                ))
                .child(div().flex().gap_2().children(buttons))
            })
            .when(off, |d| d.child(self.line("report-off", "k0 Cloud is switched off on this computer, so nothing can be sent.".into(), danger)))
            .when(!out && !off, |d| {
                d.child(
                    div().flex().child(
                        Button::new("report-send")
                            .label(if sending { "Sending…" } else { "Send" })
                            .primary()
                            .disabled(sending || !ready || !self.signed_in())
                            .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
                    ),
                )
            })
            .children(self.trouble.clone().map(|why| self.line("report-trouble", why, danger)))
            .into_any_element()
    }

    fn done(&self, title: String, line: String, link: Option<Button>, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("report-done")
            .test_support()
            .role(Role::Label)
            .aria_label(format!("{title} {line}"))
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child(line))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .children(link)
                    .child(Button::new("report-again").label("Report another").on_click(cx.listener(|this, _, window, cx| this.again(window, cx)))),
            )
            .into_any_element()
    }
}

const NOBODY: &str = "k0 is not running on this computer.";

impl Render for ReportView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.went.clone() {
            Went::Writing | Went::Sending => self.form(cx),
            Went::Sent { key, url } => self.done(
                format!("Sent: it is {key}."),
                "Thank you. Its answers and how it stands are on the page of your requests.".into(),
                Some(Self::link("report-follow", format!("Follow {key}"), url).primary()),
                cx,
            ),
            Went::Waiting(why) => self.done(
                "It leaves as soon as it can.".into(),
                format!("{why} k0 keeps it and sends it by itself, even after a restart. Its number will be here."),
                None,
                cx,
            ),
        };
        // The one just sent is said above, with its button.
        let here = match &self.went {
            Went::Sent { key, .. } => Some(key.clone()),
            _ => None,
        };
        let before: Vec<Before> = self.said.before.iter().filter(|b| b.key.is_none() || b.key != here).cloned().collect();
        let (muted, border) = (cx.theme().muted_foreground, cx.theme().border);
        div().id("report").test_support().child(body).when(!before.is_empty(), |d| {
            d.child(div().mt_8().mb_2().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child("SENT BEFORE")).children(
                before.into_iter().enumerate().map(|(ix, b)| {
                    let when = crate::pages::when(b.at);
                    let line = div().id(("report-before", ix)).test_support().flex().items_center().gap_3().py_2().border_b_1().border_color(border).text_sm();
                    match b.key {
                        Some(key) => line
                            .aria_label(format!("{key}, {when}"))
                            .child(Self::link(("report-open", ix), key, b.url).small())
                            .child(div().text_color(muted).child(when)),
                        None => line.aria_label(format!("Waiting to leave, {when}")).child("Waiting to leave").child(div().text_color(muted).child(format!("{when} · {}", b.why))),
                    }
                }),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn what_the_server_says() {
        let said = read(&json!({
            "text": "k0 1.5.0\n", "account": "in",
            "waiting": [{"id": "a", "at": 2, "why": "k0 Cloud cannot be reached."}],
            "sent": [{"id": "b", "at": 1, "key": "T12", "url": "https://k0-board.com/app/requests.html#x/b"}]
        }));
        assert_eq!((said.text.as_deref(), said.account.as_str()), (Some("k0 1.5.0\n"), "in"));
        assert_eq!(said.before.iter().map(|b| b.key.as_deref()).collect::<Vec<_>>(), [None, Some("T12")]);
        assert_eq!(read(&json!({"text": null})), Said::default());
    }
}

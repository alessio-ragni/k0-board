//! The Tickets view: what clients asked for, one row each, and the panel with everything on one of
//! them. Only to read: a ticket is answered and moved by Claude, not here. What a client wrote is
//! shown as plain text, never as markdown: nothing in it is followed, drawn or made into a link.

use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;

use crate::chrome::{h3, tip, when};
use crate::glyph::{Glyph, glyph};
use crate::look::Look;
use crate::model::{num, opt_num};
use crate::{BoardView, Side};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    pub url: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comment {
    pub voice: String,
    pub author: String,
    pub text: String,
    pub at: i64,
}

/// A ticket as the list and a story's panel show it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ticket {
    pub key: String,
    pub title: String,
    pub status: String,
    pub requester: String,
    pub requested_at: i64,
    pub kind: String,
    pub module: String,
    pub blocking: bool,
    pub scope: String,
    /// The story that does the work: its id and key.
    pub story: Option<(i64, String)>,
    pub links: Vec<Link>,
    pub last: Option<Comment>,
}

/// Everything on one ticket.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TicketView {
    pub ticket: Ticket,
    pub original: String,
    pub comments: Vec<Comment>,
    /// The client's name for each file, and what went wrong bringing it here.
    pub files: Vec<(String, String)>,
    /// The states it has been in: which, who moved it, when.
    pub history: Vec<(String, String, i64)>,
    /// First reply, taken on, closed: how long each took from the request, when it has happened.
    pub times: [Option<i64>; 3],
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn all<T>(v: &Value, f: impl Fn(&Value) -> T) -> Vec<T> {
    v.as_array().map(|a| a.iter().map(f).collect()).unwrap_or_default()
}

fn comment(v: &Value) -> Comment {
    Comment { voice: s(&v["voice"]), author: s(&v["author"]), text: s(&v["text"]), at: num(&v["at"]) }
}

impl Ticket {
    pub fn read(v: &Value) -> Ticket {
        Ticket {
            key: s(&v["key"]),
            title: s(&v["title"]),
            status: s(&v["status"]),
            requester: s(&v["requester"]),
            requested_at: num(&v["requested_at"]),
            kind: s(&v["type"]),
            module: s(&v["module"]),
            blocking: v["blocking"] == true,
            scope: s(&v["blocking_scope"]),
            story: opt_num(&v["story"]["id"]).map(|id| (id, s(&v["story"]["key"]))),
            links: all(&v["links"], |l| Link { url: s(&l["url"]), label: s(&l["label"]) }),
            last: v["last_comment"].is_object().then(|| comment(&v["last_comment"])),
        }
    }

    fn blocks(&self) -> Option<&'static str> {
        match (self.blocking, self.scope.as_str()) {
            (false, _) => None,
            (_, "everyone") => Some("Blocking, for everyone"),
            (_, "requester") => Some("Blocking, for who asked"),
            _ => Some("Blocking"),
        }
    }

    /// When, who, what kind and where, in one line.
    fn facts(&self) -> String {
        let parts = [when(self.requested_at), self.requester.clone(), self.kind.clone(), self.module.clone()];
        parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("  ·  ")
    }
}

impl TicketView {
    pub fn read(v: &Value) -> Option<TicketView> {
        v["key"].is_string().then(|| TicketView {
            ticket: Ticket::read(v),
            original: s(&v["original"]),
            comments: all(&v["comments"], comment),
            files: all(&v["attachments"], |a| (s(&a["name"]), s(&a["trouble"]))),
            history: all(&v["events"], |e| e.clone())
                .iter()
                .filter(|e| e["kind"] == "status" || e["kind"] == "close_refused")
                .map(|e| (s(&e["status"]), by_whom(&s(&e["by"]), &s(&e["who"]), e["kind"] == "status"), num(&e["at"])))
                .collect(),
            times: ["first_reply", "taken_on", "closed"].map(|k| opt_num(&v["times"][k]["after"])),
        })
    }
}

/// Who said it, in words.
fn voice(c: &str) -> &'static str {
    match c {
        "client" => "Client",
        "ai" => "AI",
        "owner" => "You",
        _ => "k0",
    }
}

/// Who made a line of the history, in words: the side, then the name when there is one. With
/// `moved` false it asked to close the ticket after the work had started, and nothing moved.
fn by_whom(by: &str, who: &str, moved: bool) -> String {
    if !moved {
        return format!("{} asked to close it, but the work had started", if who.is_empty() { "The client" } else { who });
    }
    match (by, who) {
        ("owner", _) => "You".into(),
        ("api", "") => "A program".into(),
        ("api", who) => who.into(),
        (by, "") => voice(by).into(),
        (by, who) => format!("{}  ·  {who}", voice(by)),
    }
}

/// How long something took, in the biggest unit that says it.
fn took(ms: i64) -> String {
    let m = ms / 60_000;
    match m {
        0 => "under a minute".into(),
        1..60 => format!("{m} min"),
        60..2880 => format!("{} h", m / 60),
        _ => format!("{} days", m / 1440),
    }
}

/// Only what a browser should be handed: whatever a row says, nothing else is opened.
fn opens(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.starts_with("https://") || u.starts_with("http://")
}

fn pill(status: &str, l: &Look) -> Div {
    let colour = match status {
        "New" => "IDLE",
        "Needs info" | "Blocked" => "ASK",
        "In evaluation" | "Accepted" => "PLANNING",
        "In progress" | "In release" => "WORKING",
        "Online" | "Answered" | "Validated" => "COMPLETED",
        _ => "OUT",
    };
    div()
        .flex_none()
        .px(px(9.))
        .py(px(1.))
        .rounded_full()
        .bg(l.status(colour))
        .text_color(l.note_ink)
        .text_size(l.t(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(status.to_string())
}

fn link<I: Into<ElementId>>(id: I, k: &Link, whole: bool, l: &Look) -> impl IntoElement + use<I> {
    let url = k.url.clone();
    div()
        .id(id)
        .test_support()
        .max_w_full()
        .truncate()
        .text_size(l.t(13.))
        .border_b_1()
        .border_color(l.line)
        .cursor_pointer()
        .hover(|d| d.text_color(l.keep))
        .tooltip(tip(k.url.clone()))
        .child(if whole { format!("{}  {}", k.label, k.url) } else { k.label.clone() })
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            if opens(&url) {
                cx.open_url(&url)
            }
        })
}

/// How often the list is asked for again while it is in front.
const AGAIN: Duration = Duration::from_secs(5);

impl BoardView {
    /// Tickets on the bar's switch, or back to what was there.
    pub fn set_tickets(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.tickets = on;
        self.prefs.roadmap = self.prefs.roadmap && !on;
        self.prefs.save();
        if on {
            self.load_tickets(true, cx);
        }
        cx.notify();
    }

    /// One repository's tickets, wherever the board was; every one of them for `""`.
    pub fn show_tickets(&mut self, repo: &str, cx: &mut Context<Self>) {
        self.prefs.lane = None;
        self.prefs.repo = repo.to_string();
        self.tickets = None;
        self.set_tickets(true, cx);
    }

    pub fn is_tickets(&self) -> bool {
        self.backlog() && self.prefs.tickets
    }

    /// Asks for the tickets of the repository the board is filtered to, or of all of them.
    pub(crate) fn load_tickets(&mut self, now: bool, cx: &mut Context<Self>) {
        if !now && self.tickets_at.is_some_and(|t| t.elapsed() < AGAIN) {
            return;
        }
        self.tickets_at = Some(Instant::now());
        let repo = self.prefs.repo.clone();
        let (client, asked) = (self.client.clone(), repo.clone());
        let reading = cx.background_executor().spawn(async move { client.tickets(&asked) });
        cx.spawn(async move |this, cx| {
            let answer = reading.await;
            let _ = this.update(cx, |this, cx| {
                if this.prefs.repo != repo {
                    return;
                }
                match answer {
                    Ok(v) => {
                        this.tickets = Some(all(&v, Ticket::read));
                        this.tickets_trouble = None;
                    }
                    Err(e) => this.tickets_trouble = Some(e.said),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn open_side_ticket(&mut self, key: &str, cx: &mut Context<Self>) {
        if matches!(&self.side, Some(Side::Ticket(o)) if o == key) {
            return self.shut_side(cx);
        }
        self.open_side(Side::Ticket(key.to_string()), cx);
    }

    pub(crate) fn render_tickets(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = Look::of(cx);
        let page = div().id("tickets").test_support().size_full().overflow_y_scroll().px(px(28.)).pt(px(22.)).pb(px(60.));
        let Some(every) = self.tickets.clone() else {
            if self.tickets_at.is_none() {
                self.load_tickets(true, cx);
            }
            let said = self.tickets_trouble.clone().unwrap_or_else(|| "Reading the tickets…".into());
            return page.child(div().text_color(l.muted).child(said)).into_any_element();
        };
        let shown: Vec<Ticket> = every
            .iter()
            .filter(|t| {
                !self.prefs.hidden_types.contains(&t.kind) && self.prefs.module.as_ref().is_none_or(|m| *m == t.module)
            })
            .cloned()
            .collect();
        let open = match &self.side {
            Some(Side::Ticket(k)) => k.clone(),
            _ => String::new(),
        };
        // With a panel beside it and not much window, the panel is where links and story are read.
        let wide = self.side.is_none() || window.viewport_size().width > px(1250.);
        let name = if self.prefs.repo.is_empty() { "Tickets".to_string() } else { format!("{} — tickets", self.name_of(&self.prefs.repo)) };
        let head = div()
            .pb(px(8.))
            .border_b_1()
            .border_color(l.line)
            .flex()
            .items_baseline()
            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(l.t(crate::look::COLUMN_NAME + 4.)).text_color(l.heading).child(name))
            .child(div().ml_auto().text_size(l.t(13.)).text_color(l.muted).child(match shown.len() {
                1 => "1 ticket".to_string(),
                n => format!("{n} tickets"),
            }));
        let page = page.child(head);
        if shown.is_empty() {
            let said = if every.is_empty() { "No client has asked for anything here yet." } else { "Nothing here: the filters have put it all away." };
            return page.child(div().mt(px(14.)).text_color(l.muted).child(said)).into_any_element();
        }
        page.children(shown.iter().map(|t| self.ticket_row(t, t.key == open, wide, &l, cx))).into_any_element()
    }

    fn ticket_row(&self, t: &Ticket, open: bool, wide: bool, l: &Look, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let key = t.key.clone();
        div()
            .id(SharedString::from(format!("ticket-{}", t.key)))
            .test_support()
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(8.))
            .py(px(9.))
            .border_b_1()
            .border_color(l.line)
            .cursor_pointer()
            .when(open, |d| d.bg(l.hover))
            .hover(|d| d.bg(l.hover))
            .child(div().flex_none().w(px(52.)).font_family(l.mono()).font_weight(FontWeight::BOLD).text_size(l.t(13.)).child(t.key.clone()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_size(l.t(15.)).font_weight(FontWeight::SEMIBOLD).child(t.title.clone()))
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .text_size(l.t(13.))
                            .text_color(l.muted)
                            .when_some(t.blocks(), |d, why| d.child(div().flex_none().text_color(l.alert).font_weight(FontWeight::SEMIBOLD).child(why)))
                            .child(div().min_w_0().truncate().child(t.facts())),
                    ),
            )
            .when(wide, |d| {
                let more = t.links.len().saturating_sub(3);
                d.child(
                    div()
                        .flex_none()
                        .w(px(150.))
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .children(t.links.iter().take(3).enumerate().map(|(i, k)| link(SharedString::from(format!("link-{}-{i}", t.key)), k, false, l)))
                        .when(more > 0, |d| d.child(div().text_size(l.t(13.)).text_color(l.muted).child(format!("+{more}")))),
                )
            })
            .child(div().flex_none().w(px(112.)).flex().child(pill(&t.status, l)))
            .when(wide, |d| d.child(div().flex_none().w(px(58.)).children(t.story.as_ref().map(|s| self.story_chip("row", &t.key, s, l, cx)))))
            .on_click(cx.listener(move |this, _, _, cx| this.open_side_ticket(&key, cx)))
    }

    fn story_chip(&self, place: &str, of: &str, story: &(i64, String), l: &Look, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = story.0;
        div()
            .id(SharedString::from(format!("ticket-story-{place}-{of}")))
            .test_support()
            .font_family(l.mono())
            .text_size(l.t(13.))
            .cursor_pointer()
            .hover(|d| d.text_color(l.keep))
            .tooltip(tip("The story that does the work"))
            .child(story.1.clone())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_side_story(id, cx)
            }))
    }

    /// The tickets a story works for, in its own panel.
    pub(crate) fn tickets_of_story(&self, tickets: &[Ticket], l: &Look, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div().child(h3("TICKETS", l)).children(tickets.iter().map(|t| {
            let key = t.key.clone();
            div()
                .id(SharedString::from(format!("story-ticket-{}", t.key)))
                .test_support()
                .py(px(8.))
                .border_t_1()
                .border_color(l.line)
                .cursor_pointer()
                .hover(|d| d.bg(l.hover))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .child(div().flex_none().font_family(l.mono()).font_weight(FontWeight::BOLD).text_size(l.t(13.)).child(t.key.clone()))
                        .child(pill(&t.status, l))
                        .child(div().min_w_0().truncate().text_size(l.t(14.)).child(t.requester.clone())),
                )
                .children(t.last.as_ref().map(|c| {
                    let said = c.text.split_whitespace().collect::<Vec<_>>().join(" ");
                    div().mt(px(3.)).truncate().text_size(l.t(13.5)).text_color(l.muted).child(format!("{}: {said}", voice(&c.voice)))
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.open_side_ticket(&key, cx)))
        }))
    }

    pub(crate) fn ticket_panel(&mut self, l: &Look, cx: &mut Context<Self>) -> impl IntoElement {
        let close = div()
            .id("panel-close")
            .test_support()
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
            .on_click(cx.listener(|this, _, _, cx| this.shut_side(cx)));
        let Some(v) = self.ticket_view.clone() else {
            let said = self.ticket_gone.clone().unwrap_or_else(|| "Reading the ticket…".into());
            return div().relative().child(div().text_color(l.muted).child(said)).child(close).into_any_element();
        };
        let t = &v.ticket;
        let quiet = |said: String| div().text_size(l.t(13.)).text_color(l.muted).child(said);
        let times: Vec<String> = [("First reply", v.times[0]), ("Taken on", v.times[1]), ("Closed", v.times[2])]
            .into_iter()
            .filter_map(|(what, ms)| ms.map(|ms| format!("{what} in {}", took(ms))))
            .collect();
        div()
            .id("ticket-panel")
            .test_support()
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
                            .items_center()
                            .gap(px(10.))
                            .child(div().font_family(l.mono()).font_weight(FontWeight::BOLD).text_size(l.t(17.)).child(t.key.clone()))
                            .child(pill(&t.status, l))
                            .children(t.story.as_ref().map(|s| self.story_chip("panel", &t.key, s, l, cx))),
                    )
                    .child(div().mt(px(6.)).text_size(l.t(20.)).font_weight(FontWeight::SEMIBOLD).child(t.title.clone()))
                    .child(div().mt(px(6.)).child(quiet(t.facts())))
                    .when_some(t.blocks(), |d, why| {
                        d.child(div().mt(px(4.)).text_size(l.t(13.)).font_weight(FontWeight::SEMIBOLD).text_color(l.alert).child(why))
                    })
                    .child(close),
            )
            .when(!v.original.is_empty(), |d| d.child(h3("WHAT THEY WROTE", l)).child(div().text_size(l.t(15.)).child(v.original.clone())))
            .when(!t.links.is_empty(), |d| {
                d.child(h3("LINKS", l)).child(
                    div().flex().flex_col().items_start().gap(px(7.)).children(t.links.iter().enumerate().map(|(i, k)| link(("ticket-link", i), k, true, l))),
                )
            })
            .when(!v.files.is_empty(), |d| {
                d.child(h3("FILES", l)).children(v.files.iter().map(|(name, trouble)| {
                    div()
                        .py(px(3.))
                        .child(div().truncate().text_size(l.t(14.)).child(name.clone()))
                        .when(!trouble.is_empty(), |d| d.child(quiet(trouble.clone())))
                }))
            })
            .child(h3("COMMENTS", l))
            .when(v.comments.is_empty(), |d| d.child(quiet("Nobody has written yet.".into())))
            .children(v.comments.iter().map(|c| {
                let who = if c.author.is_empty() { voice(&c.voice).to_string() } else { format!("{}  ·  {}", voice(&c.voice), c.author) };
                div()
                    .py(px(9.))
                    .border_t_1()
                    .border_color(l.line)
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_size(l.t(13.))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(who))
                            .child(div().text_color(l.muted).child(when(c.at))),
                    )
                    .child(div().mt(px(3.)).text_size(l.t(15.)).child(c.text.clone()))
            }))
            .child(h3("HISTORY", l))
            .children(v.history.iter().map(|(status, by, at)| {
                div()
                    .py(px(3.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .when(!status.is_empty(), |d| d.child(div().flex_none().w(px(112.)).flex().child(pill(status, l))))
                    .child(div().min_w_0().child(quiet(format!("{}  ·  {by}", when(*at)))))
            }))
            .when(!times.is_empty(), |d| d.child(div().mt(px(10.)).child(quiet(times.join("  ·  ")))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Ticket, TicketView, opens, took};
    use serde_json::json;

    #[test]
    fn a_ticket_is_read_from_the_servers_answer() {
        let t = Ticket::read(&json!({"key": "T4", "blocking": true, "blocking_scope": "everyone", "story": null, "last_comment": null}));
        assert_eq!((t.blocks(), &t.story, &t.last), (Some("Blocking, for everyone"), &None, &None));
        assert!(TicketView::read(&json!(null)).is_none());
        let v = TicketView::read(&json!({"key": "T4", "events": [{"kind": "reopened", "at": 1}, {"kind": "status", "status": "New", "by": "client", "at": 2}],
            "times": {"first_reply": {"at": 5, "after": 7_200_000}, "taken_on": null}})).unwrap();
        assert_eq!((v.history.len(), v.times), (1, [Some(7_200_000), None, None]));
    }

    #[test]
    fn the_history_says_who() {
        let v = TicketView::read(&json!({"key": "T4", "events": [
            {"kind": "status", "status": "New", "by": "owner", "who": "Alessio", "at": 1},
            {"kind": "validated", "by": "client", "who": "Maria", "at": 2},
            {"kind": "status", "status": "Validated", "by": "client", "who": "Maria", "at": 2},
            {"kind": "status", "status": "Closed", "by": "api", "who": "Night job", "at": 3},
            {"kind": "status", "status": "Closed", "by": "client", "who": "", "at": 4},
            {"kind": "close_refused", "by": "k0", "who": "Maria", "at": 5}]}))
        .unwrap();
        let said: Vec<&str> = v.history.iter().map(|h| h.1.as_str()).collect();
        assert_eq!(said, ["You", "Client  ·  Maria", "Night job", "Client", "Maria asked to close it, but the work had started"]);
    }

    #[test]
    fn durations_and_addresses() {
        assert_eq!([took(10), took(60_000 * 5), took(3_600_000 * 30), took(86_400_000 * 3)], ["under a minute", "5 min", "30 h", "3 days"]);
        assert!(opens("HTTPS://x.y") && !opens("file:///etc/passwd") && !opens("k0://x"));
    }
}

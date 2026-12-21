//! k0 in the car: what is said, what is on the screen, and what goes to the Mac.
//!
//! CarPlay draws the screens and the phone speaks and listens; everything in between is decided
//! here, so that it is the same code whatever draws it, and can be tried without a car. An event
//! goes in — the first screen as the Mac sees it, what was pressed, what was heard, that k0 has
//! finished speaking — and out comes the screen, what to say, whether to listen, and what to ask
//! of the Mac. Nothing here touches the network.
//!
//! The rules are `docs/mockup` (`#car`) and the skill `k0-ui-mobile`: nothing is said until
//! something is pressed, unless Continuous is on; then only who is blocked, the longest wait first,
//! never interrupting. A plan, a permission or a closing goes only with a clear yes to that very
//! question, decided here and not by a model.
//!
//! What is said is understood twice over. Numbers, yes, no, later and stop are understood here, at
//! once. Anything else is asked of the Claude kept warm on the Mac (`think`), which answers the
//! driver or says what it thinks they want; [`Car::proposed`] decides what of that is done. When it
//! does not answer, the words are taken as they are ([`Car::plainly`]).

use std::collections::HashMap;

use k0_engine::conversation::{AskKind, Item};
use serde_json::{Value, json};

use crate::Talk;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Lang {
    En,
    It,
}

/// What k0 says, in the phone's language.
fn t(lang: Lang, en: &str, it: &str) -> String {
    (if lang == Lang::It { it } else { en }).to_string()
}

const GROUPS: [&str; 3] = ["approve", "answer", "finished"];
const TYPES: [&str; 5] = ["Bug", "Feature", "Change", "Question", "Chore"];

#[derive(Clone, PartialEq, Debug)]
enum Screen {
    Home,
    List(&'static str),
    Choices,
    Voice,
}

/// What a session is asked about, read off its conversation when k0 opens it.
#[derive(Clone, PartialEq, Debug)]
enum Need {
    /// The questions, each with its choices, and the answers gathered so far.
    Questions {
        id: String,
        qs: Vec<(String, Vec<String>, bool)>,
        at: usize,
        said: Vec<(String, String)>,
    },
    Plan {
        id: String,
    },
    Permission {
        id: String,
    },
    Stopped,
    Turn,
    Review,
    /// Its conversation is not here yet.
    Loading,
}

#[derive(Clone, PartialEq, Debug)]
enum Topic {
    Session {
        key: String,
        need: Need,
    },
    /// A new story, a step at a time: what, where, what kind, then a yes.
    Story {
        text: String,
        title: Option<String>,
        repo: Option<(String, String)>,
        kind: Option<String>,
        made: bool,
    },
    /// Talk was pressed: k0 listens first.
    Talk,
    /// Something to say, and then nothing to wait for.
    Said,
}

pub struct Car {
    lang: Lang,
    /// Whether the driver has spoken: until then k0 speaks the language of the session.
    heard_them: bool,
    /// What was said and is being thought about, and which time it is: a late answer is not taken.
    thinking: Option<String>,
    thought: usize,
    /// The last thing k0 said, and whether it has heard itself: then it cannot be spoken over.
    said: String,
    heard_itself: bool,
    stories: Vec<Value>,
    repos: Vec<(String, String)>,
    /// The sessions followed live: who is blocked, so that a question is known before it is opened.
    talks: HashMap<String, Talk>,
    screen: Screen,
    topic: Option<Topic>,
    title: String,
    buttons: Vec<&'static str>,
    listening: bool,
    /// What comes once k0 has finished saying the last thing.
    then_listen: bool,
    cont: bool,
    /// Put off with Later or No, until the session moves on.
    later: Vec<(String, String)>,
    served: usize,
    quiet_said: bool,
    away: bool,
    picks: Vec<usize>,
    /// The choices Show choices opens, and whether more than one can be picked.
    choices: Vec<String>,
    many: bool,
    asked: usize,
    // What goes out with the next answer.
    say: Option<String>,
    send: Vec<Value>,
    follow: Vec<String>,
}

impl Default for Car {
    fn default() -> Self {
        Car {
            lang: Lang::En,
            heard_them: false,
            thinking: None,
            thought: 0,
            said: String::new(),
            heard_itself: false,
            stories: Vec::new(),
            repos: Vec::new(),
            talks: HashMap::new(),
            screen: Screen::Home,
            topic: None,
            title: String::new(),
            buttons: Vec::new(),
            listening: false,
            then_listen: false,
            cont: false,
            later: Vec::new(),
            served: 0,
            quiet_said: false,
            away: false,
            picks: Vec::new(),
            choices: Vec::new(),
            many: false,
            asked: 0,
            say: None,
            send: Vec::new(),
            follow: Vec::new(),
        }
    }
}

// ── Reading the first screen ─────────────────────────────────────────────────

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

fn group_of(story: &Value) -> Option<&'static str> {
    match s(story, "stand") {
        "approve" => Some("approve"),
        "ask" | "stopped" => Some("answer"),
        "turn" => Some("finished"),
        _ if s(story, "state") == "Review" => Some("finished"),
        _ => None,
    }
}

fn spoken(story: &Value) -> String {
    s(story, "title").replace('-', " ")
}

fn since(story: &Value) -> String {
    story["since"].to_string()
}

impl Car {
    fn group(&self, g: &str) -> Vec<&Value> {
        let mut l: Vec<&Value> = self.stories.iter().filter(|s| group_of(s) == Some(g)).collect();
        // The longest wait first.
        l.sort_by_key(|s| s["since"].as_i64().unwrap_or(i64::MAX));
        l
    }

    /// Who is blocked, the longest wait first, leaving out what was put off and has not moved since.
    fn blocked(&self) -> Vec<&Value> {
        let mut l: Vec<&Value> = self
            .stories
            .iter()
            .filter(|s| matches!(group_of(s), Some("approve" | "answer")))
            .filter(|s| !self.later.iter().any(|(k, at)| k == self::s(s, "key") && *at == since(s)))
            .collect();
        l.sort_by_key(|s| s["since"].as_i64().unwrap_or(i64::MAX));
        l
    }

    fn story(&self, key: &str) -> Option<&Value> {
        self.stories.iter().find(|s| self::s(s, "key") == key)
    }

    fn who(&self, story: &Value) -> String {
        format!("{}, in {}", spoken(story), s(story, "repo"))
    }

    // ── Going in ─────────────────────────────────────────────────────────────

    /// One event in, the whole car out.
    pub fn call(&mut self, ev: &Value) -> Value {
        if let Some(l) = ev["lang"].as_str() {
            // Whisper's names and the phones': "italian", "it-IT". Any other language changes nothing.
            match l.get(..2) {
                Some("it") => self.lang = Lang::It,
                Some("en") => self.lang = Lang::En,
                _ => {}
            }
        }
        self.heard_them |= ev["heard"].as_str().is_some_and(|h| words(h).len() > 1);
        if ev.get("home").is_some() {
            self.home(&ev["home"]);
        } else if ev.get("history").is_some() {
            self.history(&ev["history"]);
        } else if ev.get("event").is_some() {
            self.event(&ev["event"]);
        } else if let Some(a) = ev["away"].as_bool() {
            self.away = a;
            if a {
                self.listening = false;
            }
        } else if let Some(a) = ev["tap"].as_str() {
            self.tap(a, &ev["x"]);
        } else if let Some(what) = ev["deaf"].as_str() {
            // Nothing can be heard: said once, and the screen is still there to be pressed.
            self.cont = false;
            let why = if what == "mic" {
                t(self.lang, "I have no microphone here. The buttons still work.", "Qui non ho il microfono. I pulsanti funzionano lo stesso.")
            } else {
                t(self.lang, "Your Mac isn't writing down what you say. The buttons still work.", "Il tuo Mac non scrive quello che dici. I pulsanti funzionano lo stesso.")
            };
            self.utter(Topic::Said, why, false);
        } else if ev["over"] == true && ev["heard"].as_str().is_some_and(|h| self.itself(h)) {
            // It heard its own voice, and stopped for it: said again, and from now on only a touch stops it.
            self.heard_itself = true;
            let listen = !matches!(self.topic, Some(Topic::Said));
            self.speak(self.said.clone(), listen);
        } else if let Some(h) = ev["heard"].as_str() {
            self.listening = false;
            self.heard(h.trim());
        } else if ev["spoken"] == true {
            self.spoken();
        } else if ev["interrupt"] == true {
            self.interrupted();
        } else if ev.get("done").is_some() {
            self.done(&ev["done"]);
        }
        self.as_they_ask();
        self.out()
    }

    /// Where a blocked session stands is told by what it asks, which is heard live: a plan and a
    /// permission are to approve, a question to answer, whatever the board made of it.
    fn as_they_ask(&mut self) {
        for i in 0..self.stories.len() {
            if !matches!(s(&self.stories[i], "stand"), "ask" | "approve") {
                continue;
            }
            if let Some(a) = self.open_ask(s(&self.stories[i], "session")) {
                self.stories[i]["stand"] = if matches!(a.kind, AskKind::Questions(_)) { "ask" } else { "approve" }.into();
            }
        }
    }

    fn home(&mut self, h: &Value) {
        if h["same"] == true {
            return;
        }
        self.away = false;
        self.stories = h["stories"].as_array().cloned().unwrap_or_default();
        self.repos = h["repos"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| (s(r, "name").to_string(), s(r, "path").to_string()))
            .collect();
        // Who is blocked is followed live, so that k0 never makes you wait for what it asks.
        self.follow = self
            .stories
            .iter()
            .filter(|st| matches!(group_of(st), Some("approve" | "answer")))
            .map(|st| s(st, "session").to_string())
            .filter(|x| !x.is_empty())
            .collect();
        self.follow_topic();
        self.talks.retain(|k, _| self.follow.contains(k));
        self.later.retain(|(k, at)| self.stories.iter().any(|s| self::s(s, "key") == k && since(s) == *at));
        // Only out of the quiet: never over a list somebody is looking at.
        if self.cont && self.topic.is_none() && self.screen == Screen::Home {
            self.next_blocked();
        }
    }

    /// The past of a followed session, read once when it starts being followed.
    fn history(&mut self, h: &Value) {
        let session = s(h, "session").to_string();
        let talk = self.talks.entry(session.clone()).or_default();
        talk.call(
            &json!({"do": "history", "lines": h["lines"], "model": h["model"], "effort": h["effort"], "cwd": h["cwd"]}),
        );
        self.arrived(&session);
    }

    /// What a followed session's stream said.
    fn event(&mut self, e: &Value) {
        let session = s(e, "session").to_string();
        self.talks.entry(session.clone()).or_default().call(&json!({"do": "event", "event": e["event"]}));
        self.arrived(&session);
    }

    /// k0 was waiting on this conversation to go on.
    fn arrived(&mut self, session: &str) {
        if let Some(Topic::Session { key, need: Need::Loading }) = &self.topic
            && self.story(key).is_some_and(|st| s(st, "session") == session)
            && self.open_ask(session).is_some()
        {
            let key = key.clone();
            self.open(&key, false);
        }
    }

    fn open_ask(&self, session: &str) -> Option<k0_engine::conversation::Ask> {
        let talk = &self.talks.get(session)?.talk;
        match &talk.items[talk.open_ask()?] {
            Item::Ask(a) => Some(a.clone()),
            _ => None,
        }
    }

    fn tap(&mut self, a: &str, x: &Value) {
        let x = x.as_str().unwrap_or_default();
        match a {
            "home" | "stop" => self.stop(),
            "hush" => self.interrupted(),
            "group" => {
                self.stop_talking();
                self.screen = GROUPS.iter().find(|g| **g == x).map_or(Screen::Home, |g| Screen::List(g));
            }
            "item" => self.open(x, true),
            "new" => self.new_story(),
            "talk" => {
                self.stop_talking();
                self.topic = Some(Topic::Talk);
                self.voice(t(self.lang, "Listening", "Ti ascolto"), vec!["stop"]);
                self.listening = true;
            }
            "continuous" => {
                if self.cont {
                    self.stop();
                } else {
                    self.drive();
                }
            }
            "yes" => self.heard("yes"),
            "no" => self.heard("no"),
            "later" => self.put_off(),
            "choices" => {
                self.stop_talking_keep_topic();
                self.picks.clear();
                self.screen = Screen::Choices;
            }
            "back" => {
                self.screen = Screen::Voice;
                self.listening = true;
            }
            "pick" => {
                let Ok(i) = x.parse::<usize>() else { return };
                if self.many {
                    if let Some(p) = self.picks.iter().position(|p| *p == i) {
                        self.picks.remove(p);
                    } else {
                        self.picks.push(i);
                        self.picks.sort_unstable();
                    }
                } else {
                    self.screen = Screen::Voice;
                    self.picked(vec![i], String::new());
                }
            }
            "send" => {
                let p = std::mem::take(&mut self.picks);
                self.screen = Screen::Voice;
                self.picked(p, String::new());
            }
            "else" => {
                self.screen = Screen::Voice;
                self.listening = true;
                self.choices.clear();
            }
            _ => {}
        }
    }

    /// Said or pressed, it stops everything: Continuous too, until it is turned on again.
    fn stop(&mut self) {
        self.cont = false;
        self.go_home();
    }

    /// Somebody spoke over k0, or touched the wave: it is quiet at once, and listens.
    fn interrupted(&mut self) {
        if self.screen != Screen::Voice || self.thinking.is_some() {
            return;
        }
        if matches!(self.topic, Some(Topic::Said) | None) {
            self.topic = Some(Topic::Talk);
        }
        self.say = None;
        self.then_listen = false;
        self.listening = true;
    }

    fn spoken(&mut self) {
        if self.thinking.is_some() {
            return;
        }
        if std::mem::take(&mut self.then_listen) {
            self.listening = true;
            return;
        }
        // The exchange is over, unless k0 is waiting for a conversation to arrive.
        if !matches!(self.topic, Some(Topic::Session { need: Need::Loading, .. })) {
            self.topic = None;
            if self.cont {
                if !self.next_blocked() {
                    self.quiet();
                }
            } else {
                self.screen = Screen::Home;
            }
        }
    }

    fn done(&mut self, d: &Value) {
        let tag = s(d, "tag");
        if let Some(n) = tag.strip_prefix("think-") {
            // Of something said before the last, or before a button was pressed: nobody waits for it.
            if n.parse() != Ok(self.thought) {
                return;
            }
            let Some(h) = self.thinking.take() else { return };
            return if d["ok"] == true { self.proposed(&h, &d["body"]) } else { self.plainly(&h) };
        }
        if d["ok"] != true {
            let why = s(d, "why");
            self.utter(
                Topic::Said,
                format!("{} {why}", t(self.lang, "I couldn't do it:", "Non ci sono riuscito:")),
                false,
            );
            return;
        }
        // A story just made: now it starts planning.
        if tag == "story"
            && let Some(id) = d["body"]["id"].as_i64()
        {
            self.send.push(json!({"tag": "start", "method": "POST", "path": format!("/api/story/{id}/start"), "body": {"command": "k0-plan"}}));
        }
    }

    // ── Opening a session ────────────────────────────────────────────────────

    fn open(&mut self, key: &str, first: bool) {
        let Some(st) = self.story(key).cloned() else { return self.go_home() };
        let session = s(&st, "session").to_string();
        let who = self.who(&st);
        let summary = [s(&st, "spoken"), s(&st, "wants")]
            .into_iter()
            .find(|w| !w.trim().is_empty())
            .unwrap_or_default()
            .trim()
            .to_string();
        let ask = self.open_ask(&session);
        let need = match (s(&st, "stand"), ask) {
            ("stopped", _) => Need::Stopped,
            (_, Some(a)) => match a.kind {
                AskKind::Questions(qs) => Need::Questions {
                    id: a.request_id,
                    qs: qs
                        .into_iter()
                        .map(|q| (q.text, q.choices.into_iter().map(|c| c.label).collect(), q.many))
                        .collect(),
                    at: 0,
                    said: Vec::new(),
                },
                AskKind::Plan(_) => Need::Plan { id: a.request_id },
                AskKind::Permission { .. } => Need::Permission { id: a.request_id },
            },
            ("ask" | "approve", None) if !session.is_empty() => Need::Loading,
            ("turn", _) => Need::Turn,
            _ if s(&st, "state") == "Review" => Need::Review,
            _ => Need::Turn,
        };
        if !self.heard_them {
            self.lang = lang_of(&format!("{summary} {}", self.detail(&st, &need))).unwrap_or(self.lang);
        }
        let l = self.lang;
        let next = if self.cont && self.served > 1 && first { t(l, "Next. ", "La prossima. ") } else { String::new() };
        let head = if first { format!("{next}{who}, ") } else { String::new() };
        let (said, buttons, listen) = match &need {
            Need::Loading => (
                format!("{head}{summary}"),
                vec!["later", "stop"],
                false,
            ),
            Need::Stopped => (
                format!(
                    "{head}{}",
                    t(l, "stopped halfway. Shall I tell it to go on?", "si è fermata a metà. Le dico di continuare?")
                ),
                self.yes_no(),
                true,
            ),
            Need::Plan { .. } => (
                format!(
                    "{head}{} {summary} {}",
                    t(l, "has its plan ready.", "ha pronto il piano."),
                    t(
                        l,
                        "Shall I approve it, and let it go ahead without asking you?",
                        "Lo approvo, e la lascio andare avanti senza chiederti niente?"
                    )
                ),
                self.yes_no(),
                true,
            ),
            Need::Permission { .. } => (
                format!(
                    "{head}{} {summary} {}",
                    t(l, "needs a permission.", "chiede un permesso."),
                    t(l, "Shall I allow it, this once?", "Lo permetto, solo per questa volta?")
                ),
                self.yes_no(),
                true,
            ),
            Need::Questions { qs, .. } => {
                let intro = if qs.len() > 1 {
                    format!(
                        "{} {}",
                        t(l, &format!("has {} questions.", qs.len()), &format!("ha {} domande.", qs.len())),
                        t(l, "The first:", "La prima:")
                    )
                } else {
                    t(l, "asks:", "chiede:")
                };
                let (q, c, many) = qs[0].clone();
                self.offer(&c, many);
                (
                    format!("{head}{intro} {q} {}", self.read_out(&c, many)),
                    vec![
                        "choices",
                        "later",
                    ],
                    true,
                )
            }
            Need::Turn => (
                format!(
                    "{head}{} {summary} {}",
                    t(l, "has finished.", "ha finito."),
                    t(l, "What shall I tell it?", "Cosa le dico?")
                ),
                vec!["later", "stop"],
                true,
            ),
            Need::Review => (
                format!(
                    "{head}{} {} {}",
                    t(l, "is in review.", "è in revisione."),
                    s(&st, "about"),
                    t(l, "Shall I close the story?", "Chiudo la storia?")
                ),
                self.yes_no(),
                true,
            ),
        };
        self.topic = Some(Topic::Session { key: key.to_string(), need });
        self.follow_topic();
        self.title = format!("{} · {}", spoken(&st), s(&st, "repo"));
        self.buttons = buttons;
        self.screen = Screen::Voice;
        self.speak(said, listen);
    }

    fn read_out(&self, choices: &[String], many: bool) -> String {
        let n = |i: usize| match self.lang {
            Lang::En => {
                ["One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight"].get(i).copied().unwrap_or("Next")
            }
            Lang::It => {
                ["Uno", "Due", "Tre", "Quattro", "Cinque", "Sei", "Sette", "Otto"].get(i).copied().unwrap_or("Poi")
            }
        };
        let l: Vec<String> = choices
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{}, {}.", n(i), c.replace(" (Recommended)", "")))
            .collect();
        let end = match (self.lang, many) {
            (Lang::En, false) => "Which one? Or tell me something else.",
            (Lang::En, true) => "Which ones? Or tell me something else.",
            (Lang::It, false) => "Quale? Oppure dimmi qualcos'altro.",
            (Lang::It, true) => "Quali? Oppure dimmi qualcos'altro.",
        };
        format!("{} {end}", l.join(" "))
    }

    fn offer(&mut self, choices: &[String], many: bool) {
        self.choices = choices.to_vec();
        self.many = many;
        self.picks.clear();
    }

    // ── What was heard ───────────────────────────────────────────────────────

    fn heard(&mut self, h: &str) {
        let Some(topic) = self.topic.clone() else { return };
        self.thinking = None;
        if h.is_empty() {
            // Nothing said: in Continuous it waits for later, otherwise k0 stops listening.
            return if self.cont && matches!(topic, Topic::Session { .. }) { self.put_off() } else { self.over() };
        }
        if stop(h) {
            return self.stop();
        }
        // What Whisper writes for a lone "Sì": the letter it sounds like. Nothing else is meant by it
        // when k0 has just asked, in Italian, for a yes or a no.
        let asked = match &topic {
            Topic::Session { need, .. } => matches!(need, Need::Plan { .. } | Need::Permission { .. } | Need::Stopped | Need::Review),
            Topic::Story { text, repo, kind, .. } => !text.is_empty() && repo.is_some() && kind.is_some(),
            _ => false,
        };
        let h = if asked && self.lang == Lang::It && words(h) == ["c"] { "sì" } else { h };
        let at_once = match &topic {
            Topic::Talk | Topic::Said => false,
            Topic::Story { text, repo, kind, .. } => match (text.is_empty(), repo, kind) {
                (true, ..) => false,
                (_, None, _) => numbers(h, self.repos.len()).is_some() || named(h, &self.repos).is_some(),
                (_, _, None) => TYPES.iter().any(|ty| words(h).contains(&kind_word(ty, self.lang))),
                _ => yes(h) || no(h),
            },
            Topic::Session { need, .. } => {
                later(h)
                    || match need {
                        Need::Questions { qs, at, .. } => {
                            numbers(h, qs[*at].1.len()).is_some() || label(h, &qs[*at].1).is_some()
                        }
                        Need::Turn => go(h),
                        Need::Loading => false,
                        _ => yes(h) || no(h),
                    }
            }
        };
        if at_once { self.plainly(h) } else { self.think(h) }
    }

    /// What was said, taken as it is: a number, a yes, or whole words when Claude is not there.
    fn plainly(&mut self, h: &str) {
        let Some(topic) = self.topic.clone() else { return };
        match topic {
            Topic::Talk | Topic::Said => self.asked_first(h),
            Topic::Story { .. } => self.story_heard(h),
            Topic::Session { key, need } => {
                if later(h) {
                    return self.put_off();
                }
                let Some(st) = self.story(&key).cloned() else { return self.go_home() };
                self.act(&st, h, need);
                self.dealt_with(&st);
            }
        }
    }

    /// Done with, until it moves on.
    fn dealt_with(&mut self, st: &Value) {
        if !self.send.is_empty() {
            self.later.push((s(st, "key").to_string(), since(st)));
        }
    }

    // ── The Claude on the Mac ────────────────────────────────────────────────

    fn think(&mut self, h: &str) {
        self.thought += 1;
        self.thinking = Some(h.to_string());
        self.send.push(
            json!({"tag": format!("think-{}", self.thought), "method": "POST", "path": "/api/drive/turn", "wait": 7,
            "body": {"said": h, "lang": if self.lang == Lang::It { "it" } else { "en" }, "state": self.state()}}),
        );
    }

    /// What is in front of the driver, for Claude to answer from.
    fn state(&self) -> Value {
        let brief = |g: &str| -> Vec<Value> {
            self.group(g).iter().take(12).map(|st| json!({"key": s(st, "key"), "name": spoken(st), "repo": s(st, "repo"), "needs": self.wants(st)})).collect()
        };
        let mut waiting = brief("approve");
        waiting.extend(brief("answer"));
        let now = match &self.topic {
            Some(Topic::Session { key, need }) => self.story(key).map(|st| {
                let needs = match need {
                    Need::Questions { .. } => "an answer to its question",
                    Need::Plan { .. } => "a yes to its plan",
                    Need::Permission { .. } => "a yes to a permission",
                    Need::Stopped => "to be told to go on: it stopped halfway",
                    Need::Review => "a yes to close the story",
                    Need::Turn | Need::Loading => "a word on what to do next: it has finished",
                };
                json!({"session": spoken(st), "repo": s(st, "repo"), "needs": needs, "detail": self.detail(st, need)})
            }),
            Some(Topic::Story { text, repo, kind, .. }) => Some(
                json!({"needs": "what is missing of a new story", "so far": {"text": text, "repo": repo.as_ref().map(|r| &r.0), "type": kind}}),
            ),
            _ => None,
        };
        json!({"now": now, "waiting": waiting, "finished": brief("finished"), "repos": self.repos.iter().map(|r| &r.0).collect::<Vec<_>>()})
    }

    fn wants(&self, st: &Value) -> String {
        [s(st, "spoken"), s(st, "wants"), s(st, "about")]
            .into_iter()
            .find(|w| !w.trim().is_empty())
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    /// All there is to know of what a session asks: the question with its choices, the plan, the
    /// command, or the last thing it said.
    fn detail(&self, st: &Value, need: &Need) -> String {
        let session = s(st, "session");
        let text = match self.open_ask(session).map(|a| a.kind) {
            Some(AskKind::Questions(qs)) => {
                let at = if let Need::Questions { at, .. } = need { *at } else { 0 };
                qs.get(at).map_or(String::new(), |q| {
                    let l: Vec<String> = q
                        .choices
                        .iter()
                        .enumerate()
                        .map(|(i, c)| format!("{}. {}: {}", i + 1, c.label, c.description))
                        .collect();
                    format!("{}\n{}", q.text, l.join("\n"))
                })
            }
            Some(AskKind::Plan(plan)) => plan,
            Some(AskKind::Permission { tool, about, detail }) => format!("{tool}: {about}\n{detail}"),
            None => {
                let said = self.talks.get(session).and_then(|t| {
                    t.talk
                        .items
                        .iter()
                        .rev()
                        .find_map(|i| if let Item::Claude { text, .. } = i { Some(text.clone()) } else { None })
                });
                said.unwrap_or_else(|| self.wants(st))
            }
        };
        text.chars().take(6000).collect()
    }

    /// What Claude made of it. It answers, or it says what it thinks is wanted: never both, and what
    /// needs a yes is asked, whatever it says.
    fn proposed(&mut self, h: &str, v: &Value) {
        if self.heard_them {
            self.lang = if s(v, "lang") == "en" { Lang::En } else { Lang::It };
        }
        let say = s(v, "say").trim().to_string();
        if !say.is_empty() {
            // Read by the voice of the language it is really in.
            self.lang = lang_of(&say).unwrap_or(self.lang);
            return self.speak(say, true);
        }
        let act = &v["do"];
        let text = [s(act, "text"), h].into_iter().find(|w| !w.trim().is_empty()).unwrap_or_default().to_string();
        let topic = self.topic.clone();
        match (s(act, "kind"), topic) {
            ("stop", _) => self.stop(),
            ("later", Some(Topic::Session { .. })) => self.put_off(),
            ("open", _) if self.story(s(act, "key")).is_some() => self.open(s(act, "key"), true),
            ("finished", _) => self.tell_group("finished"),
            ("waiting", _) => self.tell_group("waiting"),
            ("story", topic) => {
                let (repo, kind, before) = match topic {
                    Some(Topic::Story { repo, kind, text, made: false, .. }) => (repo, kind, text),
                    _ => (None, None, String::new()),
                };
                let title = Some(s(act, "title")).filter(|t| !t.is_empty()).map(title_of);
                let repo = self.repos.iter().find(|r| r.0 == s(act, "repo")).cloned().or(repo);
                let kind = TYPES.iter().find(|k| **k == s(act, "type")).map(|k| k.to_string()).or(kind);
                let text = if s(act, "text").is_empty() && !before.is_empty() { before } else { text };
                self.title = t(self.lang, "New story", "Nuova storia");
                self.topic = Some(Topic::Story { text, title, repo, kind, made: false });
                self.story_next();
            }
            (kind @ ("answer" | "say" | "change" | "approve"), Some(Topic::Session { key, need })) => {
                let Some(st) = self.story(&key).cloned() else { return self.go_home() };
                let session = s(&st, "session").to_string();
                match (kind, need) {
                    // Whatever it understood, the yes is asked for.
                    ("approve", Need::Plan { .. } | Need::Permission { .. } | Need::Review | Need::Stopped) => {
                        self.speak(t(self.lang, "Is that a yes?", "È un sì?"), true);
                    }
                    ("approve", _) => self.lost(),
                    (_, Need::Questions { id, qs, at, mut said }) => {
                        said.push((qs[at].0.clone(), text));
                        self.next_question(key, session, id, qs, at, said);
                    }
                    (_, Need::Plan { id } | Need::Permission { id }) => {
                        if !self.still_asked(&session, &id) {
                            return self.changed();
                        }
                        self.send.push(json!({"tag": "op", "method": "POST", "path": format!("/api/session/{session}/send"), "body": {"op": {"op": "reject", "id": id, "why": text}}}));
                        self.utter(
                            Topic::Said,
                            format!(
                                "{} {text}",
                                t(self.lang, "Not approved. I told it:", "Non approvato. Le ho detto:")
                            ),
                            false,
                        );
                    }
                    (_, _) if session.is_empty() => self.lost(),
                    _ => {
                        self.say_to(&session, &text);
                        self.utter(Topic::Said, format!("{} {text}", t(self.lang, "Sent:", "Inviato:")), false);
                    }
                }
                self.dealt_with(&st);
            }
            _ => self.lost(),
        }
    }

    fn lost(&mut self) {
        self.speak(t(self.lang, "I didn't get that. Say it again?", "Non ho capito. Me lo ripeti?"), true);
    }

    fn changed(&mut self) {
        let text = t(
            self.lang,
            "The question changed in the meantime, so nothing was sent.",
            "Nel frattempo la domanda è cambiata, quindi non ho inviato niente.",
        );
        self.utter(Topic::Said, text, false);
    }

    /// Who is there, then k0 listens: the next thing said is likely one of the names.
    fn tell_group(&mut self, g: &str) {
        let l: Vec<String> = if g == "finished" {
            self.group(g).iter().map(|s| self.who(s)).collect()
        } else {
            self.blocked().iter().map(|s| self.who(s)).collect()
        };
        let text = if l.is_empty() {
            t(self.lang, "Nobody, for now.", "Nessuno, per ora.")
        } else {
            format!("{}.", l.join("; "))
        };
        self.title = if g == "finished" {
            t(self.lang, "Finished", "Hanno finito")
        } else {
            t(self.lang, "Who waits", "Chi aspetta")
        };
        self.utter(Topic::Talk, text, true);
    }

    /// The session being talked about is followed too, blocked or not: what it last said is asked about.
    fn follow_topic(&mut self) {
        if let Some(Topic::Session { key, .. }) = &self.topic
            && let Some(x) = self.story(key).map(|st| s(st, "session").to_string())
            && !x.is_empty()
            && !self.follow.contains(&x)
        {
            self.follow.push(x);
        }
    }

    fn act(&mut self, st: &Value, h: &str, need: Need) {
        let (key, session) = (s(st, "key").to_string(), s(st, "session").to_string());
        let st = st.clone();
        {
            {
                match need {
                    Need::Questions { id, qs, at, mut said } => {
                        let (_, choices, many) = &qs[at];
                        let picks = numbers(h, choices.len()).or_else(|| label(h, choices));
                        let answer = match picks {
                            Some(p) if !p.is_empty() && (*many || p.len() == 1) => p
                                .iter()
                                .map(|i| choices[*i].replace(" (Recommended)", ""))
                                .collect::<Vec<_>>()
                                .join(", "),
                            _ => h.to_string(),
                        };
                        said.push((qs[at].0.clone(), answer));
                        self.next_question(key, session, id, qs, at, said);
                    }
                    Need::Plan { id } => self.confirm(
                        h,
                        &key,
                        &session,
                        &id,
                        json!({"op": "approve_plan", "id": id, "then": "bypassPermissions"}),
                        t(self.lang, "Approved. It has started.", "Approvato. È partita."),
                    ),
                    Need::Permission { id } => self.confirm(
                        h,
                        &key,
                        &session,
                        &id,
                        json!({"op": "approve", "id": id, "remember": false}),
                        t(self.lang, "Allowed. It's running.", "Permesso. Sta andando."),
                    ),
                    Need::Stopped => {
                        if yes(h) {
                            self.send.push(json!({"tag": "resume", "method": "POST", "path": format!("/api/story/{}/start", st["id"]), "body": {"resume": true}}));
                            self.utter(
                                Topic::Said,
                                t(
                                    self.lang,
                                    "Sent: go on. It's picking the work up.",
                                    "Inviato: continua. Riprende il lavoro.",
                                ),
                                false,
                            );
                        } else {
                            self.refuse(&st);
                        }
                    }
                    Need::Review => {
                        if yes(h) {
                            self.send.push(json!({"tag": "done", "method": "POST", "path": format!("/api/story/{}/done", st["id"]), "body": {}}));
                            self.utter(
                                Topic::Said,
                                t(
                                    self.lang,
                                    "Closed. It closes as soon as it has finished.",
                                    "Chiusa. Si chiude appena ha finito.",
                                ),
                                false,
                            );
                        } else {
                            self.refuse(&st);
                        }
                    }
                    Need::Turn | Need::Loading => {
                        self.say_to(&session, h);
                        self.utter(Topic::Said, format!("{} {h}", t(self.lang, "Sent:", "Inviato:")), false);
                    }
                }
            }
        }
    }

    /// The answers of a question pressed, or other words said, as if they had been heard.
    fn picked(&mut self, picks: Vec<usize>, words: String) {
        match &self.topic {
            Some(Topic::Story { .. }) => {
                if let Some(c) = picks.first().and_then(|i| self.choices.get(*i)).cloned() {
                    self.story_heard(&c);
                }
            }
            Some(Topic::Session { .. }) => {
                let said = if words.is_empty() {
                    picks.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(" ")
                } else {
                    words
                };
                self.heard(&said);
            }
            _ => {}
        }
    }

    fn next_question(
        &mut self,
        key: String,
        session: String,
        id: String,
        qs: Vec<(String, Vec<String>, bool)>,
        at: usize,
        said: Vec<(String, String)>,
    ) {
        if at + 1 < qs.len() {
            let (q, c, many) = qs[at + 1].clone();
            self.offer(&c, many);
            let text =
                format!("{} {q} {}", t(self.lang, "Next question:", "Prossima domanda:"), self.read_out(&c, many));
            self.topic = Some(Topic::Session { key, need: Need::Questions { id, qs, at: at + 1, said } });
            return self.speak(text, true);
        }
        // Still the same question? Otherwise nothing goes.
        if !self.still_asked(&session, &id) {
            return self.changed();
        }
        let answers: Vec<Value> = said.iter().map(|(q, a)| json!([q, a])).collect();
        self.send.push(json!({"tag": "answer", "method": "POST", "path": format!("/api/session/{session}/send"), "body": {"op": {"op": "answer", "id": id, "answers": answers}}}));
        let told =
            said.iter().map(|(_, a)| a.as_str()).collect::<Vec<_>>().join(t(self.lang, ". Then, ", ". Poi, ").as_str());
        self.utter(Topic::Said, format!("{} {told}.", t(self.lang, "Sent:", "Inviato:")), false);
    }

    /// A yes, to that very question, while it is still asked: anything else is a no.
    fn confirm(&mut self, h: &str, key: &str, session: &str, id: &str, op: Value, done: String) {
        if yes(h) {
            if !self.still_asked(session, id) {
                return self.utter(
                    Topic::Said,
                    t(
                        self.lang,
                        "The question changed in the meantime, so nothing was approved.",
                        "Nel frattempo la domanda è cambiata, quindi non ho approvato niente.",
                    ),
                    false,
                );
            }
            self.send.push(json!({"tag": "op", "method": "POST", "path": format!("/api/session/{session}/send"), "body": {"op": op}}));
            return self.utter(Topic::Said, done, false);
        }
        if no(h) {
            return self.refuse(&self.story(key).cloned().unwrap_or_default());
        }
        // Neither: asked once more, and nothing is done.
        let again = t(
            self.lang,
            "That wasn't a clear yes, so nothing has been done. Yes or no?",
            "Non era un sì chiaro, quindi non ho fatto niente. Sì o no?",
        );
        self.speak(again, true);
    }

    fn still_asked(&self, session: &str, id: &str) -> bool {
        self.open_ask(session).is_some_and(|a| a.request_id == id)
            && self
                .stories
                .iter()
                .any(|st| self::s(st, "session") == session && matches!(group_of(st), Some("approve" | "answer")))
    }

    fn refuse(&mut self, st: &Value) {
        self.later.push((s(st, "key").to_string(), since(st)));
        self.utter(
            Topic::Said,
            t(
                self.lang,
                "All right. Nothing has been done, and it's still waiting.",
                "Va bene. Non ho fatto niente, e aspetta ancora.",
            ),
            false,
        );
    }

    fn put_off(&mut self) {
        if let Some(Topic::Session { key, .. }) = &self.topic
            && let Some(st) = self.story(key)
        {
            self.later.push((key.clone(), since(st)));
        }
        self.utter(Topic::Said, t(self.lang, "All right, later.", "Va bene, dopo."), false);
    }

    fn say_to(&mut self, session: &str, text: &str) {
        self.send.push(json!({"tag": "say", "method": "POST", "path": format!("/api/session/{session}/send"), "body": {"op": {"op": "say", "text": text}}}));
    }

    /// Talk was pressed: which session, a new story, or who has finished.
    fn asked_first(&mut self, h: &str) {
        let low = h.to_lowercase();
        if ["new story", "nuova storia"].iter().any(|w| low.contains(w)) {
            return self.new_story();
        }
        if ["finished", "finito", "hanno finito"].iter().any(|w| low.contains(w)) {
            return self.tell_group("finished");
        }
        let words: Vec<String> =
            low.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(str::to_string).collect();
        let found = self
            .stories
            .iter()
            .filter(|st| !s(st, "session").is_empty() || s(st, "state") == "Review")
            .map(|st| {
                (
                    words
                        .iter()
                        .filter(|w| {
                            spoken(st).to_lowercase().contains(w.as_str()) || s(st, "key").eq_ignore_ascii_case(w)
                        })
                        .count(),
                    st,
                )
            })
            .filter(|(n, _)| *n > 0)
            .max_by_key(|(n, _)| *n)
            .map(|(_, st)| s(st, "key").to_string());
        match found {
            Some(k) => self.open(&k, true),
            None => self.utter(
                Topic::Said,
                t(
                    self.lang,
                    "I didn't understand which session. Say its name, or new story, or who has finished.",
                    "Non ho capito quale sessione. Dimmi il nome, oppure nuova storia, oppure chi ha finito.",
                ),
                false,
            ),
        }
    }

    // ── A new story ──────────────────────────────────────────────────────────

    fn new_story(&mut self) {
        self.stop_talking();
        self.topic = Some(Topic::Story { text: String::new(), title: None, repo: None, kind: None, made: false });
        self.title = t(self.lang, "New story", "Nuova storia");
        self.buttons = vec!["stop"];
        self.screen = Screen::Voice;
        self.speak(t(self.lang, "What do you want done?", "Cosa vuoi fare?"), true);
    }

    fn story_heard(&mut self, h: &str) {
        let Some(Topic::Story { mut text, title, mut repo, mut kind, made }) = self.topic.clone() else { return };
        if made {
            return;
        }
        let asking_repo = !text.is_empty() && repo.is_none();
        let asking_kind = repo.is_some() && kind.is_none();
        let waiting_yes = kind.is_some();
        if text.is_empty() {
            text = h.to_string();
            repo = named(h, &self.repos);
            kind = guess_kind(h);
        } else if asking_repo {
            repo = numbers(h, self.repos.len())
                .and_then(|p| p.first().copied())
                .map(|i| self.repos[i].clone())
                .or_else(|| named(h, &self.repos));
        } else if asking_kind {
            kind = TYPES
                .iter()
                .find(|ty| h.to_lowercase().contains(&kind_word(ty, self.lang)))
                .map(|t| t.to_string())
                .or_else(|| guess_kind(h));
        } else if waiting_yes {
            if yes(h) {
                let (_, path) = repo.clone().unwrap_or_default();
                self.send.push(json!({"tag": "story", "method": "POST", "path": "/api/story",
                    "body": {"title": title.clone().unwrap_or_else(|| title_of(&text)), "text": text, "repo_path": path, "type": kind}}));
                self.topic = Some(Topic::Story { text, title, repo, kind, made: true });
                return self.utter(
                    Topic::Said,
                    t(
                        self.lang,
                        "It's on the board, and planning is starting.",
                        "È sul board, e la pianificazione sta partendo.",
                    ),
                    false,
                );
            }
            return self.utter(
                Topic::Said,
                t(self.lang, "All right, I haven't created anything.", "Va bene, non ho creato niente."),
                false,
            );
        }
        self.topic = Some(Topic::Story { text, title, repo, kind, made: false });
        self.story_next();
    }

    /// Asks for the first thing still missing, or reads the story back for a yes.
    fn story_next(&mut self) {
        let Some(Topic::Story { text, title, repo, kind, .. }) = self.topic.clone() else { return };
        let stop = "stop";
        let choices = "choices";
        if repo.is_none() {
            let names: Vec<String> = self.repos.iter().map(|r| r.0.clone()).collect();
            self.offer(&names, false);
            self.buttons = vec![choices, stop];
            let ask = t(self.lang, "In which repository?", "In quale repository?");
            // A handful are read out; more than that are for the screen, or for whoever knows the name.
            let q = if names.len() <= 4 { format!("{ask} {}", self.read_out(&names, false)) } else { ask };
            return self.speak(q, true);
        }
        if kind.is_none() {
            let kinds: Vec<String> = TYPES.iter().map(|k| kind_word(k, self.lang)).collect();
            self.offer(&kinds, false);
            self.buttons = vec![choices, stop];
            return self.speak(
                t(
                    self.lang,
                    "Is it a bug, a feature, a change, a question or a chore?",
                    "È un bug, una funzionalità, una modifica, una domanda o un lavoro di manutenzione?",
                ),
                true,
            );
        }
        self.buttons = self.yes_no();
        let read = format!(
            "{}, {}, in {}: {} {}",
            title.unwrap_or_else(|| title_of(&text)).replace('-', " "),
            kind_word(kind.as_deref().unwrap_or("Feature"), self.lang),
            repo.map(|r| r.0).unwrap_or_default(),
            if text.ends_with(['.', '!', '?']) { text } else { format!("{text}.") },
            t(self.lang, "Shall I create it and start planning?", "La creo e comincio a pianificarla?")
        );
        self.speak(read, true);
    }

    // ── Continuous ───────────────────────────────────────────────────────────

    fn drive(&mut self) {
        self.cont = true;
        self.served = 0;
        self.quiet_said = false;
        let n = self.blocked().len();
        let l = self.lang;
        let text = if n == 0 {
            t(
                l,
                "Continuous is on. Nobody is blocked: I'll tell you when somebody is.",
                "Modalità continua accesa. Nessuno è bloccato: te lo dico io quando succede.",
            )
        } else {
            format!(
                "{} {} {}",
                t(l, "Continuous is on.", "Modalità continua accesa."),
                if n == 1 {
                    t(l, "One session is blocked.", "Una sessione è bloccata.")
                } else {
                    t(l, &format!("{n} sessions are blocked."), &format!("{n} sessioni sono bloccate."))
                },
                t(
                    l,
                    "I'll start with the one that has waited longest.",
                    "Comincio da quella che aspetta da più tempo."
                )
            )
        };
        self.title = t(l, "Continuous", "Continua");
        self.buttons = vec!["stop"];
        self.utter(Topic::Said, text, false);
        self.quiet_said = n == 0;
    }

    /// The next one blocked, when nobody is being talked to. True when there was one.
    fn next_blocked(&mut self) -> bool {
        if self.away {
            return false;
        }
        let Some(key) = self.blocked().first().map(|st| s(st, "key").to_string()) else { return false };
        self.served += 1;
        self.quiet_said = false;
        self.open(&key, true);
        true
    }

    fn quiet(&mut self) {
        if !self.quiet_said {
            self.quiet_said = true;
            self.title = t(self.lang, "Continuous", "Continua");
            return self.utter(
                Topic::Said,
                t(
                    self.lang,
                    "Nobody else needs you. I'll be quiet until somebody does.",
                    "Nessun altro ha bisogno di te. Sto zitto finché qualcuno non si ferma.",
                ),
                false,
            );
        }
        self.screen = Screen::Home;
    }

    // ── Talking ──────────────────────────────────────────────────────────────

    /// Whether what was heard over k0 is k0: nearly every word of it is in what it was saying.
    fn itself(&self, h: &str) -> bool {
        let (h, said) = (words(h), words(&self.said));
        h.len() > 2 && h.iter().filter(|w| said.contains(w)).count() * 10 >= h.len() * 8
    }

    fn speak(&mut self, text: String, then_listen: bool) {
        // Put together from pieces, some of which may be empty or end by themselves.
        let mut text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        while text.contains("..") {
            text = text.replace("..", ".");
        }
        self.said = text.clone();
        self.say = Some(text);
        self.then_listen = then_listen;
        self.listening = false;
        self.screen = Screen::Voice;
    }

    fn utter(&mut self, topic: Topic, text: String, listen: bool) {
        self.topic = Some(topic);
        self.buttons = vec!["stop"];
        self.speak(text, listen);
    }

    fn voice(&mut self, title: String, buttons: Vec<&'static str>) {
        self.title = title;
        self.buttons = buttons;
        self.screen = Screen::Voice;
    }

    fn stop_talking(&mut self) {
        self.topic = None;
        self.stop_talking_keep_topic();
    }

    fn stop_talking_keep_topic(&mut self) {
        self.thinking = None;
        self.listening = false;
        self.then_listen = false;
        self.asked += 1;
    }

    /// Nothing more to say or hear: quiet in Continuous, the first screen otherwise.
    fn over(&mut self) {
        self.stop_talking();
        self.screen = Screen::Home;
    }

    fn go_home(&mut self) {
        self.stop_talking();
        self.screen = Screen::Home;
    }

    fn yes_no(&self) -> Vec<&'static str> {
        vec!["yes", "no"]
    }

    // ── Going out ────────────────────────────────────────────────────────────

    fn out(&mut self) -> Value {
        let l = self.lang;
        let cont = json!({"action": "continuous", "label": t(l, "Continuous", "Continua"), "on": self.cont});
        let home = json!({"action": "home", "label": t(l, "Home", "Home")});
        let screen = if self.away {
            json!({"kind": "away", "title": t(l, "Your Mac isn't answering", "Il tuo Mac non risponde"), "about": t(l, "Nothing has been sent.", "Non è stato inviato niente."), "again": t(l, "Try again", "Riprova")})
        } else {
            match &self.screen {
                Screen::Home => json!({
                    "kind": "home",
                    "title": if self.cont { t(l, "Quiet until you're needed", "In silenzio finché servi") } else { "k0".into() },
                    "left": {"action": "talk", "label": t(l, "Talk", "Parla")}, "right": cont,
                    "cells": [
                        {"action": "new", "label": t(l, "New story", "Nuova storia"), "tint": "grey", "badge": 0},
                        {"action": "group", "x": "approve", "label": t(l, "To approve", "Da approvare"), "tint": "approve", "badge": self.group("approve").len()},
                        {"action": "group", "x": "answer", "label": t(l, "To answer", "Da rispondere"), "tint": "ask", "badge": self.group("answer").len()},
                        {"action": "group", "x": "finished", "label": t(l, "Finished", "Hanno finito"), "tint": "turn", "badge": self.group("finished").len()},
                    ],
                }),
                Screen::List(g) => json!({
                    "kind": "list",
                    "title": match *g { "approve" => t(l, "To approve", "Da approvare"), "answer" => t(l, "To answer", "Da rispondere"), _ => t(l, "Finished", "Hanno finito") },
                    "left": home, "right": cont, "empty": t(l, "Nobody, for now", "Nessuno, per ora"),
                    "rows": self.group(g).iter().take(12).map(|st| json!({
                        "action": "item", "x": s(st, "key"), "title": spoken(st),
                        "detail": format!("{} · {}", s(st, "repo"), if s(st, "stand") == "turn" || s(st, "stand").is_empty() { if s(st, "state") == "Review" { t(l, "In review", "In revisione") } else { t(l, "Your turn", "Tocca a te") } } else if s(st, "stand") == "approve" { t(l, "Needs approval", "Da approvare") } else if s(st, "stand") == "stopped" { t(l, "Stopped halfway", "Ferma a metà") } else { t(l, "Needs answer", "Da rispondere") }),
                        "tint": if s(st, "stand") == "stopped" { "stopped" } else if s(st, "state") == "Review" && s(st, "stand") != "approve" && s(st, "stand") != "ask" { "turn" } else { s(st, "stand") },
                    })).collect::<Vec<_>>(),
                }),
                Screen::Choices => json!({
                    "kind": "choices",
                    "title": if self.many { t(l, "Choose one or more", "Scegline una o più") } else { t(l, "Choose one", "Scegline una") },
                    "left": {"action": "back", "label": t(l, "Back", "Indietro")},
                    "right": if self.many { json!({"action": "send", "label": t(l, "Send", "Invia"), "off": self.picks.is_empty()}) } else { cont },
                    "rows": self.choices.iter().enumerate().map(|(i, c)| json!({"action": "pick", "x": i.to_string(), "number": i + 1, "title": c.replace(" (Recommended)", ""), "on": self.picks.contains(&i)}))
                        .chain([json!({"action": "else", "title": t(l, "Something else", "Qualcos'altro"), "mic": true})]).collect::<Vec<_>>(),
                }),
                Screen::Voice => json!({
                    "kind": "voice",
                    "title": self.title,
                    "mode": if self.thinking.is_some() { "thinking" } else if self.listening { "listening" } else { "speaking" },
                    "left": home, "right": cont, "stop": {"action": "stop", "label": "Stop"},
                    "buttons": self.buttons.iter().map(|a| json!({"action": a, "label": match *a {
                        "yes" => t(l, "Yes", "Sì"),
                        "choices" => t(l, "Show choices", "Mostra scelte"),
                        "later" => t(l, "Later", "Dopo"),
                        "no" => "No".into(),
                        _ => "Stop".into(),
                    }})).collect::<Vec<_>>(),
                }),
            }
        };
        json!({
            "screen": screen,
            "say": self.say.take(),
            "listen": self.listening && !self.away,
            "send": std::mem::take(&mut self.send),
            "follow": self.follow,
            "continuous": self.cont,
            "over": !self.heard_itself,
            // The language of what is said now, and of the word that is expected.
            "lang": if self.lang == Lang::It { "it" } else { "en" },
        })
    }
}

// ── Understanding a few words, without a model ───────────────────────────────

fn words(h: &str) -> Vec<String> {
    h.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// A clear yes: it begins with yes, has nothing against it, and is short.
pub fn yes(h: &str) -> bool {
    const YES: [&str; 8] = ["yes", "yeah", "yep", "sì", "si", "sí", "certo", "sure"];
    const BUT: [&str; 10] = ["no", "not", "don't", "but", "wait", "non", "ma", "però", "aspetta", "forse"];
    let w = words(h);
    !w.is_empty() && YES.contains(&w[0].as_str()) && w.len() <= 4 && !w.iter().any(|x| BUT.contains(&x.as_str()))
}

fn no(h: &str) -> bool {
    let w = words(h);
    !w.is_empty() && w.len() <= 4 && ["no", "nope", "non"].contains(&w[0].as_str())
}

fn later(h: &str) -> bool {
    let w = words(h).join(" ");
    w.len() < 24 && ["later", "dopo", "più tardi", "piu tardi"].iter().any(|x| w.contains(x))
}

/// Enough of k0, whatever it is saying.
fn stop(h: &str) -> bool {
    const STOP: [&str; 13] = [
        "stop",
        "basta",
        "fermati",
        "ferma",
        "zitto",
        "silenzio",
        "quiet",
        "enough",
        "smettila",
        "shut up",
        "stop it",
        "basta così",
        "ok basta",
    ];
    let w = words(h);
    w.len() <= 3
        && (STOP.contains(&w.join(" ").as_str())
            || w.first().is_some_and(|f| ["stop", "basta", "fermati"].contains(&f.as_str()))
                && !w.iter().any(|x| x == "non"))
}

/// Said to one that has finished: go on with what it proposed.
fn go(h: &str) -> bool {
    ["go", "go on", "go ahead", "vai", "vai pure", "vai avanti", "continua", "procedi", "ok vai"]
        .contains(&words(h).join(" ").as_str())
}

/// The language of a text, by the small words only one of the two has.
fn lang_of(text: &str) -> Option<Lang> {
    const IT: [&str; 18] = [
        "il", "di", "che", "è", "non", "per", "una", "con", "sono", "della", "gli", "nel", "più", "quando", "questo",
        "alla", "quale", "come",
    ];
    const EN: [&str; 18] = [
        "the", "of", "that", "is", "not", "for", "with", "are", "and", "to", "when", "this", "which", "how", "its",
        "it", "on", "what",
    ];
    let w = words(text);
    let n = |l: &[&str]| w.iter().filter(|x| l.contains(&x.as_str())).count();
    let (it, en) = (n(&IT), n(&EN));
    if it == en { None } else { Some(if it > en { Lang::It } else { Lang::En }) }
}

/// The choices named by number, when nothing else is said: "one and three", "la seconda", "number 2".
/// Any other word, and it is a sentence: "one thing first" is not the first choice.
fn numbers(h: &str, count: usize) -> Option<Vec<usize>> {
    const N: [&[&str]; 8] = [
        &["1", "one", "first", "uno", "una", "primo", "prima"],
        &["2", "two", "second", "due", "secondo", "seconda"],
        &["3", "three", "third", "tre", "terzo", "terza"],
        &["4", "four", "fourth", "quattro", "quarto", "quarta"],
        &["5", "five", "fifth", "cinque", "quinto", "quinta"],
        &["6", "six", "sixth", "sei", "sesto", "sesta"],
        &["7", "seven", "seventh", "sette", "settimo", "settima"],
        &["8", "eight", "eighth", "otto", "ottavo", "ottava"],
    ];
    const AROUND: [&str; 16] = [
        "the", "and", "number", "option", "la", "il", "lo", "l", "e", "numero", "opzione", "scelta", "please",
        "grazie", "ok", "direi",
    ];
    let mut w = words(h);
    // "The second one" is one choice, not two.
    if w.len() > 1 && w.last().is_some_and(|x| x == "one") && w[w.len() - 2] != "and" {
        w.pop();
    }
    let mut out = Vec::new();
    for x in &w {
        match N.iter().position(|n| n.contains(&x.as_str())) {
            Some(i) if i < count && !out.contains(&i) => out.push(i),
            Some(_) => return None,
            None if AROUND.contains(&x.as_str()) => {}
            None => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}

fn label(h: &str, choices: &[String]) -> Option<Vec<usize>> {
    let said = words(h).join(" ");
    choices
        .iter()
        .position(|c| {
            let c = words(&c.replace(" (Recommended)", ""));
            // "The arrows" picks it; a sentence that happens to hold those words is said as it is.
            !c.is_empty() && said.contains(&c.join(" ")) && words(h).len() <= c.len() + 2
        })
        .map(|i| vec![i])
}

fn named(h: &str, repos: &[(String, String)]) -> Option<(String, String)> {
    let low = h.to_lowercase();
    repos.iter().filter(|(n, _)| !n.is_empty() && low.contains(&n.to_lowercase())).max_by_key(|(n, _)| n.len()).cloned()
}

fn guess_kind(h: &str) -> Option<String> {
    let low = h.to_lowercase();
    let bug = [
        "doesn't work",
        "don't work",
        "broken",
        "error",
        "crash",
        "bug",
        "non funziona",
        "non funzionano",
        "rotto",
        "errore",
        "si blocca",
    ];
    bug.iter().any(|w| low.contains(w)).then(|| "Bug".to_string())
}

fn kind_word(kind: &str, lang: Lang) -> String {
    let it = match kind {
        "Bug" => "bug",
        "Feature" => "funzionalità",
        "Change" => "modifica",
        "Question" => "domanda",
        _ => "manutenzione",
    };
    t(lang, &kind.to_lowercase(), it)
}

/// Four words at most, joined by dashes, as every title of k0: the first ones that say something.
pub fn title_of(text: &str) -> String {
    const EMPTY: [&str; 52] = [
        "the", "a", "an", "to", "of", "i", "we", "it", "is", "and", "that", "please", "want", "would", "like", "so",
        "for", "in", "on", "il", "lo", "la", "gli", "le", "un", "una", "uno", "di", "da", "del", "della", "che", "e",
        "ed", "allora", "vorrei", "voglio", "per", "con", "è", "ok", "mi", "ci", "si", "al", "alla", "nel", "nella",
        "sul", "sulla", "don't", "i'd",
    ];
    let all: Vec<&str> = text.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    let full: Vec<&str> = all.iter().copied().filter(|w| !EMPTY.contains(&w.to_lowercase().as_str())).take(4).collect();
    let l = if full.is_empty() { all.into_iter().take(4).collect() } else { full };
    l.iter()
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn story(key: &str, title: &str, stand: &str, since: i64) -> Value {
        json!({"id": key[1..].parse::<i64>().unwrap(), "key": key, "title": title, "repo": "k0-desk", "repo_path": "/r/k0-desk",
            "stand": stand, "state": "Working", "session": format!("s-{key}"), "since": since, "wants": "It wants something.", "about": "About it."})
    }

    fn home(stories: Vec<Value>) -> Value {
        json!({"home": {"stories": stories, "repos": [{"name": "k0-desk", "path": "/r/k0-desk"}, {"name": "payments", "path": "/r/payments"}, {"name": "site", "path": "/r/site"}]}})
    }

    fn live(session: &str, line: Value) -> Value {
        json!({"event": {"session": session, "event": {"k0": "line", "line": line}}})
    }

    fn question(session: &str, id: &str, many: bool) -> Value {
        live(
            session,
            json!({"type": "control_request", "request_id": id, "request": {"subtype": "can_use_tool",
            "tool_name": "AskUserQuestion", "input": {"questions": [{"question": "Which details stay?", "header": "Details", "multiSelect": many,
            "options": [{"label": "State and time", "description": ""}, {"label": "Memory in use", "description": ""}, {"label": "The arrows", "description": ""}]}]}}}),
        )
    }

    fn plan(session: &str, id: &str) -> Value {
        live(
            session,
            json!({"type": "control_request", "request_id": id, "request": {"subtype": "can_use_tool",
            "tool_name": "ExitPlanMode", "input": {"plan": "Colour the tab."}}}),
        )
    }

    fn car() -> Car {
        let mut c = Car::default();
        c.call(&json!({"lang": "en"}));
        c
    }

    fn tap(c: &mut Car, a: &str, x: &str) -> Value {
        c.call(&json!({"tap": a, "x": x}))
    }

    /// Heard with no Claude to ask: what is not understood at once is taken as it is.
    fn heard(c: &mut Car, h: &str) -> Value {
        let o = c.call(&json!({"heard": h}));
        match o["send"][0]["tag"].as_str().filter(|t| t.starts_with("think-")) {
            Some(tag) => c.call(&json!({"done": {"tag": tag, "ok": false, "why": "no Claude"}})),
            None => o,
        }
    }

    /// Heard, and Claude made this of it.
    fn thought(c: &mut Car, h: &str, lang: &str, say: &str, act: Value) -> Value {
        let o = c.call(&json!({"heard": h}));
        let tag =
            o["send"][0]["tag"].as_str().unwrap_or_else(|| panic!("“{h}” was not asked of Claude: {o}")).to_string();
        assert_eq!((&o["screen"]["mode"], &o["listen"]), (&json!("thinking"), &json!(false)));
        c.call(&json!({"done": {"tag": tag, "ok": true, "body": {"say": say, "lang": lang, "do": act}}}))
    }

    fn spoken(c: &mut Car) -> Value {
        c.call(&json!({"spoken": true}))
    }

    #[test]
    fn it_opens_in_silence_with_the_four_groups() {
        let mut c = car();
        let o = c.call(&home(vec![
            story("K14", "Tab-Bar-Colours", "approve", 1),
            story("K12", "Native-Board", "ask", 2),
            story("K4", "Pricing-Page", "turn", 3),
            story("K16", "Dictation", "work", 4),
        ]));
        assert_eq!(o["say"], Value::Null, "nothing is said until something is pressed");
        let badges: Vec<i64> =
            o["screen"]["cells"].as_array().unwrap().iter().map(|c| c["badge"].as_i64().unwrap()).collect();
        assert_eq!(badges, [0, 1, 1, 1]);
        assert_eq!(o["screen"]["cells"][0]["tint"], "grey");
        assert!(!o.to_string().contains("Dictation"), "nobody at work is shown");
        assert_eq!(o["follow"], json!(["s-K14", "s-K12"]), "who is blocked is followed live");
    }

    #[test]
    fn finished_is_your_turn_and_in_review() {
        let mut c = car();
        let mut review = story("K19", "File-Viewer", "", 1);
        review["state"] = "Review".into();
        review["session"] = Value::Null;
        c.call(&home(vec![review, story("K4", "Pricing-Page", "turn", 5)]));
        let o = tap(&mut c, "group", "finished");
        let rows: Vec<&str> =
            o["screen"]["rows"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap()).collect();
        assert_eq!(rows, ["File Viewer", "Pricing Page"]);
    }

    #[test]
    fn a_question_is_read_by_number_and_answered_by_number() {
        let mut c = car();
        c.call(&home(vec![story("K12", "Native-Board", "ask", 1)]));
        c.call(&question("s-K12", "r1", true));
        let o = tap(&mut c, "item", "K12");
        let said = o["say"].as_str().unwrap();
        assert!(
            said.starts_with(
                "Native Board, in k0-desk, asks: Which details stay? One, State and time. Two, Memory in use."
            ),
            "{said}"
        );
        assert!(said.ends_with("Or tell me something else."));
        assert_eq!(o["listen"], false, "it listens once it has finished speaking");
        assert_eq!(spoken(&mut c)["listen"], true);
        let o = heard(&mut c, "One and three");
        assert_eq!(
            o["send"][0]["body"]["op"],
            json!({"op": "answer", "id": "r1", "answers": [["Which details stay?", "State and time, The arrows"]]})
        );
        assert_eq!(o["say"], "Sent: State and time, The arrows.");
    }

    #[test]
    fn a_question_can_be_answered_in_ones_own_words_or_pressed() {
        let mut c = car();
        c.call(&home(vec![story("K12", "Native-Board", "ask", 1)]));
        c.call(&question("s-K12", "r1", false));
        tap(&mut c, "item", "K12");
        let o = tap(&mut c, "choices", "");
        assert_eq!(o["screen"]["rows"].as_array().unwrap().len(), 4, "three choices and Something else");
        let o = tap(&mut c, "pick", "1");
        assert_eq!(o["send"][0]["body"]["op"]["answers"][0][1], "Memory in use");
        c.call(&live("s-K12", json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "r1", "content": "ok"}]}})));
        c.call(&home(vec![story("K12", "Native-Board", "ask", 2)]));
        c.call(&question("s-K12", "r2", false));
        tap(&mut c, "item", "K12");
        let o = heard(&mut c, "Keep the state and the arrows, hide the rest");
        assert_eq!(o["send"][0]["body"]["op"]["answers"][0][1], "Keep the state and the arrows, hide the rest");
    }

    #[test]
    fn a_plan_goes_only_with_a_clear_yes() {
        let mut c = car();
        c.call(&home(vec![story("K14", "Tab-Bar-Colours", "approve", 1)]));
        c.call(&plan("s-K14", "p1"));
        let o = tap(&mut c, "item", "K14");
        assert!(o["say"].as_str().unwrap().contains("has its plan ready. It wants something. Shall I approve it"));
        for vague in ["Mm, I suppose. What about the board?", "yes but wait", "sì, ma non adesso"] {
            let o = heard(&mut c, vague);
            assert_eq!(o["send"], json!([]), "{vague}");
        }
        let o = heard(&mut c, "Yes please");
        assert_eq!(o["send"][0]["body"]["op"], json!({"op": "approve_plan", "id": "p1", "then": "bypassPermissions"}));
    }

    #[test]
    fn a_yes_to_a_question_that_changed_approves_nothing() {
        let mut c = car();
        c.call(&home(vec![story("K14", "Tab-Bar-Colours", "approve", 1)]));
        c.call(&plan("s-K14", "p1"));
        tap(&mut c, "item", "K14");
        // Meanwhile somebody answered it on the Mac, and it wrote another plan.
        c.call(&json!({"event": {"session": "s-K14", "event": {"k0": "op", "op": {"op": "reject", "id": "p1", "why": "no"}}}}));
        c.call(&plan("s-K14", "p2"));
        let o = heard(&mut c, "yes");
        assert_eq!(o["send"], json!([]));
        assert!(o["say"].as_str().unwrap().contains("changed in the meantime"));
    }

    #[test]
    fn a_permission_is_allowed_once_and_a_no_does_nothing() {
        let mut c = car();
        c.call(&home(vec![story("K2", "Refund-Flow", "approve", 1)]));
        c.call(&live("s-K2", json!({"type": "control_request", "request_id": "q", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "npm run migrate"}}})));
        tap(&mut c, "item", "K2");
        let o = tap(&mut c, "no", "");
        assert_eq!(o["send"], json!([]));
        tap(&mut c, "item", "K2");
        let o = tap(&mut c, "yes", "");
        assert_eq!(o["send"][0]["body"]["op"], json!({"op": "approve", "id": "q", "remember": false}));
    }

    #[test]
    fn one_that_stopped_is_resumed_and_one_in_review_is_closed_after_a_yes() {
        let mut c = car();
        let mut review = story("K19", "File-Viewer", "", 1);
        review["state"] = "Review".into();
        c.call(&home(vec![story("K16", "Dictation", "stopped", 1), review]));
        tap(&mut c, "item", "K16");
        assert_eq!(heard(&mut c, "yes")["send"][0]["body"], json!({"resume": true}));
        tap(&mut c, "item", "K19");
        assert_eq!(heard(&mut c, "sì")["send"][0]["path"], "/api/story/19/done");
    }

    #[test]
    fn what_is_said_to_one_that_finished_goes_as_it_is() {
        let mut c = car();
        c.call(&home(vec![story("K4", "Pricing-Page", "turn", 1)]));
        tap(&mut c, "item", "K4");
        let o = heard(&mut c, "Go.");
        assert_eq!(o["send"][0]["body"]["op"], json!({"op": "say", "text": "Go."}));
        assert_eq!(o["say"], "Sent: Go.");
    }

    #[test]
    fn a_new_story_asks_what_is_missing_then_waits_for_a_yes() {
        let mut c = car();
        c.call(&home(vec![]));
        assert_eq!(tap(&mut c, "new", "")["say"], "What do you want done?");
        let o = heard(&mut c, "The links in the footer don't work on phones, I'd like them fixed");
        assert!(
            o["say"].as_str().unwrap().starts_with("In which repository? One, k0-desk."),
            "a bug, so only where is asked"
        );
        let o = heard(&mut c, "three");
        let said = o["say"].as_str().unwrap();
        assert!(
            said.starts_with("Links-Footer-Work-Phones".replace('-', " ").as_str()) && said.contains("bug, in site"),
            "{said}"
        );
        assert_eq!(o["send"], json!([]), "nothing before the yes");
        let o = heard(&mut c, "yes");
        assert_eq!(o["send"][0]["body"]["type"], "Bug");
        assert_eq!(o["send"][0]["body"]["repo_path"], "/r/site");
        let o = c.call(&json!({"done": {"tag": "story", "ok": true, "body": {"id": 77}}}));
        assert_eq!(o["send"][0]["path"], "/api/story/77/start");
    }

    #[test]
    fn continuous_goes_by_itself_the_longest_wait_first_and_never_interrupts() {
        let mut c = car();
        c.call(&home(vec![
            story("K12", "Native-Board", "ask", 30),
            story("K14", "Tab-Bar-Colours", "approve", 10),
            story("K4", "Pricing-Page", "turn", 1),
        ]));
        c.call(&plan("s-K14", "p1"));
        c.call(&question("s-K12", "r1", false));
        let o = tap(&mut c, "continuous", "");
        assert!(o["say"].as_str().unwrap().contains("2 sessions are blocked"));
        let o = spoken(&mut c);
        assert!(o["say"].as_str().unwrap().starts_with("Tab Bar Colours, in k0-desk"), "the longest wait first: {o}");
        // Meanwhile another one stops: nothing is said about it now.
        let o = c.call(&home(vec![
            story("K12", "Native-Board", "ask", 30),
            story("K14", "Tab-Bar-Colours", "approve", 10),
            story("K6", "Fix-Footer", "ask", 40),
        ]));
        assert_eq!(o["say"], Value::Null);
        spoken(&mut c);
        heard(&mut c, "yes");
        let o = spoken(&mut c);
        assert!(
            o["say"].as_str().unwrap().starts_with("Next. Native Board")
                || o["say"].as_str().unwrap().contains("Native Board"),
            "{o}"
        );
        assert!(!o.to_string().contains("Pricing Page"), "who has finished is never brought up");
    }

    #[test]
    fn continuous_is_quiet_when_nobody_is_blocked_and_speaks_when_somebody_stops() {
        let mut c = car();
        c.call(&home(vec![story("K4", "Pricing-Page", "turn", 1)]));
        tap(&mut c, "continuous", "");
        let o = spoken(&mut c);
        assert_eq!(
            (o["say"].clone(), o["listen"].clone(), o["screen"]["kind"].clone()),
            (Value::Null, json!(false), json!("home"))
        );
        let o = c.call(&home(vec![story("K6", "Fix-Footer", "ask", 50)]));
        assert!(o["say"].as_str().unwrap().starts_with("Fix Footer, in k0-desk"), "{o}");
    }

    #[test]
    fn without_continuous_nothing_is_said_by_itself() {
        let mut c = car();
        c.call(&home(vec![]));
        let o = c.call(&home(vec![story("K6", "Fix-Footer", "ask", 50)]));
        assert_eq!(o["say"], Value::Null);
    }

    #[test]
    fn italian_when_the_phone_is_in_italian() {
        let mut c = Car::default();
        c.call(&json!({"lang": "it-IT"}));
        let mut st = story("K14", "Tab-Bar-Colours", "approve", 1);
        st["wants"] = "Il piano è pronto.".into();
        c.call(&home(vec![st]));
        c.call(&plan("s-K14", "p1"));
        let o = tap(&mut c, "item", "K14");
        assert!(o["say"].as_str().unwrap().contains("ha pronto il piano"));
        assert!(!yes("sì, ma aspetta"));
        assert!(yes("Sì grazie"));
        assert_eq!(numbers("la seconda", 3), Some(vec![1]));
    }

    #[test]
    fn the_mac_away_sends_nothing() {
        let mut c = car();
        c.call(&home(vec![]));
        let o = c.call(&json!({"away": true}));
        assert_eq!((o["screen"]["kind"].clone(), o["listen"].clone()), (json!("away"), json!(false)));
    }

    fn on_the_plan() -> Car {
        let mut c = car();
        c.call(&home(vec![story("K14", "Tab-Bar-Colours", "approve", 1), story("K4", "Pricing-Page", "turn", 2)]));
        c.call(&plan("s-K14", "p1"));
        tap(&mut c, "item", "K14");
        spoken(&mut c);
        c
    }

    #[test]
    fn stop_said_or_pressed_turns_continuous_off_for_good() {
        for how in ["stop", "basta", "fermati per favore", "Stop.", "(pressed)", "(home)"] {
            let mut c = car();
            c.call(&home(vec![story("K14", "Tab-Bar-Colours", "approve", 1)]));
            c.call(&plan("s-K14", "p1"));
            tap(&mut c, "continuous", "");
            spoken(&mut c);
            let o = match how {
                "(pressed)" => tap(&mut c, "stop", ""),
                "(home)" => tap(&mut c, "home", ""),
                said => c.call(&json!({"heard": said})),
            };
            assert_eq!(
                (&o["continuous"], &o["say"], &o["listen"], &o["send"]),
                (&json!(false), &Value::Null, &json!(false), &json!([])),
                "{how}"
            );
            let o =
                c.call(&home(vec![story("K14", "Tab-Bar-Colours", "approve", 1), story("K6", "Fix-Footer", "ask", 9)]));
            assert_eq!(o["say"], Value::Null, "{how}: three seconds later it is still quiet");
        }
    }

    #[test]
    fn a_list_being_looked_at_is_not_spoken_over() {
        let mut c = car();
        c.call(&home(vec![]));
        tap(&mut c, "continuous", "");
        spoken(&mut c);
        tap(&mut c, "group", "finished");
        assert_eq!(c.call(&home(vec![story("K6", "Fix-Footer", "ask", 9)]))["say"], Value::Null);
    }

    #[test]
    fn a_question_about_the_plan_is_answered_and_the_yes_is_still_waited_for() {
        let mut c = on_the_plan();
        let o = c.call(&json!({"heard": "quali file cambia?", "lang": "italian"}));
        assert_eq!(o["send"][0]["path"], "/api/drive/turn");
        let state = &o["send"][0]["body"]["state"];
        assert_eq!((&state["now"]["detail"], &state["finished"][0]["key"]), (&json!("Colour the tab."), &json!("K4")));
        // It answers and, by mistake, also acts: only the answer counts.
        let o = c.call(&json!({"done": {"tag": "think-1", "ok": true, "body": {"say": "Due file.", "lang": "it", "do": {"kind": "approve"}}}}));
        assert_eq!((&o["say"], &o["send"], &o["lang"]), (&json!("Due file."), &json!([]), &json!("it")));
        assert_eq!(spoken(&mut c)["listen"], true);
        assert_eq!(heard(&mut c, "sì")["send"][0]["body"]["op"]["op"], "approve_plan");
    }

    #[test]
    fn claude_never_approves_by_itself() {
        let mut c = on_the_plan();
        let o = thought(&mut c, "sì dai mi sembra buono approvalo pure", "it", "", json!({"kind": "approve"}));
        assert_eq!((&o["send"], &o["say"]), (&json!([]), &json!("È un sì?")));
        assert_eq!(o["screen"]["buttons"][0]["label"], "Sì", "the buttons too");
        spoken(&mut c);
        assert_eq!(c.call(&json!({"heard": "sì"}))["send"][0]["body"]["op"]["op"], "approve_plan");
        // And a kind nobody knows does nothing at all.
        let mut c = on_the_plan();
        for kind in ["delete", "approve_plan", "done", ""] {
            let o = thought(&mut c, "please do the thing", "en", "", json!({"kind": kind}));
            assert_eq!(o["send"], json!([]), "{kind}");
        }
    }

    #[test]
    fn what_should_change_in_a_plan_goes_back_with_a_no() {
        let mut c = on_the_plan();
        let o = thought(
            &mut c,
            "tell it to keep the dot in front too",
            "en",
            "",
            json!({"kind": "change", "text": "Keep the dot in front too."}),
        );
        assert_eq!(
            o["send"][0]["body"]["op"],
            json!({"op": "reject", "id": "p1", "why": "Keep the dot in front too."})
        );
    }

    #[test]
    fn an_answer_that_comes_late_is_not_taken() {
        let mut c = on_the_plan();
        c.call(&json!({"heard": "what about the tests"}));
        tap(&mut c, "no", "");
        let o = c.call(&json!({"done": {"tag": "think-1", "ok": true, "body": {"say": "They run.", "lang": "en", "do": {"kind": "none"}}}}));
        assert_eq!(o["say"], Value::Null);
    }

    #[test]
    fn a_story_said_whole_only_waits_for_the_yes() {
        let mut c = car();
        c.call(&home(vec![]));
        tap(&mut c, "talk", "");
        let o = thought(
            &mut c,
            "nuova storia, sul sito i link del footer non funzionano",
            "it",
            "",
            json!({"kind": "story", "text": "I link del footer non funzionano", "title": "Link del footer rotti", "repo": "site", "type": "Bug"}),
        );
        let said = o["say"].as_str().unwrap();
        assert!(
            said.starts_with("Link Footer Rotti, bug, in site: I link del footer non funzionano. La creo"),
            "{said}"
        );
        assert_eq!(o["send"], json!([]));
        let b = &c.call(&json!({"heard": "sì"}))["send"][0]["body"];
        assert_eq!(
            (&b["title"], &b["repo_path"], &b["type"]),
            (&json!("Link-Footer-Rotti"), &json!("/r/site"), &json!("Bug"))
        );
    }

    #[test]
    fn a_lone_si_is_heard_as_a_letter_and_only_there_is_a_yes() {
        let mut c = on_the_plan();
        c.call(&json!({"lang": "it"}));
        assert_eq!(c.call(&json!({"heard": "C.", "lang": "spanish"}))["send"][0]["body"]["op"]["op"], "approve_plan");
        let mut c = on_the_plan();
        assert_eq!(c.call(&json!({"heard": "C."}))["send"][0]["path"], "/api/drive/turn", "not in English");
        assert!(!yes("C."));
    }

    #[test]
    fn a_plan_the_board_calls_a_question_is_to_approve() {
        let mut c = car();
        c.call(&home(vec![story("K14", "Tab-Bar-Colours", "ask", 1)]));
        c.call(&plan("s-K14", "p1"));
        assert_eq!(tap(&mut c, "group", "approve")["screen"]["rows"][0]["x"], "K14");
    }

    #[test]
    fn k0_can_be_interrupted_and_listens() {
        let mut c = car();
        c.call(&home(vec![story("K4", "Pricing-Page", "turn", 1)]));
        tap(&mut c, "item", "K4");
        let o = c.call(&json!({"interrupt": true}));
        assert_eq!((&o["say"], &o["listen"], &o["screen"]["mode"]), (&Value::Null, &json!(true), &json!("listening")));
        let o = c.call(&json!({"heard": "vai"}));
        assert_eq!(o["send"][0]["body"]["op"]["text"], "vai");
        // Even when it only had something to tell.
        assert_eq!(tap(&mut c, "hush", "")["listen"], true);
    }

    #[test]
    fn when_it_hears_itself_it_says_it_again_and_only_a_touch_stops_it() {
        let mut c = on_the_plan();
        let said = c.said.clone();
        c.call(&json!({"interrupt": true}));
        let o = c.call(&json!({"heard": "has its plan ready it wants something", "over": true}));
        assert_eq!((&o["say"], &o["over"]), (&json!(said), &json!(false)));
        let mut c = on_the_plan();
        c.call(&json!({"interrupt": true}));
        let o = c.call(&json!({"heard": "yes", "over": true}));
        assert_eq!(o["send"][0]["body"]["op"]["op"], "approve_plan", "a real word over it is heard");
    }

    #[test]
    fn the_language_is_the_drivers_and_before_that_the_sessions() {
        let mut c = car();
        let mut st = story("K4", "Pricing-Page", "turn", 1);
        st["wants"] = "La pagina è pronta, dimmi quale testo mettere per il titolo.".into();
        c.call(&home(vec![st, story("K5", "Blog", "turn", 2)]));
        let o = tap(&mut c, "item", "K4");
        assert!(o["lang"] == "it" && o["say"].as_str().unwrap().contains("Cosa le dico?"), "{o}");
        assert_eq!(c.call(&json!({"heard": "let me think about it", "lang": "english"}))["lang"], "en");
        // A word alone does not turn it round, nor a language k0 does not speak.
        assert_eq!(c.call(&json!({"heard": "ok", "lang": "spanish"}))["lang"], "en");
        tap(&mut c, "stop", "");
        assert_eq!(tap(&mut c, "item", "K4")["lang"], "en", "now it is the driver's");
    }

    #[test]
    fn a_number_is_a_choice_only_when_nothing_else_is_said() {
        assert_eq!(numbers("the second one", 3), Some(vec![1]));
        assert_eq!(numbers("la uno e la tre", 3), Some(vec![0, 2]));
        assert_eq!(numbers("one thing first", 3), None);
        assert_eq!(numbers("sei", 3), None, "out of the choices, and also a verb");
        assert!(!stop("non fermarti") && stop("ok basta") && !stop("stop using the old button there"));
    }
}

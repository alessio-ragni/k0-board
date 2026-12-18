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
    Questions { id: String, qs: Vec<(String, Vec<String>, bool)>, at: usize, said: Vec<(String, String)> },
    Plan { id: String },
    Permission { id: String },
    Stopped,
    Turn,
    Review,
    /// Its conversation is not here yet.
    Loading,
}

#[derive(Clone, PartialEq, Debug)]
enum Topic {
    Session { key: String, need: Need },
    /// A new story, a step at a time: what, where, what kind, then a yes.
    Story { text: String, repo: Option<(String, String)>, kind: Option<String>, made: bool },
    /// Talk was pressed: k0 listens first.
    Talk,
    /// Something to say, and then nothing to wait for.
    Said,
}

pub struct Car {
    lang: Lang,
    stories: Vec<Value>,
    repos: Vec<(String, String)>,
    /// The sessions followed live: who is blocked, so that a question is known before it is opened.
    talks: HashMap<String, Talk>,
    screen: Screen,
    topic: Option<Topic>,
    title: String,
    buttons: Vec<(&'static str, String)>,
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
            self.lang = if l.starts_with("it") { Lang::It } else { Lang::En };
        }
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
        } else if let Some(h) = ev["heard"].as_str() {
            self.listening = false;
            self.heard(h.trim());
        } else if ev["spoken"] == true {
            self.spoken();
        } else if ev.get("done").is_some() {
            self.done(&ev["done"]);
        }
        self.out()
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
        self.talks.retain(|k, _| self.follow.contains(k));
        self.later.retain(|(k, at)| self.stories.iter().any(|s| self::s(s, "key") == k && since(s) == *at));
        if self.cont && self.topic.is_none() {
            self.next_blocked();
        }
    }

    /// The past of a followed session, read once when it starts being followed.
    fn history(&mut self, h: &Value) {
        let session = s(h, "session").to_string();
        let talk = self.talks.entry(session.clone()).or_default();
        talk.call(&json!({"do": "history", "lines": h["lines"], "model": h["model"], "effort": h["effort"], "cwd": h["cwd"]}));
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
            "home" => self.go_home(),
            "group" => {
                self.stop_talking();
                self.screen = GROUPS.iter().find(|g| **g == x).map_or(Screen::Home, |g| Screen::List(g));
            }
            "item" => self.open(x, true),
            "new" => self.new_story(),
            "talk" => {
                if self.cont && self.next_blocked() {
                    return;
                }
                self.topic = Some(Topic::Talk);
                self.voice(t(self.lang, "Listening", "Ti ascolto"), vec![("stop", self.word("Stop", "Stop"))]);
                self.listening = true;
            }
            "continuous" => {
                if self.cont {
                    self.cont = false;
                    self.go_home();
                } else {
                    self.drive();
                }
            }
            "yes" => self.heard(if self.lang == Lang::It { "sì" } else { "yes" }),
            "no" => self.heard("no"),
            "later" => self.put_off(),
            "stop" => self.go_home(),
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

    fn spoken(&mut self) {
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
        if d["ok"] != true {
            let why = s(d, "why");
            self.utter(Topic::Said, format!("{} {why}", t(self.lang, "I couldn't do it:", "Non ci sono riuscito:")), false);
            return;
        }
        // A story just made: now it starts planning.
        if tag == "story" && let Some(id) = d["body"]["id"].as_i64() {
            self.send.push(json!({"tag": "start", "method": "POST", "path": format!("/api/story/{id}/start"), "body": {"command": "k0-plan"}}));
        }
    }

    // ── Opening a session ────────────────────────────────────────────────────

    fn open(&mut self, key: &str, first: bool) {
        let Some(st) = self.story(key).cloned() else { return self.go_home() };
        let session = s(&st, "session").to_string();
        let who = self.who(&st);
        let summary = [s(&st, "spoken"), s(&st, "wants")].into_iter().find(|w| !w.trim().is_empty()).unwrap_or_default().trim().to_string();
        let ask = self.open_ask(&session);
        let need = match (s(&st, "stand"), ask) {
            ("stopped", _) => Need::Stopped,
            (_, Some(a)) => match a.kind {
                AskKind::Questions(qs) => Need::Questions {
                    id: a.request_id,
                    qs: qs.into_iter().map(|q| (q.text, q.choices.into_iter().map(|c| c.label).collect(), q.many)).collect(),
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
        let l = self.lang;
        let next = if self.cont && self.served > 1 && first { t(l, "Next. ", "La prossima. ") } else { String::new() };
        let head = if first { format!("{next}{who}, ") } else { String::new() };
        let (said, buttons, listen) = match &need {
            Need::Loading => (format!("{head}{summary}"), vec![("later", self.word("Later", "Dopo")), ("stop", self.word("Stop", "Stop"))], false),
            Need::Stopped => (
                format!("{head}{}", t(l, "stopped halfway. Shall I tell it to go on?", "si è fermata a metà. Le dico di continuare?")),
                self.yes_no(),
                true,
            ),
            Need::Plan { .. } => (
                format!(
                    "{head}{} {summary} {}",
                    t(l, "has its plan ready.", "ha pronto il piano."),
                    t(l, "Shall I approve it, and let it go ahead without asking you?", "Lo approvo, e la lascio andare avanti senza chiederti niente?")
                ),
                self.yes_no(),
                true,
            ),
            Need::Permission { .. } => (
                format!("{head}{} {summary} {}", t(l, "needs a permission.", "chiede un permesso."), t(l, "Shall I allow it, this once?", "Lo permetto, solo per questa volta?")),
                self.yes_no(),
                true,
            ),
            Need::Questions { qs, .. } => {
                let intro = if qs.len() > 1 {
                    format!("{} {}", t(l, &format!("has {} questions.", qs.len()), &format!("ha {} domande.", qs.len())), t(l, "The first:", "La prima:"))
                } else {
                    t(l, "asks:", "chiede:")
                };
                let (q, c, many) = qs[0].clone();
                self.offer(&c, many);
                (format!("{head}{intro} {q} {}", self.read_out(&c, many)), vec![("choices", self.word("Show choices", "Mostra scelte")), ("later", self.word("Later", "Dopo"))], true)
            }
            Need::Turn => (
                format!("{head}{} {summary} {}", t(l, "has finished.", "ha finito."), t(l, "What shall I tell it?", "Cosa le dico?")),
                vec![("later", self.word("Later", "Dopo")), ("stop", self.word("Stop", "Stop"))],
                true,
            ),
            Need::Review => (
                format!("{head}{} {} {}", t(l, "is in review.", "è in revisione."), s(&st, "about"), t(l, "Shall I close the story?", "Chiudo la storia?")),
                self.yes_no(),
                true,
            ),
        };
        self.topic = Some(Topic::Session { key: key.to_string(), need });
        self.title = format!("{} · {}", spoken(&st), s(&st, "repo"));
        self.buttons = buttons;
        self.screen = Screen::Voice;
        self.speak(said, listen);
    }

    fn read_out(&self, choices: &[String], many: bool) -> String {
        let n = |i: usize| match self.lang {
            Lang::En => ["One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight"].get(i).copied().unwrap_or("Next"),
            Lang::It => ["Uno", "Due", "Tre", "Quattro", "Cinque", "Sei", "Sette", "Otto"].get(i).copied().unwrap_or("Poi"),
        };
        let l: Vec<String> = choices.iter().enumerate().map(|(i, c)| format!("{}, {}.", n(i), c.replace(" (Recommended)", ""))).collect();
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
        if h.is_empty() {
            // Nothing said: in Continuous it waits for later, otherwise the buttons stay.
            if self.cont {
                return self.put_off();
            }
            return;
        }
        match topic {
            Topic::Talk => self.asked_first(h),
            Topic::Story { .. } => self.story_heard(h),
            Topic::Said => {}
            Topic::Session { key, need } => {
                if later(h) {
                    return self.put_off();
                }
                let Some(st) = self.story(&key).cloned() else { return self.go_home() };
                self.act(&st, h, need);
                // Done with, until it moves on.
                if !self.send.is_empty() {
                    self.later.push((key, since(&st)));
                }
            }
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
                        let picks = numbers(h, choices.len(), self.lang).or_else(|| label(h, choices));
                        let answer = match picks {
                            Some(p) if !p.is_empty() && (*many || p.len() == 1) => {
                                p.iter().map(|i| choices[*i].replace(" (Recommended)", "")).collect::<Vec<_>>().join(", ")
                            }
                            _ => h.to_string(),
                        };
                        said.push((qs[at].0.clone(), answer));
                        self.next_question(key, session, id, qs, at, said);
                    }
                    Need::Plan { id } => self.confirm(h, &key, &session, &id, json!({"op": "approve_plan", "id": id, "then": "bypassPermissions"}), t(self.lang, "Approved. It has started.", "Approvato. È partita.")),
                    Need::Permission { id } => self.confirm(h, &key, &session, &id, json!({"op": "approve", "id": id, "remember": false}), t(self.lang, "Allowed. It's running.", "Permesso. Sta andando.")),
                    Need::Stopped => {
                        if yes(h) {
                            self.send.push(json!({"tag": "resume", "method": "POST", "path": format!("/api/story/{}/start", st["id"]), "body": {"resume": true}}));
                            self.utter(Topic::Said, t(self.lang, "Sent: go on. It's picking the work up.", "Inviato: continua. Riprende il lavoro."), false);
                        } else {
                            self.refuse(&st);
                        }
                    }
                    Need::Review => {
                        if yes(h) {
                            self.send.push(json!({"tag": "done", "method": "POST", "path": format!("/api/story/{}/done", st["id"]), "body": {}}));
                            self.utter(Topic::Said, t(self.lang, "Closed. It closes as soon as it has finished.", "Chiusa. Si chiude appena ha finito."), false);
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
                let said = if words.is_empty() { picks.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(" ") } else { words };
                self.heard(&said);
            }
            _ => {}
        }
    }

    fn next_question(&mut self, key: String, session: String, id: String, qs: Vec<(String, Vec<String>, bool)>, at: usize, said: Vec<(String, String)>) {
        if at + 1 < qs.len() {
            let (q, c, many) = qs[at + 1].clone();
            self.offer(&c, many);
            let text = format!("{} {q} {}", t(self.lang, "Next question:", "Prossima domanda:"), self.read_out(&c, many));
            self.topic = Some(Topic::Session { key, need: Need::Questions { id, qs, at: at + 1, said } });
            return self.speak(text, true);
        }
        // Still the same question? Otherwise nothing goes.
        if !self.still_asked(&session, &id) {
            return self.utter(Topic::Said, t(self.lang, "The question changed in the meantime, so nothing was sent.", "Nel frattempo la domanda è cambiata, quindi non ho inviato niente."), false);
        }
        let answers: Vec<Value> = said.iter().map(|(q, a)| json!([q, a])).collect();
        self.send.push(json!({"tag": "answer", "method": "POST", "path": format!("/api/session/{session}/send"), "body": {"op": {"op": "answer", "id": id, "answers": answers}}}));
        let told = said.iter().map(|(_, a)| a.as_str()).collect::<Vec<_>>().join(t(self.lang, ". Then, ", ". Poi, ").as_str());
        self.utter(Topic::Said, format!("{} {told}.", t(self.lang, "Sent:", "Inviato:")), false);
    }

    /// A yes, to that very question, while it is still asked: anything else is a no.
    fn confirm(&mut self, h: &str, key: &str, session: &str, id: &str, op: Value, done: String) {
        if yes(h) {
            if !self.still_asked(session, id) {
                return self.utter(Topic::Said, t(self.lang, "The question changed in the meantime, so nothing was approved.", "Nel frattempo la domanda è cambiata, quindi non ho approvato niente."), false);
            }
            self.send.push(json!({"tag": "op", "method": "POST", "path": format!("/api/session/{session}/send"), "body": {"op": op}}));
            return self.utter(Topic::Said, done, false);
        }
        if no(h) {
            return self.refuse(&self.story(key).cloned().unwrap_or_default());
        }
        // Neither: asked once more, and nothing is done.
        let again = t(self.lang, "That wasn't a clear yes, so nothing has been done. Yes or no?", "Non era un sì chiaro, quindi non ho fatto niente. Sì o no?");
        self.speak(again, true);
    }

    fn still_asked(&self, session: &str, id: &str) -> bool {
        self.open_ask(session).is_some_and(|a| a.request_id == id) && self.stories.iter().any(|st| self::s(st, "session") == session && matches!(group_of(st), Some("approve" | "answer")))
    }

    fn refuse(&mut self, st: &Value) {
        self.later.push((s(st, "key").to_string(), since(st)));
        self.utter(Topic::Said, t(self.lang, "All right. Nothing has been done, and it's still waiting.", "Va bene. Non ho fatto niente, e aspetta ancora."), false);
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
            let f: Vec<String> = self.group("finished").iter().map(|s| self.who(s)).collect();
            let text = if f.is_empty() { t(self.lang, "Nobody, for now.", "Nessuno, per ora.") } else { format!("{}.", f.join("; ")) };
            self.title = t(self.lang, "Finished", "Hanno finito");
            return self.utter(Topic::Said, text, false);
        }
        let words: Vec<String> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(str::to_string).collect();
        let found = self
            .stories
            .iter()
            .filter(|st| !s(st, "session").is_empty() || s(st, "state") == "Review")
            .map(|st| (words.iter().filter(|w| spoken(st).to_lowercase().contains(w.as_str()) || s(st, "key").eq_ignore_ascii_case(w)).count(), st))
            .filter(|(n, _)| *n > 0)
            .max_by_key(|(n, _)| *n)
            .map(|(_, st)| s(st, "key").to_string());
        match found {
            Some(k) => self.open(&k, true),
            None => self.utter(
                Topic::Said,
                t(self.lang, "I didn't understand which session. Say its name, or new story, or who has finished.", "Non ho capito quale sessione. Dimmi il nome, oppure nuova storia, oppure chi ha finito."),
                false,
            ),
        }
    }

    // ── A new story ──────────────────────────────────────────────────────────

    fn new_story(&mut self) {
        self.stop_talking();
        self.topic = Some(Topic::Story { text: String::new(), repo: None, kind: None, made: false });
        self.title = t(self.lang, "New story", "Nuova storia");
        self.buttons = vec![("stop", self.word("Stop", "Stop"))];
        self.screen = Screen::Voice;
        self.speak(t(self.lang, "What do you want done?", "Cosa vuoi fare?"), true);
    }

    fn story_heard(&mut self, h: &str) {
        let Some(Topic::Story { mut text, mut repo, mut kind, made }) = self.topic.clone() else { return };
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
            repo = numbers(h, self.repos.len(), self.lang)
                .and_then(|p| p.first().copied())
                .map(|i| self.repos[i].clone())
                .or_else(|| named(h, &self.repos));
        } else if asking_kind {
            kind = TYPES.iter().find(|ty| h.to_lowercase().contains(&kind_word(ty, self.lang))).map(|t| t.to_string()).or_else(|| guess_kind(h));
        } else if waiting_yes {
            if yes(h) {
                let (_, path) = repo.clone().unwrap_or_default();
                self.send.push(json!({"tag": "story", "method": "POST", "path": "/api/story",
                    "body": {"title": title_of(&text), "text": text, "repo_path": path, "type": kind}}));
                self.topic = Some(Topic::Story { text, repo, kind, made: true });
                return self.utter(Topic::Said, t(self.lang, "It's on the board, and planning is starting.", "È sul board, e la pianificazione sta partendo."), false);
            }
            return self.utter(Topic::Said, t(self.lang, "All right, I haven't created anything.", "Va bene, non ho creato niente."), false);
        }
        self.topic = Some(Topic::Story { text: text.clone(), repo: repo.clone(), kind: kind.clone(), made: false });
        let stop = ("stop", self.word("Stop", "Stop"));
        let choices = ("choices", self.word("Show choices", "Mostra scelte"));
        if repo.is_none() {
            let names: Vec<String> = self.repos.iter().map(|r| r.0.clone()).collect();
            self.offer(&names, false);
            self.buttons = vec![choices, stop];
            let q = format!("{} {}", t(self.lang, "In which repository?", "In quale repository?"), self.read_out(&names, false));
            return self.speak(q, true);
        }
        if kind.is_none() {
            let kinds: Vec<String> = TYPES.iter().map(|k| kind_word(k, self.lang)).collect();
            self.offer(&kinds, false);
            self.buttons = vec![choices, stop];
            return self.speak(t(self.lang, "Is it a bug, a feature, a change, a question or a chore?", "È un bug, una funzionalità, una modifica, una domanda o un lavoro di manutenzione?"), true);
        }
        self.buttons = self.yes_no();
        let read = format!(
            "{}, {}, in {}: {text} {}",
            title_of(&text).replace('-', " "),
            kind_word(kind.as_deref().unwrap_or("Feature"), self.lang),
            repo.map(|r| r.0).unwrap_or_default(),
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
            t(l, "Continuous is on. Nobody is blocked: I'll tell you when somebody is.", "Modalità continua accesa. Nessuno è bloccato: te lo dico io quando succede.")
        } else {
            format!(
                "{} {} {}",
                t(l, "Continuous is on.", "Modalità continua accesa."),
                if n == 1 { t(l, "One session is blocked.", "Una sessione è bloccata.") } else { t(l, &format!("{n} sessions are blocked."), &format!("{n} sessioni sono bloccate.")) },
                t(l, "I'll start with the one that has waited longest.", "Comincio da quella che aspetta da più tempo.")
            )
        };
        self.title = t(l, "Continuous", "Continua");
        self.buttons = vec![("stop", self.word("Stop", "Stop"))];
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
            return self.utter(Topic::Said, t(self.lang, "Nobody else needs you. I'll be quiet until somebody does.", "Nessun altro ha bisogno di te. Sto zitto finché qualcuno non si ferma."), false);
        }
        self.screen = Screen::Home;
    }

    // ── Talking ──────────────────────────────────────────────────────────────

    fn speak(&mut self, text: String, then_listen: bool) {
        self.say = Some(text);
        self.then_listen = then_listen;
        self.listening = false;
        self.screen = Screen::Voice;
    }

    fn utter(&mut self, topic: Topic, text: String, listen: bool) {
        self.topic = Some(topic);
        self.buttons = vec![("stop", self.word("Stop", "Stop"))];
        self.speak(text, listen);
    }

    fn voice(&mut self, title: String, buttons: Vec<(&'static str, String)>) {
        self.title = title;
        self.buttons = buttons;
        self.screen = Screen::Voice;
    }

    fn stop_talking(&mut self) {
        self.topic = None;
        self.stop_talking_keep_topic();
    }

    fn stop_talking_keep_topic(&mut self) {
        self.listening = false;
        self.then_listen = false;
        self.asked += 1;
    }

    fn go_home(&mut self) {
        self.stop_talking();
        self.screen = Screen::Home;
    }

    fn word(&self, en: &str, it: &str) -> String {
        t(self.lang, en, it)
    }

    fn yes_no(&self) -> Vec<(&'static str, String)> {
        vec![("yes", self.word("Yes", "Sì")), ("no", self.word("No", "No"))]
    }

    // ── Going out ────────────────────────────────────────────────────────────

    fn out(&mut self) -> Value {
        let l = self.lang;
        let cont = json!({"action": "continuous", "label": t(l, "Continuous", "Continua"), "on": self.cont});
        let home = json!({"action": "home", "label": t(l, "Home", "Home")});
        let screen = if self.away {
            json!({"kind": "away", "title": t(l, "Your Mac isn't answering", "Il tuo Mac non risponde"), "about": t(l, "Nothing has been sent.", "Non è stato inviato niente.")})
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
                    "mode": if self.listening { "listening" } else { "speaking" },
                    "left": home, "right": cont,
                    "buttons": self.buttons.iter().map(|(a, label)| json!({"action": a, "label": label})).collect::<Vec<_>>(),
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
        })
    }
}

// ── Understanding a few words, without a model ───────────────────────────────

fn words(h: &str) -> Vec<String> {
    h.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// A clear yes: it begins with yes, has nothing against it, and is short.
pub fn yes(h: &str) -> bool {
    const YES: [&str; 7] = ["yes", "yeah", "yep", "sì", "si", "certo", "sure"];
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

/// The choices named by number, in a short answer: "one and three", "la seconda", "2".
fn numbers(h: &str, count: usize, _lang: Lang) -> Option<Vec<usize>> {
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
    let w = words(h);
    if w.len() > 7 {
        return None;
    }
    let mut out = Vec::new();
    for x in &w {
        if let Some(i) = N.iter().position(|n| n.contains(&x.as_str()))
            && i < count
            && !out.contains(&i)
        {
            out.push(i);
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
    let bug = ["doesn't work", "don't work", "broken", "error", "crash", "bug", "non funziona", "non funzionano", "rotto", "errore", "si blocca"];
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
        "the", "a", "an", "to", "of", "i", "we", "it", "is", "and", "that", "please", "want", "would", "like", "so", "for", "in",
        "on", "il", "lo", "la", "gli", "le", "un", "una", "uno", "di", "da", "del", "della", "che", "e", "ed", "allora", "vorrei",
        "voglio", "per", "con", "è", "ok", "mi", "ci", "si", "al", "alla", "nel", "nella", "sul", "sulla", "don't", "i'd",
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
        live(session, json!({"type": "control_request", "request_id": id, "request": {"subtype": "can_use_tool",
            "tool_name": "AskUserQuestion", "input": {"questions": [{"question": "Which details stay?", "header": "Details", "multiSelect": many,
            "options": [{"label": "State and time", "description": ""}, {"label": "Memory in use", "description": ""}, {"label": "The arrows", "description": ""}]}]}}}))
    }

    fn plan(session: &str, id: &str) -> Value {
        live(session, json!({"type": "control_request", "request_id": id, "request": {"subtype": "can_use_tool",
            "tool_name": "ExitPlanMode", "input": {"plan": "Colour the tab."}}}))
    }

    fn car() -> Car {
        let mut c = Car::default();
        c.call(&json!({"lang": "en"}));
        c
    }

    fn tap(c: &mut Car, a: &str, x: &str) -> Value {
        c.call(&json!({"tap": a, "x": x}))
    }

    fn heard(c: &mut Car, h: &str) -> Value {
        c.call(&json!({"heard": h}))
    }

    fn spoken(c: &mut Car) -> Value {
        c.call(&json!({"spoken": true}))
    }

    #[test]
    fn it_opens_in_silence_with_the_four_groups() {
        let mut c = car();
        let o = c.call(&home(vec![story("K14", "Tab-Bar-Colours", "approve", 1), story("K12", "Native-Board", "ask", 2), story("K4", "Pricing-Page", "turn", 3), story("K16", "Dictation", "work", 4)]));
        assert_eq!(o["say"], Value::Null, "nothing is said until something is pressed");
        let badges: Vec<i64> = o["screen"]["cells"].as_array().unwrap().iter().map(|c| c["badge"].as_i64().unwrap()).collect();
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
        let rows: Vec<&str> = o["screen"]["rows"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap()).collect();
        assert_eq!(rows, ["File Viewer", "Pricing Page"]);
    }

    #[test]
    fn a_question_is_read_by_number_and_answered_by_number() {
        let mut c = car();
        c.call(&home(vec![story("K12", "Native-Board", "ask", 1)]));
        c.call(&question("s-K12", "r1", true));
        let o = tap(&mut c, "item", "K12");
        let said = o["say"].as_str().unwrap();
        assert!(said.starts_with("Native Board, in k0-desk, asks: Which details stay? One, State and time. Two, Memory in use."), "{said}");
        assert!(said.ends_with("Or tell me something else."));
        assert_eq!(o["listen"], false, "it listens once it has finished speaking");
        assert_eq!(spoken(&mut c)["listen"], true);
        let o = heard(&mut c, "One and three");
        assert_eq!(o["send"][0]["body"]["op"], json!({"op": "answer", "id": "r1", "answers": [["Which details stay?", "State and time, The arrows"]]}));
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
        assert!(o["say"].as_str().unwrap().starts_with("In which repository? One, k0-desk."), "a bug, so only where is asked");
        let o = heard(&mut c, "three");
        let said = o["say"].as_str().unwrap();
        assert!(said.starts_with("Links-Footer-Work-Phones".replace('-', " ").as_str()) && said.contains("bug, in site"), "{said}");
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
        c.call(&home(vec![story("K12", "Native-Board", "ask", 30), story("K14", "Tab-Bar-Colours", "approve", 10), story("K4", "Pricing-Page", "turn", 1)]));
        c.call(&plan("s-K14", "p1"));
        c.call(&question("s-K12", "r1", false));
        let o = tap(&mut c, "continuous", "");
        assert!(o["say"].as_str().unwrap().contains("2 sessions are blocked"));
        let o = spoken(&mut c);
        assert!(o["say"].as_str().unwrap().starts_with("Tab Bar Colours, in k0-desk"), "the longest wait first: {o}");
        // Meanwhile another one stops: nothing is said about it now.
        let o = c.call(&home(vec![story("K12", "Native-Board", "ask", 30), story("K14", "Tab-Bar-Colours", "approve", 10), story("K6", "Fix-Footer", "ask", 40)]));
        assert_eq!(o["say"], Value::Null);
        spoken(&mut c);
        heard(&mut c, "yes");
        let o = spoken(&mut c);
        assert!(o["say"].as_str().unwrap().starts_with("Next. Native Board") || o["say"].as_str().unwrap().contains("Native Board"), "{o}");
        assert!(!o.to_string().contains("Pricing Page"), "who has finished is never brought up");
    }

    #[test]
    fn continuous_is_quiet_when_nobody_is_blocked_and_speaks_when_somebody_stops() {
        let mut c = car();
        c.call(&home(vec![story("K4", "Pricing-Page", "turn", 1)]));
        tap(&mut c, "continuous", "");
        let o = spoken(&mut c);
        assert_eq!((o["say"].clone(), o["listen"].clone(), o["screen"]["kind"].clone()), (Value::Null, json!(false), json!("home")));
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
        c.call(&home(vec![story("K14", "Tab-Bar-Colours", "approve", 1)]));
        c.call(&plan("s-K14", "p1"));
        let o = tap(&mut c, "item", "K14");
        assert!(o["say"].as_str().unwrap().contains("ha pronto il piano"));
        assert!(!yes("sì, ma aspetta"));
        assert!(yes("Sì grazie"));
        assert_eq!(numbers("la seconda", 3, Lang::It), Some(vec![1]));
    }

    #[test]
    fn the_mac_away_sends_nothing() {
        let mut c = car();
        c.call(&home(vec![]));
        let o = c.call(&json!({"away": true}));
        assert_eq!((o["screen"]["kind"].clone(), o["listen"].clone()), (json!("away"), json!(false)));
    }
}

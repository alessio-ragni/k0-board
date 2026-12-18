//! k0 Car: what the car says about a session, ready before anybody asks.
//!
//! When a session stops for the driver, k0 asks Claude on this Mac, once, for one or two sentences to
//! be read aloud: no tools, the small model, the person's own subscription. The car gets them with
//! the first screen (`/api/home?car=<lang>`), and until they are ready it says the one line k0
//! already has (`wants`), so nobody ever waits for a model in the car.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use crate::App;
use crate::services::run::Cmd;
use crate::services::writer;

/// What is sent at most, of a long plan or answer.
const MOST: usize = 8000;

#[derive(Default)]
pub struct Summaries {
    /// By session: what it was made for (the session's state since, and the language), and the words.
    known: Mutex<HashMap<String, (String, Option<String>)>>,
}

/// The instruction, in the language the car speaks.
fn asking(lang: &str) -> String {
    let language = if lang.starts_with("it") { "Italian" } else { "English" };
    format!(
        "You are k0's voice in a car. Below is what a coding session is waiting for from its developer, who is driving. \
         Say in {language}, in at most two short sentences, what it wants, so that it can be read aloud. \
         No Markdown, no lists, no code, no file paths, no numbers that are hard to say. \
         Do not name the session and do not ask anything: begin with the content itself."
    )
}

impl Summaries {
    /// The sentences for `session` as it stands since `since`, when they are ready. The first time
    /// they are asked for, they are started, and `None` comes back.
    pub fn of(&self, app: &App, session: &str, since: &str, lang: &str, what: &str) -> Option<String> {
        let at = format!("{since}|{lang}");
        {
            let mut known = self.known.lock().unwrap();
            if let Some((was, said)) = known.get(session)
                && *was == at
            {
                return said.clone();
            }
            known.insert(session.to_string(), (at.clone(), None));
        }
        let Some(claude) = writer::claude(app).filter(|_| !what.trim().is_empty()) else { return None };
        let input: String = what.chars().take(MOST).collect();
        let cmd = Cmd::new(claude)
            .args(["-p".to_string(), asking(lang), "--model".into(), "haiku".into(), "--tools".into(), String::new(), "--no-session-persistence".into(), "--output-format".into(), "text".into()])
            .cwd(&app.cfg.root)
            // The subscription, never tokens on a key (docs/mobile/README.md).
            .env_remove("ANTHROPIC_API_KEY")
            .stdin(input.into_bytes())
            .timeout(Duration::from_secs(90));
        let (me, session) = (app.arc(), session.to_string());
        std::thread::spawn(move || {
            let out = me.run.run(&cmd);
            let said = String::from_utf8_lossy(&out.stdout).split_whitespace().collect::<Vec<_>>().join(" ");
            if out.code == Some(0) && !said.is_empty() {
                let mut known = me.svc.mobile.car.known.lock().unwrap();
                // Only if the session has not moved on meanwhile.
                if let Some((was, words)) = known.get_mut(&session)
                    && *was == at
                {
                    *words = Some(said);
                }
            }
        });
        None
    }
}

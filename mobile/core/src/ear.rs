//! When somebody begins to speak and when they have finished, from how loud it is.
//!
//! The device sends the loudness of each short piece of sound; this says what to make of it. The
//! noise around is learnt as it goes, so a motorway and a quiet desk both work, and while k0 itself
//! is speaking it takes more to be heard, so that it does not hear itself.

use std::collections::VecDeque;

use serde_json::{Value, json};

/// The quietest thing that is ever a voice, of a full scale of 1.
const VOICE: f64 = 0.008;
/// A cough or a door is shorter than this.
const BEGINS: f64 = 180.0;
/// Over k0 a little more, but no more than a "stop".
const OVER_K0: f64 = 200.0;
/// How long a silence ends a phrase: people breathe in the middle of one.
const ENDS: f64 = 700.0;
/// Nobody speaks: k0 stops waiting.
const NOTHING: f64 = 9_000.0;
const LONGEST: f64 = 60_000.0;
/// The last three seconds or so say what the noise around is: a voice has gaps, a motorway has not.
const LATELY: usize = 60;
const ENOUGH: usize = 8;

pub struct Ear {
    lately: VecDeque<f64>,
    loud: f64,
    quiet: f64,
    since: f64,
    speaking: bool,
}

impl Default for Ear {
    fn default() -> Self {
        Ear { lately: VecDeque::new(), loud: 0.0, quiet: 0.0, since: 0.0, speaking: false }
    }
}

impl Ear {
    /// `{reset: true}`, or `{level, ms, over}`: how loud a piece `ms` long is, and whether k0 is
    /// speaking. → `{is}`: `quiet`, `began`, `speaking`, `ended`, or `nothing` when nobody did.
    pub fn call(&mut self, ask: &Value) -> Value {
        if ask["reset"] == true {
            // What the noise around is like is kept.
            *self = Ear { lately: std::mem::take(&mut self.lately), ..Ear::default() };
            return json!({"is": "quiet"});
        }
        let (level, ms) = (ask["level"].as_f64().unwrap_or(0.0), ask["ms"].as_f64().unwrap_or(0.0));
        let over = ask["over"] == true;
        self.lately.push_back(level);
        if self.lately.len() > LATELY {
            self.lately.pop_front();
        }
        let mut sorted: Vec<f64> = self.lately.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let floor = sorted[sorted.len() / 5];
        let bar = (floor * if over { 4.0 } else { 2.6 }).max(VOICE);
        self.since += ms;
        // Half the bar is enough to go on: the end of a word is softer than its beginning.
        let voice = level > if self.speaking { bar * 0.6 } else { bar };
        if voice {
            self.loud += ms;
            self.quiet = 0.0;
        } else {
            self.quiet += ms;
            if !self.speaking {
                self.loud = (self.loud - ms).max(0.0);
            }
        }
        let is = if self.speaking {
            if self.quiet >= ENDS || self.since >= LONGEST {
                self.speaking = false;
                self.loud = 0.0;
                "ended"
            } else {
                "speaking"
            }
        } else if self.lately.len() >= ENOUGH && self.loud >= if over { OVER_K0 } else { BEGINS } {
            self.speaking = true;
            self.since = 0.0;
            "began"
        } else if !over && self.since >= NOTHING {
            "nothing"
        } else {
            "quiet"
        };
        json!({"is": is})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hear(ear: &mut Ear, level: f64, ms: usize, over: bool) -> Vec<String> {
        (0..ms / 50).map(|_| ear.call(&json!({"level": level, "ms": 50, "over": over}))["is"].as_str().unwrap().to_string()).filter(|s| s != "quiet" && s != "speaking").collect()
    }

    #[test]
    fn a_phrase_with_a_breath_in_it_is_one() {
        for noise in [0.002, 0.02] {
            let mut ear = Ear::default();
            hear(&mut ear, noise, 4000, false);
            ear.call(&json!({"reset": true}));
            assert_eq!(hear(&mut ear, noise, 1000, false), Vec::<String>::new(), "the noise around is not a voice: {noise}");
            assert_eq!(hear(&mut ear, 0.12, 700, false), ["began"]);
            assert_eq!(hear(&mut ear, noise, 500, false), Vec::<String>::new());
            assert_eq!(hear(&mut ear, 0.12, 700, false), Vec::<String>::new());
            assert_eq!(hear(&mut ear, noise, 900, false), ["ended"]);
        }
    }

    #[test]
    fn a_knock_is_nothing_and_nobody_is_waited_for_nine_seconds() {
        let mut ear = Ear::default();
        assert_eq!(hear(&mut ear, 0.3, 100, false), Vec::<String>::new());
        assert_eq!(hear(&mut ear, 0.002, 8800, false).len(), 0);
        assert_eq!(hear(&mut ear, 0.002, 150, false).first().map(String::as_str), Some("nothing"));
    }

    #[test]
    fn over_k0_it_takes_a_real_voice() {
        let mut ear = Ear::default();
        hear(&mut ear, 0.01, 4000, true);
        assert_eq!(hear(&mut ear, 0.03, 3000, true), Vec::<String>::new(), "what is left of its own voice");
        assert_eq!(hear(&mut ear, 0.2, 250, true), ["began"], "a stop is this short");
    }
}

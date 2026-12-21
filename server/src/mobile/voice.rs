//! What is said to a phone, a tablet or a browser, turned into text here by Whisper, the one k0
//! Dictate uses ([`dictate`]).
//!
//! The sound arrives while the person is still speaking, so at the end there is only the writing to
//! wait for. It is 16-bit mono at 16 kHz, kept in memory and then in one file, which goes as soon as
//! it has been heard.
//!
//! A phone on a train loses the network: a piece may come twice, or not come, and is sent again.
//! Each says where in the recording it begins (`at`), so nothing is kept twice and a gap is asked for
//! again; the phone keeps the whole recording until the text has come back.

use std::collections::HashMap;
use std::sync::Mutex;

use k0_core::js;
use serde_json::json;

use crate::App;
use crate::api::{Res, send};
use crate::services::{cloud, dictate};

const RATE: u32 = 16_000;
/// Ten minutes. Nobody says more than that at a phone in one go.
const MOST: usize = RATE as usize * 2 * 60 * 10;
/// One left hanging by a phone that lost the network: it may come back to it within the hour.
const STALE: i64 = 60 * 60_000;

struct Take {
    device: String,
    sound: Vec<u8>,
    heard: i64,
}

#[derive(Default)]
pub struct Voice {
    takes: Mutex<HashMap<String, Take>>,
}

impl Voice {
    #[cfg(test)]
    pub fn test_take(&self, id: &str, device: &str) {
        self.takes.lock().unwrap().insert(id.into(), Take { device: device.into(), sound: Vec::new(), heard: js::now() });
    }
}

/// Whether this Mac can write down what is said.
pub fn ready(app: &App) -> bool {
    dictate::find_whisper(app).is_some() && dictate::find_model(app).is_some()
}

pub fn begin(app: &App, device: &str) -> Res {
    // Whisper takes a moment to wake: it does it while the person speaks.
    if !ready(app) || dictate::warm(app).is_none() {
        super::jot(app, "voice: no Whisper on this Mac");
        return send(503, json!({"error": "This Mac has no Whisper to write down what you say. Write it instead."}));
    }
    let now = js::now();
    let id = cloud::random_uuid();
    let mut takes = app.svc.mobile.voice.takes.lock().unwrap();
    // Several may wait, one per recording the phone could not finish; an hour later they are gone.
    takes.retain(|_, t| now - t.heard < STALE);
    takes.insert(id.clone(), Take { device: device.into(), sound: Vec::new(), heard: now });
    send(200, json!({"id": id, "rate": RATE}))
}

fn gone() -> Res {
    send(404, json!({"error": "k0 lost that recording. Say it again."}))
}

/// A piece of the recording, from byte `at` on (the end, when not said). Answers how much is here.
pub fn more(app: &App, device: &str, id: &str, at: Option<usize>, sound: &[u8]) -> Res {
    let mut takes = app.svc.mobile.voice.takes.lock().unwrap();
    let Some(take) = takes.get_mut(id).filter(|t| t.device == device) else { return gone() };
    let have = take.sound.len();
    let at = at.unwrap_or(have);
    // Something in between did not arrive: the phone sends again from here.
    if at > have {
        return send(409, json!({"error": "A piece is missing.", "have": have}));
    }
    // Sent twice: what is already here is not kept again.
    let new = sound.get(have - at..).unwrap_or_default();
    if have + new.len() > MOST {
        return send(413, json!({"error": "Ten minutes is the most k0 can hear in one go."}));
    }
    take.sound.extend_from_slice(new);
    take.heard = js::now();
    send(200, json!({"ok": true, "have": take.sound.len()}))
}

pub fn forget(app: &App, device: &str, id: &str) -> Res {
    app.svc.mobile.voice.takes.lock().unwrap().retain(|k, t| k != id || t.device != device);
    send(200, json!({"ok": true}))
}

/// Whisper finds the language by itself, but not of a word alone ("Sì" is "C." to it): for those
/// `lang` says which one is being spoken. A second and a half of it is the quiet around the word.
const A_WORD: usize = RATE as usize * 2 * 5 / 2;

pub fn end(app: &App, device: &str, id: &str, lang: Option<&str>) -> Res {
    let take = {
        let mut takes = app.svc.mobile.voice.takes.lock().unwrap();
        if !takes.get(id).is_some_and(|t| t.device == device) {
            return gone();
        }
        takes.remove(id)
    };
    let Some(take) = take else { return gone() };
    // Less than a third of a second: a tap, not a phrase.
    if take.sound.len() < RATE as usize * 2 / 3 {
        return send(200, json!({"text": ""}));
    }
    let dir = dictate::live_dir(app);
    let mut n = [0u8; 8];
    let _ = getrandom::getrandom(&mut n);
    let wav = dir.join(format!("{:015}.wav", u64::from_le_bytes(n) % 1_000_000_000_000_000));
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&wav, wave(&take.sound))).map_err(|e| e.to_string())?;
    let said = dictate::transcribe_live(app, &json!({"wav": wav.to_string_lossy(), "lang": lang.filter(|l| ["it", "en"].contains(l) && take.sound.len() < A_WORD)}), dictate::Opts::default());
    match said["error"].as_str() {
        Some(why) => {
            super::jot(app, &format!("voice: Whisper did not write down {} s: {why}", take.sound.len() / (RATE as usize * 2)));
            send(502, json!({"error": why}))
        }
        None => send(200, json!({"text": said["text"], "ms": said["ms"], "lang": said["lang"]})),
    }
}

/// The sound with the 44 bytes a WAV file begins with.
pub fn wave(sound: &[u8]) -> Vec<u8> {
    let sound = &sound[..sound.len() & !1];
    let len = sound.len() as u32;
    let mut out = Vec::with_capacity(sound.len() + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(sound);
    out
}

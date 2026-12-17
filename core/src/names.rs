//! A story's name on its sessions: `titleCase` from `web/title.js` and `titleName`/`sessionName`
//! from `server/launcher.js`.

use crate::js::{self, Row};

/// A session's name and a window's title are cut here, between two words.
pub const MAX: usize = 80;

/// Strips the combining marks NFD would split off the Latin letters people type.
fn fold_accents(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        let base = match c {
            'À'..='Å' => 'A', 'Ç' => 'C', 'È'..='Ë' => 'E', 'Ì'..='Ï' => 'I', 'Ñ' => 'N', 'Ò'..='Ö' => 'O',
            'Ù'..='Ü' => 'U', 'Ý' => 'Y', 'à'..='å' => 'a', 'ç' => 'c', 'è'..='ë' => 'e', 'ì'..='ï' => 'i',
            'ñ' => 'n', 'ò'..='ö' => 'o', 'ù'..='ü' => 'u', 'ý' | 'ÿ' => 'y',
            '\u{300}'..='\u{36f}' => continue,
            c => c,
        };
        out.push(base);
    }
    out
}

/// `titleCase(raw)`.
pub fn title_case(raw: &str) -> String {
    let t = dashed(raw);
    if t.len() <= MAX {
        return t;
    }
    // Letters, figures and dashes alone: a byte each. One word longer than that has nowhere to be cut.
    let end = if t.as_bytes()[MAX] == b'-' { MAX } else { t[..MAX].rfind('-').filter(|at| *at > 0).unwrap_or(MAX) };
    t[..end].to_string()
}

/// The title rule without a length: words with a capital, joined by dashes, nothing cut.
pub fn dashed(raw: &str) -> String {
    let folded = fold_accents(raw);
    let mut dashed = String::new();
    let mut in_run = false;
    for c in folded.chars() {
        if c.is_ascii_alphanumeric() {
            dashed.push(c);
            in_run = false;
        } else if !in_run {
            dashed.push('-');
            in_run = true;
        }
    }
    let dashed = dashed.trim_start_matches('-');
    let words: Vec<String> = dashed
        .split('-')
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                Some(f) => f.to_ascii_uppercase().to_string() + cs.as_str(),
                None => String::new(),
            }
        })
        .collect();
    words.join("-")
}

/// A story's or an epic's title has at most this many words.
pub const TITLE_WORDS: usize = 6;

/// A title as it is kept: words with a capital, joined by dashes (`Fix-The-Login`), no more than
/// [`TITLE_WORDS`]. Too many words is refused with the sentence that says so, never cut.
pub fn story_title(raw: &str) -> Result<String, String> {
    let t = dashed(raw).trim_matches('-').to_string();
    let words = t.split('-').filter(|w| !w.is_empty()).count();
    if words > TITLE_WORDS {
        return Err(format!(
            "A title has at most {TITLE_WORDS} words, joined by dashes: “{t}” has {words}. Say it in fewer words; the rest goes in the description."
        ));
    }
    Ok(t)
}

/// `titleName(title)`.
pub fn title_name(title: &str) -> String {
    let t = title_case(title);
    let t = t.trim_end_matches('-');
    if t.is_empty() { "Untitled".into() } else { t.to_string() }
}

/// `sessionName(story)`: `K1136-Fix-Now-2h`, or the title alone without a real key.
pub fn session_name(story: &Row) -> String {
    let title = match story.get("title") {
        Some(v) if js::truthy(v) => js::to_string(v),
        _ => String::new(),
    };
    let n = js::opt_number(story.get("key_num"));
    if !js::is_integer(n) || n < 1.0 {
        return title_name(&title);
    }
    let key = format!("K{}", n as i64);
    // `^\s*K42(?![0-9])[^a-zA-Z0-9]*`, case-insensitive.
    let rest = title.trim_start();
    let stripped = if rest.len() >= key.len() && rest[..key.len()].eq_ignore_ascii_case(&key) {
        let after = &rest[key.len()..];
        if after.starts_with(|c: char| c.is_ascii_digit()) {
            title.clone()
        } else {
            after.trim_start_matches(|c: char| !c.is_ascii_alphanumeric()).to_string()
        }
    } else {
        title.clone()
    };
    format!("{key}-{}", title_name(&stripped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn titles() {
        assert_eq!(story_title("fix the login"), Ok("Fix-The-Login".into()));
        assert_eq!(story_title("One Claude per session"), Ok("One-Claude-Per-Session".into()), "four words pass");
        assert_eq!(story_title("one two three four five six"), Ok("One-Two-Three-Four-Five-Six".into()), "and six");
        assert!(story_title("one two three four five six seven").is_err(), "seven are refused, not cut");
        assert_eq!(story_title(&"a".repeat(80)).unwrap().len(), 80, "a long word is never cut");
        assert_eq!(story_title("MCP di k0"), Ok("MCP-Di-K0".into()));
        assert_eq!(title_case("claude code"), "Claude-Code");
        assert_eq!(title_case("Fix-API"), "Fix-API");
        assert_eq!(title_case("fix api"), "Fix-Api");
        assert_eq!(title_case("Export CSV"), "Export-CSV");
        assert_eq!(title_case("perché sì "), "Perche-Si-");
        assert_eq!(title_name("fix now 2h "), "Fix-Now-2h");
        assert_eq!(title_name("!!!"), "Untitled");
        let long = "Storia-Non-Arrivato-Quando-Un-Invio-Fallisce-Su-Tutti-I-Canali-Del-Cliente-Finale-Oggi";
        assert_eq!(title_name(long), "Storia-Non-Arrivato-Quando-Un-Invio-Fallisce-Su-Tutti-I-Canali-Del-Cliente", "cut between two words");
        assert_eq!(title_name(&"a".repeat(90)).len(), MAX);
    }

    #[test]
    fn session_names() {
        let row = |t: &str, k: i64| json!({"title": t, "key_num": k}).as_object().unwrap().clone();
        assert_eq!(session_name(&row("fix now 2h", 1136)), "K1136-Fix-Now-2h");
        assert_eq!(session_name(&row("K1136 - fix it", 1136)), "K1136-Fix-It");
        assert_eq!(session_name(&row("K11360 thing", 1136)), "K1136-K11360-Thing");
        assert_eq!(session_name(&row("offline", -3)), "Offline");
    }
}

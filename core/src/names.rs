//! A story's name on its sessions: `titleCase` from `web/title.js` and `titleName`/`sessionName`
//! from `server/launcher.js`.

use crate::js::{self, Row};

pub const MAX: usize = 60;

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
    words.join("-").chars().take(MAX).collect()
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
        assert_eq!(title_case("claude code"), "Claude-Code");
        assert_eq!(title_case("Fix-API"), "Fix-API");
        assert_eq!(title_case("fix api"), "Fix-Api");
        assert_eq!(title_case("Export CSV"), "Export-CSV");
        assert_eq!(title_case("perché sì "), "Perche-Si-");
        assert_eq!(title_name("fix now 2h "), "Fix-Now-2h");
        assert_eq!(title_name("!!!"), "Untitled");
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

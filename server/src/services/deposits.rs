//! Stories left in k0 Cloud from outside, put on this board (docs/cloud-api.md).
//!
//! A program somewhere else leaves a story with an API key; it waits in the cloud, already with
//! its K number, until a computer that has its repository takes it. [`take`] runs at the end of
//! every sync round, so a story left while k0 was off arrives when k0 starts, and one left while it
//! is on arrives within a few seconds. It becomes an ordinary story in Backlog: nothing starts it.
//!
//! The deposit's id is the story's uid, written in the same transaction as the story. A k0 that
//! stopped between writing the story and telling the cloud finds it again and writes no second one.

use crate::App;
use crate::services::cloud::{self, CloudError, CloudResult};
use crate::services::sync;
use k0_core::db::NewStory;
use k0_core::js;
use k0_core::names;
use rusqlite::types::Value as SqlV;
use serde_json::{Value, json};
use std::sync::Mutex;

#[derive(Default)]
pub struct State {
    /// Why the last round could not put a story on the board, for `GET /api/cloud`.
    error: Mutex<Option<String>>,
}

/// What went wrong last time, if it did.
pub fn error(app: &App) -> Option<String> {
    app.svc.deposits.error.lock().unwrap().clone()
}

/// Takes what is waiting for the repositories on this machine. Never fails: the board's own sync
/// does not stop because of a story from outside, and what is still waiting is asked for again.
pub fn take(app: &App) {
    let said = match take_all(app) {
        Ok(()) => None,
        // A cloud that does not have this door yet has nothing waiting behind it.
        Err(e) if e.status == Some(404) => None,
        Err(e) if e.offline => None,
        Err(e) => Some(e.message),
    };
    *app.svc.deposits.error.lock().unwrap() = said;
}

fn take_all(app: &App) -> CloudResult<()> {
    let here = sync::local_repositories(app);
    if here.is_empty() {
        return Ok(());
    }
    let uids: Vec<&str> = here.iter().map(|(uid, _)| uid.as_str()).collect();
    let mut failed = None;
    for d in cloud::take_deposits(app, &uids)? {
        let project = js::str_or_empty(d.get("project_uid"));
        let Some((_, path)) = here.iter().find(|(uid, _)| *uid == project) else { continue };
        let done = write(app, &d, path)
            .map_err(CloudError::from)
            .and_then(|_| cloud::deposit_done(app, d.get("id").unwrap_or(&Value::Null)));
        if let Err(e) = done {
            failed = Some(e);
        }
    }
    failed.map_or(Ok(()), Err)
}

/// One deposit as a story in Backlog, with a Log line saying where it came from; nothing when it
/// is on the board already.
fn write(app: &App, d: &Value, path: &str) -> k0_core::Result<()> {
    let text = |k: &str| js::str_or_empty(d.get(k));
    let uid = text("id");
    if uid.is_empty() {
        return Err(k0_core::Error("a story from outside came without an id".into()));
    }
    let db = app.db.lock().unwrap();
    if sync::id_of_uid(&db, "story", &json!(uid))?.is_some() {
        return Ok(());
    }
    let mut id = 0;
    sync::transaction(&db, || {
        let story = db.create_story(NewStory {
            title: title(&text("title"), &text("body"), &text("prompt")).into(),
            project_path: path.to_string(),
            body: Some(text("body").into()),
            prompt: Some(text("prompt").into()),
            lang: Some(text("lang").into()),
            cloud_key: d.get("key_num").and_then(Value::as_i64),
            ..Default::default()
        })?;
        id = js::i(&story, "id").unwrap_or(0);
        db.run("UPDATE story SET uid = ? WHERE id = ?", &[SqlV::Text(uid.clone()), SqlV::Integer(id)])?;
        let at = d.get("deposited_at").and_then(Value::as_i64).unwrap_or_else(js::now);
        db.log(id, &format!("[outside] Left through k0 Cloud with the API key “{}”, {}.", text("from"), js::iso(at)))?;
        Ok(())
    })?;
    // `.k0/` is a courtesy copy; its own errors are reported where it is written.
    let _ = crate::api::mirror_story(app, &db, id);
    Ok(())
}

/// The title it came with, or the first words of its text: no more than any title has.
pub fn title(given: &str, body: &str, prompt: &str) -> String {
    if let Ok(t) = names::story_title(given) {
        if !t.is_empty() {
            return t;
        }
    }
    let words = [body, prompt].iter().flat_map(|t| t.lines()).find_map(|line| {
        let line = line.trim();
        let line = match line.get(..5) {
            Some(head) if head.eq_ignore_ascii_case("tldr:") => &line[5..],
            _ => line,
        };
        let words = names::dashed(line).split('-').filter(|w| !w.is_empty()).take(names::TITLE_WORDS).collect::<Vec<_>>().join("-");
        (!words.is_empty()).then_some(words)
    });
    names::title_name(&words.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::title;

    #[test]
    fn a_title_is_kept_or_made_from_the_first_words() {
        assert_eq!(title("fix the login", "Something else", ""), "Fix-The-Login", "the one it came with");
        assert_eq!(title("", "TLDR: Perché il login è lento?\nAltro", ""), "Perche-Il-Login-E-Lento");
        assert_eq!(title(" ", "\n---\n## Più veloce\n", "no"), "Piu-Veloce", "the first line with words in it");
        assert_eq!(title("", "", "check the map"), "Check-The-Map", "the prompt when there is no text");
        assert_eq!(title("one two three four five six seven", "Short text", ""), "Short-Text", "a title k0 refuses is not cut");
        assert_eq!(title("", "…", "!"), "Untitled");
    }
}

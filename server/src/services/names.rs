//! `server/names.js`: a story's name on every session it has had.
//!
//! A session is called after its story — key and title, see `k0_core::names::session_name` — and
//! the name follows the story wherever it changes: a title edited on the board or by a skill, a
//! provisional key the cloud has just numbered, a key handed out again on a move to another
//! repository. Rather than one hook on each of those doors, the watching loop looks at the name
//! every story should have and acts the moment it differs from the one it last saw. The first
//! round after a start sees every story for the first time, and that brings the sessions that
//! existed before into line.
//!
//! Three places, as ever: the window's title bar; the transcript of every session the story has
//! had that is no longer running, by appending the name (the last one wins); and the live session
//! itself, which only its own `/rename` can reach and which the loop types in (`renameDue`, in the
//! launcher). Nothing here touches a running transcript: its process would write the old name back.
//!
//! One difference from Node: the window title is not set where the name changes — that is with
//! the database held, and setting a title can mean an osascript — but queued, and set by
//! [`set_titles`] from the loop's thread once the database is let go (the loop is woken straight
//! after every request that writes). Node fires it without waiting for it either.

use crate::App;
use crate::services::{launcher, watcher};
use k0_core::Db;
use k0_core::finish::Live;
use k0_core::js::{self, Row};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

#[derive(Default)]
pub struct State {
    /// `seen`: story id → the name its sessions were last brought into line with.
    seen: Mutex<HashMap<i64, String>>,
    /// `index`: session id → transcript, for the round that looks at every story at once.
    index: Mutex<Option<HashMap<String, PathBuf>>>,
    /// Window titles waiting to be set: `(handle, title)`.
    titles: Mutex<Vec<(String, String)>>,
    /// A thread is setting titles now.
    titling: AtomicBool,
}

/// `names.keep(story, live)`: called by the loop for every story, every round. Costs one string
/// comparison when nothing has changed, which is every round but the first and the ones right
/// after an edit. The database is the one the loop already holds.
pub fn keep(app: &App, db: &Db, story: &Row, live: &HashMap<String, Live>) {
    let st = &app.svc.names;
    let name = k0_core::names::session_name(story);
    let id = js::i(story, "id").unwrap_or(0);
    let first = {
        let seen = st.seen.lock().unwrap();
        if seen.get(&id) == Some(&name) {
            return;
        }
        !seen.contains_key(&id)
    };
    if first && js::t(story, "session_id") {
        let mut index = st.index.lock().unwrap();
        if index.is_none() {
            *index = Some(watcher::transcript_index(app));
        }
    }
    follow(app, db, story, live);
}

/// `names.roundDone()`: the index was only good for the round that built it.
pub fn round_done(app: &App) {
    *app.svc.names.index.lock().unwrap() = None;
}

/// `names.follow(story, live)`: brings every session of one story to the name it should have
/// now. Returns how many transcripts were renamed, which is what the tests count; the window
/// title is queued for [`set_titles`], because a title bar that could not be reached is not a
/// reason to stop.
pub fn follow(app: &App, db: &Db, story: &Row, live: &HashMap<String, Live>) -> usize {
    let st = &app.svc.names;
    let name = k0_core::names::session_name(story);
    let id = js::i(story, "id").unwrap_or(0);
    st.seen.lock().unwrap().insert(id, name.clone());
    if let Some(win) = story.get("terminal_window_id").filter(|v| js::truthy(v)) {
        st.titles.lock().unwrap().push((js::to_string(win), name.clone()));
    }
    let index = st.index.lock().unwrap().clone();
    let mut renamed = 0;
    for s in db.list_sessions(id).unwrap_or_default() {
        let Some(sid) = s.get("session_id").filter(|v| js::truthy(v)).map(js::to_string) else { continue };
        if live.contains_key(&sid) {
            continue;
        }
        // With the index in hand it is the whole answer: a transcript not in it is not on the
        // machine, and looking it up again would walk the projects directory once for each one.
        let file = match &index {
            Some(ix) => ix.get(&sid).cloned(),
            None => watcher::find_transcript(app, &sid, &[js::s(&s, "work_path"), js::s(story, "project_path")]),
        };
        let Some(file) = file else { continue };
        if watcher::transcript_name(&file).as_deref() == Some(name.as_str()) {
            continue;
        }
        watcher::write_name(&file, &sid, &name);
        renamed += 1;
    }
    renamed
}

/// `followName(before, after)` of index.js: a title or key change reaches the sessions now,
/// instead of at the next round of the loop. The live session itself is renamed by the loop.
pub fn follow_name(app: &App, db: &Db, before: &Row, after: &Row) {
    use k0_core::names::session_name;
    if !js::t(after, "session_id") || session_name(after) == session_name(before) {
        return;
    }
    let live = crate::tick::live_sessions(app);
    follow(app, db, after, &live);
}

/// `names.forget(storyId)`: a story that is gone takes its entry with it.
pub fn forget(app: &App, story_id: i64) {
    app.svc.names.seen.lock().unwrap().remove(&story_id);
}

/// Sets the window titles [`follow`] queued, on a thread of its own and one batch at a time,
/// with no database held: `setWindowTitle(...).catch(() => {})` of names.js.
pub fn set_titles(app: &App) {
    let st = &app.svc.names;
    if st.titles.lock().unwrap().is_empty() || st.titling.swap(true, Ordering::SeqCst) {
        return;
    }
    let titles = std::mem::take(&mut *st.titles.lock().unwrap());
    let app = app.arc();
    std::thread::spawn(move || {
        for (handle, title) in titles {
            launcher::set_window_title(&app, &handle, &title);
        }
        app.svc.names.titling.store(false, Ordering::SeqCst);
    });
}

/// The titles waiting to be set (for tests).
pub fn titles_waiting(app: &App) -> Vec<(String, String)> {
    app.svc.names.titles.lock().unwrap().clone()
}

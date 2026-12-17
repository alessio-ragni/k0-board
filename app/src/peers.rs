//! The other sessions, as they are offered under an `@`: those with a tab first, then the ones on a
//! story of the board, then the conversations that belong to no story. A story never started has
//! nobody to ask, and one that is finished or put aside is not woken.

use std::collections::HashSet;

use gpui_kit::{App, EntityId};
use k0_board_view::logic::fuzzy_score;
use k0_engine::between::{self, Peer};

use crate::{desk, look, memory};

#[derive(Clone, Debug, PartialEq)]
pub struct Near {
    pub peer: Peer,
    /// The colour of its dot: its story's note, or where the session stands.
    pub status: &'static str,
    /// Its repository, by the name of its folder.
    pub repo: String,
}

fn near(peer: Peer, status: &'static str) -> Near {
    let repo = std::path::Path::new(&peer.cwd).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Near { peer, status, repo }
}

fn finished(state: &str) -> bool {
    matches!(state, "Done" | "Postponed" | "Discarded")
}

/// Every session that can be written to from the tab `me`, whose session is `id`. Asked by a tab
/// in the middle of its own work: it never reads itself.
pub fn all(me: EntityId, id: &str, cx: &App) -> Vec<Near> {
    let mut stories = desk::desk(cx)
        .and_then(|(_, d)| d.read(cx).board_view().read(cx).board().map(|b| b.stories().to_vec()))
        .unwrap_or_default();
    stories.sort_by_key(|s| (!s.session_alive, std::cmp::Reverse(s.updated_at)));
    let over = |id: i64| stories.iter().any(|s| s.id == id && finished(&s.state));
    let mut seen = HashSet::from([id.to_string()]);
    let mut found = Vec::new();
    for (_, view) in desk::windows(cx) {
        if view.entity_id() == me {
            continue;
        }
        let v = view.read(cx);
        let s = v.session();
        if v.story().is_some_and(over) {
            continue;
        }
        if seen.insert(s.launch.session_id.clone()) {
            let cwd = s.launch.cwd.display().to_string();
            let peer = Peer { id: s.launch.session_id.clone(), name: v.title(), cwd, story: v.story() };
            found.push(near(peer, desk::status_of(&s.talk, v.story(), cx)));
        }
    }
    let past = memory::all();
    for s in &stories {
        let Some(session) = s.session_id.clone().filter(|i| !i.is_empty()) else { continue };
        if finished(&s.state) || !seen.insert(session.clone()) {
            continue;
        }
        // Opened again in the folder it was left in: Claude Code looks for a conversation there.
        let cwd = past
            .iter()
            .find(|c| c.session_id == session)
            .map_or_else(|| s.project_path.clone(), |c| c.cwd.display().to_string());
        let title = s.title.split_whitespace().collect::<Vec<_>>().join("-");
        let name = if s.key.is_empty() { title } else { format!("{}-{title}", s.key) };
        found.push(near(Peer { id: session, name, cwd, story: Some(s.id) }, s.shown()));
    }
    for c in past.into_iter().filter(|c| c.story.is_none()) {
        if seen.insert(c.session_id.clone()) {
            let peer = Peer { id: c.session_id, name: c.name, cwd: c.cwd.display().to_string(), story: None };
            found.push(near(peer, look::status(look::Stand::Off)));
        }
    }
    found.retain(|n| !between::slug(&n.peer.name).is_empty());
    found
}

/// Those that fit what was typed after the `@`, the most alike first; all of them, in their
/// order, before anything is typed.
pub fn matching<'a>(all: &'a [Near], typed: &str) -> Vec<&'a Near> {
    let mut hits: Vec<(f32, &Near)> =
        all.iter().filter_map(|n| fuzzy_score(&between::slug(&n.peer.name), typed).map(|s| (s, n))).collect();
    if !typed.is_empty() {
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    }
    hits.into_iter().map(|(_, n)| n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn found_by_scattered_letters_and_by_number() {
        let one = |name: &str| near(Peer { id: name.into(), name: name.into(), cwd: "/code/site".into(), story: None }, "BACKLOG");
        let all = [one("K7-Audit-Report"), one("K42-Fix-Login"), one("notes of today")];
        let names = |t: &str| matching(&all, t).iter().map(|n| n.peer.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("").len(), 3);
        assert_eq!(names("fixlog"), ["K42-Fix-Login"]);
        assert_eq!(names("k42"), ["K42-Fix-Login"]);
        assert_eq!(names("ntoday"), ["notes of today"]);
        assert_eq!(all[0].repo, "site");
    }
}

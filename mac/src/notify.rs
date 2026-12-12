//! WHEN to notify — ported from `notifyNew` in `menubar/K0MenuBar.swift`.
//!
//! Only the MOVE into "Needs answer" or "Needs approval" is notified, only once per move, never
//! on the first look (that would be noise at startup), and never when the person is already
//! looking at that very session. The seen statuses are updated even with notifications off, so
//! switching them back on does not deliver everything that happened meanwhile.

use std::collections::HashMap;

use crate::board::{Live, Snapshot, Story};

/// One notification to post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub story: i64,
    pub title: String,
    pub body: String,
    /// `k0-<story>-<STATUS>`: one per move, and the click reads the story back out of it.
    pub identifier: String,
}

impl Notice {
    fn of(s: &Story, status: Live) -> Notice {
        Notice {
            story: s.id,
            title: "k0".to_owned(),
            body: format!("{} · {}", s.title, status.label()),
            identifier: identifier(s.id, status),
        }
    }
}

pub fn identifier(story: i64, status: Live) -> String {
    format!("k0-{story}-{}", status.word())
}

/// The story a notification identifier was made for — what a click hands back.
pub fn story_of(identifier: &str) -> Option<i64> {
    let rest = identifier.strip_prefix("k0-")?;
    let (id, status) = rest.split_once('-')?;
    Live::parse(status)?;
    id.parse().ok()
}

/// The memory between two looks at the board.
#[derive(Debug)]
pub struct Rules {
    seen: HashMap<i64, Live>,
    first_pass: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Rules { seen: HashMap::new(), first_pass: true }
    }
}

impl Rules {
    pub fn new() -> Rules {
        Rules::default()
    }

    /// Call on every look at the board (the Swift app did every two seconds).
    ///
    /// - `enabled`: the app's own notifications switch.
    /// - `looking_at`: true when the person is already looking at that story's session — K0 Desk
    ///   in front on that tab, or Terminal in front on that window ([`Story::window`]).
    ///
    /// Returns what to post. Posting is skipped by the caller when macOS refuses (the Swift
    /// `canNotify` guard) — the moves still count as seen.
    pub fn pass(
        &mut self,
        snapshot: &Snapshot,
        enabled: bool,
        mut looking_at: impl FnMut(&Story) -> bool,
    ) -> Vec<Notice> {
        let attention = snapshot.attention();
        let mut out = Vec::new();
        if !self.first_pass && enabled {
            for s in &attention.waiting {
                let Some(status) = s.status else { continue };
                if !matches!(status, Live::Ask | Live::Planned) {
                    continue;
                }
                if self.seen.get(&s.id) == Some(&status) {
                    continue; // already notified
                }
                if looking_at(s) {
                    continue;
                }
                out.push(Notice::of(s, status));
            }
        }
        self.seen = attention.waiting.iter().filter_map(|s| Some((s.id, s.status?))).collect();
        self.first_pass = false;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(list: &[(i64, Live)]) -> Snapshot {
        Snapshot {
            stories: list
                .iter()
                .map(|&(id, status)| Story {
                    id,
                    key: None,
                    title: format!("S{id}"),
                    project: "p".into(),
                    status: Some(status),
                    live: true,
                    since: 0.0,
                    window: Some(format!("{}", id * 10)),
                })
                .collect(),
            mode: None,
        }
    }

    fn ids(n: &[Notice]) -> Vec<i64> {
        n.iter().map(|n| n.story).collect()
    }

    #[test]
    fn nothing_on_the_first_look() {
        let mut r = Rules::new();
        assert!(r.pass(&snap(&[(1, Live::Ask)]), true, |_| false).is_empty());
        // And that one is now seen.
        assert!(r.pass(&snap(&[(1, Live::Ask)]), true, |_| false).is_empty());
    }

    #[test]
    fn the_move_into_ask_or_planned_once() {
        let mut r = Rules::new();
        r.pass(&snap(&[(1, Live::Working)]), true, |_| false);
        let n = r.pass(&snap(&[(1, Live::Ask), (2, Live::Planned)]), true, |_| false);
        assert_eq!(ids(&n), [1, 2]);
        assert_eq!(n[0].body, "S1 · Needs answer");
        assert_eq!(n[0].identifier, "k0-1-ASK");
        assert_eq!(n[1].body, "S2 · Needs approval");
        assert!(r.pass(&snap(&[(1, Live::Ask), (2, Live::Planned)]), true, |_| false).is_empty());
    }

    #[test]
    fn your_turn_is_never_notified() {
        let mut r = Rules::new();
        r.pass(&snap(&[]), true, |_| false);
        assert!(r.pass(&snap(&[(1, Live::Idle)]), true, |_| false).is_empty());
    }

    #[test]
    fn ask_then_planned_is_a_new_move() {
        let mut r = Rules::new();
        r.pass(&snap(&[(1, Live::Ask)]), true, |_| false);
        assert_eq!(ids(&r.pass(&snap(&[(1, Live::Planned)]), true, |_| false)), [1]);
    }

    #[test]
    fn leaving_and_coming_back_notifies_again() {
        let mut r = Rules::new();
        r.pass(&snap(&[]), true, |_| false);
        assert_eq!(ids(&r.pass(&snap(&[(1, Live::Ask)]), true, |_| false)), [1]);
        r.pass(&snap(&[(1, Live::Working)]), true, |_| false);
        assert_eq!(ids(&r.pass(&snap(&[(1, Live::Ask)]), true, |_| false)), [1]);
    }

    #[test]
    fn switched_off_still_remembers() {
        let mut r = Rules::new();
        r.pass(&snap(&[]), true, |_| false);
        assert!(r.pass(&snap(&[(1, Live::Ask)]), false, |_| false).is_empty());
        // Switched back on: what happened meanwhile is not delivered.
        assert!(r.pass(&snap(&[(1, Live::Ask)]), true, |_| false).is_empty());
    }

    #[test]
    fn not_when_looking_at_it() {
        let mut r = Rules::new();
        r.pass(&snap(&[]), true, |_| false);
        let n = r.pass(&snap(&[(1, Live::Ask), (2, Live::Ask)]), true, |s| s.window.as_deref() == Some("10"));
        assert_eq!(ids(&n), [2]);
        // Seen while looking: not notified later either.
        assert!(r.pass(&snap(&[(1, Live::Ask), (2, Live::Ask)]), true, |_| false).is_empty());
    }

    #[test]
    fn identifiers_carry_the_story_back() {
        assert_eq!(story_of(&identifier(42, Live::Planned)), Some(42));
        assert_eq!(story_of("k0-42-NOPE"), None);
        assert_eq!(story_of("other-42-ASK"), None);
        assert_eq!(story_of("k0-x-ASK"), None);
    }
}

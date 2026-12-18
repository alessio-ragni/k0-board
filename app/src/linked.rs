//! Which sessions sit under which: the board's arrows, read between the sessions open in the window.
//!
//! An arrow goes from the story that waits to the story it waits on. A conductor of `/k0-ultrawork`
//! waits on every story it drives, a session that handed work over waits on the story it made, and
//! any story waits on what its arrows point to: in all three the waiting one is the *root* and the
//! others are *linked* under it. Only sessions open here count: an arrow to a story with no session
//! open is nobody's business in the strip.
//!
//! A root has a tab; a linked session has none, and is reached from the row under its root's bar.
//! One linked to two roots is in both rows. A chain (A waits on B, B on C) puts B and C under A, in
//! one flat row. A ring with nothing outside it waiting on it would leave nobody with a tab: the one
//! opened first takes the tab, and the others go under it.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// The roots, in the order the sessions were given, and every root's linked sessions, in the order
/// of the arrows, each once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Families<K: Eq + Hash> {
    pub roots: Vec<K>,
    pub under: HashMap<K, Vec<K>>,
}

impl<K: Copy + Eq + Hash> Families<K> {
    /// Everything that lives in the strip as it is: every session a root.
    pub fn flat(open: &[K]) -> Self {
        Families { roots: open.to_vec(), under: HashMap::new() }
    }

    pub fn is_root(&self, k: K) -> bool {
        self.roots.contains(&k)
    }

    /// Whether a session has no tab because it is under another. One the families have not been
    /// told of yet is not hidden.
    pub fn hides(&self, k: K) -> bool {
        !self.is_root(k) && self.under.values().any(|v| v.contains(&k))
    }

    /// The sessions under a root; none for one that is not a root.
    pub fn linked(&self, root: K) -> &[K] {
        self.under.get(&root).map_or(&[], Vec::as_slice)
    }

    /// The roots a session is under, in the strip's order: itself when it is one.
    pub fn roots_of(&self, k: K) -> Vec<K> {
        if !self.hides(k) {
            return vec![k];
        }
        self.roots.iter().copied().filter(|r| self.linked(*r).contains(&k)).collect()
    }
}

/// `open` are the sessions in the window in the order they were opened, each with its story;
/// `waits_on` is the board's arrows, by the story that waits.
pub fn families<K: Copy + Eq + Hash>(open: &[(K, Option<i64>)], waits_on: &HashMap<i64, Vec<i64>>) -> Families<K> {
    // The sessions on each story: one story may have more than one window.
    let mut on: HashMap<i64, Vec<K>> = HashMap::new();
    for (k, story) in open {
        if let Some(s) = story {
            on.entry(*s).or_default().push(*k);
        }
    }
    let children = |k: K, story: Option<i64>| -> Vec<K> {
        let Some(s) = story else { return Vec::new() };
        waits_on.get(&s).into_iter().flatten().filter(|d| **d != s).flat_map(|d| on.get(d).into_iter().flatten().copied()).filter(|c| *c != k).collect()
    };
    let story_of: HashMap<K, Option<i64>> = open.iter().copied().collect();
    let mut has_parent: HashSet<K> = HashSet::new();
    for (k, story) in open {
        has_parent.extend(children(*k, *story));
    }
    // Everything below a root, depth first in the order of the arrows, each once.
    let below = |root: K| -> Vec<K> {
        let mut seen: HashSet<K> = HashSet::from([root]);
        let mut out = Vec::new();
        let mut stack: Vec<K> = children(root, story_of[&root]).into_iter().rev().collect();
        while let Some(k) = stack.pop() {
            if !seen.insert(k) {
                continue;
            }
            out.push(k);
            stack.extend(children(k, story_of[&k]).into_iter().rev());
        }
        out
    };
    let mut roots: Vec<K> = open.iter().map(|(k, _)| *k).filter(|k| !has_parent.contains(k)).collect();
    let mut under: HashMap<K, Vec<K>> = HashMap::new();
    let mut reached: HashSet<K> = HashSet::new();
    for r in &roots {
        let b = below(*r);
        reached.insert(*r);
        reached.extend(b.iter().copied());
        under.insert(*r, b);
    }
    // A ring nobody outside waits on: the first one opened takes the tab.
    while let Some((k, _)) = open.iter().find(|(k, _)| !reached.contains(k)) {
        let b = below(*k);
        reached.insert(*k);
        reached.extend(b.iter().copied());
        under.insert(*k, b);
        roots.push(*k);
    }
    // The strip keeps the order the sessions were opened in.
    let place: HashMap<K, usize> = open.iter().enumerate().map(|(i, (k, _))| (*k, i)).collect();
    roots.sort_by_key(|r| place[r]);
    under.retain(|_, v| !v.is_empty());
    Families { roots, under }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrows(pairs: &[(i64, i64)]) -> HashMap<i64, Vec<i64>> {
        let mut m: HashMap<i64, Vec<i64>> = HashMap::new();
        for (from, to) in pairs {
            m.entry(*from).or_default().push(*to);
        }
        m
    }

    #[test]
    fn a_conductor_has_the_tab_and_its_stories_go_under_it() {
        let open = [(1, Some(10)), (2, Some(11)), (3, Some(12)), (4, Some(13)), (5, Some(14)), (6, None)];
        let f = families(&open, &arrows(&[(10, 11), (10, 12), (10, 13), (10, 14)]));
        assert_eq!(f.roots, vec![1, 6]);
        assert_eq!(f.linked(1), &[2, 3, 4, 5]);
        assert_eq!(f.roots_of(3), vec![1]);
    }

    #[test]
    fn one_waited_on_by_two_is_under_both() {
        let open = [(1, Some(10)), (2, Some(20)), (3, Some(30))];
        let f = families(&open, &arrows(&[(10, 30), (20, 30)]));
        assert_eq!(f.roots, vec![1, 2]);
        assert_eq!(f.linked(1), &[3]);
        assert_eq!(f.linked(2), &[3]);
        assert_eq!(f.roots_of(3), vec![1, 2]);
    }

    #[test]
    fn a_chain_is_one_flat_row_under_its_head() {
        let open = [(3, Some(30)), (2, Some(20)), (1, Some(10))];
        let f = families(&open, &arrows(&[(10, 20), (20, 30)]));
        assert_eq!(f.roots, vec![1]);
        assert_eq!(f.linked(1), &[2, 3]);
    }

    #[test]
    fn a_ring_gives_the_tab_to_the_first_opened() {
        let open = [(1, Some(10)), (2, Some(20)), (3, Some(30))];
        let f = families(&open, &arrows(&[(10, 20), (20, 30), (30, 10)]));
        assert_eq!(f.roots, vec![1]);
        assert_eq!(f.linked(1), &[2, 3]);
    }

    #[test]
    fn with_its_root_closed_a_session_has_its_tab_again() {
        let open = [(2, Some(11)), (3, Some(12))];
        let f = families(&open, &arrows(&[(10, 11), (10, 12)]));
        assert_eq!(f.roots, vec![2, 3]);
        assert!(f.under.is_empty());
    }

    #[test]
    fn an_arrow_to_a_story_with_no_session_changes_nothing() {
        let open = [(1, Some(10))];
        let f = families(&open, &arrows(&[(10, 99), (10, 10)]));
        assert_eq!(f, Families::flat(&[1]));
    }
}

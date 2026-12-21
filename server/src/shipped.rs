//! What k0 brings with it: the `k0-*` commands, kept inside the program.
//!
//! They go to two places. `<k0 home>/shipped` is k0's own copy, for what it asks Claude to write up
//! by itself. `~/.claude/skills` is where Claude Code reads them: without them there, *Plan*,
//! *Work* and *Done* send a command nobody knows. A command already there that k0 did not put, or
//! that somebody changed, is left as it is.

use sha1_smol::Sha1;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/skills.rs"));

/// Beside a command k0 has put there: the sum of its files as k0 wrote them.
const MARK: &str = ".k0";

/// Where the files k0 comes with are: this repository when it is there, or k0's own copy.
pub fn root(k0_home: &Path) -> PathBuf {
    let here = crate::default_root();
    if here.join("skills").is_dir() { here } else { k0_home.join("shipped") }
}

fn by_skill() -> BTreeMap<&'static str, Vec<(&'static str, &'static str)>> {
    let mut all: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (path, text) in SKILLS {
        let (skill, rest) = path.split_once('/').expect("a file of a command is in its folder");
        all.entry(skill).or_default().push((rest, *text));
    }
    all
}

fn sum<'a>(files: impl Iterator<Item = (&'a str, Vec<u8>)>) -> String {
    let mut h = Sha1::new();
    for (path, text) in files {
        h.update(path.as_bytes());
        h.update(&[0]);
        h.update(&text);
        h.update(&[0]);
    }
    h.digest().to_string()
}

/// Puts the commands in `into`, or brings them up to date. What could not be written says why, once
/// the others are done.
pub fn give(into: &Path) -> Result<(), String> {
    let mut trouble = None;
    for (skill, files) in by_skill() {
        if let Err(e) = give_one(&into.join(skill), &files) {
            trouble.get_or_insert(format!("{skill}: {e}"));
        }
    }
    trouble.map_or(Ok(()), Err)
}

fn give_one(dir: &Path, files: &[(&str, &str)]) -> std::io::Result<()> {
    let mark = dir.join(MARK);
    let ours = sum(files.iter().map(|(p, t)| (*p, t.as_bytes().to_vec())));
    if dir.exists() {
        let Ok(was) = std::fs::read_to_string(&mark) else { return Ok(()) };
        // First the sum, then the files it was made of, a line each.
        let mut lines = was.lines();
        let put = lines.next().unwrap_or_default();
        if put == ours {
            return Ok(());
        }
        let old: Vec<&str> = lines.collect();
        let there = sum(old.iter().map(|p| (*p, std::fs::read(dir.join(p)).unwrap_or_default())));
        if there != put {
            return Ok(());
        }
        for gone in old.iter().filter(|p| !files.iter().any(|(f, _)| f == *p)) {
            let _ = std::fs::remove_file(dir.join(gone));
        }
    }
    for (path, text) in files {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().expect("inside the folder"))?;
        std::fs::write(file, text)?;
    }
    let names: Vec<&str> = files.iter().map(|(p, _)| *p).collect();
    std::fs::write(mark, format!("{ours}\n{}\n", names.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commands_the_buttons_send_are_all_here() {
        let all = by_skill();
        for skill in ["k0-discuss", "k0-plan", "k0-work", "k0-ultrawork", "k0-uat", "k0-verify", "k0-done", "k0-story", "k0-whatsnew"] {
            assert!(all.get(skill).is_some_and(|f| f.iter().any(|(p, t)| *p == "SKILL.md" && !t.is_empty())), "{skill}");
        }
        assert!(!all.contains_key("k0-links"), "a plugin is not a command");
    }

    #[test]
    fn given_brought_up_to_date_and_never_over_somebody_elses() {
        let dir = std::env::temp_dir().join(format!("k0-shipped-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let theirs = dir.join("k0-plan");
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(theirs.join("SKILL.md"), "mine").unwrap();
        give(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(theirs.join("SKILL.md")).unwrap(), "mine", "not k0's to touch");
        assert!(dir.join("k0-work/SKILL.md").is_file());

        // An older one of k0's, with a file that is no longer part of it.
        let one = dir.join("one");
        give_one(&one, &[("SKILL.md", "old"), ("gone.md", "x")]).unwrap();
        give_one(&one, &[("SKILL.md", "new")]).unwrap();
        assert_eq!(std::fs::read_to_string(one.join("SKILL.md")).unwrap(), "new");
        assert!(!one.join("gone.md").exists());
        // Changed by the person: left alone from then on.
        std::fs::write(one.join("SKILL.md"), "changed").unwrap();
        give_one(&one, &[("SKILL.md", "newer")]).unwrap();
        assert_eq!(std::fs::read_to_string(one.join("SKILL.md")).unwrap(), "changed");
        let _ = std::fs::remove_dir_all(dir);
    }
}

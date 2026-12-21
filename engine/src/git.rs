//! Where a folder stands in git: the repository it belongs to and the branch it is on, as the bar
//! of a session says them. Only read, only local.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::conversation::{How, Went};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The repository's own name: in a worktree, the one it was opened from, not the copy's folder.
    pub repo: String,
    /// The branch, or the short commit when there is none.
    pub branch: String,
    /// The folder's name, when it is a copy of the repository other than the one opened.
    pub copy: Option<String>,
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    if !crate::launch::git_known() {
        return None;
    }
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(args).stdin(Stdio::null());
    crate::launch::quiet(&mut cmd);
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

/// A working tree: its folder, and where its repository keeps the history. The copies of a
/// repository (`git worktree`) share the second and not the first.
#[derive(Clone)]
struct Tree {
    top: PathBuf,
    common: PathBuf,
}

/// The tree a folder is in; for a folder that is not there, the nearest one above it that is.
fn tree(dir: &Path) -> Option<Tree> {
    let dir = dir.ancestors().find(|d| d.is_dir())?;
    let folders = git(dir, &["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-common-dir"])?;
    let mut folders = folders.lines().map(PathBuf::from);
    Some(Tree { top: folders.next()?, common: folders.next()? })
}

/// None outside a repository, or where git is missing.
pub fn place(dir: &Path) -> Option<Place> {
    working_place(dir, &[])
}

/// Where a session opened in `opened` is really working: in the last tree of the same repository
/// Claude wrote in or went to. Going back to the tree it was opened in with a `cd` is not enough,
/// a look around does that all the time: it has to write there, or to move there for good. Another
/// repository counts only when Claude Code itself says it has moved there.
pub fn working_place(opened: &Path, went: &[Went]) -> Option<Place> {
    let first = tree(opened);
    let now = went.iter().rev().find_map(|w| {
        let at = tree(&w.dir)?;
        let ours = first.as_ref().is_some_and(|f| f.common == at.common);
        let elsewhere = first.as_ref().is_none_or(|f| f.top != at.top);
        let counts = match &w.how {
            How::Wrote => ours,
            How::Entered => ours && elsewhere,
            How::Moved(from) => tree(from).is_none_or(|t| t.top != at.top),
        };
        counts.then_some(at)
    });
    let now = now.or_else(|| first.clone())?;
    // A repository keeps its history in its `.git`, and so do its worktrees. A submodule keeps it
    // inside the repository around it: there the folder's own name is the right one.
    let root = match now.common.parent() {
        Some(parent) if now.common.file_name().is_some_and(|n| n == ".git") => parent,
        _ => &now.top,
    };
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let branch = git(&now.top, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .or_else(|| git(&now.top, &["rev-parse", "--short", "HEAD"]))?;
    let opened_here = first.is_some_and(|f| f.top == now.top);
    let copy = if opened_here || now.top == root { None } else { name(&now.top) };
    Some(Place { repo: name(root)?, branch, copy })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_and_branch() {
        let scratch = std::env::temp_dir().join(format!("k0-place-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let repo = scratch.join("shop");
        std::fs::create_dir_all(repo.join("src")).unwrap();
        assert_eq!(place(&scratch), None, "not a repository");

        let run = |args: &[&str]| assert!(git_ok(&repo, args), "git {args:?}");
        run(&["init", "-q", "-b", "main"]);
        let at = |branch: &str| Some(Place { repo: "shop".into(), branch: branch.into(), copy: None });
        assert_eq!(place(&repo), at("main"), "before the first commit too");
        run(&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "one"]);
        assert_eq!(place(&repo.join("src")), at("main"), "a folder inside says the repository");

        let copy = scratch.join("copy");
        run(&["worktree", "add", "-q", "-b", "wt-K1", copy.to_str().unwrap()]);
        assert_eq!(place(&copy), at("wt-K1"), "a worktree says the repository it came from");

        run(&["checkout", "-q", "-b", "fix/totals"]);
        assert_eq!(place(&repo), at("fix/totals"));
        run(&["checkout", "-q", "--detach"]);
        let commit = git(&repo, &["rev-parse", "--short", "HEAD"]).unwrap();
        assert_eq!(place(&repo), at(&commit), "on no branch, the commit");
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn where_claude_writes() {
        let scratch = std::env::temp_dir().join(format!("k0-working-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let (shop, other) = (scratch.join("shop"), scratch.join("other"));
        for repo in [&shop, &other] {
            std::fs::create_dir_all(repo.join("src")).unwrap();
            assert!(git_ok(repo, &["init", "-q", "-b", "main"]));
        }
        assert!(git_ok(&shop, &["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "one"]));
        let (by_hand, by_k0) = (scratch.join("shop-refunds"), shop.join(".claude/worktrees/K1-Shop"));
        assert!(git_ok(&shop, &["worktree", "add", "-q", "-b", "refunds", by_hand.to_str().unwrap()]));
        assert!(git_ok(&shop, &["worktree", "add", "-q", "-b", "wt-K1", by_k0.to_str().unwrap()]));

        let went = |dir: &Path, how: How| Went { dir: dir.into(), how };
        let at = |went: &[Went]| working_place(&shop, went).map(|p| (p.branch, p.copy)).unwrap();
        let main = ("main".to_string(), None);
        let refunds = ("refunds".to_string(), Some("shop-refunds".to_string()));
        assert_eq!(at(&[]), main);
        assert_eq!(at(&[went(&by_hand.join("new/folder"), How::Wrote)]), refunds, "a folder still to be made");
        assert_eq!(at(&[went(&by_hand, How::Entered)]), refunds);
        assert_eq!(at(&[went(&by_k0, How::Wrote)]), ("wt-K1".into(), Some("K1-Shop".into())));

        let mut all = vec![went(&by_hand, How::Wrote), went(&other, How::Wrote), went(&scratch, How::Wrote), went(&shop, How::Entered)];
        assert_eq!(at(&all), refunds, "another repository, no repository and a look at the first do not count");
        all.push(went(&shop.join("src"), How::Moved(shop.clone())));
        assert_eq!(at(&all), refunds, "nor does moving about in the first");
        let left = [all.clone(), vec![went(&shop, How::Moved(by_hand.clone()))]].concat();
        assert_eq!(at(&left), main, "it left the copy");
        let wrote = [all.clone(), vec![went(&shop.join("src"), How::Wrote)]].concat();
        assert_eq!(at(&wrote), main, "it writes in the first again");

        let moved = |from: &Path| [all.clone(), vec![went(&other, How::Moved(from.into()))]].concat();
        assert_eq!(working_place(&shop, &moved(&shop)).unwrap().repo, "other", "Claude Code says it works in another one");
        assert_eq!(working_place(&scratch, &moved(&scratch)).unwrap().repo, "other", "from outside any");
        assert_eq!(working_place(&scratch, &all), None);

        assert!(git_ok(&shop, &["worktree", "remove", "--force", by_hand.to_str().unwrap()]));
        assert_eq!(at(&all), main, "the copy is gone");
        let _ = std::fs::remove_dir_all(&scratch);
    }

    fn git_ok(dir: &Path, args: &[&str]) -> bool {
        Command::new("git").arg("-C").arg(dir).args(args).status().is_ok_and(|s| s.success())
    }
}

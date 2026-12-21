//! Where a folder stands in git: the repository it belongs to and the branch it is on, as the bar
//! of a session says them. Only read, only local.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The repository's own name: in a worktree, the one it was opened from, not the copy's folder.
    pub repo: String,
    /// The branch, or the short commit when there is none.
    pub branch: String,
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

/// None outside a repository, or where git is missing.
pub fn place(dir: &Path) -> Option<Place> {
    let folders = git(dir, &["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-common-dir"])?;
    let mut folders = folders.lines().map(PathBuf::from);
    let (top, common) = (folders.next()?, folders.next()?);
    // A repository keeps its history in its `.git`, and so do its worktrees. A submodule keeps it
    // inside the repository around it: there the folder's own name is the right one.
    let root = match common.parent() {
        Some(parent) if common.file_name().is_some_and(|n| n == ".git") => parent.to_path_buf(),
        _ => top,
    };
    let repo = root.file_name()?.to_string_lossy().into_owned();
    let branch = git(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .or_else(|| git(dir, &["rev-parse", "--short", "HEAD"]))?;
    Some(Place { repo, branch })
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
        let at = |branch: &str| Some(Place { repo: "shop".into(), branch: branch.into() });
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

    fn git_ok(dir: &Path, args: &[&str]) -> bool {
        Command::new("git").arg("-C").arg(dir).args(args).status().is_ok_and(|s| s.success())
    }
}

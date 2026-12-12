//! `test/worktree.test.mjs`: a worktree opened and merged back, in real repositories made in a
//! scratch directory with real git — and nothing else real. The runner lets only git through, with
//! no system or user configuration, so nothing on this machine decides the result. Nothing is ever
//! pushed: the one remote is a bare repository in the same scratch directory.

use k0_core::db::NewStory;
use k0_core::js::{self, Row};
use k0_server::services::run::{Child, Cmd, HttpReq, HttpResp, Output, Real, Runner, SpawnOpts};
use k0_server::services::worktree as wt;
use k0_server::{App, Config};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Real git, alone, with the machine's configuration out of the way.
struct GitOnly {
    home: PathBuf,
}

impl GitOnly {
    fn settle(&self, cmd: &Cmd) -> Cmd {
        assert!(cmd.program.ends_with("/git"), "only git may run here, not {}", cmd.program);
        let mut c = cmd.clone();
        c.env.push(("GIT_CONFIG_NOSYSTEM".into(), "1".into()));
        c.env.push(("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()));
        c.env.push(("HOME".into(), self.home.to_string_lossy().into_owned()));
        c
    }
}

impl Runner for GitOnly {
    fn run(&self, cmd: &Cmd) -> Output {
        Real.run(&self.settle(cmd))
    }
    fn spawn(&self, cmd: &Cmd, _: &SpawnOpts) -> Result<Child, String> {
        panic!("nothing is spawned here: {}", cmd.line())
    }
    fn signal(&self, _: i32, _: i32) -> Result<(), i32> {
        Err(3)
    }
    fn http(&self, _: &HttpReq) -> Result<HttpResp, String> {
        Err("no network".into())
    }
}

struct World {
    dir: PathBuf,
    app: Arc<App>,
    n: std::cell::Cell<usize>,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl World {
    fn new(name: &str) -> World {
        let dir = k0_server::testing::temp_dir(name).canonicalize().unwrap();
        let app = App::open_with(Config::scratch(&dir), Arc::new(GitOnly { home: dir.join("home") })).unwrap();
        World { dir, app, n: 0.into() }
    }

    fn git(&self, args: &[&str], cwd: &Path) -> std::process::Output {
        std::process::Command::new("git")
            .args(args)
            .current_dir(cwd)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("HOME", self.dir.join("home"))
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str], cwd: &Path) -> bool {
        self.git(args, cwd).status.success()
    }

    fn out(&self, args: &[&str], cwd: &Path) -> String {
        String::from_utf8_lossy(&self.git(args, cwd).stdout).trim().to_string()
    }

    fn tmp(&self, prefix: &str) -> PathBuf {
        self.n.set(self.n.get() + 1);
        let d = self.dir.join(format!("{prefix}{}", self.n.get()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A repository of its own with one commit, its own author, no signing, empty hooks.
    fn repo(&self) -> PathBuf {
        let repo = self.tmp("k0-wt-");
        self.git(&["init", "-q", "-b", "main", repo.to_str().unwrap()], &self.dir);
        let hooks = repo.join(".empty-hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        let mut cfg = std::fs::read_to_string(repo.join(".git/config")).unwrap();
        cfg.push_str(&format!(
            "[user]\n\temail = test@example.invalid\n\tname = k0 test\n[commit]\n\tgpgsign = false\n[core]\n\thooksPath = {}\n\tautocrlf = false\n",
            hooks.display()
        ));
        std::fs::write(repo.join(".git/config"), cfg).unwrap();
        std::fs::write(repo.join("README.md"), "# start\n").unwrap();
        self.git(&["add", "-A"], &repo);
        self.git(&["commit", "-qm", "chore: start"], &repo);
        repo
    }

    /// A story in that repository with a session on it.
    fn story(&self, repo: &Path, title: &str) -> Row {
        let db = self.app.db.lock().unwrap();
        let s = db
            .create_story(NewStory { title: title.into(), project_path: repo.to_string_lossy().into(), ..Default::default() })
            .unwrap();
        let id = js::i(&s, "id").unwrap();
        db.attach_session(id, &format!("session-{id}"), None).unwrap();
        db.get_story(id).unwrap().unwrap()
    }

    fn live(&self, story: &Row) -> Row {
        self.app.db.lock().unwrap().current_session(js::i(story, "id").unwrap()).unwrap().unwrap()
    }

    fn open(&self, story: &Row) -> Value {
        let s = self.live(story);
        wt::open(&self.app, &s, Some(story))
    }

    fn merge(&self, story: &Row) -> Value {
        wt::merge(&self.app, &self.live(story))
    }

    /// Two commits that touch the same lines of the same files, left mid-merge and conflicted.
    fn conflict_in(&self, repo: &Path, files: &[&str]) {
        let branch = self.out(&["rev-parse", "--abbrev-ref", "HEAD"], repo);
        self.git(&["checkout", "-q", "-b", "other"], repo);
        for f in files {
            std::fs::write(repo.join(f), "theirs\n").unwrap();
        }
        self.git(&["add", "-A"], repo);
        self.git(&["commit", "-qm", "chore: theirs"], repo);
        self.git(&["checkout", "-q", &branch], repo);
        for f in files {
            std::fs::write(repo.join(f), "ours\n").unwrap();
        }
        self.git(&["add", "-A"], repo);
        self.git(&["commit", "-qm", "chore: ours"], repo);
        self.git(&["merge", "other"], repo);
    }
}

fn key(story: &Row) -> String {
    format!("K{}", js::i(story, "key_num").unwrap())
}

fn session(fields: Value) -> Row {
    fields.as_object().unwrap().clone()
}

fn read(p: impl AsRef<Path>) -> String {
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn a_worktree_opened_and_merged_back() {
    let w = World::new("wt-main");
    let repo = w.repo();
    let bare = w.tmp("k0-remote-");
    w.git(&["init", "-q", "--bare", bare.to_str().unwrap()], &w.dir);
    w.git(&["remote", "add", "origin", bare.to_str().unwrap()], &repo);
    let base = w.out(&["rev-parse", "--abbrev-ref", "HEAD"], &repo);

    let story = w.story(&repo, "Fix the invoicing API");
    let opened = w.open(&story);
    assert_eq!(opened["ok"], true, "it opens: {opened}");
    assert_eq!(opened["branch"], format!("wt-{}", key(&story)), "on a branch named for the story");
    assert_eq!(opened["base"], base.as_str(), "from the branch you were standing on");
    let path = opened["path"].as_str().unwrap().to_string();
    assert_eq!(Path::new(&path).parent().unwrap(), repo.join(".claude/worktrees"), "under .claude/worktrees");
    assert!(Path::new(&path).join(".git").exists());
    assert_eq!(w.live(&story)["work_path"], path.as_str(), "the session remembers where it is working");
    assert!(w.ok(&["check-ignore", "-q", &path], &repo), "the folder is kept out of the way");
    assert!(!repo.join(".gitignore").exists(), "and .gitignore was not the place it was done");

    let twice = w.open(&story);
    assert_eq!(twice["ok"], false, "a second worktree for the same session is refused");
    assert!(twice["error"].as_str().unwrap().contains(&path), "and says where the first one is");

    std::fs::write(Path::new(&path).join("answer.txt"), "42\n").unwrap();
    let seen = wt::state(&w.app, &w.live(&story));
    assert_eq!(seen["exists"], true);
    assert_eq!(seen["branch"], format!("wt-{}", key(&story)));
    assert_eq!(seen["base"], base.as_str());
    assert_eq!(seen["dirty"], 1);
    assert_eq!(seen["commits"], 0);

    let merged = w.merge(&story);
    assert_eq!(merged["ok"], true, "it merges: {merged}");
    assert_eq!(merged["commit"], "feat: fix the invoicing API", "having committed what was left pending");
    assert_eq!(merged["hooks"], true, "and says the repository hooks ran in the copy");
    assert!(merged["commits"].as_i64().unwrap() > 0);
    assert!(repo.join("answer.txt").exists(), "the work is in the repository");
    assert!(!Path::new(&path).exists(), "the copy is gone");
    assert!(!w.ok(&["show-ref", "--verify", "--quiet", &format!("refs/heads/wt-{}", key(&story))], &repo), "so is its branch");
    assert_eq!(w.live(&story)["work_path"], Value::Null);
    assert_eq!(
        merged.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["ok", "merged", "commits", "commit", "hooks", "branch", "base", "path", "repo", "note"]
    );
    assert_eq!(w.out(&["for-each-ref"], &bare), "", "nothing was pushed");
    assert_eq!(w.merge(&story)["ok"], false, "merging again has nothing to merge");

    let second = w.story(&repo, "Something else");
    std::fs::write(repo.join("README.md"), "# changed by hand\n").unwrap();
    let dirty = w.open(&second);
    assert_eq!(dirty["ok"], true, "a worktree opens over uncommitted work that is not its own");
    assert_eq!(dirty["pending"], json!(["README.md"]), "and names the files it will not see");
    assert_eq!(read(repo.join("README.md")), "# changed by hand\n");
    assert_ne!(read(Path::new(dirty["path"].as_str().unwrap()).join("README.md")), "# changed by hand\n");
    assert_eq!(w.merge(&second)["ok"], true, "a worktree with nothing in it goes away again");
    w.git(&["checkout", "--", "README.md"], &repo);

    // Merging back: what it refuses, against this repository.
    assert!(
        wt::merge(&w.app, &session(json!({"id": 1, "work_path": repo.to_str().unwrap()})))["error"]
            .as_str()
            .unwrap()
            .contains("not a worktree of a repository"),
        "the repository itself is not a worktree of anything"
    );
    let bare2 = w.tmp("k0-bare-");
    std::fs::remove_dir_all(&bare2).unwrap();
    w.git(&["clone", "-q", "--bare", repo.to_str().unwrap(), bare2.to_str().unwrap()], &w.dir);
    let branch = w.out(&["rev-parse", "--abbrev-ref", "HEAD"], &bare2);
    let out = w.dir.join("bare-wt");
    w.git(&["worktree", "add", "-q", out.to_str().unwrap(), &branch], &bare2);
    assert!(
        wt::merge(&w.app, &session(json!({"id": 1, "work_path": out.to_str().unwrap()})))["error"]
            .as_str()
            .unwrap()
            .contains("not a worktree of a repository"),
        "and neither is a worktree of a bare repository"
    );

    // Where it is: the repository looked at as a worktree belongs nowhere.
    let itself = wt::state(&w.app, &session(json!({"id": 1, "work_path": repo.to_str().unwrap()})));
    assert_eq!(itself["repo"], Value::Null);
    assert_eq!(itself["commits"], 0);
    assert_eq!(itself["exists"], true);
}

#[test]
fn a_worktree_that_does_nothing() {
    let w = World::new("wt-nothing");
    let repo = w.repo();
    let story = w.story(&repo, "Have a think about it");
    let opened = w.open(&story);
    let merged = w.merge(&story);
    assert_eq!(merged["ok"], true, "a merge with nothing in it is not a failure");
    assert_eq!(merged["merged"], false);
    assert_eq!(merged["commits"], 0);
    assert_eq!(merged["commit"], Value::Null);
    assert_eq!(merged["hooks"], false);
    assert!(!Path::new(opened["path"].as_str().unwrap()).exists(), "the copy is cleared away all the same");
    assert!(!w.ok(&["show-ref", "--verify", "--quiet", &format!("refs/heads/{}", opened["branch"].as_str().unwrap())], &repo));
}

#[test]
fn opening_what_it_refuses() {
    let w = World::new("wt-refuse-open");
    assert_eq!(wt::open(&w.app, &Row::new(), None)["ok"], false, "a request that names no session is refused");
    let err = |s: Value, st: Option<Value>| -> String {
        let st = st.map(|v| v.as_object().unwrap().clone());
        wt::open(&w.app, &session(s), st.as_ref())["error"].as_str().unwrap().to_string()
    };
    assert!(err(json!({"id": 1, "story_id": null}), None).contains("no longer belongs to a story"));
    assert!(err(json!({"id": 1, "story_id": 987654}), None).contains("no longer belongs to a story"));
    assert!(err(json!({"id": 1}), Some(json!({"key_num": 1, "title": "nowhere", "project_path": ""}))).starts_with("That folder"));
    let plain = w.tmp("k0-plain-");
    let p = plain.to_str().unwrap();
    assert!(err(json!({"id": 1}), Some(json!({"key_num": 1, "title": "nowhere", "project_path": p}))).contains(p));

    // A folder standing where the copy would go, then a branch left behind.
    let repo = w.repo();
    let story = w.story(&repo, "Add the ledger export");
    let dir = repo.join(".claude/worktrees").join(format!("{}-{}", key(&story), wt::dir_name("Add the ledger export")));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("left-behind.txt"), "mine\n").unwrap();
    assert_eq!(w.open(&story)["ok"], false, "a folder already standing is not written over");
    assert!(dir.join("left-behind.txt").exists());
    std::fs::remove_dir_all(&dir).unwrap();
    let again = w.open(&story);
    assert_eq!(again["ok"], true, "with the folder gone it opens");
    std::fs::remove_dir_all(again["path"].as_str().unwrap()).unwrap();
    let third = w.open(&story);
    assert!(third["error"].as_str().unwrap().contains(again["branch"].as_str().unwrap()), "the branch left behind refuses it");

    let detached = w.repo();
    w.git(&["checkout", "-q", "--detach"], &detached);
    let off = w.open(&w.story(&detached, "Work on nothing in particular"));
    assert_eq!(off["ok"], false);
    assert!(off["error"].as_str().unwrap().contains("not on a branch"));

    let busy = w.repo();
    w.conflict_in(&busy, &["README.md"]);
    let stopped = w.open(&w.story(&busy, "Start something new"));
    assert!(stopped["error"].as_str().unwrap().contains("in the middle of a merge"));
    w.git(&["merge", "--abort"], &busy);

    let broken = w.tmp("k0-broken-");
    std::fs::write(broken.join(".git"), "gitdir: /nowhere-at-all\n").unwrap();
    let lost = w.open(&w.story(&broken, "Pick up the pieces"));
    assert!(lost["error"].as_str().unwrap().contains("would not say what state"), "{lost}");

    let blocked = w.repo();
    std::fs::write(blocked.join(".claude"), "not a folder\n").unwrap();
    let story = w.story(&blocked, "Try it anyway");
    let failed = w.open(&story);
    assert_eq!(failed["ok"], false);
    assert!(!failed["detail"].as_str().unwrap().is_empty(), "what git said is kept");
    assert_eq!(w.live(&story)["work_path"], Value::Null);

    let nowrite = w.repo();
    std::fs::write(nowrite.join(".git/config.lock"), "").unwrap();
    let story = w.story(&nowrite, "Rename the ledger columns");
    let undone = w.open(&story);
    std::fs::remove_file(nowrite.join(".git/config.lock")).unwrap();
    assert_eq!(undone["ok"], false, "a copy whose origin cannot be written down is not left standing");
    assert!(!nowrite.join(".claude/worktrees").join(format!("{}-rename-the-ledger-columns", key(&story))).exists());
    assert!(!w.ok(&["show-ref", "--verify", "--quiet", &format!("refs/heads/wt-{}", key(&story))], &nowrite));

    let stubborn = w.repo();
    let exclude = stubborn.join(".git/info/exclude");
    std::fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    std::fs::write(&exclude, "# nothing here\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&exclude, std::fs::Permissions::from_mode(0o444)).unwrap();
    let opened = w.open(&w.story(&stubborn, "Keep going regardless"));
    std::fs::set_permissions(&exclude, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(opened["ok"], true, "a repository that will not take the exclude line still gets its worktree");
}

#[test]
fn pending_work_that_is_not_in_the_way() {
    let w = World::new("wt-pending");
    let many = w.repo();
    std::fs::write(many.join("one.txt"), "one\n").unwrap();
    std::fs::write(many.join("two.txt"), "two\n").unwrap();
    w.git(&["add", "-A"], &many);
    w.git(&["commit", "-qm", "chore: two files"], &many);
    std::fs::write(many.join("one.txt"), "changed\n").unwrap();
    std::fs::write(many.join("two.txt"), "changed\n").unwrap();
    let story = w.story(&many, "Tidy the exporter");
    std::fs::create_dir_all(many.join(".k0/stories")).unwrap();
    std::fs::write(many.join(".k0/stories/K1.md"), "one\n").unwrap();
    w.git(&["add", ".k0"], &many);
    w.git(&["commit", "-qm", "chore: the board copy"], &many);
    std::fs::write(many.join(".k0/stories/K1.md"), "rewritten by the board\n").unwrap();
    let opened = w.open(&story);
    assert_eq!(opened["pending"], json!(["one.txt", "two.txt"]), "uncommitted work is listed, file by file");
    w.git(&["checkout", "--", "one.txt", "two.txt"], &many);
    assert_eq!(wt::pending(&w.app, many.to_str().unwrap()).len(), 0, "only the board has written: nothing pending");
    std::fs::write(Path::new(opened["path"].as_str().unwrap()).join("three.txt"), "the session\n").unwrap();
    std::fs::write(many.join("one.txt"), "another session\n").unwrap();
    let done = w.merge(&story);
    assert_eq!(done["ok"], true, "a merge goes through over uncommitted work it does not touch: {done}");
    assert_eq!(read(many.join("three.txt")), "the session\n");
    assert_eq!(read(many.join("one.txt")), "another session\n");
    assert_eq!(read(many.join(".k0/stories/K1.md")), "rewritten by the board\n");
}

#[test]
fn merging_back_what_it_refuses() {
    let w = World::new("wt-refuse-merge");
    assert_eq!(wt::merge(&w.app, &Row::new())["ok"], false);
    assert!(wt::merge(&w.app, &session(json!({"id": 1, "work_path": null})))["error"].as_str().unwrap().contains("no worktree"));
    let gone = w.dir.join("k0-not-here");
    assert!(
        wt::merge(&w.app, &session(json!({"id": 1, "work_path": gone.to_str().unwrap()})))["error"]
            .as_str()
            .unwrap()
            .contains("not there any more")
    );
    let empty = wt::state(&w.app, &session(json!({"id": 1, "work_path": null})));
    assert_eq!((empty["exists"].clone(), empty["path"].clone()), (json!(false), Value::Null));
    let g = wt::state(&w.app, &session(json!({"id": 1, "work_path": gone.to_str().unwrap()})));
    assert_eq!(g["exists"], false, "a worktree removed by hand reads as gone, not as empty");
    assert!(g["path"].as_str().unwrap().ends_with("k0-not-here"));

    // No branch, then halfway through a merge of its own.
    let repo = w.repo();
    let story = w.story(&repo, "Look at it from a distance");
    let opened = w.open(&story);
    let path = PathBuf::from(opened["path"].as_str().unwrap());
    w.git(&["checkout", "-q", "--detach"], &path);
    assert!(w.merge(&story)["error"].as_str().unwrap().contains("is not on a branch"));
    w.git(&["checkout", "-q", opened["branch"].as_str().unwrap()], &path);
    w.conflict_in(&path, &["README.md"]);
    assert!(w.merge(&story)["error"].as_str().unwrap().contains("in the middle of a merge"));
    w.git(&["merge", "--abort"], &path);

    // Where it came from, forgotten, or on a remote.
    let repo = w.repo();
    let story = w.story(&repo, "Forget where it came from");
    let opened = w.open(&story);
    let branch = opened["branch"].as_str().unwrap();
    w.git(&["branch", "--unset-upstream", branch], &repo);
    assert!(w.merge(&story)["error"].as_str().unwrap().contains("Merge it by hand"));
    w.git(&["update-ref", "refs/remotes/origin/elsewhere", "HEAD"], &repo);
    w.git(&["branch", "--set-upstream-to=origin/elsewhere", branch], &repo);
    assert_eq!(w.merge(&story)["ok"], false, "an upstream that is not on this machine is no better");

    // Nothing can be staged.
    let repo = w.repo();
    let story = w.story(&repo, "Write something down");
    let opened = w.open(&story);
    let path = PathBuf::from(opened["path"].as_str().unwrap());
    std::fs::write(path.join("note.txt"), "something\n").unwrap();
    let lock = repo.join(".git/worktrees").join(path.file_name().unwrap()).join("index.lock");
    std::fs::write(&lock, "").unwrap();
    let stuck = w.merge(&story);
    std::fs::remove_file(&lock).unwrap();
    assert!(stuck["error"].as_str().unwrap().contains("nothing safe to commit"));
    assert_eq!(read(path.join("note.txt")), "something\n");

    // A hook that says no.
    let repo = w.repo();
    let hooks = repo.join(".refusing-hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    std::fs::write(hooks.join("pre-commit"), "#!/bin/sh\necho \"the suite failed\" >&2\nexit 1\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(hooks.join("pre-commit"), std::fs::Permissions::from_mode(0o755)).unwrap();
    w.git(&["config", "core.hooksPath", hooks.to_str().unwrap()], &repo);
    let story = w.story(&repo, "Break the build");
    let opened = w.open(&story);
    let path = PathBuf::from(opened["path"].as_str().unwrap());
    std::fs::write(path.join("broken.txt"), "oops\n").unwrap();
    let refused = w.merge(&story);
    assert_eq!(refused["ok"], false);
    assert!(refused["detail"].as_str().unwrap().contains("the suite failed"), "the hook was not stepped round");
    assert_eq!(refused["hooks"], true);
    assert_eq!(refused["branch"], opened["branch"]);
    assert!(path.join("broken.txt").exists());
    assert!(!repo.join("broken.txt").exists());
    assert_eq!(w.live(&story)["work_path"], path.to_str().unwrap());

    // The repository standing elsewhere, on no branch, with the same file changed, halfway.
    let repo = w.repo();
    let story = w.story(&repo, "Stand somewhere else");
    let opened = w.open(&story);
    let path = PathBuf::from(opened["path"].as_str().unwrap());
    let base = opened["base"].as_str().unwrap();
    std::fs::write(path.join("work.txt"), "done\n").unwrap();
    w.git(&["checkout", "-q", "-b", "elsewhere"], &repo);
    let elsewhere = w.merge(&story);
    assert!(elsewhere["error"].as_str().unwrap().contains(base));
    w.git(&["checkout", "-q", "--detach"], &repo);
    assert!(w.merge(&story)["error"].as_str().unwrap().contains("is on no branch now"));
    w.git(&["checkout", "-q", base], &repo);
    std::fs::write(repo.join("README.md"), "# changed by hand\n").unwrap();
    std::fs::write(path.join("README.md"), "# changed by the session\n").unwrap();
    let messy = w.merge(&story);
    assert_eq!(messy["ok"], false);
    assert_eq!(messy["overlap"], json!(["README.md"]));
    assert!(messy["error"].as_str().unwrap().contains("README.md"));
    assert_eq!(read(repo.join("README.md")), "# changed by hand\n");
    assert!(path.exists());
    w.git(&["checkout", "--", "README.md"], &repo);
    w.conflict_in(&repo, &["README.md"]);
    assert!(w.merge(&story)["error"].as_str().unwrap().contains("in the middle of a merge"));
    w.git(&["merge", "--abort"], &repo);
}

#[test]
fn conflicts_hooks_and_a_locked_copy() {
    let w = World::new("wt-conflicts");
    let repo = w.repo();
    std::fs::write(repo.join("ledger.txt"), "one\n").unwrap();
    std::fs::write(repo.join("totals.txt"), "one\n").unwrap();
    w.git(&["add", "-A"], &repo);
    w.git(&["commit", "-qm", "chore: the ledger"], &repo);
    let story = w.story(&repo, "Rewrite the ledger");
    let opened = w.open(&story);
    let path = PathBuf::from(opened["path"].as_str().unwrap());
    for f in ["ledger.txt", "totals.txt"] {
        std::fs::write(path.join(f), "the session\n").unwrap();
    }
    w.git(&["add", "-A"], &path);
    w.git(&["commit", "-qm", "feat: the session"], &path);
    for f in ["ledger.txt", "totals.txt"] {
        std::fs::write(repo.join(f), "somebody else\n").unwrap();
    }
    w.git(&["add", "-A"], &repo);
    w.git(&["commit", "-qm", "feat: somebody else"], &repo);
    let clash = w.merge(&story);
    assert_eq!(clash["ok"], false);
    assert_eq!(clash["conflicts"], json!(["ledger.txt", "totals.txt"]));
    assert!(clash["error"].as_str().unwrap().contains("both changed 2 files"));
    assert!(!repo.join(".git/MERGE_HEAD").exists(), "the merge was backed out");
    assert_eq!(read(repo.join("ledger.txt")), "somebody else\n");
    assert_eq!(read(path.join("ledger.txt")), "the session\n");
    assert_eq!(w.live(&story)["work_path"], path.to_str().unwrap());

    let repo = w.repo();
    let story = w.story(&repo, "Fall foul of the message hook");
    let opened = w.open(&story);
    let path = PathBuf::from(opened["path"].as_str().unwrap());
    std::fs::write(path.join("work.txt"), "done\n").unwrap();
    w.git(&["add", "-A"], &path);
    w.git(&["commit", "-qm", "feat: done"], &path);
    let hook = repo.join(".empty-hooks/commit-msg");
    std::fs::write(&hook, "#!/bin/sh\necho \"that message will not do\" >&2\nexit 1\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let beaten = w.merge(&story);
    std::fs::remove_file(&hook).unwrap();
    assert_eq!(beaten["ok"], false);
    assert!(beaten["detail"].as_str().unwrap().contains("that message will not do"), "{beaten}");
    assert!(!repo.join(".git/MERGE_HEAD").exists());
    assert!(path.join("work.txt").exists());

    let repo = w.repo();
    let story = w.story(&repo, "Leave the copy locked");
    let opened = w.open(&story);
    let path = PathBuf::from(opened["path"].as_str().unwrap());
    std::fs::write(path.join("work.txt"), "done\n").unwrap();
    w.git(&["worktree", "lock", path.to_str().unwrap()], &repo);
    let kept = w.merge(&story);
    w.git(&["worktree", "unlock", path.to_str().unwrap()], &repo);
    assert_eq!(kept["merged"], true, "a copy that will not be removed does not undo the merge");
    assert_eq!(kept["ok"], false);
    assert_eq!(read(repo.join("work.txt")), "done\n");
    assert!(kept["error"].as_str().unwrap().contains(path.to_str().unwrap()));

    // Where it is: a commit in the copy waits to come home.
    let repo = w.repo();
    let story = w.story(&repo, "Commit as you go");
    let opened = w.open(&story);
    let path = PathBuf::from(opened["path"].as_str().unwrap());
    std::fs::write(path.join("work.txt"), "done\n").unwrap();
    w.git(&["add", "-A"], &path);
    w.git(&["commit", "-qm", "feat: done"], &path);
    let seen = wt::state(&w.app, &w.live(&story));
    assert_eq!(seen["commits"], 1);
    assert_eq!(seen["dirty"], 0);
    assert_eq!(seen["repo"], repo.to_str().unwrap());
}

/// The route: the backlog on, `{session, action}`.
#[test]
fn the_route() {
    let w = World::new("wt-route");
    w.app.settings.ensure();
    let repo = w.repo();
    let story = w.story(&repo, "Through the door");
    let sid = js::i(&w.live(&story), "id").unwrap();
    let call = |b: Value| k0_server::testing::call(&w.app, "POST", "/api/backlog/worktree", Some(b));
    assert!(w.app.backlog_on(), "the backlog is on by default");
    let (c, v) = call(json!({"session": 999}));
    assert_eq!(c, 404);
    assert_eq!(v["error"], "k0 does not know that session. Send { \"session\": <the id of the session block> }.");
    assert_eq!(call(json!({"session": sid, "action": "fly"})).0, 400);
    let (c, v) = call(json!({"session": sid}));
    assert_eq!((c, v["exists"].clone()), (200, json!(false)));
    let (c, v) = call(json!({"session_id": format!("session-{}", js::i(&story, "id").unwrap()), "action": "open"}));
    assert_eq!(c, 200, "{v}");
    let (c, _) = call(json!({"session": sid, "action": "open"}));
    assert_eq!(c, 409, "a second one is refused");
    let (c, v) = call(json!({"session": sid, "action": "merge"}));
    assert_eq!((c, v["ok"].clone()), (200, json!(true)));
}

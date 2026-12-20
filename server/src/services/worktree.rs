//! `server/worktree.js`: a session's working copy of its own — a git worktree under
//! `<repo>/.claude/worktrees/`, on a branch of its own, opened from the branch you are standing on,
//! merged back as one merge commit and destroyed.
//!
//! What it will never do: push or open a pull request; run tests, a build or a dev server (a
//! commit does run the repository's own hooks, and `merge` says so with `hooks: true`); refuse
//! over uncommitted work that is not in its way; resolve a conflict.
//!
//! Every git call goes through `app.run`; the database is taken only for a moment at a time.

use crate::App;
use crate::api::{Res, body_obj, send};
use crate::http::Req;
use crate::services::git::{basename, git_path, parse_status};
use crate::services::run::{Cmd, Output};
use k0_core::js::{self, Row};
use k0_core::mirror::slug;
use serde_json::{Map, Value, json};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

#[derive(Default)]
pub struct State {}

/// Reading something git already knows.
const OPTS: Duration = Duration::from_millis(10_000);
/// Moving files about: `worktree add`, `merge`, `worktree remove`.
const MOVE: Duration = Duration::from_millis(120_000);
/// A commit runs the repository's own hooks, which may run a whole test suite.
const COMMIT: Duration = Duration::from_millis(15 * 60 * 1000);

const MAX_SUBJECT: usize = 72;
const MAX_DETAIL: usize = 2000;

fn git(app: &App, args: &[&str], timeout: Duration) -> Output {
    match git_path() {
        Some(g) => app.run.run(&Cmd::new(g).args(args.iter().copied()).timeout(timeout)),
        None => Output { error: Some("spawn null ENOENT".into()), ..Default::default() },
    }
}

fn line(args: &[&str]) -> String {
    std::iter::once(git_path().unwrap_or_default().as_str()).chain(args.iter().copied()).collect::<Vec<_>>().join(" ")
}

// ── Failures ─────────────────────────────────────────────────────────────────

/// `fail(error, detail)`: `{ok: false, error, detail}`, the detail being the tail of what git said.
fn fail(error: impl Into<String>, detail: &str) -> Map<String, Value> {
    let d = js::trim(detail);
    let units: Vec<u16> = d.encode_utf16().collect();
    let d = if units.len() > MAX_DETAIL { String::from_utf16_lossy(&units[units.len() - MAX_DETAIL..]) } else { d.to_string() };
    let mut m = Map::new();
    m.insert("ok".into(), false.into());
    m.insert("error".into(), error.into().into());
    m.insert("detail".into(), d.into());
    m
}

fn with(mut m: Map<String, Value>, extra: Value) -> Value {
    if let Value::Object(e) = extra {
        m.extend(e);
    }
    Value::Object(m)
}

/// `words(err)`: what git actually said, out of a failed run — the last twelve lines of stderr
/// and stdout; that it ran out of time; or the message the run failed with. `None` (no failure at
/// all) says nothing. `cmd` is the command line, for the message `execFile` would have used.
pub fn words(o: Option<&Output>, cmd: &str) -> String {
    let Some(o) = o else { return String::new() };
    let said = format!("{}\n{}", String::from_utf8_lossy(&o.stderr), String::from_utf8_lossy(&o.stdout));
    let said = js::trim(&said);
    if !said.is_empty() {
        let lines: Vec<&str> = said.split('\n').filter(|l| !l.is_empty()).collect();
        return lines[lines.len().saturating_sub(12)..].join("\n");
    }
    match &o.error {
        Some(e) if e.starts_with("spawn ") => e.clone(),
        Some(_) => "git took too long and was given up on.".into(),
        None if cmd.is_empty() => String::new(),
        None => format!("Command failed: {cmd}\n"),
    }
}

fn said(o: &Output, args: &[&str]) -> String {
    words(Some(o), &line(args))
}

// ── Names ────────────────────────────────────────────────────────────────────

/// `dirName(title)`: the rule `.k0/` files are named by, and `story` when nothing is left.
pub fn dir_name(title: &str) -> String {
    let s = slug(title);
    if s.is_empty() { "story".into() } else { s }
}

// ── Looking around ───────────────────────────────────────────────────────────

/// `path.resolve(base, p)`.
fn resolve(base: &str, p: &str) -> String {
    let joined = if Path::new(p).is_absolute() { PathBuf::from(p) } else { Path::new(base).join(p) };
    let mut out = PathBuf::from("/");
    for c in joined.components() {
        match c {
            // A Windows drive and its root are kept, as `path.resolve` keeps them.
            Component::Prefix(drive) => out = PathBuf::from(drive.as_os_str()),
            Component::RootDir => out.push(Component::RootDir),
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(n) => out.push(n),
            Component::CurDir => {}
        }
    }
    out.to_string_lossy().into_owned()
}

fn dirname(p: &str) -> String {
    Path::new(p).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into())
}

/// `statusOf(dir, untracked)`: the branch and how much is pending, or None when git would not say.
fn status_of(app: &App, dir: &str, untracked: &str) -> Option<(Option<String>, i64)> {
    let u = format!("--untracked-files={untracked}");
    let o = git(app, &["--no-optional-locks", "-C", dir, "status", "--porcelain=v2", "--branch", &u], OPTS);
    if o.ok() { Some(parse_status(&o.text())) } else { None }
}

const HALFWAY: [(&str, &str); 6] = [
    ("MERGE_HEAD", "a merge"),
    ("CHERRY_PICK_HEAD", "a cherry-pick"),
    ("REVERT_HEAD", "a revert"),
    ("rebase-merge", "a rebase"),
    ("rebase-apply", "a rebase"),
    ("BISECT_LOG", "a bisect"),
];

/// `halfway(dir)`: the operation this directory is in the middle of.
fn halfway(app: &App, dir: &str) -> Option<&'static str> {
    let o = git(app, &["-C", dir, "rev-parse", "--git-dir"], OPTS);
    if !o.ok() {
        return None;
    }
    let at = resolve(dir, js::trim(&o.text()));
    HALFWAY.iter().find(|(m, _)| Path::new(&at).join(m).exists()).map(|(_, n)| *n)
}

/// `repoOf(worktree)`: the repository a worktree belongs to, by `--git-common-dir`.
fn repo_of(app: &App, worktree: &str) -> Option<String> {
    let own = git(app, &["-C", worktree, "rev-parse", "--git-dir"], OPTS);
    let common = git(app, &["-C", worktree, "rev-parse", "--git-common-dir"], OPTS);
    if !own.ok() || !common.ok() {
        return None;
    }
    let own = resolve(worktree, js::trim(&own.text()));
    let common = resolve(worktree, js::trim(&common.text()));
    if own == common || basename(&common) != ".git" {
        return None;
    }
    Some(dirname(&common))
}

/// `baseOf(repo, branch)`: the branch it came from — its upstream, when that is a local branch.
fn base_of(app: &App, repo: &str, branch: &str) -> Option<String> {
    let up = format!("{branch}@{{upstream}}");
    let o = git(app, &["-C", repo, "rev-parse", "--abbrev-ref", "--symbolic-full-name", &up], OPTS);
    let name = if o.ok() { js::trim(&o.text()).to_string() } else { String::new() };
    if name.is_empty() {
        return None;
    }
    if branch_exists(app, repo, &name) { Some(name) } else { None }
}

/// `ahead(repo, base, branch)`.
fn ahead(app: &App, repo: &str, base: &str, branch: &str) -> i64 {
    let range = format!("{base}..{branch}");
    let o = git(app, &["-C", repo, "rev-list", "--count", &range], OPTS);
    let n = if o.ok() { js::str_to_number(js::trim(&o.text())) } else { 0.0 };
    if n.is_nan() { 0 } else { n as i64 }
}

/// `pending(dir)`: tracked files with uncommitted changes, k0's own `.k0/` copy left out.
pub fn pending(app: &App, dir: &str) -> Vec<String> {
    let o = git(app, &["-C", dir, "diff", "--name-only", "--no-renames", "-z", "HEAD"], OPTS);
    let out = if o.ok() { o.text() } else { String::new() };
    out.split('\0').filter(|p| !p.is_empty() && !p.starts_with(".k0/")).map(String::from).collect()
}

/// `changedOn(repo, base, branch)`.
fn changed_on(app: &App, repo: &str, base: &str, branch: &str) -> Vec<String> {
    let range = format!("{base}...{branch}");
    let o = git(app, &["-C", repo, "diff", "--name-only", "--no-renames", "-z", &range], OPTS);
    let out = if o.ok() { o.text() } else { String::new() };
    out.split('\0').filter(|p| !p.is_empty()).map(String::from).collect()
}

fn branch_exists(app: &App, repo: &str, branch: &str) -> bool {
    let r = format!("refs/heads/{branch}");
    git(app, &["-C", repo, "show-ref", "--verify", "--quiet", &r], OPTS).ok()
}

/// `keepOutOfSight(repo, dir)`: `/.claude/worktrees/` in `.git/info/exclude`, never `.gitignore`.
fn keep_out_of_sight(app: &App, repo: &str, dir: &str) {
    if git(app, &["-C", repo, "check-ignore", "-q", dir], OPTS).ok() {
        return;
    }
    let o = git(app, &["-C", repo, "rev-parse", "--git-common-dir"], OPTS);
    if !o.ok() {
        return;
    }
    let file = Path::new(&resolve(repo, js::trim(&o.text()))).join("info").join("exclude");
    let line = "/.claude/worktrees/";
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    if text.split('\n').any(|l| js::trim(l) == line) {
        return;
    }
    // A repository that will not take the line still works; the folder just shows up.
    let _ = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(file.parent().unwrap())?;
        let gap = if !text.is_empty() && !text.ends_with('\n') { "\n" } else { "" };
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&file)?;
        write!(f, "{gap}# k0 keeps a session's working copy here.\n{line}\n")
    })();
}

fn get_story(app: &App, id: i64) -> Option<Row> {
    app.db.lock().unwrap().get_story(id).ok().flatten()
}

fn patch_work_path(app: &App, session: &Row, to: Value) {
    let mut f = Row::new();
    f.insert("work_path".into(), to);
    let _ = app.db.lock().unwrap().patch_session(js::i(session, "id").unwrap_or(0), &f);
}

fn exists(p: &str) -> bool {
    !p.is_empty() && Path::new(p).exists()
}

// ── Opening ──────────────────────────────────────────────────────────────────

/// `open(session, story)`: a working copy for this session on `wt-K<n>`, from the branch the
/// repository is on. `{ok, path, branch, base, repo, pending}`, or `{ok: false, error, detail}`.
pub fn open(app: &App, session: &Row, story: Option<&Row>) -> Value {
    if git_path().is_none() {
        return Value::Object(fail("k0 cannot find git on this machine, so it cannot open a worktree.", ""));
    }
    if !session.get("id").is_some_and(js::truthy) {
        return Value::Object(fail("A worktree belongs to a session, and this request does not name one.", ""));
    }
    let s = match story {
        Some(s) => Some(s.clone()),
        None => match session.get("story_id").filter(|v| js::truthy(v)) {
            Some(id) => get_story(app, js::to_number(id) as i64),
            None => None,
        },
    };
    let Some(s) = s else {
        return Value::Object(fail("That session no longer belongs to a story, so there is nothing to open a worktree for.", ""));
    };
    let repo = js::s(&s, "project_path").unwrap_or("").to_string();
    if repo.is_empty() || !Path::new(&repo).join(".git").exists() {
        let who = if repo.is_empty() { "That folder" } else { &repo };
        return Value::Object(fail(format!("{who} is not a git repository, so k0 cannot open a worktree in it."), ""));
    }
    if let Some(w) = js::s(session, "work_path").filter(|w| exists(w)) {
        return Value::Object(fail(format!("This session is already working in {w}. Merge that back before opening another."), ""));
    }
    let key = format!("K{}", js::to_string(&js::or_null(&s, "key_num")));
    let title = js::to_string(&js::or_null(&s, "title"));
    let dir = Path::new(&repo).join(".claude").join("worktrees").join(format!("{key}-{}", dir_name(&title)));
    let dir = dir.to_string_lossy().into_owned();
    let branch = format!("wt-{key}");
    if Path::new(&dir).exists() {
        return Value::Object(fail(format!("There is already a folder at {dir}. Move it out of the way, or remove it, and ask again."), ""));
    }
    if branch_exists(app, &repo, &branch) {
        return Value::Object(fail(
            format!("The branch {branch} is still here from an earlier worktree for {key}. Merge it or delete it first."),
            "",
        ));
    }
    let Some((here, _)) = status_of(app, &repo, "no") else {
        return Value::Object(fail(format!("git would not say what state {repo} is in, so k0 stopped rather than guess."), ""));
    };
    let Some(base) = here else {
        return Value::Object(fail(
            format!("{repo} is not on a branch right now, so there is nothing for the worktree to branch off."),
            "",
        ));
    };
    if let Some(busy) = halfway(app, &repo) {
        return Value::Object(fail(
            format!("{repo} is in the middle of {busy}. Finish that first: a worktree opened now would inherit it."),
            "",
        ));
    }
    let left = pending(app, &repo);

    let add = ["-C", repo.as_str(), "worktree", "add", "-b", &branch, &dir, &base];
    let o = git(app, &add, MOVE);
    if !o.ok() {
        return Value::Object(fail(format!("git would not open a worktree at {dir}."), &said(&o, &add)));
    }
    let up = format!("--set-upstream-to={base}");
    let set = ["-C", repo.as_str(), "branch", &up, &branch];
    let o = git(app, &set, OPTS);
    if !o.ok() {
        git(app, &["-C", &repo, "worktree", "remove", "--force", &dir], MOVE);
        git(app, &["-C", &repo, "branch", "-D", &branch], OPTS);
        return Value::Object(fail(
            format!("k0 could not record that {branch} came from {base}, so it undid the worktree rather than leave one it would not know how to merge back."),
            &said(&o, &set),
        ));
    }
    keep_out_of_sight(app, &repo, &dir);
    patch_work_path(app, session, dir.clone().into());
    json!({"ok": true, "path": dir, "branch": branch, "base": base, "repo": repo, "pending": left})
}

// ── The commit message ───────────────────────────────────────────────────────

/// One file of `diff --cached --name-status -z`.
#[derive(Clone, Debug, PartialEq)]
pub struct NameStatus {
    pub status: String,
    pub path: String,
}

/// `parseNameStatus(out)`: a rename or copy carries two paths and is one file, at its new path.
pub fn parse_name_status(out: &str) -> Vec<NameStatus> {
    let parts: Vec<&str> = out.split('\0').collect();
    let mut files = vec![];
    let mut i = 0;
    while i < parts.len() {
        let code = parts[i];
        if !code.is_empty() {
            let letter = code.chars().next().unwrap().to_string();
            let renamed = letter == "R" || letter == "C";
            let step = if renamed { 2 } else { 1 };
            if let Some(p) = parts.get(i + step).filter(|p| !p.is_empty()) {
                files.push(NameStatus { status: letter, path: p.to_string() });
            }
            i += step;
        }
        i += 1;
    }
    files
}

fn is_doc(p: &str) -> bool {
    let l = p.to_lowercase();
    l.ends_with(".md") || l.ends_with(".mdx") || l.ends_with(".adoc")
}

fn is_chore(p: &str) -> bool {
    [".claude", ".github", ".vscode", ".editorconfig", ".gitignore", "package.json", "package-lock.json"]
        .iter()
        .any(|c| p.starts_with(c))
}

/// `commitType(files)`: a guess from the shape of the diff.
fn commit_type(files: &[NameStatus]) -> &'static str {
    if files.is_empty() {
        return "chore";
    }
    if files.iter().all(|f| is_doc(&f.path) || f.path.starts_with("docs/")) {
        return "docs";
    }
    if files.iter().all(|f| f.path.starts_with("test/") || f.path.contains(".test.")) {
        return "test";
    }
    if files.iter().all(|f| is_chore(&f.path)) {
        return "chore";
    }
    if files.iter().any(|f| f.status == "A") {
        return "feat";
    }
    "fix"
}

/// `commonDir(paths)`: the longest directory all of them are under, with its slash.
fn common_dir(paths: &[&str]) -> String {
    let dirs = |p: &str| -> Vec<String> {
        let mut v: Vec<String> = p.split('/').map(String::from).collect();
        v.pop();
        v
    };
    let first = dirs(paths[0]);
    let mut n = first.len();
    for p in paths {
        let parts = dirs(p);
        let mut i = 0;
        while i < n && i < parts.len() && parts[i] == first[i] {
            i += 1;
        }
        n = i;
    }
    if n > 0 { format!("{}/", first[..n].join("/")) } else { String::new() }
}

fn verb(s: &str) -> &'static str {
    match s {
        "A" => "add",
        "D" => "remove",
        "R" => "rename",
        "C" => "copy",
        _ => "update",
    }
}

/// `describe(files)`: what moved, when there is nothing better to say.
fn describe(files: &[NameStatus]) -> String {
    if files.is_empty() {
        return "save the work in progress".into();
    }
    if files.len() <= 3 {
        return files.iter().map(|f| format!("{} {}", verb(&f.status), f.path)).collect::<Vec<_>>().join(", ");
    }
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    let dir = common_dir(&paths);
    if dir.is_empty() { format!("update {} files", files.len()) } else { format!("update {} files under {dir}", files.len()) }
}

/// `subjectOf(story)`: a title as the first words of a sentence.
fn subject_of(story: Option<&Row>) -> String {
    let raw = story.map(|s| js::or_null(s, "title")).map(|v| if v.is_null() { String::new() } else { js::to_string(&v) });
    let raw = raw.unwrap_or_default();
    let mut t = String::new();
    let mut space = false;
    for c in js::trim(&raw).chars() {
        if js::is_js_space_pub(c) {
            if !space {
                t.push(' ');
            }
            space = true;
        } else {
            t.push(c);
            space = false;
        }
    }
    let t = t.trim_end_matches(|c: char| c == '.' || js::is_js_space_pub(c)).to_string();
    let mut chars = t.chars();
    match (chars.next(), chars.next()) {
        (Some(a), Some(b)) if a.is_ascii_uppercase() && b.is_ascii_lowercase() => {
            format!("{}{}", a.to_ascii_lowercase(), &t[1..])
        }
        _ => t,
    }
}

/// `cut(text, n)`: at a word when there is one past the twentieth character.
fn cut(text: &str, n: usize) -> String {
    let u: Vec<u16> = text.encode_utf16().collect();
    if u.len() <= n {
        return text.to_string();
    }
    let space = u[..=n.min(u.len() - 1)].iter().rposition(|c| *c == b' ' as u16);
    let end = match space {
        Some(s) if s > 20 => s,
        _ => n,
    };
    js::trim(&String::from_utf16_lossy(&u[..end])).to_string()
}

/// `commitMessage(files, story)`: one line, the diff deciding the type, the story's title the
/// subject.
pub fn commit_message(files: &[NameStatus], story: Option<&Row>) -> String {
    let ty = commit_type(files);
    let subject = subject_of(story);
    let subject = if subject.is_empty() { describe(files) } else { subject };
    format!("{ty}: {}", cut(&subject, MAX_SUBJECT - ty.len() - 2))
}

// ── Merging back ─────────────────────────────────────────────────────────────

/// `merge(session)`: commit what is pending in the worktree, merge its branch into the one it
/// came from with `--no-ff`, remove the copy and its branch. Local, always.
pub fn merge(app: &App, session: &Row) -> Value {
    if git_path().is_none() {
        return Value::Object(fail("k0 cannot find git on this machine, so it cannot merge this worktree back.", ""));
    }
    if !session.get("id").is_some_and(js::truthy) {
        return Value::Object(fail("A worktree belongs to a session, and this request does not name one.", ""));
    }
    let Some(dir) = js::s(session, "work_path").filter(|w| !w.is_empty()).map(String::from) else {
        return Value::Object(fail("This session has no worktree, so there is nothing to merge back.", ""));
    };
    if !Path::new(&dir).join(".git").exists() {
        return Value::Object(fail(format!("The worktree at {dir} is not there any more, so there is nothing left to merge."), ""));
    }
    let Some(repo) = repo_of(app, &dir) else {
        return Value::Object(fail(format!("{dir} is not a worktree of a repository k0 can merge into, so it stopped."), ""));
    };
    let Some((here, dirty)) = status_of(app, &dir, "all") else {
        return Value::Object(fail(format!("git would not say what is in {dir}, so k0 stopped rather than guess."), ""));
    };
    let Some(branch) = here else {
        return Value::Object(fail(format!("The worktree at {dir} is not on a branch, so there is nothing to merge."), ""));
    };
    if let Some(busy) = halfway(app, &dir) {
        return Value::Object(fail(format!("The worktree is in the middle of {busy}. Finish that inside it, then merge."), ""));
    }
    let Some(base) = base_of(app, &repo, &branch) else {
        return Value::Object(fail(
            format!("k0 cannot tell which branch {branch} came from, so it will not guess where to merge it. Merge it by hand, or delete it if the work is gone."),
            "",
        ));
    };
    let story = session.get("story_id").filter(|v| js::truthy(v)).and_then(|id| get_story(app, js::to_number(id) as i64));
    let mut message: Option<String> = None;
    let mut hooks = false;
    if dirty > 0 {
        let add = ["-C", dir.as_str(), "add", "-A"];
        let o = git(app, &add, MOVE);
        if !o.ok() {
            return Value::Object(fail(format!("Nothing in {dir} could be staged, so there is nothing safe to commit."), &said(&o, &add)));
        }
        let o = git(app, &["-C", &dir, "diff", "--cached", "--name-status", "-z"], MOVE);
        let files = parse_name_status(&if o.ok() { o.text() } else { String::new() });
        if !files.is_empty() {
            let m = commit_message(&files, story.as_ref());
            message = Some(m.clone());
            hooks = true;
            // No `--no-verify`, ever: the hooks are the repository's own opinion.
            let commit = ["-C", dir.as_str(), "commit", "-m", &m];
            let o = git(app, &commit, COMMIT);
            if !o.ok() {
                return with(
                    fail(
                        format!("The commit in {dir} was refused, so the merge did not happen and nothing was lost. A commit hook usually says why below — and it ran inside the worktree, not in the repository, so a test it ran there tested the copy."),
                        &said(&o, &commit),
                    ),
                    json!({"hooks": hooks, "branch": branch, "base": base, "path": dir}),
                );
            }
        }
    }

    let commits = ahead(app, &repo, &base, &branch);
    let Some((there, _)) = status_of(app, &repo, "no") else {
        return Value::Object(fail(format!("git would not say what state {repo} is in, so k0 stopped rather than merge blind."), ""));
    };
    if there.as_deref() != Some(base.as_str()) {
        return Value::Object(fail(
            format!(
                "{repo} is on {} now, and this work belongs on {base}. Go back to {base} and ask again — k0 does not change the branch you are standing on.",
                there.as_deref().unwrap_or("no branch")
            ),
            "",
        ));
    }
    if let Some(busy) = halfway(app, &repo) {
        return Value::Object(fail(format!("{repo} is in the middle of {busy}. Finish that first, then merge."), ""));
    }
    let left = pending(app, &repo);
    if !left.is_empty() {
        let touched = changed_on(app, &repo, &base, &branch);
        let both: Vec<String> = left.into_iter().filter(|p| touched.contains(p)).collect();
        if !both.is_empty() {
            let (n, has) = if both.len() == 1 { ("a file".to_string(), "has") } else { (format!("{} files", both.len()), "have") };
            return with(
                fail(
                    format!(
                        "This work changed {n} that also {has} uncommitted changes in {repo}: {}. A merge on top of them either refuses halfway or buries them, so nothing was merged and the worktree at {dir} is untouched. Commit or stash those first.",
                        both.join(", ")
                    ),
                    "",
                ),
                json!({"overlap": both, "branch": branch, "base": base, "path": dir}),
            );
        }
    }

    if commits > 0 {
        let m = ["-C", repo.as_str(), "merge", "--no-ff", "--no-edit", &branch];
        let o = git(app, &m, MOVE);
        if !o.ok() {
            // Read the conflicted files BEFORE backing out: the abort is what makes them go.
            let c = git(app, &["-C", &repo, "diff", "--name-only", "--diff-filter=U"], OPTS);
            let conflicts: Vec<String> =
                if c.ok() { c.text().split('\n').filter(|l| !l.is_empty()).map(String::from).collect() } else { vec![] };
            git(app, &["-C", &repo, "merge", "--abort"], MOVE);
            if !conflicts.is_empty() {
                let n = if conflicts.len() == 1 { "a file".to_string() } else { format!("{} files", conflicts.len()) };
                return with(
                    fail(
                        format!("{branch} and {base} both changed {n}, and k0 will not pick a side. The merge was backed out and everything is still where it was: the worktree at {dir} is untouched. Merge it by hand."),
                        "",
                    ),
                    json!({"conflicts": conflicts, "branch": branch, "base": base, "path": dir}),
                );
            }
            return Value::Object(fail(format!("The merge of {branch} into {base} would not go through, so it was backed out."), &said(&o, &m)));
        }
    }

    // Plain `remove`, never `--force`.
    let rm = ["-C", repo.as_str(), "worktree", "remove", &dir];
    let o = git(app, &rm, MOVE);
    if !o.ok() {
        return with(
            fail(
                format!("The work is on {base} — that part went through — but the copy at {dir} could not be removed. There is probably something in it git does not know about. Remove it by hand when you have looked."),
                &said(&o, &rm),
            ),
            json!({"merged": true, "commits": commits, "commit": message, "branch": branch, "base": base, "path": dir}),
        );
    }
    // `-d`, not `-D`: the last check that the merge really did what it said.
    let del = ["-C", repo.as_str(), "branch", "-d", &branch];
    let o = git(app, &del, OPTS);
    let kept = if o.ok() { None } else { Some(said(&o, &del)) }.filter(|w| !w.is_empty());
    git(app, &["-C", &repo, "worktree", "prune"], OPTS);
    patch_work_path(app, session, Value::Null);
    json!({
        "ok": true,
        "merged": commits > 0,
        "commits": commits,
        "commit": message,
        "hooks": hooks,
        "branch": branch,
        "base": base,
        "path": dir,
        "repo": repo,
        "note": kept.map(|_| format!("The worktree is gone, but the branch {branch} is still here and had to be left alone.")),
    })
}

// ── Where it is ──────────────────────────────────────────────────────────────

/// `state(session)`: where the worktree is, what is in it, and whether it is still on disk.
pub fn state(app: &App, session: &Row) -> Value {
    let dir = js::s(session, "work_path").filter(|w| !w.is_empty()).map(String::from);
    let mut out = json!({"path": null, "repo": null, "exists": false, "branch": null, "base": null, "dirty": 0, "commits": 0, "error": null});
    let Some(dir) = dir else { return out };
    out["path"] = dir.clone().into();
    if git_path().is_none() {
        out["error"] = "k0 cannot find git on this machine, so it cannot look inside.".into();
        return out;
    }
    if !Path::new(&dir).join(".git").exists() {
        return out;
    }
    let Some((branch, dirty)) = status_of(app, &dir, "all") else {
        out["exists"] = true.into();
        out["error"] = format!("git would not say what is in {dir}.").into();
        return out;
    };
    let repo = repo_of(app, &dir);
    let base = match (&repo, &branch) {
        (Some(r), Some(b)) => base_of(app, r, b),
        _ => None,
    };
    let commits = match (&repo, &base, &branch) {
        (Some(r), Some(ba), Some(b)) => ahead(app, r, ba, b),
        _ => 0,
    };
    json!({"path": dir, "repo": repo, "exists": true, "branch": branch, "base": base, "dirty": dirty, "commits": commits, "error": null})
}

// ── The route ────────────────────────────────────────────────────────────────

/// `POST /api/backlog/worktree`, reached from `backlogApi` with the database NOT held. `None`
/// when the request is not this route. `session` is the row id; `session_id` the Claude Code
/// session, for a session that only knows itself by that.
pub fn backlog_api(app: &App, req: &Req, seg: &[&str]) -> Option<Res> {
    if seg.get(2) != Some(&"worktree") || req.method != "POST" {
        return None;
    }
    Some(route(app, req))
}

fn route(app: &App, req: &Req) -> Res {
    let body = body_obj(&req.body()?, "session")?;
    let row = {
        let db = app.db.lock().unwrap();
        if body.get("session").is_some_and(js::truthy) {
            db.get_session(js::opt_number(body.get("session"))).map_err(|e| e.0)?
        } else if body.get("session_id").is_some_and(js::truthy) {
            db.get_session_by_claude_id(&js::to_string(&body["session_id"])).map_err(|e| e.0)?
        } else {
            None
        }
    };
    let Some(row) = row else {
        return send(404, json!({"error": "k0 does not know that session. Send { \"session\": <the id of the session block> }."}));
    };
    let action = body.get("action");
    match action.and_then(Value::as_str) {
        Some("open") => {
            let out = open(app, &row, None);
            send(if out["ok"] == true { 200 } else { 409 }, out)
        }
        Some("merge") => {
            let out = merge(app, &row);
            send(if out["ok"] == true { 200 } else { 409 }, out)
        }
        Some("state") => send(200, state(app, &row)),
        _ if !action.is_some_and(js::truthy) => send(200, state(app, &row)),
        _ => send(400, json!({"error": "A worktree can be opened or merged, and nothing else."})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ns(s: &str, p: &str) -> NameStatus {
        NameStatus { status: s.into(), path: p.into() }
    }

    fn titled(t: &str) -> Row {
        let mut r = Row::new();
        r.insert("title".into(), t.into());
        r
    }

    // ── The names and the message ──
    #[test]
    fn the_names_and_the_message() {
        assert_eq!(dir_name("Fix the invoicing API"), "fix-the-invoicing-api");
        assert_eq!(dir_name(&format!("  {}", "a".repeat(45))), "a".repeat(40), "trimmed before it is cut");
        assert_eq!(dir_name("!!!"), "story");
        let renamed = parse_name_status("R100\0old/name.js\0new/name.js\0M\0server/db.js\0");
        assert_eq!(renamed.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["new/name.js", "server/db.js"]);
        assert_eq!(renamed[0].status, "R");
        assert_eq!(parse_name_status("C75\0lib/one.js\0lib/two.js\0"), [ns("C", "lib/two.js")]);
        assert_eq!(parse_name_status("M\0").len(), 0, "a letter git cut off before its path is not a file");
        assert_eq!(parse_name_status("").len(), 0);

        let docs: Vec<NameStatus> = ["a", "b", "c", "d"].iter().map(|n| ns("M", &format!("docs/{n}.md"))).collect();
        assert_eq!(commit_message(&docs, None), "docs: update 4 files under docs/");
        assert_eq!(commit_message(&docs, Some(&titled("Fix the invoicing API"))), "docs: fix the invoicing API");
        assert_eq!(commit_message(&[ns("A", "server/x.js")], Some(&titled("API returns 500"))), "feat: API returns 500");
        assert_eq!(commit_message(&[ns("M", "test/db.test.mjs")], None), "test: update test/db.test.mjs");
    }

    // ── What the diff says it is ──
    #[test]
    fn what_the_diff_says_it_is() {
        assert_eq!(commit_message(&[ns("M", "README.md"), ns("M", "docs/database.md")], None), "docs: update README.md, update docs/database.md");
        assert_eq!(commit_message(&[ns("M", "server/db.test.js")], None), "test: update server/db.test.js");
        assert_eq!(
            commit_message(&[ns("M", ".github/workflows/release.yml"), ns("M", "package.json")], None),
            "chore: update .github/workflows/release.yml, update package.json"
        );
        assert_eq!(commit_message(&[ns("A", "server/new.js"), ns("M", "server/db.js")], None), "feat: add server/new.js, update server/db.js");
        assert_eq!(commit_message(&[ns("M", "server/db.js")], None), "fix: update server/db.js");
        assert_eq!(commit_message(&[], None), "chore: save the work in progress");
        assert_eq!(commit_message(&[ns("A", "a.js"), ns("D", "b.js"), ns("R", "c.js")], None), "feat: add a.js, remove b.js, rename c.js");
        assert_eq!(commit_message(&[ns("T", "link.js")], None), "fix: update link.js");
        let twenty: Vec<NameStatus> = (0..20).map(|i| ns("M", &format!("server/part-{i}.js"))).collect();
        assert_eq!(commit_message(&twenty, None), "fix: update 20 files under server/");
        assert_eq!(
            commit_message(&[ns("M", "server/a.js"), ns("M", "web/b.js"), ns("M", "index.js"), ns("M", "other.js")], None),
            "fix: update 4 files"
        );
    }

    // ── The subject line ──
    #[test]
    fn the_subject_line() {
        let one = [ns("M", "server/db.js")];
        assert_eq!(commit_message(&one, Some(&titled("Tidy   up the parser.  "))), "fix: tidy up the parser");
        assert_eq!(commit_message(&one, Some(&titled(" ... "))), "fix: update server/db.js");
        assert_eq!(
            commit_message(&one, Some(&titled("Rewrite the invoicing exporter so every column lines up with the ledger again"))),
            "fix: rewrite the invoicing exporter so every column lines up with the"
        );
        assert_eq!(commit_message(&one, Some(&titled(&"a".repeat(80)))), format!("fix: {}", "a".repeat(67)));
        assert!(commit_message(&one, Some(&titled(&"a".repeat(80)))).len() <= 72);
    }

    // ── What git said ──
    #[test]
    fn what_git_said() {
        let err = |e: &str| Output { stderr: e.as_bytes().to_vec(), code: Some(128), ..Default::default() };
        assert_eq!(words(Some(&err("fatal: 'wt-K42' is already checked out\n")), "git x"), "fatal: 'wt-K42' is already checked out");
        let essay = (0..30).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
        let o = Output { stdout: essay.into_bytes(), code: Some(1), ..Default::default() };
        assert_eq!(words(Some(&o), "git x").split('\n').count(), 12, "only the tail of it");
        let killed = Output { error: Some("Command timed out: /usr/bin/git -C /a/b merge".into()), ..Default::default() };
        assert_eq!(words(Some(&killed), "git x"), "git took too long and was given up on.");
        assert_eq!(words(None, ""), "", "a failure with nothing to say at all says nothing");
    }
}

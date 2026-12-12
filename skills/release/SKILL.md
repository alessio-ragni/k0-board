---
name: release
description: The whole way out of a K0 Desk working tree — documentation and changelog, the tests, one commit, the merge into main, the push to GitHub, and, when it is a release, the tag vX.Y.Z whose arrival on GitHub makes the release workflow build K0 Desk.app on a macOS runner and publish it as a GitHub release, which every installed K0 Desk then finds and installs by itself. Use this skill whenever the user asks for the work to be shipped, in whatever words and whatever language — "commit and push", "ship it", "cut a release", "publish", "committa e pusha", "fai una release", "/release". It calls the changelog skill rather than repeating it. Do not use it to write a commit message on its own, to inspect what changed, or when the user only wants the changelog.
---

# Getting the work out

There is one road out of this repository: documentation, tests, one commit on `main`, a push to
`origin`, and — only when a release was asked for — a tag `vX.Y.Z` whose arrival on GitHub is
what publishes. The last step cannot be taken back: a release that reached the installed apps can
only be followed by another one.

## What this skill does not do

- **It does not write the changelog or the documentation.** That is the `changelog` skill. Invoke
  it and follow it; it also decides the version number when work lands on `main`.
- **It never creates a GitHub release by hand** (`gh release create`). The tag causes it.
- **It never installs the app on this machine.** Installing is what the app's own updater does
  once the release is out (or `scripts/mac-app.sh --install`, by hand, when the user asks).

## The stack it stands on

| What | Which |
|---|---|
| The version | `[workspace.package] version` in the root `Cargo.toml`, inherited by every crate |
| The tests | `cargo build -p k0-engine --bin fake-claude`, then `cargo test --workspace -- --include-ignored` |
| On every tag `v*` | `.github/workflows/release.yml` — checks the tag against the version, builds `K0 Desk.app` with `scripts/mac-app.sh --ad-hoc`, zips it, publishes the GitHub release with the zip |
| Where releases are looked for | the repository the code lives in; the app reads it from `K0_UPDATE_REPO` (default `alessio-ragni/k0-board`) |
| Watching the run | the `gh` CLI |

## Before anything

```bash
git rev-parse --git-dir; git rev-parse --git-common-dir   # differ → you are in a worktree
git branch --show-current
git status --porcelain
git log origin/main..HEAD --oneline
grep -m1 '^version' Cargo.toml
```

Releasing happens from `main`. A worktree is closed into its base branch first; a branch is
committed, then `git switch main && git merge --no-ff <branch>`. Stop and say so when HEAD is
detached, when a conflict is not obvious, or when there is nothing to do.

## The way out

1. **Documentation and changelog** — the `changelog` skill, to the letter. Landing on `main`, it
   closes the version too.
2. **The tests**, as above. Never `--no-verify`; a red run is information.
3. **The commit**: one line, Conventional Commits, lowercase prefix, saying what changed for the
   person using K0 Desk.
4. **The push**: `git push origin main`. Asked for by the user having asked to ship.
5. **Watch the run** (`gh run list --branch main --limit 2`, `gh run watch <id>`) and report the
   verdict, not the hope.

Stop here unless a release was asked for.

## The release

1. **The number** is the one the `changelog` skill closed; say it and why in one line. The tag and
   `Cargo.toml` must agree, or the workflow refuses the release.
2. **Tests again**, on the tree as it will be published.
3. **Commit** `chore: release x.y.z` if the close was not already committed, and **push `main`
   first**, so the released commit is on the branch.
4. **Tag it**: `git tag -a vx.y.z -m "K0 Desk x.y.z"`, then `git push origin vx.y.z`.
5. **Watch it**: `gh run list --workflow=release --limit 1`, `gh run watch <id> --exit-status`.
6. **Check it is out**: `gh release view vx.y.z` lists `K0-Desk-x.y.z-macos.zip`. Every installed
   K0 Desk finds it within the hour, downloads it, and says *Update ready — Restart*.

## When it goes wrong

| What you see | What it is |
|---|---|
| `the tag vX does not match the version Y` | the bump and the tag disagree: fix `Cargo.toml`, amend, move the tag |
| The release exists already | a re-pushed tag; the workflow replaces the zip on the same release |
| The apps never offer the update | the release went to another repository than `K0_UPDATE_REPO`, or it is a draft or a pre-release |
| `codesign --verify` fails in the run | the bundle was changed after signing; rebuild with `scripts/mac-app.sh --ad-hoc` |

## Reporting back

What the commit says and where it went; what CI decided; for a release, the version, why that
number, and whether the GitHub release carries the zip; anything skipped, and why.

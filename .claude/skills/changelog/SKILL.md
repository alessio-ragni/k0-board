---
name: changelog
description: Writes the CHANGELOG.md entry for the work just done on k0, in the voice of somebody telling a k0 user what they will notice, brings README.md and docs/ up to date in the same pass, and — when a release candidate is being prepared — decides the version number by itself and closes the entry into it. Use this skill whenever the user says they want to commit, merge or push, in whatever words and whatever language — "commit this", "push it", "committa", "pusha" — and as a step of /release-dev. Do not use it when the user is only asking what changed, when the change touches nothing but .claude/, or when it is a repair to the changelog itself.
---

# The changelog

`CHANGELOG.md`, at the root of the repository, is the only place a person who does not read code
finds out what happened to k0. It is not a list of commits and it is not for the person who
wrote them. Somebody who installed k0 last month opens it to answer one question: **what is
different for me now?** The app's updater shows the version it brings; this file says what that
version is.

This skill is not something the user invokes. It runs because they said they wanted to commit,
merge, push or release, and it runs *before* that, so the entry is part of the same commit as the
work.

## When it does not run

- The user is asking what changed, or reading a diff. Nothing is imminent.
- The change touches only `.claude/` — tooling for whoever works on k0, not k0.
- It is a repair to the changelog itself.
- The work is half finished. An entry describes something that is done.

## Where the version lives

One number, in one place: `[workspace.package] version` in the root `Cargo.toml`. Every crate
inherits it (`version.workspace = true`), the window shows it (it is read when the app is built),
and the embedded server reports it. Never write a version anywhere else.

## What to do, in this order

**1 · Look at the work, not at the commit messages.**

```
git status --porcelain
git diff --stat
git log <last tag>..HEAD --oneline --no-merges     # git describe --tags --abbrev=0
git branch --show-current
date +%F
```

Then read enough of the diff to answer the question at the top of this file. A commit message
says `fix: guard the path join`; that is not an answer.

**2 · Bring the documentation up to date first, in the same change.** `README.md` for anything a
user can see or anything that changed how the project is put together; `docs/contract.md` when the
server's routes or answers changed; `docs/mac.md` for the menu bar, notifications and Dictate. If
none of them needed touching, say so in one line when you report back.

**3 · Write the entry under `## [Unreleased]`.** Keep a Changelog sections, in this order where
more than one is used: **Added**, **Changed**, **Deprecated**, **Removed**, **Fixed**,
**Security**. If a bullet about the same thing is already there, make it better rather than adding
a second one.

**4 · Run the tests.**

```
cargo build -p k0-engine --bin fake-claude
cargo test --workspace -- --include-ignored
```

Never `--no-verify`, never a skipped test, never a weakened assertion to get a run green.

**5 · Close the version, when `/release-dev` asks for it** — never on an ordinary commit: until then
the entry stays under `[Unreleased]`. The number is decided here and now, without asking (but for the first number):

- it is counted from the last version that was **published** (the last tag `v*`), not from the last
  candidate, and the biggest thing in it decides:

  | Number | When | From 1.4.0 |
  |---|---|---|
  | the last | **no new feature**: fixes, something that was there and now works better or reads better, a key or a button for what could already be done, work nobody can see | 1.4.1 |
  | the middle | **at least one new feature**: something a person could not do with k0 before | 1.5.0 |
  | the first | **a very big new feature**, one that changes what k0 is. Rare: propose it and ask, never decide it alone | 2.0.0 |

  In doubt between the last and the middle, the last. The section a bullet is in does not decide: one under
  *Added* can be a small thing. Something removed, or that asks people to do something again, is not a
  feature by itself: say it plainly in the version's opening words;
- **one number for the whole candidate.** When `Cargo.toml` is already ahead of the last tag, this
  candidate has its number: what is under `[Unreleased]` joins that version's sections, its date
  becomes today's, and the number moves only if the new work asks for a bigger step;
- bump `[workspace.package] version` in `Cargo.toml` and let `Cargo.lock` follow
  (`cargo metadata --format-version 1 >/dev/null` is enough to rewrite it);
- turn `## [Unreleased]` into `## [x.y.z] — YYYY-MM-DD`, leave a fresh empty `## [Unreleased]`
  above it, and open the version with two or three sentences on what it is about;
- say the number and **the one bullet that decided it**, in one line: “1.5.0, for *Report a problem in one
  click*”. With no bullet to name, it is the last number.

The tag is not made here: making it is what publishes, and that is `/release-public`.

**6 · Show what you wrote.** Print the diff of `CHANGELOG.md`. Never push.

## How an entry reads

```markdown
- **A mode picked while a session sleeps is the one it wakes in.** It used to come back in the
  mode the conversation was left in, whatever the button said.
```

- **English, complete sentences**, the claim in bold, then earned.
- **Say what the reader will notice.** No file, function, module, crate or path names. No jargon
  in disguise: *endpoint*, *schema*, *refactor*, *crate*, *hook*, *migration* do not appear.
- **Never copy the commit message.**
- **Tried is not the same as written**: if it was checked on a real machine, say how; if not, say so.
- **What was removed or switched off is stated as plainly as what was added.**
- **No emoji, no superlatives, no selling.**
- **Past entries are never rewritten** once their version is published. A correction is a new entry that says what it corrects.
- **Work nobody can see** still leaves one short line that says so, and why it was worth doing.

## Reporting back

Three lines: what the entry says (and the version, if one was closed), which documents you
touched, and whether the tests passed.

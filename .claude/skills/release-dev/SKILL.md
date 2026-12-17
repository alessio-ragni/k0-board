---
name: release-dev
description: Prepares the next version of k0 and puts it on this Mac alone, to be tried — changelog, version number, the site's pages, the private data check, every test, a push of the release candidate branch, the built app waiting behind the "Update k0" button, the zip, and the site on localhost. Publishes nothing — main, the tags, the GitHub releases and k0-board.com stay as they are. Run by the user as /release-dev.
disable-model-invocation: true
---

# The next version, on this Mac only

Everything a release needs is made and tried here, and nobody else gets anything. At the end there
are five things: the changelog, the site on localhost, the built files, the candidate branch on
GitHub, and the **Update k0** button in the window. What goes out to people is `/release-public`.

**Never, here:** push `main`, make or push a tag, create a GitHub release, run `npm run
site:deploy`, press *Update k0* or restart the user's k0.

## The branches

- **`main` is what is public**: the last version people have. Work never lands on it.
- **`release-candidate/<date>` is where work lands**, and what this checkout stays on. One at a
  time, named after the day it was opened, kept until it is published however many times this
  command runs. The repository is public, so whoever opens the branch can read it: hence the
  check in step 4.

## The way

**1 · Where things stand.**

```bash
[ "$(git rev-parse --git-dir)" = "$(git rev-parse --git-common-dir)" ] || echo "in a worktree: stop"
git fetch origin
git status --short
git branch --show-current
git for-each-ref --format='%(refname:short)' refs/heads/release-candidate refs/remotes/origin/release-candidate
git tag --sort=-creatordate | head -1
git worktree list
```

Changed files that nobody committed belong to somebody's work: say which and ask. Untracked ones
(`.k0/`, `.firebase/`, `menubar/`) are left alone and never added. A worktree still open is a story
still going on: name it as not in this version, and go on.

**2 · On the candidate.** The open one is the `release-candidate/*` that `origin/main` does not
contain; with none, make `release-candidate/$(date +%F)` from here.

When the work is on `main` instead, move it. Each line only if the one before it held:

```bash
git merge-base --is-ancestor <candidate> main        # else merge it, never force it
git branch -f <candidate> main && git switch <candidate>
git merge-base --is-ancestor main <candidate> && git branch -f main origin/main
```

The last one puts `main` back to what is public. It is safe only because the candidate holds every
commit `main` had: check it, do not assume it.

**3 · Words.** The `changelog` skill, with its step 5: the version is closed here. Then the site:
for every bullet of the version, the page in `site/features/*.md` that speaks of it must be true of
the new k0 — and a feature with no page that people would look for gets one (`site/README.md` says
how). Then `npm run -s site`. Read them as somebody who has never seen k0.

**4 · Checks.** All of them, and a red one stops everything:

```bash
scripts/private-check.sh                       # keys, home folders, addresses, private names
npm run -s site:check
node scripts/mockup/check.mjs                  # the mockup is still k0, on every device
node scripts/mockup/walk.mjs                   # and every path of it works
cargo build -p k0-engine --bin fake-claude
cargo test --workspace -- --include-ignored    # as the release workflow runs them
```

What the private check finds in the tree is replaced with something made up. What it finds only in a
commit not pushed yet is in the history a push would carry: say it and ask. Never widen its
exceptions to get past it.

**5 · Tried in k0 Dev**, as `CLAUDE.md` says: `scripts/mac-app.sh --dev`, then look at what the
version brings, and at its number in Settings and in What's New. Sessions opened for the trial are
closed, and k0 Dev is quit.

**6 · Commit and push the candidate.** One line, Conventional Commits, for what is left to commit:
`chore: k0 x.y.z, release candidate`. Then `git push -u origin <candidate>` — that branch by name,
never a bare `git push`.

**7 · The built files, and the button.** After the commit, so what is built is what was pushed.

```bash
ps -axo command= | grep "/k0.app/Contents/MacOS/k0-desk" | grep -v grep   # k0 must be running
scripts/mac-app.sh --install
ditto -c -k --keepParent dist/k0.app dist/k0-x.y.z-macos.zip
```

With k0 running, the build is left in `~/.k0-desk/updates/local/` and within ten seconds the window
shows **Update k0**; the user presses it when it suits them, and every tab comes back. With k0
closed the script would replace the app at once: do not run it, say so, and wait.

Check the staged copy, not the hope: its version in `Info.plist`, `codesign --verify --deep
--strict`, and *k0 local signing* as its authority (signed ad hoc, Dictate loses its permissions).

**8 · The site on localhost.** <http://localhost:8080> is this folder, served by the globe of the
`k0` column. Down, start it from k0 (`POST /api/server` with `{"path": "<this folder>", "action":
"start"}` on `127.0.0.1:4319`), so that it outlives this session. Ask for each page that changed:
200, and the new words in it.

**9 · Nothing got out.** `git ls-remote origin main` has not moved, there is no tag `vx.y.z`, and
`gh release list` still has the old version as Latest.

## Reporting back

In the user's language, short: the number and why that one; what is new, in their words; the
addresses on localhost worth opening; where the built files are; that the button is there; what was
not tried. Last line: when it is right, `/release-public`.

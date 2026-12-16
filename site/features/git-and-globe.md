---
title: Is it saved? Is it up?
card: A mark on every repository says what is not committed or not pushed; a globe says whether the dev site is running.
summary: On the k0 board for Claude Code, a git mark shows what is uncommitted or unpushed in each repository, and a globe starts, stops and shows the dev server.
kicker: safe, and running
order: 160
updated: 2026-12-16
related: worktree, changelog, files
---

## The git mark

Next to every repository name, one symbol says whether the work is safe:

| Mark | Means |
|---|---|
| a **dot** | files are changed and nowhere yet |
| an **up arrow** | commits are made but not pushed |
| a faded **tick** | everything is saved |

In the lists at the right of the board the mark carries how many, too. Hover it to read it in full —
branch, files, commits. **Click it and [the files](/features/files/) open.**

The mark is the repository's, not a story's: sessions working in the same folder share its files.
What one session changed is in its own side panel, under [Files](/features/files/).

## The globe

Last on a column's heading, a small **globe** says whether that repository's dev server is
running. **Grey** is off, **green** is up, it **fades** while it is coming up, and **red** means
it was started and did not come up — hover it for the reason and the log.

When it is green the repository's name gets a green dashed underline and becomes a link to the
site, on the port it is really listening on.

## Why it matters

With several Claude Code sessions in several repositories, the two questions you keep asking are
*did that get committed* and *is the site running*. Both used to mean opening a terminal. Here they
are answered from across the board.

And a dev server started inside a session belongs to that session and dies with it. k0 starts the
server detached and owned by nobody: close every session, restart k0 itself, and the globe stays
green.

## How to use it

1. Nothing to set up. A repository gets a globe when its `package.json` has a `dev` script, or
   failing that a `serve` one.
2. **One click** on the globe switches the server on or off. **Two** restart it.
3. Click the repository name, once it is underlined, to open the site in your browser.
4. Click the git mark to see all the repository's files, the changed ones first.

## Small print

k0 **never runs `git fetch`**: it reads what your git already knows, which is exact for your own
pushes and blind to somebody else's until you fetch. It **never opens a socket to your server**
either — "up" means the process is alive and the operating system says it holds a port. A server
you started by hand in a terminal is recognised within a few seconds.

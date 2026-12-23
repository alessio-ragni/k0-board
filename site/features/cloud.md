---
title: Your board, on every machine
card: The board keeps a copy in k0 Cloud, to read from any browser — your code never goes with it.
summary: k0 Cloud keeps a copy of your Claude Code board: read it in a browser, on your phone too, signed in with GitHub or Google — while files, diffs and commits never leave your machine.
kicker: a copy, not a move
order: 140
since: 0.6.0
updated: 2026-12-21
related: backlog, statuses, views
---

## What it is

Your board lives on your machine and keeps working with no network at all. **k0 Cloud holds a
copy of it**, so it survives a lost laptop, reaches your other machines, and can be read from a
browser at `k0-board.com/app/` — on your phone too.

Every few seconds, while you are signed in and let in, k0 sends what changed and fetches what your other
machines changed. The same repository checked out on two machines is one column, because the
cloud names it by its `origin` remote, cleaned of any password.

## What goes up, and what never leaves

| Goes up | Stays on this machine |
|---|---|
| epics, stories, tasks | your files, diffs and commits |
| decisions, rounds, checklists | the folder a session works in |
| dependencies and the Log | which window it is in |
| the sessions a story has had, and their status | the commit a session started at |
| the name and git address of your repositories | their paths |

Sessions go up but do not come down: a session runs on the machine that opened it. The
cloud keeps its status so the web board can show it.

## Why a key needs the cloud

A key is one number for your whole account: `K150` is the same story in every repository and on
every machine. Two machines can only agree on what comes next in one place, so the number comes
from the cloud the moment you create a story.

When the cloud does not answer within two and a half seconds, the story is made anyway with a
**provisional key**, `K~3`. It works everywhere a key does, and as soon as the cloud is back it is
given its real number, oldest first.

## How to use it

1. The first time, k0 asks you to sign in with **GitHub** or **Google**, in the browser. On a computer where you
   were signed in already it asks nothing.
2. k0 is in early access: until your account is open k0 waits on its first page, and goes on by itself as
   soon as it is. A board made before signing in goes up then: its stories may get new K numbers, and a copy
   of the board as it was is kept on your computer.
3. Open `k0-board.com/app/` anywhere and sign in with **GitHub** or **Google** to read the board.
   There is no password of k0's own. It is read-only: the board is edited from k0 on your
   computer.

## Leaving a story from outside

A program of yours can put a story on the board even while your computer is off: an assistant that
takes your notes, a form, a script. Make it a key at `k0-board.com/app/keys.html`, and it sends the
story to k0 Cloud and is told its K number at once. When k0 runs, the story is in **Backlog**, in the
repository it was meant for, and its Log says which key left it.

A key only leaves stories: it cannot read your board or start a session, and you can revoke it at any
time. [How to send one](https://github.com/alessio-ragni/k0-releases/blob/main/docs/cloud-api.md).

## Your clients' requests, from your own programs

k0 sends no email and no message for you. Instead, each project has its own keys and webhooks, in
*API & webhooks* at `k0-board.com/app/projects.html`. With a key, a program of yours opens a client's
request, reads it, comments, attaches files, corrects it and says that it is validated or closed. A
webhook tells an address of yours, with a signature to check, when a request arrives, moves or gets a
comment. From there the email, the chat message or the report is yours to write.

A key reaches the requests of one project and never your stories.
[Every call, with a program to start from](https://github.com/alessio-ragni/k0-releases/blob/main/docs/tickets-api.md).

## Small print

k0 is not used without an account, but it does not need the network: once you are in, the board and the sessions
work with no connection, and what changed goes up when it is back.

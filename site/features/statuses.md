---
title: Seven colours, one glance
card: Every session is a sticky note, and its colour says whose move it is — yours or Claude's.
summary: Every Claude Code session on the k0 board is a sticky note whose colour is its status — red when it asks you something, amber when a plan waits for your yes, blue while it works, green when it is done.
kicker: how it works
home: yes
order: 10
since: 0.1.0
updated: 2026-12-15
related: views, terminal, modes
---

## A note is its status

Each Claude Code session you start from k0 is a sticky note on the board, one column per
repository. There is nothing to read on it to know where it stands: **the note is the colour of
its status**, and the colour changes by itself while the session runs.

| Colour | Status | What it means |
|---|---|---|
| grey | **Backlog** | just an idea — the session has not been started |
| red | **Needs answer** | it is asking you something |
| amber | **Needs approval** | it has finished a plan and waits for your yes |
| yellow | **Your turn** | the session is idle, waiting for you to say something |
| blue | **Working** | it is working |
| light blue | **Planning** | it is working inside a plan |
| green | **Done** | you closed it |

The first four are your move; the two blues are Claude's.

## Why colours and not a row of tabs

With ten sessions open the question is never *what is each one doing* — it is **which one needs
me now**. A red note answers that from across the room. A question asked twenty minutes ago no
longer sits unseen behind three other windows.

## How to use it

- [Download k0](/#download) and open it: ⌘0 is always the board.
- Press **+** next to a repository, give the story a title, and **Quick Start**: a Claude Code
  session opens in a tab of the same window, and its note appears.
- Work as you always do. When a note turns red or amber, double-click it and you are in that
  session.

The tabs of the sessions wear the same family of colours, the ones waiting for you first. The
colours light the menu bar icon too, which always shows the most urgent one, and the web
board k0 Cloud keeps for your phone.

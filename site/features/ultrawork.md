---
title: A conductor for the whole epic
card: /k0-ultrawork opens a Claude Code session for every story of an epic, drives each from plan to merge, and tells you which one needs you.
summary: /k0-ultrawork turns one Claude Code session into a conductor: a session per story, driven from plan to merged work in order, tested and counter-checked.
kicker: one session conducts
order: 135
since: 0.13.0
updated: 2026-12-18
related: worktree, arrows, backlog
---

## An epic is several sessions, and somebody has to keep the thread

An epic of eight stories is eight Claude Code sessions, each asking you things at its own moment.
Knowing which one is waiting, which is ready to merge and which can start now is work in itself —
the kind that gets lost between tabs.

`/k0-ultrawork` on an epic makes one session the **conductor**. It does not plan and it does not
write code. It opens an ordinary session for every story, its note going live and
moving through the columns on its own — and drives each one through its plan and its work, in the
order the [arrows](/features/arrows/) between the stories allow.

## You see it, and you can step in anywhere

The conductor puts a note of its own on the board, marked **Conductor**, with an arrow to every
story it drives. Every session stays yours: type into any of them whenever you like. While one
session asks you about its plan you can be answering another. Ask the conductor *where are we?* and
it answers with a line per story; when a session needs you — a question, a plan to approve — it
tells you which one by name, and notifies you if you have stepped away.

It merges the stories **one at a time**, so two sessions never land on your branch together. Each
session finishes in its own [worktree](/features/worktree/) and says it is ready; the conductor
merges it, runs the tests on your branch, has the change read by an agent that wrote none of it,
sends repairs back to the session that knows the code, and checks the story against every
decision. The story goes to Review, and whatever was waiting on it starts.

## One tab, and the sessions under it

The sessions the conductor drives do not fill the strip of tabs. Only the conductor has a tab; under
its bar a row shows it and every session it drives, each with the dot of its state. A click brings one
in front in the same tab, the conductor brings you back, and ✓ closes a story as its own **Done**
does. Behind, the conductor's tab takes the colour of whichever session needs you most, so a question
in one of them is never lost. The same holds for any story that waits on others by an
[arrow](/features/arrows/), and for a story handed over to another repository: the one that waits
keeps the tab. Found with [⌘K](/features/quick-find/), a driven session opens in its conductor's tab,
and after a restart everything is back where it was. On the phone and the tablet the sessions stay
one by one: the screen is small, and one at a time is right there.

## How to use it

1. Open the epic — find it with [⌘K](/features/quick-find/), or click the number of epics at the top of its
   column — and press **Ultrawork**. Or type `/k0-ultrawork K7` in a new session.
2. Answer once: **how much rope** (*interactive*, *checkpoint* or *autonomous*), **how hard** (two,
   three or five sessions at once) and **when the plans are made** (*as they come*, or *all first*
   so every question is asked in one sitting).
3. Answer the sessions it sends you to. Ask it *where are we?* whenever you like.
4. Press **Done** on the stories in Review when you are happy with them.

## Small print

It never pushes and never presses Done, and it stops when its repair attempts are spent, saying
what is still broken. Everything it does is written in its note's Log, so a conductor whose
session you closed is started again on the same epic and carries on where it was. In
*autonomous* the sessions start with every permission skipped.

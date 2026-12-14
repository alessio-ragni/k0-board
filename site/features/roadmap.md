---
title: Roadmap, the whole road at once
card: Every open epic of a repository in order, its stories as bricks, what was left out and why — and, in a session, where its story sits.
summary: The k0 Roadmap shows a repository's open epics in order, their stories as bricks filling as they close, the arrows between them, and everything deliberately left out with its reason.
kicker: where it all goes
order: 22
updated: 2026-12-13
related: views, backlog, arrows
---

## A board says what is happening; it does not say where it is going

Kanban tells you which session needs you now, and List lets you plan one epic at a time. Neither
answers the question you ask before a long stretch of work, or when you come back to it after a
week: *what is the whole road, how far along it are we, and what did we decide to leave out?* That
is what **Roadmap**, the third view next to Kanban and List, is for. It shows one repository.

## What you see

- **A strip of stages** across the top: every open epic of the repository, in the order the epics
  are in, one segment each. A segment is as long as the epic has stories, and it fills as they
  close — so a long epic looks long, and a nearly finished one looks nearly full.
- **A band per epic** below it, in the same order: its stories as **bricks**, each coloured by its
  state, next to the epic's *why*, the things it deliberately does **not** do, and its three
  **themes** — costs, alarms and monitoring, privacy and personal data. A theme nobody has gone
  through yet says **missing**, so a gap is visible before it becomes a bill or an outage.
- **The arrows** come alive on demand: put the pointer on a brick, or select it, and the arrows to
  what it waits on and to what waits on it light up — across epics, so a story that holds up half
  the road shows it.
- **An Out band** at the bottom: every story and epic that was **postponed** or **discarded**, each
  with the reason it was given. Nothing put aside disappears without a trace.

Click a brick and the story opens in the panel beside, with its rounds, decisions, plan and log;
from there you reach its session. The Roadmap itself is read-only: you look and you open, and you
change things where you always did.

## Where a story sits, from inside its session

The panel beside a session is now one **Context** panel with two tabs. **Files** is the one you
know. **Where it sits** puts the story in its road: its epic and how far that has got, the stories
that come before it and after it by their arrows, and what the epic decided not to do — every one
of them clickable — and an **Open roadmap** button for the whole picture.

## How the road gets drawn

- `/k0-epic` and `/k0-discuss` write down what is **left out** as decisions of their own, one per
  thing, each with its why. Something wanted later becomes a story of its own, **Postponed**, and
  the decision points at it.
- Before an epic's discussion closes, Claude goes through the three themes one at a time — who
  pays and how much a month, how a breakage is noticed and who is told, what is kept about people
  and for how long — and each ends as a decision, or as *not relevant* with the reason.
- A sequence of epics gets its order when it is written, and the strip follows it.

## Small print

- **Postponed** and **Discarded** are two new states for stories and epics, and neither can be set
  without a reason. What is put aside is skipped by `/k0-next` and by
  [Ultrawork](/features/ultrawork/), and does not count in an epic's progress.
- `/k0-verify` checks a decision of what was left out in the one sense it can — that the thing was
  indeed not built — and a theme like any rule, when it says something that can be checked.
- **There are no dates and no estimates anywhere.** A model asked how long something takes says
  weeks, and the work takes hours: a number like that would be the least true thing on the page.
- The Roadmap comes with the [backlog](/features/backlog/): with `"backlog": false` in
  `~/.k0/config.json` it leaves the bar with Kanban and List.

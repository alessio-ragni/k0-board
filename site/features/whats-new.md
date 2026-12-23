---
title: What changed, after an update
card: k0 updates itself when you say so, and a page says what changed since the version you had.
summary: k0 finds its own updates and installs them when you say so; a What's New page then says what changed since the version you had, in plain text.
kicker: after an update
order: 80
since: 0.5.0
updated: 2026-12-21
related: changelog, usage
---

## The version you run, and the one you learned

An update arrives, everything looks the same, and whatever changed is in a file called
`CHANGELOG.md` that nobody opens. So the version you are running drifts away from the one you
learned, and the new thing sits there unused because you never found out it was there. The What's
New page closes that gap.

## How an update arrives

k0 looks for a newer release when it starts and every hour after, downloads it, checks it, and puts
**Update k0** at the end of the tab bar, with the version it brings: *Update k0 (1.2.3)*. Nothing happens until you press it. With no session at work
it updates at once; with some, it asks: **Wait** until they finish, or **Update now**. Either way k0
comes back with every tab that was open, each on its conversation, and the version before is kept
aside.

It is the same on Windows: what is checked there is that the download is the very file that was published.
If a new version cannot be put in place, the one you had opens again and says so.

## How it shows up

A small **mark appears next to `k0`** in the board's top bar when k0 moved on while you were not
looking, or when there is a version newer than this one. Hover it and it says which.

**It never opens the page by itself.** It sits next to the name and waits, and it goes out when you
have opened the page.

## What the page says

It names the two versions it stands between — *From 1.0.0 to 1.1.0* — and shows the latest one, as
plain text you can read. The earlier ones are behind a button underneath.

Where **Explain the differences** is offered, your own Claude Code reads the changelog entries in
between and says in a few lines what is different for you.

## How to use it

- When the mark appears next to `k0`, hover it to see why, and click it to read.
- Any other time, **k0 → About k0** opens the same page.
- To look for an update now, **k0 → Check for Updates…**, or the first section of Settings.

## Small print

**Explain the differences** is the same machinery as [the ChangeLog](/features/changelog/): nothing
is stored, and there is no model of k0's own and no key of its own. It needs the `k0-whatsnew` skill
that sits beside k0's code, which the downloaded app does not find today: there the page is the
changelog alone.

The releases come from [k0's downloads](https://github.com/alessio-ragni/k0-releases/releases) on GitHub.

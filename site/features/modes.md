---
title: Four modes, from asleep to across the room
card: Sleep, Away, Nerd, Driving: one click says how awake the machine stays while Claude Code works.
summary: Four modes set how awake the Mac stays while Claude Code sessions work, and Driving makes the board big enough to read from across the room.
kicker: where you are
home: yes
order: 30
since: 0.1.0
updated: 2026-12-15
related: idle-close, always-on, statuses
---

## A scale, not four switches

How awake the machine has to stay while sessions are working. Each step includes the one before
it, and exactly **one** is always lit: you leave a mode by picking another. The icons describe
**where you are** — asleep, away, at the desk, watching from across the room.

| Mode | The machine | The screen | The board |
|---|---|---|---|
| **Sleep** | sleeps as usual | goes off | normal |
| **Away** | does not sleep | may sleep and lock | normal |
| **Nerd** | does not sleep | stays on | normal |
| **Driving** | does not sleep | stays on | large |

## Sleep

Nothing k0 does keeps the machine up. For when nothing needs to run.

## Away

The palm tree: *I am not here, but it keeps going.* A `caffeinate` left running only stops sleep
from inactivity; closing the lid is a forced sleep that goes straight past it. On macOS the only
thing that stops that one is a system flag that takes root, and the Mac app does not ask for that
permission yet. Where an earlier k0 was given it, the modes hold with the lid closed too; anywhere
else they work with the lid open only, and the lit button wears an **amber ring** to say so.

## Nerd

The machine stays awake and the screen stays on. *I am sitting here programming.*

## Driving

Nerd for the machine; the difference is size. The board's text goes to 22 pixels, and the notes
grow with it. The columns reorder by urgency, **reddest to the left**, because on a screen you
glance at only two or three are visible. The sessions keep their own size: ⌘+ and ⌘− change that.

## How to use it

- Click one of the four buttons at the end of the board's bar, or tick it in the menu of the icon in
  the menu bar.
- That is all. The mode is remembered and reapplied when k0 starts.

## Why the machine does not stay awake forever

A sleep block is system state: if k0 vanished while it was on, the machine would never sleep
again. So the block dies with k0, is released when you quit, and is put right at the next start
after a bad crash. Below **15% on battery** k0 lets go of the lid: a machine forbidden to sleep does
not just drain, it dies outright.

---
title: Dictation that stays on your Mac
card: Hold Control, speak, let go — the text lands where the cursor is. Offline, in place of Wispr Flow.
summary: Offline dictation on macOS 26 in place of Wispr Flow — hold Control, talk to Claude Code, let go. Nothing you say leaves the Mac.
kicker: hold control, speak
home: yes
order: 90
since: 0.8.0
updated: 2026-12-15
related: terminal, always-on, statuses
---

## Hold Control, speak, let go

k0 has a dictation of its own, offline, to replace Wispr Flow. Hold Control, say a phrase, let go,
and the text is pasted wherever the cursor is — the box of a Claude Code session, a browser, a
note. It comes inside the k0 app, and needs macOS 26.

## Why it matters

Talking to Claude Code is quicker than typing to it, and most dictation does it by sending your
voice to somebody else's server. This one does not. **Nothing you say leaves the Mac**: the
recording of a phrase is deleted once transcribed, and the last ten texts live in
`~/.k0/dictate/history.json` — never in the board's database, which is synced to k0 Cloud.

Nobody chooses a language either. Whisper hears which one you speak; Apple's engine listens in
Italian and English at once and keeps the surer of the two.

## Two engines

| Engine | What it needs |
|---|---|
| Apple | nothing — macOS fetches its models by itself |
| Whisper | `brew install whisper-cpp`, and the model `ggml-large-v3-turbo.bin`, about 1.6 GB, in `~/.k0/dictate/models/` |

macOS asks once for the **Microphone** and for **Accessibility** — the second is what lets k0
Dictate notice Control being held.

## How to use it

- It is off until you ask for it, and there is no switch in the window yet: in `~/.k0/config.json`
  set `"dictation": true` and `"dictationEngine"` to `"apple"` or `"whisper"`.
- **Quit Wispr Flow** — with both running, both paste.
- Quit k0 and open it again. k0 Dictate starts then, and at every login.
- Hold **Control** on its own for a phrase. **Control+Space**, or Control tapped twice, is
  hands-free; Control again finishes and pastes.

Control with any other key — Control+C, Control+A — is a shortcut, and nothing happens. **Escape**
drops the phrase.

## The pill

A small pill at the bottom of the screen says where things stand, coloured so it is never taken for
Wispr Flow's: **light blue** while it waits and listens, the bars moving with your voice; **orange**
while the words are worked out; **red** for a second only when a phrase could not be heard or could
not be pasted.

Right-click it for the last ten phrases, **Paste last transcript** for a paste that went nowhere, the
microphone, and **Reset dictation**. The text arrives all at once when you finish, through the
clipboard, and whatever was on the clipboard is put back a moment later.

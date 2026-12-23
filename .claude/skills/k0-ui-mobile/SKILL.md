---
name: k0-ui-mobile
description: The rules of k0 away from the Mac — the phone, the tablet, the web and the car — and how they stay the same k0. Read it BEFORE drawing or building any screen of k0 Mobile or k0 Car (docs/mockup, mobile/), and when a change to k0's window has to reach them. Triggers — "k0 Mobile", "phone", "tablet", "web app", "CarPlay", "k0 Car", "microphone", "voice", "telefono", "in auto".
---

# k0 away from the Mac

The model is the mockup, `docs/mockup`: what it shows is what gets built, the same layout, the same
names, the same colours. Where this page and the mockup disagree, one of the two is out of date:
ask. The window on the Mac has its own rules in `k0-ui-window`.

## What it is for

Unblocking the sessions that wait, and answering them, while away from the Mac. Nothing else. No
Claude runs there: it connects to k0 on the Mac.

## It is the same k0

- **The first tab is `k0`**, written, never an icon: the tab that holds everything, as on the Mac.
  On the phone it is followed by the sessions, with their keys alone. With the list in sight on the
  left (tablet, wide window) there is no strip.
- **States, colours and their order** are the Mac's: a strong red for one that
  stopped halfway (with Resume over the box), red a question, orange a plan or a permission,
  yellow your turn, blue at work, white asleep. So are Mode, Next and its list, Stop, the cards and
  their words.
- **A button is always filled**: black for what goes on, grey for the rest. White with an outline is
  only for what is picked or written in. One black button at a time in a card.
- **A correction to one device holds for all of them.**
- Phone, tablet and web are **one interface**, narrow or wide. Never a fourth drawing.

## The phone, the tablet, the web

- The first screen is **who waits**, each with one line on what it wants. That line is not on the
  Mac's board, on purpose.
- **Your face or your finger** opens the app, and again after five minutes it was not touched. *Keep
  the screen on* stops both, for as long as the app is in sight. Never in a browser.
- **Wherever one can write, one can speak.** With the box empty the big button is the microphone;
  with text in it, Send. What is said is written down by the Mac, not by the phone: the
  words come when one has finished, never while speaking, and there is always a way to write instead.
  They land in the box and are read before they go. **What is said is never lost**: it is kept on
  the device until the Mac has written it down, and lands in its box later when the Mac was away.
- **One box, `_writing` in `talk.dart`**, for the message and for one's own words on a card: the lists under `/` and `@`
  open in both. In an answer no setting is offered.
- The three answers to a plan, and Answer, stay over the box, within reach of the thumb. What a
  finger presses is at least 44 points high.
- Verify and Done are in the list beside Next on the phone, in the bar where there is room.
- No side panel, no files, no notifications, no photos in the first version.
- When the Mac does not answer, say so, show how things stood, and let nothing be sent.

## The car

- **One version, pressed or spoken.** The first screen has New story, To approve, To answer and
  Finished (your turn and in review, never the closed ones), with Talk in the left corner and
  Continuous in the right one. Nobody at work is shown. **Never a screen with nothing to press.**
- **k0 says nothing until something is pressed**, unless Continuous is on.
- **Continuous** is for a whole drive. k0 speaks by itself, only for who is blocked: a plan, a
  permission, a question, one that stopped halfway. The longest wait comes first. It never
  interrupts: the session in hand is finished before the next. With nobody left it is quiet, the
  microphone off and the music back, until somebody stops. No warning sounds, ever.
- k0 always begins with which session it is and in which repository, then what it wants. It does not
  read the conversation out.
- The choices of a question are read by number, with "or tell me something else" at the end. Show
  choices opens them to be pressed, and k0 is silent while they are up.
- A new story is guided: what, in which repository, of what type, then read back for a yes.
- **Flat and solid**: full colours, no gradients, nothing raised. New story is grey; colour is for
  the groups, which are the states' own. While k0 speaks or listens there is a moving sound wave and
  nothing around it, so that it is never taken for a button. Light and dark follow the car.
- **It is a conversation.** What is not a number, a yes, a no, a "later" or a "stop" goes to a small
  Claude kept warm on the Mac, which answers in a sentence or two or says what it thinks is wanted.
  It only proposes: the core does it, and asks for the yes itself.
- **It can be interrupted at any moment**, by speaking over it or touching the wave. *Stop* and *Home*,
  said or pressed, turn Continuous off for good.
- **Italian or English, with no setting**: the language last spoken to it, and before that the session's.
- **It has to flow.** Numbers, "go", yes, no and stop are understood in code, and the summary is ready
  before it is asked for. While k0 thinks the wave is low and grey.
- **A plan, a permission or the closing of a story needs a clear yes to that very question.**
  Anything else is a no. This is decided in code, never by a model. If the question changes in the
  meantime, the yes no longer counts.
- Answers and "go" are sent at once, and k0 repeats what it sent.
- Apple's own rules: the voice screen is up while k0 speaks or listens, with a title, two buttons at
  most and the corners; a grid is round buttons in rows of four, eight at most; a list scrolls and
  has twelve lines; three screens deep; never the text of an answer; never "pick up your phone"; the
  audio is held only while it is used (`docs/mobile/carplay-request.md`).

## The driving mode

The car's screens on the phone and the tablet, under *Drive* on the first screen: for whoever has no
CarPlay, and to try the car at a desk. Upright the four groups are two by two and a cross leaves it;
the screen stays on. Not in a browser. What changes in the car changes here, because it is one thing.

## Where the car is built

The logic is `mobile/core/src/car.rs` (and `ear.rs`, where a phrase begins and ends) with its tests.
CarPlay is drawn by `mobile/app/ios/Runner/CarScene.swift`, the driving mode by
`mobile/app/lib/drive.dart`. Whoever speaks, listens and carries is one for both on an iPhone
(`CarDriver.swift`, `CarVoice.swift`) and `Here` in `drive.dart` on Android. The Claude one talks with is
`server/src/mobile/drive.rs`. A change to what the car does is made in the core, tried there and with
`scripts/mobile-trial/run.sh drive`, and drawn in the mockup.

## Checklist

- [ ] Is it in the mockup first, on every device, or with the reason why not?
- [ ] Is the rule in code in one place — `mobile/core` for what a session is, `mobile/app/lib` for how it
      is drawn — and never written a second time for one device?
- [ ] Does `scripts/mobile-trial/run.sh walk <device>` pass, on a phone and on a tablet?
- [ ] Do `node scripts/mockup/check.mjs` and `node scripts/mockup/walk.mjs` pass?
- [ ] Would somebody who knows k0 on the Mac find it without being told?

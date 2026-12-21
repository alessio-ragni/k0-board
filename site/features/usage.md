---
title: Where your week went
card: What your sessions consumed, by day, model, effort and repository — and how the week's allowance is going, day by day.
summary: See what your Claude Code sessions consumed — by day, model, effort and repository — and how much of the week's allowance is left, read from your own disk.
kicker: where did the week go
order: 100
since: 0.5.0
updated: 2026-12-17
related: changelog, idle-close, modes
---

## The question Claude Code leaves you to guess at

You switch between models, between efforts, between one agent and a whole workflow — and the only
thing you ever see is a limit arriving. The icon with three bars in k0's top bar opens a page that
answers **where did the week go?**, over the last 7, 30 or 90 days.

## What it shows

- **Four numbers**: the price at API rates, the tokens, the sessions, and how long Claude was at
  work. With a subscription you do not pay that price — it is the one scale on which two models can
  be put side by side.
- The same span **by day**, **by model and effort** (fast mode is a row of its own) and **by
  repository**.
- **The sessions that cost most**, the dearest first, each with its story's key when it has one.

## How the week is going

How full your limits are is not on that page: it is beside the work. Open the side panel of any
session with **⌘F** and **Context** says what is left of the week, with a square for each of its
seven days — green for one well within its share, yellow for one close to it, red for one past it —
and the moment it starts again. The share is worked out every morning from what is left: *Today 0 of
13%*. Count it **with the weekend** or **without it**, a click each. Above it, how full this conversation is, in
tokens, measured on the size at which Claude summarises it. *Compacts at 1M*, under the bar, says that
size, and a click changes it.

## What k0 itself uses

k0 adds a little of its own to what Claude reads: the names of its skills, the story it works on, the
lines it writes on the board. The page says how much, as a share of everything Claude used, with a bar
for each of the last fourteen days, a line at the 1% k0 wants to stay under, and what weighs most first.
It is measured on your own transcripts, so the number is yours; where a figure is worked out from the
length of a text rather than written down by Claude Code, the page says so.

## Why it costs nothing to find out

No model is asked and nothing goes over the network. Claude Code already writes every reply's token
counts, model and effort into the transcripts on your disk, and k0 reads them as they grow — the
history first, a few megabytes at a time so the board never stalls, and after that once a minute.

## How to use it

- Click the three bars in the top bar, and pick the span.
- For the week, ⌘F in a session. There is nothing to set up: k0 writes down each reading Claude
  Code gives, in `~/.k0/usage/limits.jsonl`.

## Small print

Days of the week with no reading are estimated from what Claude did in them, drawn paler and marked
`≈`. The prices are Anthropic's published API rates; tokens of a model k0 has no price for are
counted, left out of the total, and said so — never shown as free.

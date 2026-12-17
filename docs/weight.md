# What k0 itself weighs

Somebody who uses Claude Code and starts using k0 asks one thing: does it eat into my week? This is
how k0 answers, and what it found the first time.

## What is counted

Read off the transcripts Claude Code keeps, over the last seven days, by
`server/src/services/weight.rs`. Every token weighs what it costs: one read from the cache a tenth of
a fresh one, one written five times as much, a smaller model less. Three things are k0's own:

| | |
|---|---|
| **Always there** | the names and descriptions of the `k0-*` skills and the closing rule, read again with every answer |
| **Opened** | the text of a `k0-*` skill once it runs, what is written to the board and what it answers, read again until the conversation is summarised |
| **Rounds** | an answer whose only doing was to talk to the board, counted whole |

Nothing is counted twice. Work on k0's own repository is left out: that is making k0, not using it.

## What it does not say

- **Nothing about what k0 saves.** Work not done twice, a decision not explained again: neither leaves
  a line in a transcript. "k0 lowers what you use" is not something this can show, and k0 does not say it.
- The steps k0 is asked for, such as `/k0-verify`, do work of their own (reading the code, running the
  tests). Only their talk with the board is here.
- It is an estimate: 3.7 characters to a token, and the closing rule is counted on every conversation.

## The first time: 17 December 2026

On one person's week, all day in k0, with several sessions open:

| | Share of the week |
|---|---|
| Always there | 0.6% |
| Opened | 1.0% |
| Rounds | 3.0% |
| **k0 itself** | **4.6%** |

So 100 with Claude Code alone were about 105 with k0. The target is 1%.

Of the rounds, reading a story was 0.7, closing one 0.4 (always two calls), the Log 0.3, worktrees 0.2,
arrows 0.1; the rest is many small ones.

## What was done about it

- The skills' descriptions went from about 12,600 characters to 4,700.
- `GET /api/backlog/brief` gives a story in one call, less than half the size of the two it replaces.
- `/k0-done` closes in one call when nothing stands in the way.
- The skills write to the Log along with the next piece of work, and not in a round of its own.

How much that takes off shows only after some days of use; worked out on the same week, it should leave
between 3 and 3.5%. The rest is in the rounds, and goes only by having k0 do by itself what Claude is now
asked to do.

## Measuring it

- The **Usage** page, once a day.
- At once: `cargo run --release -p k0-server --example weight`. It only reads.

## Pictures of a UAT

A picture cut to 700 × 450 is about 400 tokens if Claude opens it, and nothing if it does not. What a
UAT costs is its rounds, each one reading the whole conversation again: `app/examples/trial.rs` does
all the steps in one.

# What k0 itself weighs

Somebody who uses Claude Code and starts using k0 asks one thing: does it eat into my week? This is
how k0 answers, what it found the first time, and what it did about it.

## What is counted

Read off the transcripts Claude Code keeps, day by day, by `server/src/services/weight.rs`; the headline
is the last seven days. Every token weighs what it costs: one read from the cache a tenth of
a fresh one, one written five times as much, a smaller model less. Three things are k0's own:

| | |
|---|---|
| **Always there** | the names and descriptions of the `k0-*` skills and the closing rule, read again with every answer |
| **Opened** | the text of a `k0-*` skill once it runs, what is written to the board and what it answers, read again until the conversation is summarised |
| **Rounds** | an answer whose only doing was to talk to the board, counted whole, by what it was for: opening a skill, reading, writing decisions and plans, the Log, the worktree, closing |
| **The small model** | what the model that writes the Log says it used (`~/.k0/weight-log.jsonl`), in the same line as the rounds for the Log |

Nothing is counted twice. Work on k0's own repository is left out: that is making k0, not using it.

## What it does not say

- **Nothing about what k0 saves.** Work not done twice, a decision not explained again: neither leaves
  a line in a transcript. "k0 lowers what you use" is not something this can show, and k0 does not say it.
- The steps k0 is asked for, such as `/k0-verify`, do work of their own (reading the code, running the
  tests). Only their talk with the board is here.
- Rounds and the small model are what Claude Code wrote down, token by token. *Always there* and *opened* are
  worked out: the length of the text is known and its tokens are not. How many characters make a token is
  taken from the same conversations, where only k0 had added to them (2.5 until they have said it twenty
  times), and the closing rule is counted on every conversation.
- The What's New and ChangeLog summaries, written when somebody presses the button, are not in it.

## The days

Transcripts are thrown away after about a month, so each day is kept, with the version of k0 that was
running, in `~/.k0/weight-days.json`. k0 looks once an hour at today and yesterday, and at the last thirty
days the first time.

## The first time: 17 December 2026

On one person's week, all day in k0, with several sessions open:

| | Share of the week |
|---|---|
| Always there | 0.6% |
| Opened | 1.0% |
| Rounds | 3.0% |
| **k0 itself** | **4.6%** |

So 100 with Claude Code alone were about 105 with k0. The target is 1%.

That first count took 3.7 characters to a token. Counted by Claude, a skill has 2.8 and an answer of the board
2.2, so it was too kind: the same days, counted again as they are now, come to **5.4%** (always there 0.9,
opened 1.3, rounds 3.2). This is the figure to compare the next ones with.

Of the rounds, reading a story was 0.7, closing one 0.4 (always two calls), the Log 0.3, worktrees 0.2,
arrows 0.1; the rest is many small ones.

## What was done about it

- The skills' descriptions went from about 14,500 characters to 4,700.
- `GET /api/backlog/brief` gives a story in one call, less than half the size of the two it replaces.
- `/k0-done` closes in one call when nothing stands in the way.
- The skills write to the Log along with the next piece of work, and not in a round of its own.

How much that takes off shows only after some days of use; worked out on the same week, it should leave
between 3 and 3.5%. The rest is in the rounds, and goes only by having k0 do by itself what Claude is now
asked to do.

Then (K1786):

- **A skill opens with the story in it.** Claude Code runs a command while it opens a skill and puts the
  answer in its text: no round. The command has to be plain, or Claude Code stops to ask about it and the skill does not
  open: no `$$`, no `${K0_PORT:-…}`. So the session is in the address
  (`POST /api/backlog/brief/<session>`), what the person wrote goes in on standard input, and the skill
  says in `allowed-tools` that this one command is allowed. It ends well even with k0 off; the skill then asks as it used to.
- **`/k0-done` closes while it opens**, the same way (`POST /api/backlog/finish/<session>`).
- **The Log is written by the smallest model**, outside the conversation (`services/logbook.rs`): about a
  thousand tokens a step in a first trial, where a round reads the whole conversation again, 268,000 tokens in the middle case.
- The worktree is asked for beside the list of steps, and not in a round of its own.

In a trial with a real Claude, a story with two steps went from `/k0-work` to the merge with no round made
only for k0, and `/k0-done` was one answer. Worked out on the week above, this should leave between 3 and
3.5%, not 1%. What stays, the heaviest first: the text of the skills and the answers, the rounds that write
decisions, plans and checks (0.9), closing. Closing goes through Claude by choice, and costs most when the
conversation has been still for over an hour: all of it is written to the cache again, and two such
closings were 38% of what closing cost in that week.

**To be measured**, seven days after the update that brings it:

| | Share of the week |
|---|---|
| 17 December 2026, before | 5.4% |
| seven days after | |

## Measuring it

- The **Usage** page, every hour.
- At once: `cargo run --release -p k0-server --example weight`. It only reads.

## Pictures of a UAT

A picture cut to 700 × 450 is about 400 tokens if Claude opens it, and nothing if it does not. What a
UAT costs is its rounds, each one reading the whole conversation again: `app/examples/trial.rs` does
all the steps in one.

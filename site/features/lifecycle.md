---
title: How a story lives
card: Discuss, plan, work, verify, done: five steps, and what each one leaves written down so the next can be held to it.
summary: The development loop k0 gives Claude Code — discuss, plan, work, verify, Done — and what each step writes down so the next one can be checked.
kicker: from idea to Done
order: 115
since: 0.15.0
updated: 2026-12-16
related: backlog, worktree, ultrawork
---

## One loop, five steps

A story starts as a sentence and ends as finished work you have reason to trust. In between it goes
through the same five steps, each a command in Claude Code, and each leaves something written on the
story for the next one to be held to.

| Step | What happens | What stays on the story |
|---|---|---|
| **Discuss** | rounds of questions, each saying how many are left | every round, and the decisions, one sentence each |
| **Plan** | a plan you approve before anything is touched | the plan, with every question and its answer |
| **Work** | the work, [in a worktree of its own](/features/worktree/), merged back | a log, written as it goes |
| **Verify** | each decision against the finished work, one at a time | a verdict for each, with the evidence |
| **Done** | the story closes, and its session with it | when it closed |

## The UAT, when the work is big

`/k0-verify` is the check on paper. For something large there is also the **UAT**: the product tried for real, one
gesture at a time. Claude writes it under the story and does it itself, in a browser you can watch, and comes to you
only to sign in and for what it cannot do. It opens beside the conversation as a list to tick, with what was seen at
each step. Anything that writes waits until you have accepted the risks. It starts only when you press **UAT**, or
⌘⇧T, and most stories never need one.

## Why it is a loop

A decision found broken does not slip through: the story cannot be marked Done until the work is put
right, or you change your mind and a new decision takes the old one's place. Either way it is
verified again. Nothing is rewritten, so you can see what was decided, what was reversed and when.

## You always know what a session is for

Every plan begins with a **TLDR**, a **goal**, and every question asked while making it, yours and
Claude's — so a tab you come back to hours later says what it is for without you scrolling up.

## How to use it

1. Put a story on the board with `+`, or `/k0-story` in a session.
2. Press the button on its note. It is always the next step: **Discuss**, **Plan** or **Work**. In
   the session the same steps sit beside the box, each with a key: ⌘⇧S, ⌘⇧P, ⌘⇧W.
3. Answer, approve, and watch the note move through the columns by itself.
4. Press **Done** at the top of the session, or type `/k0-done`. If the counter-check is missing, or something changed after it, it runs first;
   then the story closes.

## Small print

No step is compulsory. A story can go straight to Done, and `/k0-done now` skips the check. A whole
epic can be driven through the loop by [a conductor](/features/ultrawork/).

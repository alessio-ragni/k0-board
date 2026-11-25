---
title: How a story lives
card: Discuss, plan, work, verify, done: five steps, and what each one leaves written down so the next can be held to it.
summary: The development loop k0 gives Claude Code — discuss, plan, work, verify, Done — and what each step writes down so the next one can be checked.
kicker: from idea to Done
order: 115
since:
updated: 2026-11-25
related: backlog, worktree, ultracode
---

## One loop, five steps

A story starts as a sentence and ends as finished work you have reason to trust. In between it goes
through the same five steps, each a command in Claude Code, and each leaves something written on the
story for the next one to be held to.

| Step | What happens | What stays on the story |
|---|---|---|
| **Discuss** · `/k0-discuss` | rounds of questions, each saying how many are left | every round, and the decisions, one sentence each |
| **Plan** · `/k0-plan` | a plan you approve before anything is touched | the plan, with every question and its answer |
| **Work** · `/k0-work` | the work, [in a worktree of its own](/features/worktree/), merged back | a log, written as it goes |
| **Verify** · `/k0-verify` | each decision against the finished work, one at a time | a verdict for each, with the evidence |
| **Done** · `/k0-done` | the story closes, and its window with it | when it closed |

## Why it is a loop

A decision found broken does not slip through: the story cannot be marked Done until the work is put
right, or you change your mind and a new decision takes the old one's place. Either way it is
verified again. Nothing is rewritten, so you can see what was decided, what was reversed and when.

## You always know what a window is for

Every session opens with what its story is about: the sentence in its first message, then why it is
needed and who asked for it. **Resume** says it again, with where you had got to. A plan begins the
same way — a **TLDR**, a **goal**, and every question asked while making it, yours and Claude's.

## How to use it

1. Put a story on the board with `+`, or `/k0-story` in a session.
2. Press the button on its note. It is always the next step: **Discuss**, **Plan** or **Work**.
3. Answer, approve, and watch the note move through the columns by itself.
4. Type `/k0-done`. If the counter-check is missing, or something changed after it, it runs first;
   then the story closes.

## Small print

No step is compulsory. A story can go straight to Done, and `/k0-done now` skips the check. A whole
epic can be driven through the loop by [a conductor](/features/ultracode/).

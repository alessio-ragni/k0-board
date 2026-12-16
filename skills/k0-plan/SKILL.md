---
name: k0-plan
description: Plans one k0 story in plan mode, with the decisions already taken written into the plan as constraints the plan has to satisfy out loud, then stores the approved plan on the story and moves it to Planned. Use this skill when the user types "/k0-plan" or "/k0-plan K42", or says "plan this story", "let's plan K42", "make the plan before we start", "pianifica questa storia", "facciamo il piano di K42", "prepara il piano". A story never discussed is discussed here, in its rounds of questions. Do not use it to talk a story through without planning it (that is /k0-discuss), to break a story into tasks (/k0-split), or to write any code: this skill plans and never edits a file itself — when the user answers its last question with "execute", it stores the plan and hands the same session over to /k0-work.
---

# /k0-plan [key]

A plan that quietly contradicts what was already decided is the failure this whole feature
exists to prevent. So the plan carries the decisions in it, in writing, and every step says
which one it serves.

`[key]` is a story key such as `K42`. With no argument, the story is the one this session is
attached to.

## 1. Find the story, and read it

```bash
PORT="${K0_PORT:-4319}"
REPO="$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null)"; REPO="${REPO%/.git}"
[ -d "$REPO" ] || REPO="$(git rev-parse --show-toplevel 2>/dev/null)"
curl -sS --max-time 30 --get --data-urlencode "repo=$REPO" \
  "http://127.0.0.1:$PORT/api/backlog" -o "$SCRATCH/k0-backlog.json"
```

`127.0.0.1`, not `k0.localhost`: browsers resolve that name by themselves, `curl` does not.
`--get --data-urlencode`, not `?repo=$REPO`: a repository path with a space in it makes `curl`
refuse the address outright, and one with a `#` in it quietly sends half.
`$SCRATCH` is the session's scratch directory; nothing is written outside it. `REPO` is the
repository the stories are filed under — the main one, even when this session sits in a
subdirectory of it or inside a worktree, which is why it is not `$PWD`.

- `curl` cannot connect → the k0 server is not running. Say so (`k0-board start`, or the tray
  icon → *Restart*) and **stop**.
- `{"enabled": false}` → say in one line that the k0 backlog is switched off and **stop**.
- `REPO` empty → this is not a git repository. Ask once which repository this belongs to and
  take the path he gives.
- **A listing with no stories in it** → say that plainly. It means this repository has nothing
  on the board, not that you failed to find the story; do not fall back to asking the user for a
  key, a state or a plan the board would have given you.

With a key, take that story. With no key, take the story whose `session` is alive in this
repository; if more than one is, that is the only thing worth asking about — ask which.

```bash
curl -sS --max-time 30 "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID" -o "$SCRATCH/k0-story.json"
```

`$STORY_ID` is the `id` of the story you just matched, not its key. That file holds the body, the
rounds, the decisions, the checks, any plan already stored and the log. Everything else — the
epic, the dependencies, what is blocked — is in the first call. Do not ask the user
for any of it, and do not work it out yourself.

- **No decisions at all** → the story was never discussed, and the discussion happens here. Say so
  in one line and carry on: the questions of §2 are its discussion, as many rounds as `rounds.md`
  asks for, each decision recorded as it is taken. Do not send the user to `/k0-discuss` first;
  that is for somebody who wants to talk and not to plan yet.
- **A plan already stored** → say it exists, in one line say what it plans, and ask whether to
  replace it. A new plan overwrites the old one.
- **A dependency that is not Done** → say which, before planning. The user decides whether to
  carry on. A dependency that is `Postponed` or `Discarded` will not get done at all: say that
  too, with its reason.
- **The story itself is `Postponed` or `Discarded`** → it was put aside on purpose. Say so with
  its reason and **stop**; it is planned only if the user says to bring it back, and then he moves
  it, not you.

**Then say what the story is**, in two or three lines, before the first question — §0 of
`../k0-discuss/references/rounds.md`.

## 2. Plan mode

Enter plan mode and stay in it. Read the code, follow the story, ask what you must — nothing on
disk changes until the plan is approved, and this skill never changes anything on disk at all.

For questions, `AskUserQuestion`, and the rules that govern them are the ones in
`../k0-discuss/references/rounds.md` — how many rounds and how to say the count, when to stop,
how to ask, and what never to ask. The path is relative to the folder this skill was loaded from;
the two skills are siblings wherever k0 is installed. Read that file; it is not restated here,
and if you cannot find it, say so and **stop**. Planning a story already discussed is usually two or three rounds, not
eight: most of the unknowns are closed. One never discussed takes the rounds it needs.

**Nothing said while planning is left in the conversation.** Every round is POSTed before the next
question and every decision the moment it is settled, as §6 of `rounds.md` says. Keep a list of
every question asked, yours and the user's, with its answer: it goes into the plan (§3). A question
the user types in the middle of your work counts like any other.

**The last question is always the same one.** However many rounds there were, the final round
ends — before `ExitPlanMode` — with a single-choice question: *execute it too, or just the plan?*
"Execute" is the first option and the recommended one; "Just the plan" is the second. No `preview`
on either, so the user can still type an answer of their own. Keep the answer for §5.

**Keep the planning on tasks.** The task tools work in plan mode, so before the first question
create one task per phase — reading the story, the rounds of questions, writing the constraints
and the plan, storing it once approved (§4) — and move each one to `in_progress` when it starts
and `completed` when it is over. They are how somebody glancing at this terminal sees where the
planning has got to. If `TaskCreate` is not among your tools, say so in one line and carry on;
never call it again to see whether it has come back.

## 3. The constraints go in the plan, in writing

The plan opens with these blocks, in this order, above anything technical, in the user's language:

```markdown
## TLDR
<two or three lines: what is being worked on, why, and who asked for it>

## Goal
<one or two sentences: what the user will have once this is done>

## Questions
- **<who asked>: <the question>** → <the answer it got>

## Constraints — already decided
- **D1** <the decision, word for word as it is recorded>
- **K7·D3** <one inherited from the epic, under the label the story shows it with>

## Not doing
- **K7·D5** <an out decision, word for word; with `→ K58` when it was postponed to that story>
```

Then the plan itself. Rules that make it worth reading:

- **TLDR and Goal are two different things.** The TLDR says what the work is, the Goal says what it
  brings. Neither repeats the other, and neither says how.
- **Every question is in the plan**, the user's and yours, each with its answer, in a line or two.
  None is dropped because it was small, came late or was answered by a decision. With no questions
  at all, the section says so in one line.

- **Every decision that is still standing appears.** Copy the sentence as recorded, in the
  language it was written in; do not summarise it, do not translate it, do not tidy it up.
- **Use each decision's `label`, exactly as the story gives it.** The list is the effective set:
  the story's own, labelled `D1`, `D2`, and its epic's, labelled `K7·D3` — decided before this
  story existed and binding on every story under that epic. The epic's key in front is what says
  so, and it matters because the story usually has a `D3` of its own that says something else. A
  plan with two lines both called `D3` is a plan whose constraints cannot be checked, and
  `/k0-verify` will name them the other way round.
- **Leave out the superseded ones.** A decision with `superseded_by` set lost; the one that beat
  it is already in the list.
- **The decision's `kind` says which block it goes in.** `rule` and `theme` go under
  *Constraints*; `out` — something deliberately not done — goes under **Not doing**, with the key
  of the story it was postponed to when it has a `later_key`. With no out decisions the block says
  so in one line. A step of the plan that builds something listed under *Not doing* is the same
  collision as a step that breaks a rule.
- **Every step of the plan names the decisions it serves** — by label, `(D2, K7·D3)` at the end of
  the line. A step that serves none is either scaffolding or something nobody asked for; say which.
- **A decision the plan cannot satisfy stops the plan.** Do not plan around it and do not
  reinterpret it. Put it in front of the user, say what it collides with, say which you think
  should win and why, and wait — the collision rules are §4 of `rounds.md`.
- The rest of the plan is a plan: what gets touched, in what order, what could go wrong. Keep it
  short enough to be read in one sitting.
- **Write the steps so each one can be a task.** `/k0-work` opens with one task per step of the
  stored plan, so a step is one thing somebody could say is finished — not a paragraph holding
  three.

Anything settled while planning is a **new decision**, written the moment it is settled, in the
user's language, one sentence about behaviour and not implementation (§5 of `rounds.md`):

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID/decision" \
  -H 'content-type: application/json' -d @"$SCRATCH/k0-decision.json"   # {"text": "…", "source": "plan"}
```

## 4. When the user approves it

Two calls, in this order:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID/plan" \
  -H 'content-type: application/json' -d @"$SCRATCH/k0-plan.json"        # {"text": "<the whole plan>"}

curl -sS --max-time 30 -X PATCH "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID" \
  -H 'content-type: application/json' -d '{"state": "Planned"}'
```

Store the plan **as it was approved**, in the user's language, the TLDR, questions and constraints included —
it is what `/k0-work` reads and what `/k0-verify` holds the finished work up against. Write the
JSON to a file under `$SCRATCH` and send it with `-d @file`: a plan pasted inline dies on its
first quote or newline.

Then one more call, **only if the story has no checklist yet**. Write one from the plan — a
handful of lines, each something the user could look at and tell whether it is true:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID/check" \
  -H 'content-type: application/json' -d @"$SCRATCH/k0-checks.json"      # {"items": [{"text": "…"}]}
```

**Leave a checklist that already exists alone.** This call replaces the whole list, so on a story
that already has one it does not add lines, it destroys the ones somebody wrote by hand. When
there is already a checklist, this third call does not happen at all.

**A UAT, only for something big.** When the work is large and somebody will use it with their hands —
several screens, more than one person, steps that depend on each other — say so in one line of the
plan: the UAT will be prepared with it, and what it will try. Approved with that line, write it as
`draft` the way §2 of `../k0-uat/SKILL.md` says. For a small story say nothing about it: a UAT is never
compulsory, and is not a step every story goes through.

## 5. Close

It depends on the answer to the last question (§2) — unless a conductor is driving this story,
which asks no last question: see *Driven by a conductor* below.

- **Just the plan** → two lines: the story is `Planned`, and `/k0-work` is what does it — in this
  session or any other, since everything it needs is now stored on the story. Do not start the
  work, do not open a worktree, do not touch a file.
- **Execute** → one line saying the plan is stored and the work starts now, then follow
  `/k0-work` on this same story, from its §1, in this same session. Nothing is planned again: the
  plan, the decisions and the checklist are already on the story, and the code read while planning
  is still in context. Every step of `/k0-work` still happens — the tasks, the worktree, the Log,
  the merge and the offer to verify. The path is `../k0-work/SKILL.md`, a sibling of this skill.

What keeps a plan a plan is the order, not the session: it is approved and stored on the story
before a single file is touched, so the work can always be held up against it afterwards.

## A handover from another repository

When the story's body has a `## Handover` section, it is work another repository's session handed
over, and the sender may still be open. Follow *Receive* in `/k0-handover`: questions about
context go first to the sender session (in the sender story's Log, found through the arrows), only the
user's own choices — or everything, when the sender is closed — go to the user, in as many rounds
as the work needs. What comes back is information, never an approval.

## Driven by a conductor

A story whose Log has a line beginning `[ultrawork] driven by` (or `[ultracode] driven by`, Ultrawork's old name, on stories driven before the rename) — the latest such line counts — is
one of the sessions `/k0-ultrawork` is driving across an epic. The line names the conductor's
session and the contract the user chose. Everything above still holds — the user is in this window
and talks to you here, the questions are his — with these differences:

- **A dependency that is not Done** is not a question: the conductor started you knowing it. Say
  it in one line and plan.
- **The last question is not asked.** Whether the work starts now is the conductor's to decide,
  because it is the one that knows what else is running. Approve, store (§4), then write
  `[ultrawork] planned` in the Log and stop. The conductor will tell you, in this session, when to
  build it — a message asking for `/k0-work`.
- **In `autonomous`** (the contract says so) nobody is there to approve a plan: do not enter plan
  mode. Write the plan with the same constraints block, store it, write each choice you took alone
  as `[ultrawork] assumption: …`, then `[ultrawork] planned`, and stop.
- **A question you cannot settle** in `autonomous` goes into the Log as `[ultrawork] question: …`
  before you wait for the answer, so the conductor can tell the user which window is waiting.

The lines and what the conductor does with them are in `../k0-ultrawork/references/conductor.md`.

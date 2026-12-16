# One story, with agents under it

`/k0-ultrawork K42` on a single story. There is nothing to conduct — one story is one session's
work — so the run stays inside this session: the plan is cut into assignments, each assignment
goes to an agent in a copy of the repository of its own, and the pieces come back one at a time.
An epic is the other road, in `SKILL.md`: there every story gets a window of its own.

Three words are used here and nowhere else in k0. The **manager** is this session. An
**assignment** is one slice of a plan. An **agent** is a subagent that carries out exactly one
assignment in a copy of the repository of its own. Agents never speak to the user: everything the
user hears comes from the manager.

## 1. Decisions, a plan, and the cut

```bash
curl -sS --max-time 30 "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID" -o "$SCRATCH/k0-story.json"
```

`$STORY_ID` is the `id` of the story, not its key.

- **No decisions** → the rounds of `../k0-discuss/references/rounds.md`, which is also where the
  shape of a decision and the collision rule live. In `autonomous` only the questions that would
  change the work get asked; the rest you settle yourself and write down as assumptions (§4), never
  as decisions.
- **No plan** → write one in the shape `/k0-plan` gives it: `## TLDR`, `## Goal` and `## Questions`,
  then `## Constraints — already decided` listing every standing decision verbatim **by `label`**, then
  steps that each end with the labels they serve. Store it and move the story on:

  ```bash
  curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID/plan" \
    -H 'content-type: application/json' -d @"$SCRATCH/k0-plan.json"      # {"text": "…"}
  curl -sS --max-time 30 -X PATCH "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID" \
    -H 'content-type: application/json' -d '{"state": "Planned"}'
  ```

- **The decisions that are still standing** are the constraints every agent works under. Leave out
  any with `superseded_by` set, and call each one by its `label` and never by its number: an
  inherited one is `K7·D3`, and the story may have a `D3` of its own saying something else entirely.

Then cut the plan into **assignments**, and cut it by file:

- two assignments that would write the same file are one assignment, or they are done one after the
  other — never at the same time;
- an assignment that cannot be described without naming another one is not ready to be cut;
- where the repository's own `CLAUDE.md` asks for documentation with every change — k0's does — the
  last assignment of every story is the documentation and the changelog line.

One `TaskCreate` per assignment, in order, plus one for the merge and one for the counter-check;
exactly one `in_progress` at a time. If `TaskCreate` is not among your tools, say so in one line and
carry on with the Log alone — never call it again to see whether it has come back.

Write the cut into the Log before an agent is spawned: what each assignment is, which files it
owns, which of them run together. In `interactive` and `checkpoint`, show it and wait.

## 2. The worktrees

Every agent writes in a copy of the repository of its own, and the manager owns all of them.

```
<the branch you are on>
└─ k0u-K42                the story's own branch      → $SCRATCH/k0u/K42
   ├─ k0u-K42-a1          assignment 1                → $SCRATCH/k0u/K42-a1
   └─ k0u-K42-a2          assignment 2                → $SCRATCH/k0u/K42-a2
```

```bash
git -C "$REPO" worktree add -b "k0u-$KEY" "$SCRATCH/k0u/$KEY" HEAD
git -C "$REPO" worktree add -b "k0u-$KEY-a1" "$SCRATCH/k0u/$KEY-a1" "k0u-$KEY"
```

From the branch you are on — not `main`, not `origin`. No `git pull`, no `git fetch`, no checking
out anything else first: if the user is on a feature branch, that is the branch this work belongs
to and the branch the merge goes back into.

They live in the session's scratch directory rather than in `.claude/worktrees/`, which belongs to
k0 and is swept by the server. They have no `.env` and no `node_modules`, and that is not an
oversight: it is the physical reason an agent cannot start a server or run a suite even if it
forgets it was told not to.

k0's own `POST /api/backlog/worktree` is not used here. It records one worktree against one
session, and `POST /api/backlog/story/:id/start` opens a real terminal window — on an epic of eight
stories that would be eight windows. The board stays honest all the same, because the state and the
Log are written by the manager.

## 3. The agents

One agent per assignment, `general-purpose`, on the model this session is already running. How many
run at once is the number `modes.md` gave you in `SKILL.md` §3 and no more: a fourth agent waits for
a free slot rather than starting.

What an agent is handed and what it owes back is `references/agent-brief.md` — the assignment, the
standing decisions verbatim by label, the path of its worktree as the only place on disk it may
write, and the shape of its report. Read it before spawning the first one.

An agent cannot ask the user anything. It comes back with its questions written down, and they are
the manager's to answer: in `interactive` they go to the user as they arrive; in `checkpoint` they
are held to the next stop; in `autonomous` you answer them yourself unless the answer would
contradict a standing decision — that one always comes back to the user — and each answer becomes
an assumption in the Log.

An agent that comes back empty, or that says it could not do the assignment, is not retried on the
spot. That is a repair, and repairs are counted and spent in §4.

## 4. Back together, then the only things that are ever run

The agents' branches come into the story's branch one at a time, in the order the assignments were
cut:

```bash
git -C "$SCRATCH/k0u/$KEY" merge --no-ff "k0u-$KEY-a1"
```

A conflict here means the cut was wrong. In `interactive` and `checkpoint`: stop, show which files,
let the user decide. In `autonomous`: resolve it only where the conflict is inside the files that
assignment owned and a standing decision says which side wins; otherwise leave that assignment out,
say so plainly, and carry on with the rest — the good work still goes in.

Then the story goes into the branch the run started on:

```bash
git -C "$SCRATCH/k0u/$KEY" add -A && git -C "$SCRATCH/k0u/$KEY" commit -m "…"   # if anything is pending
git -C "$REPO" merge --no-ff "k0u-$KEY"
```

One line, Conventional Commits, English, written from the diff, saying what changed for the person
using this project rather than which function moved. The base repository must be clean first: if it
is not, stop and say so rather than committing somebody else's work.

**Never `git push`. Never a pull request.** Not with a flag, not because the branch tracks a remote,
not to be helpful. What leaves this machine leaves it through `/release`, and only when
the user asks.

Then, in the base repository and nowhere else:

1. **The tests.** `npm test` in k0, and whatever the repository says its gate is anywhere else.
   This is the only thing this skill ever runs, and it runs here because here the code on the disk
   is the code that was merged. Inside a worktree it would be a green run against the wrong code.
2. **A fresh pair of eyes.** An agent that wrote none of it reads this story's diff against the plan
   and the standing decisions and tries to knock it down. On `hard`, two of them with a lens each —
   one on the decisions, one on correctness — and a third asking what the plan forgot.
3. **The repairs.** Red tests, or a finding worth acting on: one agent, in the base repository,
   committing `fix: …`. Two attempts on `medium` and `hard`, one on `light`. After the last one,
   stop. Say in one line what is still broken and leave everything else merged — work that passes
   is not held hostage by work that does not.
4. **The counter-check.** `/k0-verify` on this story: the state goes to `Review`, every standing
   decision gets `kept`, `violated` or `na` with its evidence, and the run goes in one call. Do not
   set `Done`: `Done` is the button the user presses, and nothing else may press it.
5. **The UAT.** When the story has one, bring its words in line with what was built, set it to `ready`
   and say it is there. For big work with none, suggest it in one line. Never start it: `/k0-uat` is the
   user's to ask for.

Last, put the worktrees away — whatever happened, including after a failure:

```bash
git -C "$REPO" worktree remove --force "$SCRATCH/k0u/$KEY-a1"
git -C "$REPO" branch -D "k0u-$KEY-a1"
```

A run that ends with a `k0u-*` branch still standing is a run that lied about being finished.

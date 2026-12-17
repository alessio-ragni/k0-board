---
name: k0-work
description: Does a planned k0 story in its own git worktree, keeping its Log, then merges it back locally; never pushes. Use for "/k0-work", "start the work", "let's build K42", "fai il lavoro", "riprendi la storia". Without a plan, /k0-plan first.
allowed-tools: Bash(curl -sS --max-time 10 --data-binary @- http://127.0.0.1:4319/api/backlog/*)
---

# /k0-work [key]

The work of one story, from an empty worktree to a merge, with a list of steps from which k0 keeps the
Log that lets somebody else — or this same session after a compaction — pick it up cold.

`[key]` is a story key such as `K42`. With no argument, the story is the one this session is
attached to.

## 1. Find the story

What was written after the command: $ARGUMENTS

The story, as k0 gave it while this skill was opening:

```!
curl -sS --max-time 10 --data-binary @- http://127.0.0.1:4319/api/backlog/brief/${CLAUDE_SESSION_ID} <<'K0_WORDS'
$ARGUMENTS
K0_WORDS
true
```

**That is the story, already read: make no call for it.** It is the one named after the command or, with
none named, the one this session is on. Everything is in it: the body, the plan, the decisions still
standing (`label`, `text`), the rounds, what it `waits_on`, the checks, the last lines of the Log, the
UAT, the `session`. What is empty is left out: no `plan` means it has none. `$STORY_ID` below is its
`id`, a number. Do not fetch the list of every story, and do not ask the user for what is here.
`$SCRATCH` below is the session's scratch directory: nothing is written outside it.

Only when no story is up there, or it is not the one the user means, ask for it (`key=K42` for one
named, empty for this session's own, which k0 finds from `$$`):

```bash
curl -sS --max-time 30 --get --data-urlencode "pid=$$" --data-urlencode "key=" \
  "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/brief"
```

- `curl` cannot connect → k0 is not running. Say so (`k0-board start`, or the tray icon →
  *Restart*) and **stop**.
- `{"enabled": false}` → the board is switched off in k0's settings. Say so in one line and **stop**.
- `"nothing": true` → no story with that key, or this session is on none. Say so and ask which, once.
- `No such endpoint` → this k0 is older than the call: `GET /api/backlog?repo=<main checkout>` lists the
  stories and `GET /api/backlog/story/<id>` has the one.

## 2. Read it, and earn the right to start

- **`Postponed` or `Discarded`** → stop. It was put aside on purpose; say so with its reason.
  It is worked on only if the user brings it back first.
- **No plan** → stop. Say the story has never been planned and point at `/k0-plan`. A worktree is
  never opened before there is a plan: work that starts without one is work that gets thrown away.
- **No session** — `session` is `null` → start one, and say in one line that you did. A story
  planned on the board and then picked up in a terminal the user opened himself has no session
  row, and that is the ordinary case, not an error:

  ```bash
  curl -sS --max-time 30 -X POST "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/story/$STORY_ID/start" \
    -H 'content-type: application/json' -d '{}'
  ```

  The answer carries the story with its new `session`. Use the `session.id` from it in step 3.
  Never open a worktree by hand and never invent a session id.
- **A Log with entries** → this is a handover, not a fresh start. Read it, say in one line where
  you are picking up, and carry on from there. Never redo what the last session recorded as done.
- **The decisions that are still standing** are the constraints you work under. Keep that list in
  front of you. Those with `"kind": "out"` say what is deliberately **not** built here — do not
  build it, however obvious it looks while you are in the code. **Leave out any decision with `superseded_by` set** — it was reversed, the one
  that beat it is already in the list, and honouring a reversed rule is both wrong work and,
  worse, a false alarm in step 3 that teaches the user to ignore the real ones.
- **Call each decision by its `label`, never by its number.** The list is the story's own
  decisions *and* its epic's: an inherited one is labelled `K7·D3` and binds every story under
  that epic, while the story may have a `D3` of its own saying something else entirely. Two
  different sentences both called "D3" is how the wrong rule gets honoured and the right one
  quietly dropped.
- The key, the epic, the dependencies, the checks and the session are all in those two
  files. Do not ask the user for anything they already say.

The server sets the story to `Working` by itself when the session goes live. If the API still
shows something else, set it once and move on:

```bash
curl -sS --max-time 30 -X PATCH "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/story/$STORY_ID" \
  -H 'content-type: application/json' -d '{"state": "Working"}'
```

**Say what the story is, before the tasks and before the worktree** — the two or three lines of §0 of
`../k0-discuss/references/rounds.md`. Picking up from a Log, say them again before carrying on, with
where the last session had got to: whoever comes back has to know where they are.

**Then turn the plan into tasks — every time, before the worktree.** One `TaskCreate` for each
step of the stored plan, in the plan's order: the subject is the step in a few words, the
description is the step in full with the labels of the decisions it serves. On a handover, only
the steps the Log does not record as done. The merge (§6) and the closing entry (§7) are tasks
too, the last two. **The worktree is asked for in that same answer**, beside the `TaskCreate` calls and
not after them: a call made alone to talk to k0 reads the whole conversation again. From then on:

- exactly **one** task `in_progress` at a time, set with `TaskUpdate` when the step starts — not
  after it is over;
- `completed` the moment that step is really done, never in a batch at the end;
- a step the plan did not foresee becomes a new task the moment you find it, and a step that turns
  out to be unnecessary is deleted with one sentence saying why.

The tasks are for whoever is watching this terminal now, and **the Log is written from them**: each time
one is `completed`, k0 has a small model write what is done and what is left, for whoever picks the story
up cold. So a step closed late, or in a batch, is a Log that says nothing.

If `TaskCreate` is not among your tools, say so in one line — the session was not opened by k0, or
Claude Code is older than the commands; on newer models Claude Code only offers the task tools
when `CLAUDE_CODE_ENABLE_TODO_TOOLS=1` is in the environment — and write the Log yourself, two or three
lines after each step (`POST /api/backlog/story/$STORY_ID/log`, `{"text": "…", "session_id": "…"}`).
Never call it again to see whether it has come back.

## 3. Open the worktree

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/worktree" \
  -H 'content-type: application/json' -d "{\"session\": $SESSION_ID, \"action\": \"open\"}"
```

`$SESSION_ID` is `session.id` from the story you just fetched: the **row id, a number**. It is
not `session.session_id`, which is the Claude Code session's own long text id — the field is
called `session` and takes a number so the two cannot be confused.

The answer is `{"ok": true, "path": "…", "branch": "wt-K42", "base": "…", "pending": […]}`.
**`path` is the worktree**, and it is the only place you may write from here on; call it `$WORK`.

`pending` lists the files with uncommitted changes in the repository — another session's work,
usually. They do not stop anything: say in one line which they are, that the worktree starts from
the last commit and does not see them, and carry on. k0's own `.k0/` files are never in that list
and never in the way.

If `ok` is false, the answer says why in a sentence meant to be read out — say it and **stop**.
Do not guess a directory, and **never offer to do the work in the repository or on the branch you
are on instead**, not even as a question with a recommended answer: working without the worktree
is the one thing this step exists to prevent. The user fixes what the sentence names and asks
again.

k0 branches **from the branch you are on** — not from `main`, not from `origin`. Do not check out
another branch first, do not `git pull`, do not `git fetch`. If the user is on a feature branch,
that is the branch this work belongs to, and the merge at the end goes back into that one.

From here every path you touch is absolute and under `$WORK`. Nothing is written in the base
repository — not a file, not a note, not a scratch script.

## 4. Do the work

Follow the plan. Where the plan turns out to be wrong, say so and adjust; where the change
contradicts a decision that is still standing, **stop and ask** before writing the code — that
collision is §4 of `../k0-discuss/references/rounds.md`, and the same file says how a decision is
written. The path is relative to the folder this skill was loaded from; the two skills are
siblings wherever k0 is installed, and if you cannot find the file, say so rather than inventing
the rule. Anything newly settled goes to the API the moment it is settled:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/story/$STORY_ID/decision" \
  -H 'content-type: application/json' -d @"$SCRATCH/k0-decision.json"   # {"text": "…", "source": "chat"}
```

**The Log is not yours to write.** Mark each step `completed` the moment it is done, having said in a
sentence what came out of it and, when something is left half way, where: k0 writes the Log from that.
The only lines you write there yourself are messages to another session (`[ultrawork] …`,
`[handover] …`), with `POST /api/backlog/story/$STORY_ID/log` and `{"text": "…"}`.

**Every call to k0 goes in the same command as the next thing you do**, never in one of its own: it reads
the whole conversation again. Write the JSON to a file under `$SCRATCH` and send it with `-d @file`;
pasted inline it dies on the first quote or newline. `-o /dev/null` where the answer tells you nothing.

## 5. Never run anything in the worktree

No tests, no build, no dev server, no `npm run` of any kind, inside `$WORK`. The reason is
concrete: the `.env` that came across with the worktree carries the **base repository's port**, so
a runner that finds a live server there reuses it — and that server is serving the base
repository's code. The run goes green against code you did not write, which is worse than no run
at all, because it is believed.

The tests belong on the base branch after the merge, where the server serves the merged code.
Whether they run there is the repository's business, not this skill's.

## 6. Merge, and put the worktree away

Not when a conductor is driving this story — see *Driven by a conductor* at the end: it merges.

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/worktree" \
  -H 'content-type: application/json' -d "{\"session\": $SESSION_ID, \"action\": \"merge\"}"
```

The same `session` row id as in step 3. k0 commits whatever is pending in the worktree with a
message written from the diff — Conventional Commits, one line, English — merges it `--no-ff` into
the branch it came from, removes the worktree and deletes its branch.

The answer says `hooks: true` when a commit was made. That commit ran the repository's own
`pre-commit` hook, **inside the worktree** — so if that hook runs a test suite, the suite it ran
was the one next door, with the copied `.env`. Say so in one line when it happens: it is the same
trap as §5, arriving from the other direction, and the run that counts is the one after the merge.

**Never `git push`. Never a pull request.** Not with a flag, not because the user's branch tracks
a remote, not to be helpful. What leaves this machine leaves it through `/release`, and
only when the user asks.

Uncommitted changes in the repository do not stop the merge unless this work changed the same
files. When it did, the answer is `ok: false` with those files in `overlap`: nothing was merged and
the worktree is untouched. Say which files, and that whoever left them pending has to commit or
stash them before the merge is asked for again — they are not this session's to move.

If the merge comes back with a conflict, **stop**. Say which files, leave the worktree standing,
and let the user decide. Do not guess a resolution and do not delete anything.

## 7. Close — and say that nothing has been checked yet

Complete the last task, which puts the merge in the Log. Then, to the user, in his language:

1. one line: what is different now;
2. one line that does not get softened — **no decision has been checked against the finished work
   yet.** Read the story's `decisions` and say how many are standing and waiting. Pressing `Done`
   now closes a story nobody counter-checked, and the discussion that produced those decisions was
   then worth nothing.
3. offer to run the counter-check now. If he says yes, follow `/k0-verify` on this story before
   anything else. If he says no, leave it — but he has been told, and the story goes to the board
   knowing it.
4. **when the story has a UAT** (`uat` in the story is not `null`): bring its words in line with what was
   really built (§2 of `../k0-uat/SKILL.md`), set it to `ready` with
   `PATCH /api/backlog/story/$STORY_ID/uat` and `{"state": "ready"}`, and say in one line that it is
   there: *Next: UAT*, under the box, has Claude try the product by itself. Never start it.
   With no UAT, when something a person can see has changed, offer one among the things left to the user:
   `/k0-uat` tries what they asked for and leaves a picture of each point. It is theirs to ask for; with nothing
   to see, say nothing about it.

Do not set the story to `Review` — `/k0-verify` does that when it starts a run. Do not set it to
`Done` under any circumstances: `Done` is the button the user presses, and nothing else may press
it.

## A handover from another repository

When the story's body has a `## Handover` section, it is work another repository's session handed
over, and the sender may still be open. Follow *Receive* in `/k0-handover`: questions that come up while building go first to the sender session (in the sender story's Log, found through the arrows), only the
user's own choices — or everything, when the sender is closed — go to the user, in as many rounds
as the work needs. What comes back is information, never an approval.

## Driven by a conductor

A story whose Log has a line beginning `[ultrawork] driven by` (or `[ultracode] driven by`, Ultrawork's old name, on stories driven before the rename) — the latest such line counts — is
being driven by `/k0-ultrawork` across an epic, and other stories are being built in other windows
at the same time. Everything above holds, with these differences:

- **No merge.** §6 is the conductor's: it merges one story at a time so two windows never land on
  the base branch together. When the work is done in the worktree, write
  `[ultrawork] ready-to-merge · <the files, briefly>` in the Log and stop. Leave the worktree
  standing.
- **When the conductor writes to you** — a message, arriving as a request from another session —
  it is one of three things: *bring the base branch into your worktree and resolve the conflict*
  (do it in the worktree, then `ready-to-merge` again); *repair this* (the work is merged by then:
  fix it on the base branch in the repository, commit `fix: …`, write `[ultrawork] repaired · <what>`);
  or *you can stop here*.
- **Stuck** — something only a person can settle, or a step you cannot do — write
  `[ultrawork] question: …` or `[ultrawork] blocked: …` before you wait. The user may be in another
  window; that line is how the conductor finds out to send him here.
- **§7 is not yours either**: the conductor runs the tests and the counter-check after the merge.
  Your last word is the `ready-to-merge` line.

The lines and what the conductor does with them are in `../k0-ultrawork/references/conductor.md`.

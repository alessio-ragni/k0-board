---
name: k0-verify
description: Checks a finished k0 story against every decision taken, one at a time, with evidence, then its checklist. Use for "/k0-verify", "check it against what we decided", "verifica la storia", "controlla le decisioni". Not a code review, and does not close (/k0-done).
allowed-tools: Bash(curl -sS --max-time 10 --data-binary @- http://127.0.0.1:4319/api/backlog/*)
---

# /k0-verify [story key]

A discussion is only worth what somebody later checks. This is the check. One decision, one
verdict, one piece of evidence — and no summary standing in for the row.

## Before anything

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

Then, with the first thing you look at and not in a command of its own:

```bash
curl -sS --max-time 30 -X PATCH "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/story/$STORY_ID" \
  -H 'content-type: application/json' -d '{"state": "Review"}' -o /dev/null
```

A run of checks is what puts a story in `Review`.

**Say what the story is first**, in two or three lines — §0 of `../k0-discuss/references/rounds.md`.
When `/k0-done` brought you here in a session that has already said it, do not repeat it.

**The run number comes out of that file, not out of your head.** It carries `latest_run`, and the
run you are about to write is **`latest_run + 1`** — `0` there means nothing has ever been checked
and this is run 1. `runs` beside it lists what each earlier run found. Do not count anything
yourself: a run that collides with an earlier one quietly rewrites what was checked last time.

**Put the whole run on tasks before looking at anything.** One task per standing decision, its
subject the label and a few words of the sentence; then one per checklist item — or a single
*write the checklist* when there is none — and a last one for the outcome. A decision's task goes
`in_progress` when you start looking and `completed` when its verdict is written down, with the
verdict and the evidence in its description. Nothing is marked completed on the strength of a
group: the tasks exist so that a skipped decision shows up as a task still open. If `TaskCreate`
is not among your tools, say so in one line and carry on; never call it again to see whether it
has come back.

**This is the check on paper**: the work held against what was decided. Trying the product for real,
step by step, is the story's UAT, `/k0-uat`, which only the user starts. When the story has one, a step
that is `pass` there is evidence here (*UAT 2.3*): do not do it a second time.

## 1. Every decision, one at a time

Walk the decisions in the order the file has them. **Never in a group, never as a summary, never
"the rest were all respected".** A decision skipped is the whole failure this feature exists
to prevent.

Each one carries a `label` and an `owner`, and both matter:

- `owner: "story"` — labelled `D3`. Decided about this story.
- `owner: "epic"` — labelled `K7·D3`. Decided about the whole epic, before this story existed,
  and inherited by every story under it. It is checked here exactly like the story's own, and the
  verdict is about **this** story: the same epic decision can be kept in one story and violated in
  another, and that is right, not a contradiction to resolve.

Use the label when you talk about a decision, always. `D3` and `K7·D3` are two different
sentences and a story usually has both.

For each one, go and look. Read the code, the interface, the file it says will exist — do not
answer from what you remember writing.

| verdict | when | evidence |
|---|---|---|
| `kept` | the finished work does what the sentence says | `server/db.js:120` — the file and the line where it is true |
| `violated` | it does not, or it does something else | the file and line where it goes wrong, and one sentence saying how |
| `na` | the sentence cannot apply to this work | one sentence saying why, in the user's language |

`na` is for a decision about something that was never built in this story, and for one that was
**superseded**: the evidence is *superseded by* the label of whatever replaced it, and that one is
what gets checked.

`na` is not an escape hatch. If you cannot find where a decision landed, that is `violated`,
not `na` — "I could not find it" is a finding, not an exemption.

**What the decision's `kind` changes:**

- `rule` — the default — is checked exactly as above.
- `out` says something was deliberately **not** done. It is checked in that sense only: `kept`
  when you can see the thing was indeed not built, with the evidence of where it would have been;
  `violated` when it was built after all; `na` when not being built is not something this work can
  show either way — say why in one sentence.
- `theme` — costs, alarms, privacy — is checked like a rule whenever it says something that can
  be verified (*the logs never contain an email address*, *a failed import sends a message*). A
  theme that cannot be — *Not relevant: …*, or a monthly figure nobody can see from the code —
  is `na`, with why.

Post the whole run in one call, all decisions together, once you have looked at all of them:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/story/$STORY_ID/verify" \
  -H 'content-type: application/json' -d @"$SCRATCH/k0-verify.json"
```

with `{ "run": 2, "results": [{ "decision_id": 41, "verdict": "kept", "evidence": "…" }, …] }`.
**Name each decision by its `id`**, the row id from the file — not by its number. A story's `D3`
and its epic's `K7·D3` are both "3", and a number would attach half the run to the wrong
sentences. Write the JSON to a file and send it with `-d @file`: evidence sentences carry quotes
and newlines and do not survive being pasted inline.

**A run is the whole set.** The server answers `409` and writes nothing if a decision that is
still standing has no verdict in it, and names the ones it did not find — look at those and send
the whole run again. Nothing is half-recorded, so there is no half-run to repair.

## 2. The checklist

The checklist is what somebody would do to convince themselves the story is finished. If the
story has one, use the `checks` you have already read — each carries the `id` you will
mark it with.

If it has none, write one — one line per thing, plain language — post it, and then **fetch the
story again**, because posting replaces the whole checklist and the items you are about to mark
are new rows with ids that did not exist a moment ago:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/story/$STORY_ID/check" \
  -H 'content-type: application/json' -d @"$SCRATCH/k0-checks.json"     # { "items": [{ "text": "…" }] }

curl -sS --max-time 30 --get --data-urlencode "pid=$$" --data-urlencode "key=K42" "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/brief"
```

Never `PATCH` a check by an id you have not just read back. A stale id either fails or marks the
wrong line passed, and a checklist that says something was proved when it was not is worse than
no checklist.

**Do yourself everything a machine can do.** The user's time is the scarce thing here; leaving
him a checklist you could have run is handing back your own work.

- **The project's tests** — run them the way the repository runs them, on the branch that holds
  the merged work, never inside a session worktree: the worktree's copied `.env` carries the
  base repository's port, and a runner that reuses a live server goes green against the wrong
  code.
- **The browser, through Chrome DevTools MCP**, when the thing has an interface: open the page,
  do the gesture the decision describes, look at it. A screenshot is evidence; "it should work"
  is not.
- **Anything else with an exit code** — a build, a linter, a script the repository already has.

Record each one as you go, so a terminal that dies keeps what was already proved:

```bash
curl -sS --max-time 30 -X PATCH "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/check/$CHECK_ID" \
  -H 'content-type: application/json' -d '{"state": "pass", "evidence": "npm test — 214/214", "by": "claude"}'
```

`$CHECK_ID` is the `id` of that item as it came back from the story. `state` is `pass`, `fail` or
`skip`; `by` is `claude` for what you ran.

**What is left for the user** is only what genuinely needs a person: a judgement about how
something feels, a device or an account you do not have, an action with a consequence outside
this machine. Leave those `todo`, list them as a short numbered list with what to look at and
what would count as passing, and mark them `pass` or `fail` with `"by": "user"` from what he
answers. Never mark them yourself.

## 3. The outcome

Present it in the user's language, in this order and nothing more:

1. one line: how many decisions, how many kept, how many violated, how many not applicable;
2. **every `violated` decision in full** — the sentence, quoted, and where it went wrong;
3. **the kept ones, one line each** — the number and the sentence, short. Not a count standing in
   for them: those sentences are the reason he sat through the discussion, and *"the other nine
   were fine"* is exactly the summary this skill exists to refuse. Say where the full record with
   the evidence lives, in one line: the story's page on the board, and the *Verification* section
   of `<repo>/.k0/stories/K42-….md`, which is a plain file he can open six months from now;
4. the checks that failed;
5. the checks still waiting on him.

Then, and only then, the proposal. **The counter-check never closes anything by itself.** Closing
is the user's call: the **Done** button on the post-it, or `/k0-done`, which closes the story once
this session has finished. When `/k0-done` is what ran this check, hand back to it and let it close.

- Everything kept, every check passed → say the story looks finished, and that **Done** on the
  post-it or `/k0-done` here is what closes it.
- **A `violated` verdict standing unacknowledged → do not propose closing at all.** Not softly,
  not with a caveat. Say what is broken and offer to fix it, or wait for him to say the verdict
  is wrong or that he accepts it — an acknowledged violation is one he has answered, and his
  answer becomes a decision of its own through `/k0-discuss`. Write it the way
  `../k0-discuss/references/rounds.md` says decisions are written — the path is relative to the
  folder this skill was loaded from, and the two skills are siblings wherever k0 is installed —
  and then verify again as a new run.
- Checks still waiting on him → say what you need from him and stop there.

Nothing goes in the Log: the verdicts are on the story, run by run, and k0 writes the Log by itself.

## Rules

- **Talk to the user in his language, and store what he says in his language.** The evidence
  strings that are file and line stay as they are; the sentences around them are his.
- **Never ask for what the API can tell you** — the key, the state, the decisions,
  what is blocked. It is all in the two calls at the top.
- **Do not invent evidence.** A line number you did not open is worse than no verdict.
- **Do not edit or delete a decision.** Verdicts are recorded against it; the sentence itself
  only ever changes by being superseded, and that is `/k0-discuss`'s job.
- **No files outside the scratch directory.**
- A second run never overwrites the first. Runs stack, and reading them in order is how
  somebody sees that the thing was actually fixed — which is why the run number is read off the
  story rather than assumed.
- **A violation is never cleared by silence, and never by `na`.** It stands until a later run
  finds that decision `kept`, or until the decision itself is superseded because it was the
  decision that was wrong. Those are the two answers, and the board holds you to them: a story
  cannot be marked Done while one is open, whatever any later run says about anything else.

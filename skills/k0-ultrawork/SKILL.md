---
name: k0-ultrawork
description: Runs a whole epic as a conductor — this session opens a real Claude Code session, in its own window, for every story of the epic, moves each one from plan to merged work in the order the arrows allow, merges them one at a time, runs the tests and the counter-check, and tells the user where things stand and which window needs him; on a single story it runs the work with agents under it instead. Use this skill when the user types "/k0-ultrawork" or "/k0-ultrawork K7", or says "run the whole epic", "take this and go", "drive the sessions", "do it with agents", "fallo tutto tu", "porta avanti l'epica", "pilota le sessioni", "usa gli agenti", "vai fino in fondo". Do not use it to talk a story through (that is /k0-discuss), to write a plan and stop (/k0-plan), to do one story by hand in one session (/k0-work), or to push, tag or release anything (/release).
---

# /k0-ultrawork [key]

`[key]` is an epic such as `K7` or a story such as `K42`. With no argument, the story is the one
this session is attached to. With something that is not a key — a sentence, a file — there is
nothing on the board yet, and §2 puts it there before anything else happens.

**On an epic this session is the conductor.** It does not plan and it does not write code. It opens
an ordinary session for every story — a window the user can type into whenever he likes, a post-it
that moves through the columns by itself — drives each one through `/k0-plan` and `/k0-work`,
merges the work one story at a time, and is the one place that says where the epic stands and which
window is waiting for a person. While one session asks him about its plan, he can be answering
another in the next window.

**On a single story** there is nothing to conduct: follow §1 to §3 here, then
`references/single-story.md`, where the work is cut into assignments for agents under this session.
Every path in this skill is relative to the folder it was loaded from.

## 1. Find what you were pointed at

```bash
PORT="${K0_PORT:-4319}"
REPO="$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null)"; REPO="${REPO%/.git}"
[ -d "$REPO" ] || REPO="$(git rev-parse --show-toplevel 2>/dev/null)"
curl -sS --max-time 30 --get --data-urlencode "repo=$REPO" \
  "http://127.0.0.1:$PORT/api/backlog" -o "$SCRATCH/k0-backlog.json"
```

`127.0.0.1`, not `k0.localhost`: browsers resolve that name by themselves, `curl` does not.
`--get --data-urlencode`, not `?repo=$REPO`: a repository path with a space in it makes `curl`
refuse the address outright, and one with a `#` in it quietly sends half. `$SCRATCH` is the
session's scratch directory, and nothing is written outside it.

- `curl` cannot connect → the k0 server is not running. Say so (`k0-board start`, or the tray
  icon → *Restart*) and **stop**.
- `{"enabled": false}` → say in one line that the k0 backlog is switched off and **stop**.
- `REPO` empty → this is not a git repository. Ask once which repository this belongs to and take
  the path he gives.

An epic key gives the epic and the stories under it, in the order the board already has them and
with the arrows it already knows. A story key gives one story. If two things could be meant, ask
once, showing both.

## 2. Nothing on the board yet

A sentence said out loud, a document, an idea: it goes onto the board first, because everything
after this reads the board and nothing else.

- Something big — a feature, an area of the product → `/k0-epic`: its rounds, its decisions, its
  tree of stories, approved before a line is written.
- One thing he already knows he wants → `/k0-story`, and carry on here.

Follow those skills rather than paraphrasing them. When they are done there is a key, and §3 starts
on it.

## 3. Ask once

Read `references/modes.md` now and hold it for the whole run. Then one `AskUserQuestion`, and
**never a `preview` on an option** — the free-text box disappears when there is one:

- **how much rope** — `interactive`, `checkpoint` (default) or `autonomous`;
- **how hard** — `light`, `medium` (default) or `hard`;
- **when the plans are made**, on an epic only — `as they come` (default) or `all first`;
- **the stories outside the epic**, only when there are some: a story filed elsewhere — often in
  another repository — that waits on a story of this epic. Read them off
  `GET /api/backlog/story/<any story of the epic>/linked` (the `stories` whose `repo` or epic is
  not this one) and ask whether to drive them too, naming each with its repository.

Say the answer back in one line, the way `modes.md` shows. On a single story, write it into the
story's Log and go to `references/single-story.md`. On an epic, it goes into the conductor's Log as
`[ultrawork] contract: …` as soon as §4 has made it.

## 4. The conductor's post-it

The conductor is a post-it like any other, in the epic, with an arrow to every story it drives —
*the conductor waits on K1271* is exactly what the arrow means — and the board marks it
*Conductor*. Find it first: a story of this epic whose `session.opened_with` is `k0-ultrawork`.
When there is one, this is a run picked up again: go to §9 before anything else. When there is
none, make it:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/story" \
  -H 'content-type: application/json' -d @"$SCRATCH/k0-conductor.json"
# {"project_path": "<the epic's repository>", "epic_key": "K7", "title": "Ultrawork · K7",
#  "body": "<the contract line>", "lang": "<the user's language>", "type": "Chore"}
```

Then put this session on it — no window is opened, this session *is* the window:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/story/$CONDUCTOR_ID/attach" \
  -H 'content-type: application/json' \
  -d "{\"session_id\": \"$CLAUDE_CODE_SESSION_ID\", \"command\": \"k0-ultrawork\"}"
```

A `409` says this session is already running on another story: say so in one line — the conductor
is best started from a fresh terminal or from the *Ultrawork* button on the epic's panel — and carry on unattached; the
post-it and its arrows still do their job.

Then one arrow per driven story, the conductor on the waiting end:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/dependency" \
  -H 'content-type: application/json' -d '{"story_key": "<conductor key>", "depends_on_key": "K1271"}'
```

Stories already `Done` are left out, and so are the ones `Postponed` or `Discarded`: they were put
aside on purpose, with a reason, and a run does not pick them back up. A story of the epic that
waits on a postponed or discarded one cannot start until the user says what to do about it — say
so, by key, before anything starts. The arrows between the stories themselves are the board's and
stay as they are: they are what decides the order.

Last, the name other sessions reach this one by: the first line `ListAgents` returns ("This session
is …"). Keep it; every `driven by` line carries it.

## 5. The eyes

```
Monitor  command: node "<this skill's folder>/references/watch.mjs" <conductor id>
         description: "k0-ultrawork K7: sessions that need attention"   timeout_ms: 1800000
```

`watch.mjs` asks k0 every three seconds about the stories the conductor's arrows point to, and
prints a line **only** when something needs acting on: a story changing column, a session starting
or ending, a session waiting (`ASK`, `PLANNED` — a plan waiting for approval —, `IDLE`), and the
`[ultrawork]` lines of `references/conductor.md`. Its first lines are a roll call of where every
story stands. When it expires, arm it again; when every driven story is in `Review` or `Done` — or
was put aside as `Postponed` or `Discarded` while the run went on — it ends by itself, and so does
the run.

It is the only way the conductor looks at the sessions. Never poll the board by hand, never ask a
session whether it has finished, never read a session's transcript.

## 6. Driving the sessions

A story **can start** when every story it waits on is in `Review` or `Done` (the conductor's own
arrows do not count — they point the other way). A **place** is a session planning or building
right now; how many there are is in `modes.md`.

While there is a free place, in the board's order:

1. Pick the next story that needs a session — under `as they come`, one that can start; under
   `all first`, any story with no plan yet comes before any story waiting to be built.
2. Write `[ultrawork] driven by <this session's name> · <contract line>` into its Log.
3. Start it:

   ```bash
   curl -sS --max-time 60 -X POST "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID/start" \
     -H 'content-type: application/json' \
     -d '{"command": "k0-plan", "permission_mode": "plan"}'
   ```

   `k0-plan` when the story has no plan, `k0-work` when it has one. `permission_mode` is `plan`,
   except in `autonomous`, where it is `bypassPermissions`. A window opens, the post-it goes live,
   and the answer carries `name` — the window's name, which is also the name `SendMessage` reaches
   it by. Log `[ultrawork] launched K42 (plan)` on the conductor.

What the session does then is `/k0-plan` and `/k0-work`'s own business: both have a section *Driven
by a conductor* that reads the `driven by` line. In short, it plans with the user in its window,
stores the plan and writes `[ultrawork] planned`; it builds in a k0 worktree and writes
`[ultrawork] ready-to-merge` **instead of merging**, then waits.

What the conductor does with each line from the watch:

| The watch says | The conductor |
|---|---|
| `K42 ASK` · `K42 PLANNED` · `[ultrawork] question: …` | tells the user, in one line, which window and what it is waiting for — *K1272 is waiting for you in K1272-Progetti-Gruppi-Di-Repo: its plan is ready to approve.* In `autonomous`, answers a question itself only as `modes.md` allows. |
| `[ultrawork] planned` | if the story can start, sends its session `/k0-work K42`; otherwise it is parked and its place is free |
| `[ultrawork] ready-to-merge` | §7 |
| `[ultrawork] blocked: …` | tells the user; a repair is spent if the cause is something to fix |
| `K42 session ended` with work not merged | opens a new session on it with `k0-work` — the plan and the Log carry everything over. Once; a second death is the user's to hear about |
| `K42 IDLE` with no `[ultrawork]` line since the last one | one message asking it to write the line that says where it is; nothing more |

A session holding a message for the user's approval is the user's to unblock: say which window.
When the user may have stepped away and something needs him, send a `PushNotification` as well —
one line, the window first.

When a story becomes able to start because another just went to `Review`, its turn comes at the
next free place: the parked plan is built in the session that wrote it if that session is still
there, in a new one otherwise.

## 7. Merging, one story at a time

Only one story is ever being merged. A second `ready-to-merge` waits for the first to be closed.

```bash
curl -sS --max-time 30 "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID/live" -o "$SCRATCH/k0-live.json"
curl -sS --max-time 120 -X POST "http://127.0.0.1:$PORT/api/backlog/worktree" \
  -H 'content-type: application/json' -d "{\"session\": $SESSION_ROW_ID, \"action\": \"merge\"}"
```

`$SESSION_ROW_ID` is `session.id` from `/live`. k0 commits what is pending, merges `--no-ff` into
the branch the worktree came from and removes it. **Never `git push`, never a pull request** — what
leaves this machine leaves it through `/release`, when the user asks.

- `409` with `overlap` → uncommitted changes in that repository touch the same files. They are not
  the conductor's to move: say which files and wait for the user.
- `409` with a conflict → send the session: *merge the base branch into your worktree, resolve, and
  write `[ultrawork] ready-to-merge` again*. Under `interactive` and `checkpoint` tell the user
  first. A second conflict on the same story stops and goes to him.

Then, in the repository the story belongs to and nowhere else:

1. **The tests.** `npm test` in k0, and whatever that repository's `CLAUDE.md` names as its gate
   anywhere else. Here the code on disk is the code that was merged; in a worktree it would be a
   green run against the wrong code.
2. **A fresh pair of eyes.** A subagent that wrote none of it reads this merge's diff against the
   story's plan and its standing decisions, by label, and tries to knock it down. It answers in at
   most fifteen lines. On `hard`, the lenses of `modes.md`.
3. **The repairs.** Red tests, or a finding worth acting on: send the list to the story's session —
   it has the context — to fix on the base branch, commit `fix: …` and write `[ultrawork] repaired`.
   If that session is gone, one subagent does it in the base repository. As many attempts as
   `modes.md` allows; after the last, say in one line what is still broken and leave the rest
   merged — work that passes is not held hostage by work that does not.
4. **The counter-check.** A subagent runs `/k0-verify` on the story: every standing decision gets
   `kept`, `violated` or `na` with its evidence, and the story goes to `Review`. Its answer, too, is
   fifteen lines at most. Do not set `Done`: `Done` is the user's button and nobody else's.
5. **The UAT, if the story has one.** Set it to `ready` (`PATCH /api/backlog/story/<id>/uat`,
   `{"state": "ready"}`) and name it in what you tell the user. It is never started from here:
   `/k0-uat` is theirs to ask for.

Log `[ultrawork] merged …` and `[ultrawork] closed · in Review` on the story, one line on the
conductor, and tell the session it can stop there. Then back to §6: something may have just become
able to start.

## 8. Keeping this session light

The conductor's context is the one thing the whole epic depends on, and it is spent on purpose:

- it reads the watch's lines, the board's answers and the Logs — never code, never a diff, never a
  session's transcript; reading is what the sessions and the subagents are for;
- every subagent answers in fifteen lines or fewer, and the answer goes into a Log line, not into a
  retelling;
- every fact the run needs again is in the conductor's Log the moment it happens: the contract, each
  launch, each merge, each assumption, each story closed. A compaction then costs nothing, and
  neither does a closed terminal;
- no checking messages, no "are you done?", no re-reading the plan of a story: the session that
  owns the story holds it.

## 9. Picking it up cold

Running `/k0-ultrawork K7` again finds the conductor's post-it (§4) and reads its Log. The
`contract` line is the contract — keep it, do not ask again. If this session is not the one on the
post-it, put it there with `attach`: the old one is over. Arm the watch, let its roll call say where
every story stands, say in one line where the run got to, and carry on from §6. Nothing the Log
records as merged is merged twice, and a session that is still alive is driven, not replaced.

## 10. Where we are

Whenever the user asks — *a che punto siamo?* — and every time a story closes, one short table
from a single `GET /api/backlog/story/<conductor id>/linked`: one row per driven story with its
column, whether a window is open and what it is doing, what it waits on, and who it is waiting for
— *you, in K1272-…* or *K1272*. Then, in one line, what happens next.

## 11. Close

When the watch says every driven story is in `Review` or `Done`, or when the run stops on one of
the reasons in `modes.md`, Log it on the conductor. When every driven story made it, move the
conductor's own post-it to `Review` too (`PATCH /api/backlog/story/<conductor id>` with
`{"state": "Review"}`) — it closes with them, by the user's hand. Then say, in the user's language — the two
headings too — and nothing after it:

**What I did** — story by story: merged or not, whether the tests were green, what the fresh pair
of eyes said, how the counter-check came out.

**What is left for you** — the assumptions taken alone, so he can overturn any of them with
`/k0-discuss`; anything left unmerged and what it needs; whatever the repairs did not fix; and that
the stories are in `Review` waiting for him to press `Done`, the conductor's post-it with them.

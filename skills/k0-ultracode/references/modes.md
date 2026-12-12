# How much rope, how hard, and when the plans are made

Asked once, in §3 of `/k0-ultracode`. One `AskUserQuestion` with all of them in it, and no
`preview` on any option — a single-choice question with a preview loses the free-text box, and
this is the moment the user is most likely to want to type something of his own. The third
question is only asked on an epic: a single story has one plan, and it is made where it is made.

## How much rope

**`interactive`** — everything passes the user. On an epic: every session is launched only after
he has seen which one and why, every plan is approved by him in its own window, every story is
merged only after he has said so. On a single story: each assignment is shown as it lands, each
question an agent brings back is asked while it is still warm, each conflict is his to settle.

**`checkpoint`** (the default) — the stops that matter and no others. On an epic: the plans,
approved by him in the window of each story; a merge that conflicts; the tests still red after the
last repair. Between them the conductor carries on by itself and only reports. On a single story:
the cut into assignments before any agent starts, the moment before the story goes into the
branch, and a red test run.

**`autonomous`** — no stops. On an epic the sessions are started with every permission skipped
(`permission_mode: bypassPermissions`), the user's own way of running Claude, because nobody is
sitting at those windows to approve anything: each one writes its plan, stores it without a plan
mode to leave, and goes on to the work. Questions a session cannot settle still come to the user,
because they are his — the conductor answers alone only what touches no standing decision, and
writes each such answer down as an assumption. It stops early for three things and nothing else:

- an answer that would contradict a decision that is still standing;
- a conflict that the session that made it could not resolve;
- the tests still red after the last repair attempt.

Autonomous means autonomous. A mode that asks anyway is the mode the user did not choose, and the
question that could have waited for the final block should have waited for it.

## How hard

| | at work at once | repair attempts | the fresh pair of eyes |
|---|---|---|---|
| `light` | 2 | 1 | one agent |
| `medium` (default) | 3 | 2 | one agent |
| `hard` | 5 | 2 | two agents, a lens each — the decisions, correctness — and a third asking what the plan forgot |

On an epic *at work at once* counts **sessions**: windows that are planning or building right now.
A session parked with its plan stored, waiting for the stories it depends on, does not hold a
place. On a single story it counts agents.

The numbers are ceilings, not targets: three places do not mean three sessions, and an epic whose
next step is one story is done by one. A fourth waits for a place rather than starting.

Nothing here loops until it runs out of things to find. The repair attempts are spent and then the
run says what is still broken — that is the difference between this and a run that never ends.

## When the plans are made (epic only)

**`as they come`** (the default) — a story is planned when it can start: the stories it waits on
are in `Review` or `Done`. Its session plans it and, the plan approved, builds it. Fewer plans
written against code that is about to change under them.

**`all first`** — every story without a plan gets a planning session straight away, up to the
places above, whatever it waits on. The user answers the questions of all of them in one sitting —
which is the point: the questions come first and the rest of the run needs him as little as
possible. A story whose plan is stored and whose dependencies are not ready is parked until they
are; then the same session builds it.

Either way the questions are better asked early than late, and a session that can ask one now
should not save it for the middle of the work.

## Saying it back

One line to the user, and the same line into the conductor's Log, before anything starts:

> checkpoint, medium, as they come: three sessions at a time, two repair attempts; you approve each
> plan in its own window, and I come back when the epic is in Review or when something needs you.

A run picked up cold reads that line first and keeps the contract the user agreed to, rather than
choosing a new one on his behalf.

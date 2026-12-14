# The lines the conductor and its sessions say to each other

The conductor and the sessions it drives never share a conversation. What they share is the Log of
each story, and a handful of lines in it that begin with `[ultrawork]`. The conductor's watch
(`watch.mjs`) prints those lines and nothing else from the Log, so the protocol is exactly this
list: a line that is not on it is a session talking to itself, and nobody acts on it.

Every line is written with the story's own Log call:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID/log" \
  -H 'content-type: application/json' -d @"$SCRATCH/k0-log.json"     # {"text": "[ultrawork] …"}
```

## Written by the conductor

Ultrawork was called Ultracode before: a Log written then says `[ultracode]` where these lines say `[ultrawork]`, and is read the same way.

| Line | When |
|---|---|
| `[ultrawork] driven by <conductor session name> · <contract line>` | on the story, just before its session is started — it is what tells `/k0-plan` and `/k0-work` they are driven |
| `[ultrawork] merged <short sha> · tests <green\|red> · eyes: <one line>` | on the story, after §7 of the skill |
| `[ultrawork] closed · in Review` | on the story, after the counter-check |
| `[ultrawork] contract: <line>` · `[ultrawork] launched K42 (plan\|work)` · `[ultrawork] K42 closed …` · `[ultrawork] assumption: …` | on the conductor's own post-it — its Log is the run |

The session name in the first line is the one `ListAgents` gives this session on its first line
("This session is …"): it is the address a driven session uses to write back with `SendMessage`.

## Written by a driven session

| Line | Means | The conductor does |
|---|---|---|
| `[ultrawork] planned` | the plan is approved and stored on the story | builds it now if it can start, or parks it |
| `[ultrawork] question: <the question>` | something only a person can settle, and the session is still waiting | tells the user which window; in `autonomous` may answer itself (see `modes.md`) |
| `[ultrawork] ready-to-merge · <files, briefly>` | the work is done in its worktree, nothing merged | merges it — §7 of the skill |
| `[ultrawork] repaired · <what>` | a repair the conductor asked for is committed | runs the tests again |
| `[ultrawork] blocked: <why>` | cannot go on | tells the user; spends a repair if one is left |

A driven session still talks to the user in its own window as it always does — questions,
plan approval, anything. These lines are not a replacement for that; they are how the conductor
knows without reading the window.

## Messages, not lines

The conductor speaks to a driven session with `SendMessage`, to the name k0 gave the window
(`K42-Title`, the same one `ListAgents` lists). It does so for three things only: *build it now*
(`/k0-work K42`), *bring the base branch into your worktree and resolve the conflict*, and *repair
this*. Never to ask whether it has finished — the watch already says. A message arrives in the
other session as a request from a teammate; a session in another permission mode may hold it for
the user to approve, and then the conductor tells the user which window is holding it.

A driven session may write to the conductor the same way, by the name in its `driven by` line —
useful for something the conductor should hear sooner than the next look. The Log line is still
written: the message is a nudge, the line is the record.

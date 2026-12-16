---
name: k0-done
description: Closes the k0 story this session is working on — or the one named — and does it the safe way from inside a session, where Done cannot be pressed there and then because it shuts the very terminal still writing: the story stays in Working and closes by itself, window and all, as soon as this session has finished its last answer. If the story has never been counter-checked, or something changed after its last counter-check, it runs /k0-verify first, so this one command is both, unless told "now" or "subito". k0 refuses the close while a decision found broken is still standing, and then the story comes back to the user in Review. Use this skill when the user types "/k0-done" or "/k0-done K42", or says "close the story", "mark it done", "we're done here, close it", "chiudi la storia", "segnala come fatta", "abbiamo finito, chiudi". Do not use it to check the work against the decisions on its own (that is /k0-verify), and never close a story the user did not ask to close.
---

# /k0-done [key] [now | subito]

Closes a story. With no key, the story is the one this session is attached to.

The same thing is a one-liner for any skill of any project that wants to end its round by closing
the story — see *From a skill of your own*, below.

## 1. Which story, and can it close

```bash
PORT="${K0_PORT:-4319}"
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/finish" \
  -H 'content-type: application/json' -d "{\"pid\": $$, \"dry\": true}"
```

With a key, send it with its repository instead of `pid` — `"key": "K42", "repo": "$REPO"` — where
`REPO` is the main checkout: `git rev-parse --path-format=absolute --git-common-dir`, without the
trailing `/.git`.

`$$` is the number of the shell this command runs in, and that shell is a child of this session:
k0 walks up from it to the session and from the session to its story. Nothing to look up by hand,
and nothing to guess.

- `curl` cannot connect → k0 is not running. Say so (`k0-board start`, or the tray icon →
  *Restart*) and **stop**.
- `{"enabled": false}` → the backlog is switched off in k0's settings. Say so in one line and **stop**.
- `"nothing": true` → this session is not on any story. Say so and **stop**; never close a story you
  picked yourself.
- `"already": true` → it is already done. Say so and stop.
- The story is `Postponed` or `Discarded` → it was put aside, not finished. Say so with its reason
  and ask once whether he really means to close it as done; that is the only question here.
- `"ok": false` → k0 would refuse: its `error` says which decision a counter-check found broken.
  Say it in the user's words and offer to put it right — **do not try to close**.

## 2. The counter-check, when it is missing or out of date

`"verified": false` means the story has decisions and no counter-check that still holds: none was
ever run, or — with `"stale": true` — a decision, a commit or an uncommitted file changed after the
last one. The commit may be another session's in the same repository; check again anyway. Then say
in one line which of the two it is and, unless the user said `now` or `subito`, run `/k0-verify` on that story first and follow it to
the end. If it finds a decision broken, stop there: the close would be refused anyway, and what is
broken is what the user needs to hear.

With `now` or `subito`, or `"verified": true`, go straight on. Nothing is forced: a story with no
decisions, or one checked and unchanged since, is closed without ceremony.

## The UAT, when there is one

Read `uat` in the story (`GET /api/backlog/story/<id>`). With steps failed, waiting for the user or never
tried, say so in one line with their number — *the UAT has 2 steps that failed and 5 not tried* — and
close all the same: it warns, it never refuses. `null` → say nothing about it.

## Before closing a handover — tell the sender

When the story's body has a `## Handover` section, report to the sender before closing, as
*Receive → At the end* in `/k0-handover` says: what was done, how to verify it from the sender's
side, what is left — as one `[handover] from <THIS_KEY> · done: …` line in the
**sender story's** Log, whether the sender's session is open (its watch wakes it) or closed.

## 3. Close it

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/finish" \
  -H 'content-type: application/json' -d "{\"pid\": $$, \"by\": \"/k0-done\"}"
```

(With a key: `"key"` and `"repo"` again, in place of `pid`.)

- `"scheduled": true` → the ordinary answer from inside the story's own session. Tell the user in
  one line that the story closes, and this window with it, as soon as this answer is finished.
  Then finish the answer — whatever closing block the user's instructions ask for comes last as
  usual — and do nothing else: no further tool calls, nothing that keeps the session busy.
- `"done": true` → closed at once (asked from another session, or with `"when": "now"`). Say so.
- HTTP 409 → refused: say why, as in step 1.

If the session is still waiting on something when it finishes — a question, a permission — the
story waits with it. If a decision is found broken in between, k0 does not close it: it puts the
story in Review, leaves the window open and writes the reason in the story's Log. Pressing Done or
Close on the post-it in the meantime withdraws the wait: whatever the user pressed wins.

## From a skill of your own

Any skill, in any repository, can end by closing its story with one line. It does nothing, and
breaks nothing, on a machine where k0 is not running:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/finish" \
  -H 'content-type: application/json' -d "{\"pid\": $$, \"by\": \"my-skill\"}" || true
```

`k0-board done --by my-skill` does the same where the `k0-board` command is installed, and answers
in one line with an exit code a script can branch on: 0 closed or closing, 2 refused, 3 nothing to
close here.

## Rules

- **Close only what the user asked to close.** No key and no session on a story → stop, never pick.
- **Never get round a refusal.** A broken decision is answered by putting it right and running the
  counter-check again, or by the user superseding the decision through `/k0-discuss` — never by
  closing anyway, and never by recording `na` against it.
- **Do not press Done any other way.** No `PATCH` with `completed`: from inside the session it
  would shut this window before the answer is written.
- Talk to the user in their language.

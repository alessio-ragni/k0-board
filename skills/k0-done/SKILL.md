---
name: k0-done
description: Closes the k0 story of this session, safely from inside it, after the counter-check when one is missing. Use for "/k0-done", "close the story", "mark it done", "chiudi la storia", "abbiamo finito, chiudi". Never close a story the user did not ask to close.
allowed-tools: Bash(curl -sS --max-time 10 --data-binary @- http://127.0.0.1:4319/api/backlog/*)
---

# /k0-done [key] [now | subito]

Closes a story. With no key, the story is the one this session is attached to.

The same thing is a one-liner for any skill of any project that wants to end its round by closing
the story — see *From a skill of your own*, below.

## 1. Close it, if nothing stands in the way

What was written after the command: $ARGUMENTS

k0 was asked while this skill was opening, and answered:

```!
curl -sS --max-time 10 --data-binary @- http://127.0.0.1:4319/api/backlog/finish/${CLAUDE_SESSION_ID} <<'K0_WORDS'
$ARGUMENTS
K0_WORDS
true
```

**Do not ask again.** It closed the story if nothing stood in the way: the one named after the command,
or this session's own. `now` or `subito` let it go past a missing counter-check; any other word made it
only look, because it may be a condition — read it, see to it, then §3 closes.

Only when there is no answer up there (the command is there instead, or nothing), ask by hand:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/finish" \
  -H 'content-type: application/json' -d "{\"pid\": $$, \"by\": \"/k0-done\", \"dry\": \"unless-ready\"}"
```

With a key, `"key": "K42", "repo": "<the main checkout>"` instead of `pid`.

- `"scheduled": true`, or `"done": true` for a story that is not this session's → done: go to §3 for
  what to say, and call nothing. This is the ordinary case.
- `"dry": true` → something has to be seen to first: what follows says what, then §3 closes it.
- `curl` cannot connect → k0 is not running. Say so (`k0-board start`, or the tray icon →
  *Restart*) and **stop**.
- `{"enabled": false}` → the backlog is switched off in k0's settings. Say so in one line and **stop**.
- `"nothing": true` → this session is not on any story. Say so and **stop**; never close a story you
  picked yourself.
- `"already": true` → it is already done. Say so and stop.
- `"state"` is `Postponed` or `Discarded` → it was put aside, not finished. Say so with its reason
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

It comes in the answer, as `uat`. With steps failed, waiting for the user or never
tried, say so in one line with their number — *the UAT has 2 steps that failed and 5 not tried* — and
close all the same: it warns, it never refuses. `null` → say nothing about it.

## Before closing a handover — tell the sender

With `"handover": true` in the answer, report to the sender before closing, as
*Receive → At the end* in `/k0-handover` says: what was done, how to verify it from the sender's
side, what is left — as one `[handover] from <THIS_KEY> · done: …` line in the
**sender story's** Log, whether the sender's session is open (its watch wakes it) or closed.

## 3. Close it

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/finish" \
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

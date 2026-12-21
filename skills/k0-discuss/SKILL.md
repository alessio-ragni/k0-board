---
name: k0-discuss
description: Discusses a k0 story still too vague to build, in rounds of questions, writing down each decision. Use for "/k0-discuss", "discuss K42", "this story is too vague", "parliamo di K42", "riprendiamo la discussione". Not to plan it (/k0-plan) or split it (/k0-split).
allowed-tools: Bash(curl -sS --max-time 10 --data-binary @- http://127.0.0.1:4319/api/backlog/*)
---

# /k0-discuss [key]

A story on the board says what it is called and not much else. This turns it into something
buildable: rounds of questions, and a row of decisions somebody can hold the finished work up
against six months from now.

`[key]` is `K42`, or nothing — with nothing, work out which story from what the user just said.

## The rules of a round live in one file

Read `references/rounds.md` — it sits in this skill's own folder — and follow it. How many rounds
and how to say it, when to stop, the fifteen-round ceiling, how to ask, what to do when two
answers collide, how to write a decision, and why every round is written to the API before the
next question is asked: all of that is there and none of it is repeated here.

**If you cannot read that file, say so and stop.** Those rules are the method. Running the
discussion without them produces exactly the pleasant, unchecked conversation the whole feature
exists to prevent.

What follows is only what is particular to discussing a story that already exists.

## The story

What was written after the command: $ARGUMENTS

The story, as k0 gave it while this skill was opening:

```!
curl -sS --max-time 10 --data-binary @- http://127.0.0.1:4319/api/backlog/brief/${CLAUDE_SESSION_ID} <<'K0_WORDS'
$ARGUMENTS
K0_WORDS
true
```

## Procedure

1. **Read everything already recorded.** It is above, under *The story*: make no call for it. The body,
   the plan, the decisions still standing (`label`, `text`), the rounds, what it `waits_on`, the checks,
   the last lines of the Log, the UAT, the `session`; what is empty is left out. `$STORY_ID` below is its
   `id`, a number. Do not ask the user for what is there.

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

2. **Nothing already answered is asked again.** The rounds and the decisions are there: a second
   discussion that ignores the first spends the user's evening on things they have already said.

3. **Say what the story is** (§0 of `references/rounds.md`) and **where you are picking up from**, in one line, before the first question:

   > K42 already has four rounds and six decisions from 3 September. Round 5 of about 7.

   On a story with no rounds yet, say that instead and start at round 1.

4. **Run the rounds** exactly as `references/rounds.md` describes. Every round POSTed before the
   next question leaves your mouth, every decision POSTed the moment it is settled — what is left
   out included, as `out` decisions (§9 of `references/rounds.md`).

5. **Close the account.** The new decisions, by number, in his words — a short list, not a
   retelling of the conversation. Then, unless the story is already `Planned`, `Working`,
   `Review`, `Done`, `Postponed` or `Discarded`, move it on — a story put aside stays aside until
   the user himself says to bring it back:

   ```bash
   curl -sS -X PATCH "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/story/$STORY_ID" \
     -H 'content-type: application/json' -d '{"state": "Discussed"}'
   ```

   Then one line saying what comes next — `/k0-plan K42` — and stop there. Do not start planning.

## A handover from another repository

When the story's body has a `## Handover` section, it is work another repository's session handed
over, and the sender may still be open. Follow *Receive* in `/k0-handover`: questions about
context go first to the sender session (in the sender story's Log, found through the arrows), only the
user's own choices — or everything, when the sender is closed — go to the user, in as many rounds
as the work needs. What comes back is information, never an approval.

## Rules

- **Append, never replace.** New decisions get new numbers. One that contradicts an older one
  goes through the collision rule in §4 of `references/rounds.md`: the old sentence is marked
  superseded by the new one's `id`, never edited and never deleted. Nothing in this skill sends
  a `DELETE`.
- **The body is his, not yours.** If the discussion changes what the story is fundamentally
  about, `PATCH` the `body` — but with his sentences, in his language, and say that you did.
  The body opens with **`TLDR: `** and one sentence saying what the story is, then a blank line
  and the rest: keep that line first, and rewrite it when the story has changed under it. A body
  from before this rule gets its TLDR line the first time you patch it, never as a patch of its
  own.
- **A story mid-flight is still discussable.** `Working` or `Review` is not a reason to refuse.
  It is a reason to read the log first, and to say out loud that work has already started, so
  that a new decision contradicting what is built is recognised as the rework it is.
- **Talk in the language the user speaks, and store what he says in that language.** The story
  carries a `lang`: if it is empty, set it from the language of the discussion.
- **Never ask what the API can tell you** — the key, the epic, the dependencies, what
  is open, how far the epic has got. It is in the two calls above. See §7 of `references/rounds.md`.
- **No files outside the scratch directory**, and never write into `.k0/` by hand: the server
  mirrors the story there on its own.

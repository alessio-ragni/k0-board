---
name: k0-uat
description: The UAT of a k0 story — Claude tries the finished product for real, step by step, with a picture of each, and asks the user only what needs a person. Use for "/k0-uat", "do the UAT", "try it for real", "fai l'UAT", "prova tutto tu", "fammi vedere che funziona". Never start it unasked. Not the decisions (/k0-verify) nor the automatic tests.
allowed-tools: Bash(curl -sS --max-time 10 --data-binary @- http://127.0.0.1:4319/api/backlog/*)
---

# /k0-uat [story key | a UAT file]

`/k0-verify` asks whether the work does what was decided, and answers from the code. A UAT asks
whether the thing works in somebody's hands, and answers by using it. **You are those hands.** A UAT
handed back for the user to carry out, step by step, is this skill failing: they come in only where a
person is needed, and can always choose to do a step themselves.

It is never compulsory and never starts by itself. Small stories do without one.

## 1. The story, and the UAT it has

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

Then its UAT, in the same command once you know the `id`, or in the next one:

```bash
curl -sS --max-time 30 "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/story/$STORY_ID/uat"
```

`$SCRATCH` is the session's scratch directory.

- `{"none": true}` → write it (§2), then carry on with §3.
- `draft` → finish writing it, then §3.
- `ready` or `running` → §3, from the first step that is `todo` or `doing`. What is `pass` is not
  tried again, whoever ticked it.
- `waiting` → only steps for the user are left: list them, each with where to go and what to look at.
- `finished` → say how it went in two lines. Offer to try again what is a `fail`.
- **A file was given** → bring it under the story (§2, *From a file*) and stop there: run it only if asked.

Put the run on tasks, one per part, if `TaskCreate` is among your tools.

## 2. Writing it

From the story's plan and decisions, the code and the product itself, **in the user's language**.

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/story/$STORY_ID/uat" \
  -H 'content-type: application/json' -d @"$SCRATCH/k0-uat-new.json"
```

```json
{ "title": "The shop, before it opens",
  "intro": "Two people: **Anna** buys, **Bruno** runs the shop. On `http://localhost:8084`.",
  "risks": "It writes on the test shop. One email goes to anna@example.com. Nobody else sees anything.",
  "restore": "Empty the cart, switch “Sales” off.",
  "state": "ready",
  "parts": [ { "title": "Buying", "about": "With the test card.", "restore": "",
    "steps": [ { "action": "In `http://localhost:8084/shop` press **Buy** on the first thing",
                 "expect": "A receipt with its price", "actor": "Anna", "touches": "test" } ] } ] }
```

- **One gesture, one thing to see.** `action` is something a person does; `expect` is something that is
  either on the screen or is not. "Check that it works" is neither.
- k0 numbers them 1.1, 1.2… Never write a number or a letter in the text yourself.
- `actor` is the person who does it, by the name `intro` gives them; empty when there is only one.
- `touches`: `nothing` for looking, `test` for what writes only on things made for the trial, `real`
  for anything else that writes, sends, pays, or changes something for other people.
- **Prefer test data, always.** Find or make people and things for the trial, call them by name in
  `intro`, and say in `restore` how they go away. A `real` step is there only when there is no other way.
- **A step only a person can do** — a judgement, their phone, a sound — is written as theirs from the start:
  `"state": "blocked"` with a `note` saying what to look at and what to answer. The window calls it *For you*.
  Keep them few: if a screen can tell, it is yours.
- Signing in is `nothing`.
- An `expect` that is your reading of a loose word (*at once*, *easy*) and not a decision is worth a question
  before the run, or it ends as a `fail` nobody can judge.
- Putting things back goes in `restore`, not in a step, unless the button that does it is part of what is tried.
- Looking at somebody else's site (a download page, a sign-in page) is `nothing`, as long as nothing is sent.
- `risks` says in plain words what is written, what is sent and to whom, what others may notice, and
  what cannot be undone. With nothing but `nothing` steps it stays empty.
- Parts follow what a person does, not the code. Five to ten minutes each. The start of one does not
  depend on a step that may fail in another, where that can be helped.
- Say what cannot be tried here, and why, in the `about` of the part it would be in.

**Changing it**: fetch it, edit what came back, post it whole, **with the `id`s**. How a step went is
kept; a step whose words changed is to be tried again; once anything has been tried no number moves
and new steps go last. Never delete it to write it again.

**From a file**: turn its tests into parts and steps — a file numbered by letters becomes 1, 2, 3 —
keep every step and its meaning, and give `state` and `by: "user"` to what is already marked as done.
Leave the file where it is and say that the story's UAT is now the one that counts.

## 3. Before the first step

1. **The right product.** Find the address that serves the finished work and make sure of it: the port
   from the project's own configuration, the process listening on it, something on the page that only
   the new work has. Never a session's worktree, whose copied `.env` answers on the base repository's
   port. Nothing running → start it the way the repository does, and stop it at the end if you did.
2. **The risks.** When there are any and `risks_accepted_at` is empty, show them in a few lines and ask,
   once: go, or not. The user may also press *Accept the risks* in the UAT. On a yes in the chat:

   ```bash
   curl -sS --max-time 30 -X POST "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/story/$STORY_ID/uat/accept" \
     -H 'content-type: application/json' -d '{"accepted": true}'
   ```

   Only ever on a yes from the user to these risks: a plan approved or "go on" said about something
   else is not one. k0 refuses (`409`) to let you do a step that writes before it. Ask before the
   first step and wait for the answer; on a no, do the steps that touch `nothing` and leave the others.
3. **The browser**, through Chrome DevTools MCP, **visible**, so that it can be followed. Where the
   user's own instructions say how a browser is driven (a profile, a command that opens it), they
   decide. Never their personal browser. One that is already running without a window, and shared with
   other sessions, is used as it is: say in one line that this time only the list can be followed, and how
   to see the browser too. A browser that is there and does not answer is not stopped, nor taken from
   somebody else: say what it said, and what would free it. No browser tools at all → say so in one line, do what can be
   done without (a command, an API, the simulator), and mark the rest `blocked`.
   Other sessions may be in the same browser: open pages of your own, and touch and close only those.
4. **One person, one context.** The first uses the browser as it is, where they may be signed in
   already — unless the UAT is about somebody who was never there, who needs an `isolatedContext` too;
   every other one gets pages with an `isolatedContext` named after them. Two people at once
   are two pages you go back and forth between: that is yours to do, not the user's.
5. **Signing in.** Open the page first and look: often they already are. A test account the project
   keeps in its `.env` is yours to use: read it at the moment of typing, never print it. A
   password met anywhere else — in the code, in a note — is not yours to use. Otherwise
   bring that page to the front, say who has to sign in and where, and **stop and wait**. The step that
   needs it is `blocked` meanwhile, with who has to sign in as its note; put it back to `doing` when they
   say it is done, and go on from there.
   **Know before the first step whether somebody will have to sign in**: nobody can in a browser without a
   window. When it is so, ask with the risks, once, for a browser they can see, by the command their
   instructions give; restarting one that other sessions are using is for them to decide. Never ask for a password or a code in the chat.

## 4. Step by step

For each step, in order:

```bash
curl -sS --max-time 30 -X PATCH "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/uat/step/$STEP_ID" \
  -H 'content-type: application/json' -d '{"state": "doing"}'
# the gesture, then look
curl -sS --max-time 30 -X PATCH "http://127.0.0.1:${K0_PORT:-4319}/api/backlog/uat/step/$STEP_ID" \
  -H 'content-type: application/json' -d @"$SCRATCH/k0-step.json"   # {"state": "pass", "note": "…", "shot": "1.4.png"}
```

`$STEP_ID` is the step's `id`, not its number. The user is watching the list: write each step down when it
has been done, a few at a time at most, never all of them at the end.

| state | when |
|---|---|
| `pass` | you did it and **saw** what `expect` says |
| `fail` | you did it and something else happened |
| `blocked` | you could not do it: it needs a person, or something that is not there |
| `skip` | it does not apply any more; say why |

- **Never `pass` what you did not see.** Not from the code, not because the one before worked, not
  because a test covers it.
- `note` is one sentence in the user's language: what was on the screen; for a `fail`, what came
  instead; for a `blocked`, exactly what is needed. No passwords, codes, or details of real people.
- **A picture of every step with something to see**, and of every `fail`: the user was not there, and k0 shows
  them one at a time (*Pictures* in the UAT), each with what was done and how it went. `shot` is its
  name, in the folder named by `pictures` in what `/uat` answers (`mkdir -p` it), called after the step, `1.4.png`.
  Where the browser may only write somewhere else, save it there and move it.
  Cut it as close as it can be to what the step is about — the smallest element that holds it
  (`take_screenshot` with its `uid`), never the page — and 700 px wide at most; the whole window for a `fail`. Never of a page with a
  password, a code, or somebody's real details on it. They stay on this computer, and go 30 days after the story is closed.
- **Say where to look.** k0 draws a red number on each thing to look at, and its words under the picture. Beside
  `1.4.png` write `1.4.json`: `{"look": [{"x": 24, "y": 80, "w": 210, "h": 32, "says": "The total, with the discount"}]}`,
  in the picture's own pixels. One thing, two when the step is about both, three at most; `says` is six words at
  most, in the user's language, and names what is seen, not what was done. Draw nothing on the picture yourself.
  In a browser, `evaluate_script` with the `uid` of what was photographed and then of each thing gives the numbers:

  ```js
  (box, ...things) => { const b = box.getBoundingClientRect(), d = devicePixelRatio
    return things.map(t => { const r = t.getBoundingClientRect(); return { x: (r.x - b.x) * d, y: (r.y - b.y) * d, w: r.width * d, h: r.height * d } }) }
  ```

  A mark that falls on the wrong thing is worse than none: when in doubt, leave it out.
- **Pictures are for the user, not for you.** What the page says in words (a snapshot, a script that reads the
  text) is your proof; open a picture only when the thing to judge is how it looks.
- **Few rounds.** Each command reads the whole conversation again, and that is what a UAT costs, far more than
  its pictures. Do together what can be done together: one script for several gestures, looks and pictures,
  and the writing down of those steps in the same command. Alone stay the steps that may surprise, and the `real` ones.
- **Something that works but is not right** — a title cut off, a button hard to find — is still a `pass`:
  say it in the note, and again at the end.
- **A phone** is the page made as narrow as one (`emulate`, 390 × 844), not the window dragged small. A
  page with smooth scrolling is still moving when the next command runs: wait until it has stopped before
  you look, and make sure that you really got to where the step says.
- **A `real` step waits for its own yes**, risks accepted or not: say what it is about to touch and ask.
  The same when a step marked `test` turns out to be in front of something that is not test data: stop
  before the gesture, and correct its `touches`.
- Look at the console and at failed requests when something is odd: the cause goes in the note.
- **Do not stop at a `fail` or a `blocked`.** Go on with every step that does not depend on it.
- **Do not repair anything while you go.** The user says what is to be put right. Then do it the way the
  story's work is done, and try again the steps it touches, `pass` ones included: put them back to
  `todo` first.
- What the user writes about a step comes quoted with its number, `> 2.3 …`: it is about that one.
  Where they change what is wanted, change the step's words too. A new rule for the product is a
  decision, written as §5 of `../k0-discuss/references/rounds.md` says.
- A step the user ticked is theirs. Read the UAT again at the start of every part.

## 5. The end

When nothing more can be done alone:

1. put things back as `restore` says, unless the user still has steps to do on them, and say which. Before
   anything that deletes more than one thing, look that all of it is the trial's own;
2. close the pages you opened and what you started;
3. tell the user, shortly: how many steps went well; **each `fail`**, with its number and what happened;
   what works but is not right, a line each; then **one list of what needs them**, each with its number, where to go and what to look at. The
   window shows the rest: do not repeat it. Nothing goes in the Log: the steps and their notes are on the story.

When they have done theirs, pick up from what is left. A `fail` does not stop a story from being closed;
it is said out loud before it is.

## Rules

- The UAT lives in k0. No UAT file, in this repository or any other.
- Never edit what a step says to make it pass.
- Never set the story's state, and never press Done.
- Driven by a conductor (`[ultrawork] driven by` in the Log): write the UAT and leave it `ready`. Running
  it is for the user to ask.

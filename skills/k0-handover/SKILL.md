---
name: k0-handover
description: Hands work over to another repository as a k0 story — never as a file. The session that finds work belonging to another repository creates the story on that repository's board with all the context, draws the arrow from its own story to the new one, and answers with the story itself; the session that later works the story asks its questions to the sender session first, and tells it what was done at the end. Use it the moment a session realises that something has to happen in another repository (a migration to apply, a change to an API, a key to rotate), whether or not the user asked for it, and when the user says "/k0-handover", "hand this over to import", "pass it to extract", "this needs a change in one-vp", "fai un handover a X", "passa a import", "serve una modifica in extract", "manda a one questa cosa". The receiving side is read by /k0-discuss, /k0-plan, /k0-work and /k0-done when the story they are on carries a `## Handover` section. Replaces the old handover-write and handover-from-repo skills and the docs/backlog/handover/ files: never write one of those again.
---

# /k0-handover [repository] [what]

A handover is **a story on the board of the repository that has to do the work**. Not a file, not
a block of text to paste: a story, with everything the other side needs written into it, an arrow
from the story that waits on it, and two sessions that talk to each other while the user only
hears what is theirs to decide.

There are two sides. **Send** runs in the session that found the work. **Receive** runs in the
session opened on the story, through `/k0-discuss`, `/k0-plan`, `/k0-work` and `/k0-done`.

## Send

### 1. k0 has to be on

```bash
PORT="${K0_PORT:-4319}"
curl -sS --max-time 10 --get --data-urlencode "repo=$TARGET" \
  "http://127.0.0.1:$PORT/api/backlog" -o "$SCRATCH/k0-target.json"
```

`curl` cannot connect → say in one line that k0 is off and has to be started (the k0 app, or the
tray icon → *Restart*), and **stop**. There is no fallback: no file, no note for later. The
stories live in k0's database; the `.k0/` files in each repository are only its readable copy.
`{"enabled": false}` → say that the backlog is switched off in k0's settings and stop.

### 2. Who is sending

- **This session's name** is the first line `ListAgents` gives ("This session is …"). When it
  starts with a key (`K1616-Incarico-300`), that is the sender story. Otherwise ask k0:
  `POST /api/backlog/finish` with `{"pid": $$, "dry": true}` (see `/k0-done`) names the story this
  session is on, if any.
- **The sender repository** is the main checkout:
  `git rev-parse --path-format=absolute --git-common-dir` without the trailing `/.git`.
- A session on no story can still hand over: the new story then has no arrow, and its
  `## Handover` section says the sender session's name only.

### 3. Which repository receives it

`$TARGET` is an absolute path. The user's repositories sit side by side in `~`: a short name
(`import`, `extract`, `one-vp`) is `~/<name>` or `~/astika-<name>`, whichever is a git repository.
If two could be meant, ask once. Never the sender repository itself: that is a story, `/k0-story`.

### 4. Not twice

Read the target board (the file saved in step 1) with `node`, printing only open stories (`state`
not `Done`, `Postponed`, `Discarded`) whose title or body shares the subject's words. If one is
plainly the same thing, **do not create another**: append to it (`POST /story/:id/log` with what is
new) and draw the arrow to it. Say which one you used.

### 5. Write the story

The story has to stand on its own: the session that opens it may know nothing else, and the sender
may be closed by then. **Everything goes in.** A thin handover makes the other side guess, and a
guess made in another repository costs twice.

- **`title`**: 2 to 4 words, capitalised, joined by dashes: `Migration-Accesso-Consulenti`.
- **`lang`**: the user's language (`it` for him).
- **`body`**: opens with `TLDR: ` and one sentence saying what has to happen. Then:

```markdown
## Handover
- From: <sender repository folder> · <sender key, e.g. K1616> · session <sender session name>
- Why: <why the sender needs it, what waits on it — a release, a feature>

## What is needed
<numbered, concrete: files, functions, tables, keys, commands>

## Already done and decided
<what the sender has done (files written, migrations drafted, tests run) and every decision the
user took that bears on it, in his words>

## How to verify
<the checks that prove it is done: queries, commands, pages, with the expected result>

## Do not touch
<what must stay as it is>

## Open questions
<what the sender does not know; "none" if none>
```

Leave out a section only when there is truly nothing for it. Paths are absolute or relative to the
target repository. Never put a secret in the story: name where it is kept.

- **`prompt`**: first line the same TLDR sentence, without the label. After a blank line:
  `Handover from <sender folder> <sender key>. Read the story's Handover section and start from
  /k0-plan — or /k0-discuss when it needs talking through first.`

Write the JSON to `$SCRATCH/k0-handover.json` and send it with `-d @file`:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/story" \
  -H 'content-type: application/json' -d @"$SCRATCH/k0-handover.json"
```

with `{"project_path": "$TARGET", "title", "body", "prompt", "lang"}`. Read `key` and `id` from the
answer.

### 6. The arrow leaves the sender

An arrow is a dependency: it goes **from the story that waits to the story it waits on**. The
sender is the one waiting, so the arrow leaves the sender story and points at the new one:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/dependency" \
  -H 'content-type: application/json' \
  -d "{\"story_key\": \"$SENDER_KEY\", \"depends_on_key\": \"$NEW_KEY\"}"
```

Never the other way round. With no sender story, no arrow. The arrow is what the other side reads
to find who sent the work and whether that session is still open, what the board reads to show the
sender as waiting, and what a release reads to find its open handovers.

Write one line in the sender story's Log too: `[handover] → <NEW_KEY> <target folder>: <TLDR>`.

### 7. Start it only if the user switched that on

```bash
SETTINGS="${K0_DESK_HOME:-$HOME/.k0-desk}/settings.json"
node -e 'try{process.stdout.write(String(!!JSON.parse(require("fs").readFileSync(process.argv[1],"utf8")).handover_autostart))}catch{process.stdout.write("false")}' "$SETTINGS"
```

`true` → start the story's session in Plan:

```bash
curl -sS --max-time 30 -X POST "http://127.0.0.1:$PORT/api/backlog/story/$NEW_ID/start" \
  -H 'content-type: application/json' -d '{"command": "k0-plan", "permission_mode": "plan"}'
```

`false` (the default) → do not start anything: the user starts it from the board.

### 8. Answer with the story

One line in the user's language — the story's key is a link in k0:

> Handover → **K1720 Migration-Accesso-Consulenti** in astika-import (Backlog). K1616 waits on it.

Add *and its session is running* when step 7 started it. Then **stop doing anything about it**. The
receiving session will write to this one with `SendMessage` when it has questions and when it has
finished; those messages arrive by themselves. Never poll and never ask the other side whether it
is done.

When its messages arrive: answer its questions from what this session knows; ask the user only
what is genuinely his to decide, and forward his answer. When the final report comes, check what it
says can be checked from here, write one line in this story's Log
(`[handover] ← <KEY> done: <one line>`), and carry on with whatever waited on it.

## Receive

Read by `/k0-discuss`, `/k0-plan`, `/k0-work` and `/k0-done` when the story they are on has a
`## Handover` section in its `body` (`### Handover` in the `.k0/` file, where headings in prose
go one level down).

### Find the sender

```bash
curl -sS --max-time 30 "http://127.0.0.1:$PORT/api/backlog/story/$STORY_ID/linked" -o "$SCRATCH/k0-linked.json"
```

The sender is the story in the chain that waits on this one, in another repository (the `From:` line
names its key). From the listing take its `repo_name`, `state` and `session_alive`; its session's name
is `<KEY>-<Title>`, the same one `ListAgents` lists.

### Questions go to the sender first

- **Questions about context** (what exactly is wanted, why, what the sender already did, what it
  expects back): ask the sender session with `SendMessage`, to its name, when `session_alive` is
  true. Its first line says what it is about:
  `Handover <THIS_KEY> (<this folder>) — question: …`. Pass `notify_when_idle: true` so this session
  hears when the sender has answered. A session in another permission mode may hold the message
  for the user: if no answer comes, ask the user instead and say which window holds it.
- **Choices that are the user's** (scope, trade-offs, anything touching money, data, people) go to
  the user, whatever the sender says.
- **Sender closed**: everything goes to the user.
- **How many rounds**: as many as the work needs. A small, clear handover may need none; one that
  changes behaviour needs real rounds — `/k0-discuss` exists for that, and some handovers are
  only ever a discussion with the user. Never one token question to look thorough, and never a
  guess written as a decision.
- Every exchange with the sender gets one line in this story's Log:
  `[handover] asked <SENDER_KEY>: … → <answer>`.

The story still starts in Plan: the plan waits for the user's approval like any other, however
much the two sessions settled between themselves.

### At the end — tell the sender

In `/k0-done`, before closing (or when the work is merged, if the story stays open): a short report
of **what was done** (commits, migrations applied, files), **how to verify it from the sender's
side**, and **what is left**, if anything.

1. Always: write it in the **sender story's** Log —
   `POST /api/backlog/story/<SENDER_ID>/log` with `{"text": "[handover] ← <THIS_KEY> <this folder>: …"}`.
2. Sender session alive → also send it with `SendMessage`, first line
   `Handover <THIS_KEY> (<this folder>) done — …`.
3. Sender session closed → the Log is all; stop there. Do not open the sender's session.

## Rules

- **Never write a handover file**, in `docs/backlog/handover/` or anywhere else, and never write
  inside the other repository: the story is the handover.
- **The arrow leaves the sender** and points at the story created for it. Always.
- **Everything into the story**: the other side may be opened days later by someone with none of
  this conversation.
- **k0 off → stop**, saying so. No fallback.
- **Never commit in the other repository** from the sending side; the receiving session works its
  own repository the usual way (`/k0-work`).
- External partners (people without a k0 board) are not handovers: write them an email.

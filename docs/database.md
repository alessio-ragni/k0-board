# The database

Everything k0 remembers between one run and the next: the stories, the sessions they are lived
through, what was decided about them, the history of both, the handful of switches the server
shares with the menu bar icon, and the dev servers it has started and is on the hook for. It is
SQLite, opened through `node:sqlite` — which is the reason Node 24 is the floor — and it is
written by `server/db.js`, the only file that talks to it.

**This is the shape the database has today.** It is not a history of how it got here: the
migrations that carry an older board forward live in the code and are of no interest to anyone
reading this. What follows is what you would find if you opened the file right now.

## Where the file is

| | |
|---|---|
| macOS and Linux | `~/.k0/k0.db` |
| Windows | `%LOCALAPPDATA%\k0\k0.db` |
| Anywhere, overridden | `K0_DB` |

`K0_DB` exists for anything that is not the server, and it is required rather than polite. Opening
this file runs every migration in it, so `server/db.js` states the rule as a permission and not as
a list of bans: **the real board may be opened by k0's own two entry points and by nothing else**,
and a copy of k0 living in a worktree may not open it at all. Everything else — a test, a script,
a one-line `node -e` — says where it wants to write, or it is refused with a sentence saying so.

It is written that way round because the other way round was not enough. It once caught only files
named `*.test.mjs`; then a copy under development imported the file with `K0_DB` unset, migrated a
running board of 323 notes out from under the installed server, and took the board down. Nothing
was lost and nothing warned: the migration did exactly what it was written to do, to the wrong
database.

The journal is in WAL mode, so the file is usually joined by `k0.db-wal` and `k0.db-shm`. All
three belong together — copying only the first copies a board missing its most recent writes.

Foreign keys are on. `node:sqlite` switches them on for every connection it opens, unlike the
`sqlite3` command line, and `server/db.js` says so out loud as well; every `ON DELETE CASCADE`
below really does fire.

## The two axes

The thing to understand before reading any of the tables: **what the work is** and **what a
session is doing** are two different questions, and they live in two different places.

- A **story** has a `state`: `Backlog` · `Discussed` · `Planned` · `Working` · `Review` · `Done`.
  Any of them may follow any other — no transition is required, and `Backlog` straight to `Done`
  is a legal thing to do. `Done` is only ever set by you.
- A **session** has a `status`: `WORKING` · `PLANNING` · `PLANNED` (a plan is on screen waiting
  for you) · `ASK` (a question is on screen) · `IDLE` (your move). All five are derived once a
  second from what Claude Code writes about the live process.

The board still draws one word per post-it, and it is the two of them put back together in one
place — the `CASE` in `STORY_COLUMNS`, which every query that returns a story is built from:
`COMPLETED` if the story is done, `BACKLOG` if it has no session, otherwise the session's own
status. It reaches the outside through `listStories`, `getStory`, `getStoryByKey`,
`storiesOfProject`, `storiesOfEpic` and `childStories`, all six of which select through it, so
there is one rule and not six to keep in step. Those seven codes are what every screen, the menu
bar icon and the colours in `web/base.css` have always spoken, and they still are. None of them is
a column: `status` is computed on every read, and `SELECT status FROM story` has nothing to answer.

## `story`

One row per note on the board. Its position in the world is `project_path`, which is the
repository the story belongs to and therefore the column it is drawn in. A **task** is a story
with `parent_story_id` set: same table, same rules, because a story that turned out too big to
close is split, not turned into another species.

| Column | Type | What it holds |
|---|---|---|
| `id` | INTEGER | The story, and what everything else points at |
| `uid` | TEXT | The name the row goes by in k0 Cloud and on every other machine. See [What the cloud has not heard yet](#what-the-cloud-has-not-heard-yet) |
| `key_num` | INTEGER | The number in `K42`. One for the whole account, never reused and never reassigned. Negative while provisional |
| `title` | TEXT | What the note says. Required |
| `project_path` | TEXT | The repository it belongs to — the column. Required |
| `epic_id` | INTEGER | The epic it sits under, or nothing. `ON DELETE SET NULL`: deleting an epic keeps its stories |
| `parent_story_id` | INTEGER | The story this one was split out of, or nothing. `ON DELETE CASCADE` |
| `prompt` | TEXT | What Claude Code is told when the session starts. May be empty |
| `description` | TEXT | Only imported stories have one; the new-story dialog no longer asks |
| `body` | TEXT | Why this story exists, in the user's own words — the *Why* section |
| `plan` | TEXT | The plan as it was approved |
| `state` | TEXT | Where the work is. See above. Defaults to `Backlog` |
| `starred` | INTEGER | `1` if you have marked it as one to do next |
| `keep_alive` | INTEGER | `1` if you have marked it always active: the idle sweep never closes its terminal. Written to the `.k0/` file only when it is on |
| `lang` | TEXT | The language the user spoke about it, e.g. `it`. The interface stays in English |
| `completed_at` | INTEGER | When you ticked it off, or nothing. Written only alongside the state `Done` |
| `color` | TEXT | The colour of the note. Defaults to `yellow` |
| `sort_hint` | INTEGER | What you dragged: lower comes first, then `id` |
| `imported_at` | INTEGER | Set only on stories dug out of past transcripts |
| `created_at` | INTEGER | Milliseconds. On an imported story, when the session really started |
| `updated_at` | INTEGER | Milliseconds. Moves when you create or edit a story **and on every status change of its live session** — which is what brings a repository to the top of the list and what keeps the idle sweep from closing a terminal you are using |

Indexed by `(project_path, sort_hint, id)`.

**The key.** `K` + `key_num`, e.g. `K42`, one number for the whole account — every repository,
every machine — shared between epics and stories. A story that moves to another repository keeps
it. With an account linked the number comes from k0 Cloud's counter, asked just before the row is
made; when the cloud cannot be asked the row is made with a **provisional** key, a negative
`key_num` printed `K~3`, which the sync replaces with a real one later. Every query that prints a
key uses the same rule — negative is `K~` and the number, positive is `K` and the number — so a
provisional key reads the same everywhere. Without an account the counter is the one in `key_seq`,
which is not a `MAX()`, so a deleted `K42` is never handed out again. It is the only name a story
has: there is no second number saying where it sits, because where it sits is the tree itself and
the tree can be read.

**What may be edited from outside.** Only `title`, `description`, `project_path`, `prompt`,
`body`, `plan`, `starred`, `keep_alive`, `lang`, `color`, `sort_hint`, `epic_id` and `parent_story_id`. `state`
is accepted too but goes through `setState`, which is the only place `completed_at` is written.
A request that asks to claim a session, invent a key or tick a story off sideways is ignored
rather than obeyed.

## `session`

A real Claude Code session. A story may have had none, one, or several over its life — usually one
at a time — and the newest is "the session" everywhere else in k0.

| Column | Type | What it holds |
|---|---|---|
| `id` | INTEGER | The row |
| `story_id` | INTEGER | The story it belongs to. `ON DELETE CASCADE` |
| `session_id` | TEXT | Claude Code's own session id, or nothing yet |
| `alive` | INTEGER | `1` while that session's process is running |
| `status` | TEXT | What it is doing. One of the five. Defaults to `IDLE` |
| `terminal_window_id` | TEXT | The terminal window it opened, so a double click can raise it |
| `work_path` | TEXT | Where it really works, when that is not the repository — an isolated worktree has a working tree of its own |
| `head_at_start` | TEXT | Where the repository stood when it started: everything after it is this session's doing |
| `auto_send` | INTEGER | `1` if the prompt is sent without waiting for you to press Enter |
| `auto_closed` | INTEGER | `1` when it was k0 that shut the terminal after a long silence, rather than you. Only there to choose one word over another at the bottom of the note; cleared the moment there is a window again |
| `opened_with` | TEXT | The command the interface opened it with — `k0-plan`, `k0-discuss` — or nothing when somebody pressed Start |
| `pid` | INTEGER | The process it runs in, as the session file last reported it while it was alive |
| `proc_start` | TEXT | When that process started, as the session file says it. With `pid`, it tells the same terminal from a stranger that inherited the number |
| `close_asked_at` | INTEGER | When this session asked for its own story to be closed — `/k0-done`, `k0-board done`, a skill ending its round — or nothing. The watching loop closes the story once the session has finished its turn, and clears it; so do Done and Close on the note |
| `close_asked_by` | TEXT | Who asked, as the asker named itself (`/k0-done`, `branch-commit-push-close`), for the line it leaves in the story's Log |
| `started_at` | INTEGER | Milliseconds |
| `ended_at` | INTEGER | When the process went, or nothing while it is running |

Indexed by `(story_id, started_at DESC)`, which is how the current session is found.

`session_id` is nullable on purpose. A row exists from the moment there is something to remember
about the session that has not started yet — whether it sends its prompt by itself — which is
before Claude Code has given it an id. The board reads a row with no session id as no session at
all, which is exactly what it is.

`pid` and `proc_start` are how a story keeps its terminal when the conversation in it changes.
`/clear` — and `/resume` onto another conversation — gives the same process a new `session_id`;
k0 finds the process by those two columns, closes the row it had off and opens a new one for the
conversation now running there, carrying over the window, the worktree, `head_at_start`,
`opened_with` and the process itself. The closed row stays so the conversation before the clear is
still the story's on the Usage page and is not offered again by `/k0-import`. Neither column leaves
the machine: like the window, the worktree and `head_at_start`, they mean nothing anywhere else.

`close_asked_at` exists because Done shuts the terminal before it marks the story, and a close asked
for from inside that terminal would cut off the answer it is still writing. So the ask is written
on the current session and the story stays where it is; a few seconds later, once the session is
`IDLE` on the board and `idle` in its own file — or its process is gone — the loop closes it the
way the button would. A decision found broken in the meantime stops it: the ask is cleared, the
story goes to `Review` and its Log says why. A new session starts with nothing asked, and nothing
here leaves the machine.

`opened_with` is what keeps a story from being called worked-on because somebody pressed "Discuss
it". A live session moves a story out of `Backlog`, `Discussed` or `Planned` into `Working` by
itself — but only `/k0-work`, `/k0-ultracode`, and a session opened with nothing at all, are the
work: everything else the interface can start only talks about the story.

`k0-ultracode` also names the post-it of a conductor. `/k0-ultracode` on an epic makes a story for
itself and puts its own, already running session on it (`POST /api/backlog/story/:id/attach`), so
the row is written without a window k0 opened; the board reads `opened_with` to mark that note
*Conductor*. A session is put on one story at a time — the attach is refused while another story's
current session is the same one.

## `session_event`

The history, and it holds both axes: one row each time a story changes state, and one each time a
live session changes status. It is what the age at the bottom of a note is measured from, and it
is deliberately not written when nothing changed — the watching loop passes over every story every
second, and a row per second per story would be a file full of nothing.

| Column | Type | What it holds |
|---|---|---|
| `id` | INTEGER | The event |
| `story_id` | INTEGER | The story it belongs to. `ON DELETE CASCADE` |
| `kind` | TEXT | `state` or `session`: which of the two axes moved |
| `status` | TEXT | Where it moved to — a state in words, a session status in capitals |
| `at` | INTEGER | Milliseconds. On an imported story, when it really happened |

`kind` is what keeps the age honest. Without it, "how long has it been like this" would match a
story's state against rows written by a session and answer with whichever it found first. With it,
`BACKLOG` and `COMPLETED` — which are not things a session does — are measured from the last
change of state, and everything else from the last time the session went into that status.

The `state` rows answer a second question too, and it is not the same one: how long the STATE has
been what it is, whatever the session has been doing. That is what decides whether a story has sat
still long enough to be worth cutting in two — a story whose terminal was abandoned in the spring
and whose state moved yesterday has not sat still at all.

Indexed by `(story_id, at DESC)`, which is how the board reads it: the age at the bottom of one
note, one story at a time. The ChangeLog reads it the other way round — everything that moved
between two moments — and that one is a scan, on purpose. The table only grows when something
really changes, so a year of it is thousands of rows and not millions.

Deleting a story deletes its events explicitly as well as by the cascade: an orphaned event keeps
the shape of a story you thought you had thrown away.

## `epic`

One repository's worth of work with a reason behind it. An epic never spans two repositories.

| Column | Type | What it holds |
|---|---|---|
| `id` | INTEGER | The epic |
| `uid` | TEXT | Its name in k0 Cloud |
| `key_num` | INTEGER | Its number, from the same counter the stories draw on; negative while provisional |
| `project_path` | TEXT | The repository. Required |
| `title` | TEXT | Required |
| `body` | TEXT | Why this epic exists, in the user's words |
| `state` | TEXT | `Open` or `Done`. Nothing else |
| `lang` | TEXT | The language the user spoke |
| `sort_hint` | INTEGER | The order the epics are drawn in |
| `created_at`, `updated_at` | INTEGER | Milliseconds |

## `decision`

What was decided, one complete sentence per row, numbered per owner and never renumbered: `D3` in
the discussion, in the plan, in the `.k0/` file and in the counter-check has to be the same `D3` a
month later. A decision that changes is **superseded**, not rewritten — the point of the
counter-check is to hold the work against what was actually said at the time.

| Column | Type | What it holds |
|---|---|---|
| `id` | INTEGER | The decision |
| `story_id` | INTEGER | The story it belongs to, or nothing. `ON DELETE CASCADE` |
| `epic_id` | INTEGER | The epic it belongs to, or nothing. `ON DELETE CASCADE` |
| `n` | INTEGER | 1-based, per owner, never reused |
| `text` | TEXT | The decision, in the user's words |
| `source` | TEXT | `discussion`, `plan` or `chat` |
| `superseded_by` | INTEGER | The decision that replaced it, or nothing. `ON DELETE SET NULL` |
| `at` | INTEGER | Milliseconds |

`CHECK ((story_id IS NULL) <> (epic_id IS NULL))` — exactly one owner, never both and never
neither. The epic half is what makes the whole feature work: an epic is discussed and decided
**before a single story of it exists**, so with a NOT NULL story those decisions had nowhere to go
but prose in the epic's body, and prose cannot be counter-checked.

A story's **effective** decisions are its own plus its epic's, inherited and never copied down: a
copy forks the first time one of them is superseded, and then two stories of the same epic are
held to two different rules with the same number on them. An inherited one is shown with its
epic's key in front — `K7·D3` — so nobody reading a run wonders where a rule they never discussed
on this story came from.

Indexed by `(story_id, n)` and by `(epic_id, n)`.

## `decision_check`

One verdict per decision per verification run: the counter-check, written whole by `/k0-verify`.

| Column | Type | What it holds |
|---|---|---|
| `id` | INTEGER | The verdict |
| `story_id` | INTEGER | The story this run belongs to. `ON DELETE CASCADE` |
| `decision_id` | INTEGER | `ON DELETE CASCADE` |
| `run` | INTEGER | Which run, 1-based per story |
| `verdict` | TEXT | `kept`, `violated` or `na` |
| `evidence` | TEXT | `file:line`, or a sentence saying why |
| `at` | INTEGER | Milliseconds |

The story is named here and not left to be read off the decision. An epic's decision is inherited
by every story under it, and it can honestly be kept in one of them and violated in another —
without this column those two verdicts would be the same row twice with nothing to tell them
apart.

Only a whole run is ever written, and only from `/verify`: a request cannot set one verdict to
`kept` on its own. What stands between a story and `Done` is a `violated` verdict that has not been
answered since, and that is read **per decision, not per run**: the verdicts about one decision are
walked in run order and the last word about it is the one that counts. `violated` opens it, a later
`kept` closes it, and `na` does neither — a run that says a broken rule no longer applies is the
escape hatch `/k0-verify` is told not to take, and a run that passes over the decision altogether
says nothing about it at all. Reading only the latest run would let both of those clear a violation
nobody had done anything about.

## `check_item`

The checklist: what has to be true for the story to be finished.

| Column | Type | What it holds |
|---|---|---|
| `id` | INTEGER | The item |
| `story_id` | INTEGER | `ON DELETE CASCADE` |
| `n` | INTEGER | Its place in the list |
| `text` | TEXT | What is to be checked |
| `state` | TEXT | `todo`, `pass`, `fail` or `skip` |
| `evidence` | TEXT | What made it a pass or a fail |
| `by` | TEXT | `claude` or `user` |
| `at` | INTEGER | Milliseconds |

The list is replaced whole, never merged: half an old list and half a new one is neither.

## `dependency`

What waits on what, and what the board draws as an arrow: from `story_id`, the story that waits,
to `depends_on`, the story it waits on. Two columns, both stories, both `ON DELETE CASCADE`, and
together the primary key. A story is *blocked* when any story it depends on is not `Done`.

The two stories may be filed under different repositories: nothing here knows about repositories,
and a key names one story on the whole board. A row that would close a ring — a story waiting on
itself, two waiting on each other, or a longer way round — is refused before it is written
(`dependencyLoop` in `server/db.js`), so the table is a set of chains and never a circle; a
database older than that refusal may still hold one, and everything that walks the table stops at
a story it has already seen.

In `.k0/` the row is the `depends_on` line of the story that waits, by key. Read back, a key that
is not in that repository's folder is looked for on the whole board, so an arrow into another
repository survives as long as the story it points at is there.

## `round`

One round of a discussion — the question asked, the answer given, and how many rounds it looked
like there would be at the time.

| Column | Type | What it holds |
|---|---|---|
| `id` | INTEGER | The round |
| `story_id` | INTEGER | The story it belongs to, or nothing. `ON DELETE CASCADE` |
| `epic_id` | INTEGER | The epic it belongs to, or nothing. `ON DELETE CASCADE` |
| `n` | INTEGER | 1-based, per owner |
| `estimated_total` | INTEGER | "round 3 of about 8", recalculated each time |
| `question` | TEXT | |
| `answer` | TEXT | |
| `at` | INTEGER | Milliseconds |

Owned exactly the way a decision is, `CHECK` included and for the same reason: the rounds that
shape an epic happen before there is a story to hang them on.

Indexed by `(story_id, n)` and by `(epic_id, n)`. A round is written before the next question is asked, so a terminal
that dies at round three does not take the first three with it; writing the same `n` twice
replaces it, because the question going down when it is asked and the answer when it arrives is
one round, not two.

## `story_log`

What happened, in the words of whoever did it: one row per entry, appended and never rewritten.
`id`, `story_id` (`ON DELETE CASCADE`), `session_id`, `text`, `at`.

## `key_seq`

Counters: `project_path` (the primary key, which by now is only a name) and `next`. Two rows are
used.

- **`''`**, the empty name, is the account-wide counter on this machine. Without an account it is
  what hands out keys; with one it is kept past every number the cloud has given, so nothing here
  is ever handed a number twice. It is a counter and not a `MAX()`, which is the whole point —
  deleting `K42` must not make the next story `K42` again — and it never starts below the highest
  key already on the board, so a database rebuilt from the `.k0/` files cannot collide with the
  keys written in them.
- **`'~provisional'`** counts provisional keys: the `3` in `K~3`, stored as `-3`.

The one-time move of a board to an account empties the table and leaves a single `''` row after
the last number it handed out.

## What the cloud has not heard yet

Nine tables are copied to k0 Cloud: `epic`, `story`, `session`, `decision`, `decision_check`,
`round`, `check_item`, `dependency` and `story_log`. Each has a **`uid`** column — a random UUID,
unique, indexed — which is the name the row goes by in the cloud and on every other machine, where
its integer `id` means nothing. A new row gets one from its insert trigger; a row that came from
the cloud arrives with its own.

Three columns of `session` never leave the machine — `terminal_window_id`, `work_path` and
`head_at_start` — and `session` rows go up but are never written from the cloud: a session is a
terminal on the machine that opened it. Columns a newer k0 on another machine sends and this one
does not have are left out rather than failing the row.

### `outbox`

Every change to one of those nine tables not yet delivered to the cloud.

| Column | Type | What it holds |
|---|---|---|
| `tbl` | TEXT | Which of the nine tables |
| `row_id` | INTEGER | The row's `rowid` there |
| `uid` | TEXT | The row's `uid`, kept here so a delete can still be named after the row is gone |
| `op` | TEXT | `upsert` or `delete` |
| `at` | INTEGER | Milliseconds. When the change was made; the cloud keeps the later of two |

The primary key is `(tbl, row_id)`: a row changed five times before the sync comes round is one
line, the latest. A line is removed only if its `at` is still the one that was sent, so a change
made while the sync was sending stays queued.

It is filled by **triggers**, three on each table — `sync_<table>_insert`, `_update`, `_delete` —
and by nothing else. About forty places in `server/db.js` write to these tables; a trigger cannot
be forgotten by any of them. Linking an account starts with every row there is queued at once, so
the first sync sends the whole board; signing out empties the table.

### `sync_flag`

One row, `id = 1`, with two switches the triggers read before writing anything:

- **`recording`** — `1` while an account is linked and the board has been moved to it. Off, the
  triggers write nothing, so a board with no cloud does not grow a queue for ever.
- **`applying`** — `1` while rows that came *from* the cloud are being written, so they are not
  sent straight back. It is reset to `0` at every start: a server that died halfway through would
  otherwise stop recording for good.

Whether the board has been moved to the account is the `pref` row `cloud.moved`, holding the
account's id.

## k0 Cloud

The cloud is a database too, PostgreSQL on Supabase, and its shape is in `supabase/migrations/`.
It does not copy the board table by table: the board's rules stay on the machine, and the cloud
keeps one document per row.

| Table | What it holds |
|---|---|
| `accounts` | One row per person who has signed in, made on their first sign-in: email, name, picture, provider, `approved` (only an admin sets it), `is_admin` |
| `workspaces` | Where rows belong. Everybody gets a `personal` one; `team` is allowed and not used yet. `next_key` is the account-wide K counter |
| `memberships` | Who is in which workspace, as `owner` or `member` |
| `records` | One row of a board: `workspace_id`, `kind` (the table it came from, or `project`), `uid`, `data` (the row as JSON, references as `<column>_uid`, the repository as `project_uid`, `project_name` and `project_remote`), `deleted`, `changed_at` (the machine's milliseconds), `machine`, and `seq` |
| `access_requests` | An address, and a line about what for, from somebody asking for early access without signing in. Anyone may write one; only an admin may read them |

`seq` moves forward on every write to `records`, and a machine asks for everything past the last
one it read, leaving out its own. An update whose `changed_at` is older than the one already there
is not written: two machines that changed the same row keep the later change, whichever arrives
second. Nothing deletes a record — a delete on a machine is `deleted = true`, so the other machines
hear about it.

What k0 calls, besides reading and writing `records`: `k0_me()` (who this is, whether they are in,
and their workspace), `k0_next_key(ws)` (the next number, handed out once), `k0_reserve_keys(ws,
upto)` (moves the counter past numbers a machine already holds) and `k0_set_approved(account,
yes)`, for admins only. Every table has row-level security: a row of `records` is readable and
writable only by a member of its workspace whose account is approved.

## `pref`

Two columns, `key` and `value`, both text. The little the server has to share with the menu bar
icon and remember across a restart — the mode, the version last seen running, what npm last said
about the version. Everything the board alone cares about lives in the browser's `localStorage`,
where only the board can see it, and is not here.

The two switches a person is expected to touch are deliberately **not** here: `backlog` and
`updateCheck` live in `~/.k0/config.json`, next to the idle timeout. A switch that needs `sqlite3`
to reach is not a switch, and one of these is the only thing in k0 that opens a socket — it has to
be somewhere a sceptical reader can find it and turn it off.

A `schema.` key is a migration that has run. There is one, `schema.sessions-split`, and it exists
because that migration MOVES ROWS: it takes the session columns off each story and makes a
`session` row out of them. A migration guarded only by the shape of the database — "is the old
column still there?" — runs again the moment one of its steps is allowed to fail quietly, and
running this one twice gives every story two of every session and a `Resume` into a conversation
that never happened. So the shape decides whether there is work to do, this row decides whether it
has already been done, and the whole thing happens inside one transaction.

## `dev_server`

The dev server k0 started for a repository, and is therefore responsible for. One row per
repository, keyed by its path.

| column | | |
|---|---|---|
| `project_path` | TEXT | the repository, and the primary key |
| `pid` | INTEGER | the process k0 spawned — the shell, not the server underneath it |
| `command` | TEXT | what it was told to run, e.g. `npm run dev` |
| `started_at` | INTEGER | when, in milliseconds |

It is deliberately **not** a record of what is running. What is running is read off the machine
every few seconds — who holds which TCP port, and from which directory — and nothing written here
could keep up with that. This is a record of *intent*: a row means "k0 started this and it is
meant to be up". Stopping deletes the row, which is the whole mechanism behind the red globe — a
row whose process has gone was never stopped, so it fell over.

The `command` is also what stops a stale row from becoming dangerous. A pid outlives its process
and the system hands the number out again, so a row is only believed while the process at that pid
is still running the command it was started with.

Servers **you** started, outside k0, have no row at all: they are recognised from the machine each
time and forgotten between readings.

## What the sessions consumed

Six tables behind the Usage page, all written by the reader of Claude Code's transcripts. None of
them holds the only copy of anything: every row was read out of a file Claude Code or the statusline
wrote, and emptying all six makes k0 read the same history again from the top.

### `usage_file`

How far each file has been read, so a restart carries on instead of reading a gigabyte again.

| column | | |
|---|---|---|
| `path` | TEXT | the transcript, a subagent's transcript, or the statusline's limits file; the primary key |
| `offset` | INTEGER | the byte after the last whole line read |
| `size` | INTEGER | the file's size when it was last looked at |
| `session_id` | TEXT | the session its lines belong to — a subagent's is the one that started it |
| `agent` | TEXT | `main`, `sub`, `workflow`, or `limits` for the statusline's file |
| `recent` | TEXT | JSON: the last request ids counted from this file |

`recent` is there because Claude Code writes one line per block of a reply, each carrying the same
usage: a request is counted the first time its id is seen. A file that has become shorter is not
read again from the start — everything in it was already counted — its offset simply moves to its
new end.

### `usage_session`

| column | | |
|---|---|---|
| `session_id` | TEXT | Claude Code's session id; the primary key |
| `project_path` | TEXT | the repository its working directory belongs to, a worktree folded into its repository |
| `cwd` | TEXT | the directory it ran in |
| `title` | TEXT | the name it was given by hand, or else the one Claude Code made up |
| `first_at` / `last_at` | INTEGER | the first and last reply or turn seen, in milliseconds |

The story a session belongs to is not stored here: it is looked up through `session.session_id`
when the page is drawn, so a session imported later finds its story without anything being
rewritten.

### `usage_hour`

The tokens, added up per hour. One row per request would be millions of rows for a year of work.

| column | | |
|---|---|---|
| `session_id` | TEXT | |
| `hour` | INTEGER | the start of the hour, in milliseconds |
| `model` | TEXT | without the snapshot date: `claude-haiku-4-5`, not `claude-haiku-4-5-20251001` |
| `effort` | TEXT | as Claude Code recorded it; empty on replies older than the field |
| `speed` | TEXT | `standard` or `fast` |
| `agent` | TEXT | `main`, `sub` or `workflow` |
| `account_uuid` | TEXT | empty when nobody was watching which account was signed in |
| `requests` | INTEGER | replies |
| `input`, `output`, `thinking` | INTEGER | tokens; `thinking` is part of `output`, kept apart as well |
| `cache_read`, `write_5m`, `write_1h` | INTEGER | cache tokens, the two write lifetimes apart because they cost differently |
| `web_search` | INTEGER | searches run on the server |
| `cost` | REAL | dollars at the API price list; NULL when the model has no price |

The primary key is every column from `session_id` to `account_uuid`, and a second reading of the
same hour adds to the row rather than replacing it.

### `usage_event`

| column | | |
|---|---|---|
| `session_id` | TEXT | |
| `at` | INTEGER | milliseconds |
| `kind` | TEXT | `work` — a turn Claude finished — or `limit` — a reply refused because a usage limit was reached |
| `ms` | INTEGER | for `work`, how long the turn took |

Only the main conversation's turns are `work`: a subagent's time is inside the turn that started it.

### `usage_account`

| column | | |
|---|---|---|
| `uuid` | TEXT | the account id; the primary key |
| `email` | TEXT | |
| `org_type`, `tier` | TEXT | e.g. `claude_max`, `default_claude_max_20x` |
| `first_seen` / `last_seen` | INTEGER | milliseconds |

### `usage_limit`

Which account was signed in at a moment, and — when the statusline wrote the row — how full its
limits were.

| column | | |
|---|---|---|
| `at` | INTEGER | milliseconds |
| `account_uuid` | TEXT | |
| `session_id` | TEXT | the session whose statusline wrote it; empty on a row k0 wrote on seeing the account change |
| `five_pct`, `week_pct` | REAL | percentage of the five-hour and weekly limit used |
| `five_resets`, `week_resets` | INTEGER | when each window resets, as Claude Code gave it; a change means a new window |

A reply is put down to an account by these rows: the nearest row of its own session within half an
hour if there is one, otherwise the last account seen signed in before it, and none at all before
the first row.

## Reading it by hand

```bash
sqlite3 ~/.k0/k0.db "SELECT 'K' || key_num, state, title FROM story ORDER BY sort_hint, id"
```

k0 holds the file open while it runs. Reading alongside it is fine; writing to it underneath a
running server is not, and the server will not notice.

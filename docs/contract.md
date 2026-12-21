# The contract

What the Rust engine (`core/`, `server/`) has to do to be k0. It was read off the Node server in
`~/k0/server/` (version 0.14.0) and it is the acceptance test of the port: the skills in `skills/`
curl these addresses and read these answers, and old k0 and the k0 app take turns on the same
`~/.k0/k0.db`. Where this page and the Node code disagree, the Node code wins and this page is
wrong.

Marks used below: **A** — implemented in phase A (the board engine); **B** — implemented in phase B,
in a module named after the Node one (`server/src/services/`). Every route of old k0's API is now
answered; none says `501` any more. What is not ported is listed in §12.

## 1. Process, environment, files

| Variable | Meaning | Default |
|---|---|---|
| `K0_PORT` | the port, bound on `127.0.0.1` only | `4319` |
| `K0_HOME` | k0's directory | `~/.k0` (`%LOCALAPPDATA%\k0` on Windows) |
| `K0_DB` | the database file | `$K0_HOME/k0.db` |
| `K0_CONFIG` | the settings file | `$K0_HOME/config.json` |
| `K0_CLOUD=off` | k0 Cloud switched off: no key is asked, no sync | on |
| `K0_CLOUD_URL`, `K0_CLOUD_KEY`, `K0_CLOUD_FILE` | cloud endpoint, publishable key, session file (`$K0_HOME/cloud.json`) | B |
| `HOME` | where projects are scanned and `~/.claude*` is read | |
| `K0_RUNNER=sandbox` | Rust only: no process, signal or request leaves the server (§11) | the machine |
| `K0_ROOT` | Rust only: where the files k0 ships with are (CHANGELOG.md, skills) | this repository |

At start: open and migrate the database, write `config.json` if missing (`settings.ensure`),
reconcile dev servers (B), start usage reading (B), start cloud sync (B), run the first round of the
watching loop, restore the power mode (B). On SIGTERM/SIGINT/SIGHUP/exit: release the power mode
(B), stop the writer jobs (B), stop sync (B).

## 2. The guard (A)

Every request, before anything else:

- `Host` must be exactly one of `127.0.0.1:<port>`, `localhost:<port>`, `k0.localhost:<port>`,
  `[::1]:<port>`.
- `Origin`, when present (non-empty), must be `http://<one of those names>:<port>`.
- Otherwise `403`, `content-type: text/plain; charset=utf-8`, body
  `k0 only answers to its own address on this machine.`

No CORS header is ever sent. Every answer of the Rust engine (the 403 included) carries
`x-k0-engine: rust`, and `/api/status` has `"engine": "rust"` — how the k0 app and the skills tell it
from old k0, which sends neither.

## 3. How answers are sent (A)

- JSON answers: `content-type: application/json; charset=utf-8`, `cache-control: no-store`, the
  body is `JSON.stringify` of the value (key order as built, numbers in JavaScript's notation:
  `3`, not `3.0`).
- If the request's `Accept-Encoding` contains the word `gzip` and the body is ≥ 4096 bytes, it is
  gzipped with `content-encoding: gzip` and `content-length`.
- Request bodies are JSON; an empty body is `{}`; a body over 1 000 000 characters, or one that is
  not JSON, ends as `500 {"error": <message>}`.
- Any exception in a handler: `500 {"error": "<message>"}`.
- Unknown `/api/...`: `404 {"error":"No such endpoint"}` (under `/api/desk`: `{"error":"Not found"}`).
- After every non-GET request under `/api/`, the watching loop is woken for an immediate round.
- Anything outside `/api/` and `/auth/callback` is a static file of `web/` (B in the k0 app, which
  has no web board: `404 Not found`, text).
- **Mirror note**: every answer marked *(mirrors)* below writes the `.k0/` copy afterwards; when
  that write fails the answer gets an extra key `"mirror": "<sentence>"` and is still 200.

### The JavaScript value rules that matter

Bodies are JavaScript values and the engine treats them the way the Node code did:

- Numbers are bound to SQLite as REAL (`node:sqlite` binds every JS number as a double); SQLite's
  column affinity turns `3.0` back into `3` in INTEGER columns and into the text `3.0` in TEXT
  columns. `true`/`false` and `undefined` cannot be bound: such a write fails with
  `Provided value cannot be bound to SQLite parameter N.` (500), except where the code turns a
  boolean into `0/1` first (story/epic/session PATCH, `auto_send`).
- Path ids go through `Number()`: `"12"` → 12, `"0x10"` → 16, `"abc"` → NaN (treated as no id).
- Keys are read with `/^K?(\d+)$/` after trimming: `K42`, `42`.

## 4. Routes

`:id` is a row id. Story rows ("flat story") are the `STORY_COLUMNS` row of §6 plus `status_since`
and `state_since`. `publicStory`, `publicEpic`, `storyView` etc. are the shapes in §5.

### 4.1 Board and status

| Method, path | Phase | Answer |
|---|---|---|
| `GET /api/board?since=<stamp>` | A (git, servers, machine, mode, update, platform are B hooks) | `{...settled, stamp, ...living}`; when `since` equals the sha1 (base64url) of `JSON.stringify(settled)`: `{same: true, stamp, ...living}` |
| `GET /api/status` | A | `{urgent, waiting: [{id,title,project,status,window}], mode}` |
| `GET /api/projects` | A | `listProjects()`: `[{name, path, last_used, known}]` |
| `GET /api/setup` | Rust only | `{folder, projects_root, commands_trouble, account, needs_move}`: `folder` is `chosen`, `missing` (chosen, not there now), `unchosen` (nobody has said yet: `listProjects()` reads nothing) or `home` (a k0 from before it was asked, on a Mac); `commands_trouble` is why the `k0-*` commands could not be put in `~/.claude/skills`, or null; `account` is how this computer stands with k0 Cloud, without asking it: `in`, `waiting` (not let in yet), `out`, `unknown` (signed in, not heard who it is yet) or `off`; `needs_move`, a board made before signing in that `POST /api/cloud/move` still has to renumber |
| `POST /api/setup` | Rust only | `{projects_root}`, an absolute folder that is there (400 with a sentence otherwise), kept as `projectsRoot` in `config.json`. From then on the projects are the folders directly inside it, git or not, but for hidden ones and what tools leave behind, and the repositories that have stories |
| `GET /api/spaces` | Rust only | the projects brought down from k0 Cloud: `[{uid, name, repos: [{uid, name, path, paths}], modules: [{name, hint}], types: ["…"], validate_days}]` (`types` are only those it adds; `validate_days` is null when it says nothing, and then it is 7); `paths` are all the folders a repository is in here (clones with the same origin are one repository), `path` the first; `name` and `path` are `null`, and `paths` empty, for a repository this machine does not have |

`settled` = `{columns, stories, projects, closeIdleAfterHours, platform, update, backlog, epics, types}`:

- `stories`: every story whose `project_path` is a directory on disk, each as the **board story**:
  `id, key, title, description, prompt, status, state, state_reason, starred, keep_alive, type, module, sort_hint,
  parent_story_id, project_path, project_name, work_path, session_id, session_alive, auto_closed,
  close_asked (bool), close_asked_by, opened_with, completed_at, created_at, updated_at,
  status_since, git` and, only with the backlog on, `epic_key, epic_title, deps
  [{id,key,title,state}], blocked, next_step`.
- `columns`: one per distinct `project_path` of those stories, `{path, name, git, server, modules, types}`,
  sorted by name (`localeCompare`). `modules` (Rust only) are the names of the modules of the
  project the repository is in, `[]` when it is in none; `types` (Rust only) those a story there can
  have: the five, then the ones its project adds.
- `projects`: `listProjects()` filtered on `known`, each with `git` and (Rust only) `modules` and `types`.
- `types` (Rust only): every type on this board, `["Bug", "Feature", "Change", "Question", "Chore"]` and
  then what the projects add, each word once.
- `closeIdleAfterHours`: the setting.
- `platform`: `{name, capabilities, notes}` of the platform adapter (B).
- `update`: `{version, jump, latest}` (B; `jump()` writes pref `update.last_seen` the first time).
- `backlog`: the `backlog` setting.
- `epics`: every epic whose repository is on disk, as `publicEpic` without `body` and `lang`
  (`state_reason` included).

`living` = `{loads, machine, k0, urgent, mode, lid, reason, now}` — all B except `urgent`
(attention rule below) and `now`.

**Attention**: among stories with a session id, `session_alive` and no `completed_at`; waiting =
status in `ASK, PLANNED, IDLE`, sorted by `ORDER = [ASK, PLANNED, IDLE, WORKING, PLANNING]` then
`status_since`; `urgent` = first waiting status, else the status of the first `WORKING`/`PLANNING`,
else null. `/api/status` uses stories on disk only.

### 4.2 The backlog — `/api/backlog...` (A unless said)

With `"backlog": false` in config every address here answers `200` with
`{enabled:false, epics:[], stories:[], story:null, waiting_for:[], blocked:[], why:"The k0 backlog is switched off. Delete the \"backlog\" line from ~/.k0/config.json to have it back."}`.

**Repository guard (`backlogRepo`)**: an absolute path that already has stories or epics, or an
existing directory containing `.git` (file or folder). In Rust also a folder of the one chosen for
the projects, git or not. Else null.

| Method, path | Body / query | Answer and effects |
|---|---|---|
| `GET /api/backlog?repo=&epic=` | | 400 `That is not a repository k0 can put a backlog in.` if not a repo. Else: `importRepo(repo)` (restore from `.k0/` when the repo has no work), once per server run `syncRepo(repo)`, then `listing` = `{enabled:true, repo, repo_name, epic: publicEpic|null, epics:[publicEpic], stories:[publicStory]}` (stories of the epic when `epic` is given, `-1` when that key is unknown); with `restored: {epics, stories, skipped, already, error}` added when anything was restored or failed |
| `GET /api/backlog/next?repo=` | | 400 as above; `next(repo)` (§5) |
| `GET /api/backlog/roadmap?repo=` | `repo` required | 400 `Say which repository: /api/backlog/roadmap?repo=<its path>.` when missing or empty, 400 `That is not a repository k0 can put a backlog in.` when not a repo; else `roadmap` (§5). Rust only |
| `GET /api/backlog/brief?pid=` \| `?key=[&repo=]` | | one story with everything a session needs to start on it: `id, key, title, state, body, plan, decisions` (standing only), `rounds, waits_on, checks, latest_run, violations, log` (the last 12, `log_before` how many came earlier)`, uat, session`. What is empty is left out. 404 `{error, nothing:true}`; 409 `{error, repos}` when two repositories have the key. Rust only |
| `POST /api/backlog/finish` | `key`+`repo` \| `pid`; `session_id`, `when` (`now`/`idle`), `by`, `dry` | see *Finish* below. `pid` lookup walks the process table (B: today the pid path answers as if no session was found) |
| `POST /api/backlog/brief/<session id>` | what was written after the command, as plain text | the same as `GET …/brief`, for the story named in the text or, with none, the session's own. What a skill asks while Claude Code is opening it. Rust only |
| `POST /api/backlog/finish/<session id>` | the same | *Finish* for that story, by `/k0-done`: closed when nothing stands in the way, also past a missing counter-check with `now` or `subito`; with any other word it only looks (`dry`). Rust only |
| `POST /api/backlog/epic` | `project_path, title, body?, lang?` | 400 `Title and a known repository are required`; creates (`cloud.nextKey()` first, null with the cloud off) → `publicEpic` *(mirrors epic)* |
| `POST /api/backlog/epic/start` | `project_path` | **B** — opens a terminal with `/k0-epic` |
| `GET /api/backlog/epic/:id` | | 404 `Epic not found`; `epicView` |
| `GET /api/backlog/epic/:id/live` | | `epicLive` |
| `POST /api/backlog/epic/:id/start` | `command` | **B** (launch) |
| `PATCH /api/backlog/epic/:id` | `title, body, state (Open, Done, Postponed, Discarded; anything else ignored), reason` (alias `state_reason`), `lang, sort_hint` | 400 `A postponed or discarded epic needs a reason: send \`reason\` with the state.` when it would be left Postponed/Discarded with no reason (staying in the same one keeps the reason it has; a blank one is refused); leaving those states clears the reason; `publicEpic` *(mirrors epic)* |
| `DELETE /api/backlog/epic/:id` | | deletes epic + its decisions, verdicts on them, rounds; stories lose `epic_id`. Removes the epic file, rewrites the orphaned stories' files. `{ok:true}` |
| `POST /api/backlog/epic/:id/round` | `n` (int ≥1), `estimated_total, question, answer` | 400 `A round is numbered: send \`n\`, one or more.`; replaces round `n`; answers the round row *(mirrors epic)* |
| `POST /api/backlog/epic/:id/decision` | `text, source?, at?, n?, kind?, theme?, later_key?` | 400 `A decision has to say something`; `kind` is `rule` (default), `out` or `theme`: 400 `A decision is a rule, out or theme, not "<x>".`; a theme decision needs `theme` = `costs`, `alarms` or `privacy`: 400 `A theme decision says which theme: costs, alarms or privacy.` (`…, not "<x>".` when it names another); 400 `Only a decision of kind theme has a theme.`; `later_key` (or a row id as `later_story_id`) only on `out`: 400 `Only a decision of kind out says which story it went to later.`; `later_key` is resolved in the owner's repository: 400 `There is no <key> here`. Answers the decision row *(mirrors epic)* |
| `POST /api/backlog/story` | `project_path, title, description, body, prompt, lang, color, type, module, epic_key, parent_key` | 400 `Title and a known repository are required` / `There is no <key> here`; the type and module refusals below; a task takes its parent's epic unless given one; `publicStory` *(mirrors)* |
| `GET /api/backlog/story/:id` | | 404 `Story not found`; `storyView` |
| `GET /api/backlog/story/:id/live` | | `liveView` |
| `GET /api/backlog/story/:id/linked` | | `linkedView` |
| `GET /api/backlog/story/:id/whereabouts` | | 404 `Story not found`; `whereabouts` (§5). Rust only |
| `PATCH /api/backlog/story/:id` | any of the patchable columns, `state`, `reason` (alias `state_reason`), `auto_send`, `completed`, `epic_key`, `parent_key` | keys resolved in the story's repo (400 `There is no <key> here`); 400 `A postponed or discarded story needs a reason: send \`reason\` with the state.` (same rule as the epic's); `state:"Done"` or truthy `completed` refused with `409 {error, violations}` while a decision stands violated; then `patchStory`, `setCompleted` if `completed` given; renames the sessions (B); removes the old file on a move; rewrites both epics' files; `publicStory` *(mirrors)*. `type` and `module` are checked against the repository the story lands in: 400 `A story's type is one of Bug, Feature, Change, Question, Chore, not "<x>".`, 400 `A story's module is one of its project's: <names>, not "<x>".`, 400 `This repository is in no project with modules, so a story here cannot have the module "<x>".`; empty or null is "none". The same checks on `POST /api/story` and `PATCH /api/story/:id`. Rust only |
| `DELETE /api/backlog/story/:id` | | deletes the story and its tasks, their files, rewrites their epics' files; `{ok:true}` |
| `POST /api/backlog/story/:id/start` | `command, permission_mode, auto_send, prompt, terminal` | **B** (launch) — `command` checked first: 400 `k0 does not start "<x>". The commands it can start are /k0-story, …` |
| `POST /api/backlog/story/:id/attach` | `session_id` (uuid), `command` (Rust: any `/slash-command`, first word kept; a bare word must be one of k0's ten), `repo` (optional: the folder the session works in — a worktree counts as its repository; a different one moves the story there, key kept, files too) | 400 `session_id has to be the id of a Claude Code session.` / command refusal; 409 `That session is already on <key>.`; attaches, closes the tab of the session that had the story when it still runs its own conversation in its own process, runs a round; `{ok:true, story: flat, session: row}` *(mirrors)* |
| `POST /api/backlog/story/:id/round` | as epic | round row *(mirrors)* |
| `POST /api/backlog/story/:id/decision` | as epic | decision row *(mirrors)* |
| `POST /api/backlog/story/:id/check` | `items: [{text, state?, evidence?, by?}]` | 400 unless `items` is an array (`The checklist is sent whole, as \`items\`: [{ "text": "…" }]. An empty list clears it; sending nothing does not.`); replaces the list; `{items}` *(mirrors)* |
| `POST /api/backlog/story/:id/verify` | `run`, `results: [{decision_id \| label \| decision_n, verdict, evidence}]` | 409 `Run <latest> is already recorded. The next one is <latest+1>.`; 409 `{error, missing:[{decision_id,label,text}]}` when a standing decision is unanswered; else `{run, written, violations}` *(mirrors)* |
| `POST /api/backlog/story/:id/finish` | as finish | *Finish* |
| `GET /api/backlog/story/:id/uat` | | `uat` (§5), or `{none: true}`. Rust only, like the five below |
| `POST /api/backlog/story/:id/uat` | `title, intro, risks, restore, state (draft \| ready), parts: [{id?, n?, title, about, restore, steps: [{id?, n?, action, expect, actor, touches (nothing \| test \| real), state?, by?, note?}]}]` | the UAT whole. 400 with a sentence when a part has no title or no steps, a step no `action` or no `expect`, or when a step writes (`test`, `real`) and there are no `risks`. A step found by `id`, or without one by its words, keeps its number and how it went: a `state` sent for it is ignored. Changed words put it back to `todo`. Once a step has been tried no number moves and new ones go last. Other risks, or a new `real` step, take back the acceptance. `uat` *(mirrors)* |
| `PATCH /api/backlog/story/:id/uat` | `state` (draft \| ready) | 404 `This story has no UAT`; `uat` *(mirrors)* |
| `DELETE /api/backlog/story/:id/uat` | | the UAT and its pictures; `{ok:true}` *(mirrors)* |
| `POST /api/backlog/story/:id/uat/accept` | `accepted` (true unless said) | the risks accepted, or taken back; `uat` *(mirrors)* |
| `PATCH /api/backlog/uat/step/:id` | `state (todo \| doing \| pass \| fail \| blocked \| skip), by (claude \| user), note, shot` | 404 `That step is in no UAT`; 409 `{error, risks: true}` when Claude starts or ends a step that writes before the risks are accepted; 400 when `shot` is not a file in the UAT's `pictures` folder. One step is `doing` at a time. The step *(mirrors)* |
| `POST /api/backlog/story/:id/plan` | `text` | sets plan; `publicStory` *(mirrors)* |
| `POST /api/backlog/story/:id/log` | `text, session_id?, at?` | 400 `A log entry has to say something`; `{log: [rows]}` *(mirrors)* |
| `PATCH /api/backlog/decision/:id` | `superseded_by` (row id, or null/"" to clear) | 404 `Decision not found`; 400 (long sentence, see code) unless same owner and not itself; decision row; mirrors its story or epic |
| `PATCH /api/backlog/check/:id` | `state, evidence, by, text` | 404 `That line is not on any checklist`; the row *(mirrors its story)* |
| `POST /api/backlog/dependency` | `story_id`\|`story_key`, `depends_on`\|`depends_on_key`, `remove`, `flip` | keys looked up on the whole board. 404 `One of those stories is not on the board`; 400 `A story cannot wait for itself`; 409 `<K12> already waits on <K7>: this arrow would leave them waiting on each other for ever` (longer rings: `K1 waits on K2 waits on K3 already: …`); `publicStory` of the waiting story; mirrors it (and the other one on flip) |
| `POST /api/backlog/worktree` | `session` \| `session_id`, `action` | **B** |
| anything else | | 404 `No such endpoint` |

**Finish** (`finishRequest`): `check = verification(id, git.lastChange(repo))` (B: last change 0);
every answer carries `verified` (fresh), `stale`, `key`, `title`. Already done → `{done:true,
already:true,…}`. `dry` → `{dry:true, ok, id, state, handover, uat, error?}`; `dry: "unless-ready"` closes at once when the counter-check is fresh and the story is neither put aside nor a handover, and is a plain `dry` otherwise. Violated → 409 `{error, violations,…}`.
`when` resolves with `whenToFinish`: `idle` needs a session (400 `This story has no session to wait
for`) and writes `close_asked_at/by` → `{scheduled:true}`; otherwise closes the terminal (B), clears
the ask, marks Done, logs `Closed by <by>.` when `by` was given → `{done:true}`.

### 4.3 The dashboard's flat story — `/api/story` (alias `/api/card`)

| Method, path | Phase | Answer |
|---|---|---|
| `POST /api/story` | A | 400 `Title and repository are required`; `createStory` → flat story *(mirrors)* |
| `PATCH /api/story/:id` | A (terminal close is B) | the reason refusal of the backlog PATCH (always), and its Done refusal (only with the backlog on); `patchStory`; Done closes the terminal first; `completed` clears the ask and calls `setCompleted`; `downstream: true` finishes the stories it waits on too (`{done, skipped}` merged into the answer); flat story *(mirrors)* |
| `DELETE /api/story/:id` | A | `{ok:true}` |
| `POST /api/story/:id/focus` | B | |
| `POST /api/story/:id/close` | B | |
| `POST /api/story/:id/start`, `/resume` | B | |

### 4.4 The k0 app's channel — `/api/desk` (A)

| | |
|---|---|
| `GET /api/desk` | `{enabled: config.terminal === "k0-desk", connected}` |
| `GET /api/desk/next?wait=<ms>` | the queued orders at once, or waits up to `min(25000, wait)` for one: `{orders:[{id, kind, ...payload}]}` (empty list on timeout) |
| `POST /api/desk/answer` | `{id, ok, error}` → `{ok:true}` or `{ok:false, error:"No such order"}` |
| `POST /api/desk/report` | `{windows:[{session, state, name, cwd, updatedAt}]}` → `{ok:true, windows:<count>}` |
| other | 404 `{"error":"Not found"}` |

`connected` = somebody is waiting on `next`, or the k0 app spoke in the last 10 s. Windows it holds
count as live idle sessions for the watching loop while connected. Orders (`open`, `focus`,
`close`, `rename`, `draft`, `send`, and `relay` from §4.6) are produced by the launcher (B) and time out after 8 s.

### 4.5 Phase B routes

| Route | Node module |
|---|---|
| `GET /api/changelog?period=`, `GET/POST /api/changelog/write` | changelog.js, writer.js |
| `GET /api/whatsnew`, `GET/POST /api/whatsnew/write?from=&lang=&level=`, `POST /api/whatsnew/seen` | update.js, writer.js |
| `POST /api/update/check` | update.js |
| `GET /api/usage?from=&to=&account=` | usage.js, prices.js. Rust adds `k0`: what k0 itself adds over the last 7 days (`share, always, opened, rounds, days, at`; null until measured; docs/weight.md) |
| `POST /api/projects/close-terminals` | launcher.js, web/knife.js |
| `POST /api/mode` | mode.js, launcher.js |
| `POST /api/server` | servers.js |
| `POST /api/windows/relayout` | launcher.js |
| `GET /api/site/<repo>/<path>` | files.js |
| `GET /api/sessions/candidates?days=&per_repo=` | sessions.js |
| `GET /api/commands/recent?repo=` | Rust only: `{commands: ["k0-done", …]}`, the commands a person gave in the repository of that folder over the last 7 days, in any session, the most used first. Counted from the transcripts |
| `POST /api/files/exist`, `GET /api/files?repo=&story=&only=&q=&nerd=` | files.js |
| `GET /api/file?repo=&path=`, `GET /api/file/raw`, `GET /api/file/pdf`, `POST /api/file/reveal`, `POST /api/file/save` | files.js, pdf.js |
| `/api/dictate/...` | dictate.js |
| `POST /api/dictate/listening` | Rust only: `{on, at}`, the helper has begun or stopped listening (`at` in ms: the latest wins) → `{ok:true}` |
| `POST /api/dictate/marks` | Rust only: `{n, at}`, number `n` was put on a picture at `at` (ms); `gone: true` takes it back, `fresh: false` changes nothing → `{listening}` |
| `POST /api/dictate/transcribe` | with `from` (ms, when the microphone opened) and `seconds`, the numbers put meanwhile are in the text as `(n)`, once |
| `POST /api/dictate/place` | Rust only, for Apple's engine: `{words:[{word, end}], from, seconds}` → `{text}`, `null` with no number to put |
| `GET /api/cloud`, `POST /api/cloud/login|logout|sync`, `GET|POST /api/cloud/move` | cloud.js, sync.js; in Rust the status also has `deposits_error`, why a story left from outside could not be written, or `null` |
| `GET /auth/callback?code=|error=` | cloud.js: exchanges the code, attaches sync, and an HTML page "You are signed in" (old k0: `302 /`, the web board, which is not here); or "Not signed in" |
| `GET /api/report?text=no` | Rust only: `{text, account, waiting: [{id, at, why}], sent: [{id, at, key, url}]}`, what would go with a problem and how the ones before are doing; `text` is null with `text=no` |
| `POST /api/report` | Rust only: `{note?, text?}` → `{state: "sent", id, key, url}` or `{state: "waiting", id, why}`, kept and tried again. 401 `Sign in to k0 Cloud first.`; 400 with the cloud off or a note over 10,000 characters (docs/problem-reports.md) |
| `POST /api/story/:id/focus|close|start|resume`, `POST /api/backlog/story/:id/start`, `POST /api/backlog/epic/start`, `POST /api/backlog/epic/:id/start`, `POST /api/backlog/worktree` | launcher.js, worktree.js, git.js |

`POST /api/sessions/import` (`items:[{session_id, project_path, title, description, started_at,
ended_at}]` → `{created, skipped, stories}`) is **A**: pure database.

### 4.6 The relay — `/api/session/:id` (Rust only)

One Claude per session, in k0; every other app connects to it here (`server/src/relay.rs`,
`engine/src/relay.rs`). Same guard as every route: this Mac only.

| | |
|---|---|
| `GET /api/session/:id/stream` | Server-Sent Events, written straight to the socket, `connection: close`. First `data: {"k0":"hello","session":id}`, then every event as it happens, `: beat` every 15 s when there is none. Ends when the listener goes or k0 stops. |
| `POST /api/session/:id/link` | `{from:{id,name,cwd,story}, to:{…}, words}`: the person named `to` with an `@` in `from`. The two may write to each other, 10 messages in all; asked again, the count starts again. `{ok, left}` |
| `POST /api/session/tell?pid=&to=<session id>` | the body is the message, as it is or as `{text}`. The sender is the session the process `pid` runs in (`$$` in its shell), never what the body says. `{ok, left}`; 404 outside a session; 409 when the two are not linked, when `to` of the link writes before `from` has asked it anything, when the messages are over, or when the other is open in a Terminal; 502/503 as `send`, and then the message is not counted. It arrives as a `hear` order, with the person's words put in it by k0 (`engine/src/between.rs`) |
| `POST /api/session/finish?pid=&to=[&now]` | only from the session the person wrote in, and only when the other is on a story: sends it `/k0-done` (`/k0-done now`), which checks and closes. `{ok, asked}`, or `{ok, already}` |
| `POST /api/session/:id/send` | `{op, cwd, name, story}` → 200 `{ok:true}` once k0 did it on the tab; 400 for an op it does not know; 503 `{"error":"k0 is not open on this Mac"}` with no k0 app connected; 502 with the reason it could not. |

The ops: `say {text, pictures:[{media_type, data(base64)}]}`, `answer {id, answers:[[question, answer]]}`,
`approve {id, remember}`, `reject {id, why}`, `approve_plan {id, then}`, `stop`, `mode {mode}`,
`model {model}`, `effort {effort}` — `mode`/`then` as Claude Code's flags (`plan`, `default`,
`acceptEdits`, `bypassPermissions`). `send` becomes a desk order `relay {session, op, cwd, name,
story}` (30 s); the app opens the session's tab from `cwd`/`name`/`story` when it has none.

One more op, `hear {text}`, is k0's own and refused by `send`: a message from another session, which
waits while a card is open instead of answering it, and opens the tab behind the one in front. The
links are kept in `$K0_HOME/talks.json`.

The events: `{"k0":"line","line":<what Claude printed>}` (only the lines the tab shows: requests it
refuses or allows by itself are not passed on), `{"k0":"op","op":<an op above>}` for everything
done to the session wherever it was done (pictures as a count of `{}`), `{"k0":"closed","code",
"complaint"}`, and — to a newcomer only, right after `hello` — each card still waiting as its
`line`, then `{"k0":"phase","phase","mode","stopped"}` and `{"k0":"can","commands":[[name, about, hint, own]],
"models":[[id, name]],"model","effort"}`. `{"k0":"beat"}` says nothing: it wakes a stream that is over. With nobody listening `publish` reads one counter and
returns.

### 4.7 Tickets — `/api/tickets` (Rust only)

What clients asked for (`core/src/tickets.rs`). `:T` is a key, `T12` or `T~3`; a number is enough.

| Method, path | Body / query | Answer and effects |
|---|---|---|
| `GET /api/tickets?repo=&space=` | both optional | every ticket, the newest request first, each as **ticketHead** (§5) |
| `GET /api/tickets/:T` | | 404 `Ticket not found`; **ticketView** |
| `POST /api/tickets` | `original` (what the client wrote) or `title`; `story_key`, `project_path` or `space_uid`; `requester, requester_id, type, module, blocking` (boolean), `blocking_scope` (`everyone`, `requester`), `status, source` (`portal, api, claude, import`; `claude` when missing), `requested_at` | ticketView *(mirrors the story)*. A ticket made for a story starts where that story is. A `status` given here is dated now, whatever `requested_at` says. 400 with a sentence for anything missing, unknown or too long (`original` 50 000 characters, the rest 200) |
| `PATCH /api/tickets/:T` | `status, title, type, module, blocking, blocking_scope, story_key` (null takes it off its story) | ticketView *(mirrors both stories)*. A status asked for here may go back. `original` and `requester` are refused: `What the client wrote, and who wrote it, is never changed: add a comment instead.` |
| `POST /api/tickets/:T/comment` | `text, author?, voice?` (`ai`, the default, or `owner`) | ticketView. `client` is refused: the client's own comments come from k0 Cloud |

Statuses: `New, Needs info, In evaluation, Accepted, Blocked, In progress, In release, Online,
Answered, Validated, Closed`. What moves by itself only goes forward: the story entering Discussed or
Planned gives Accepted, Working or Review In progress, Done Online, Postponed Blocked, Discarded
Closed, Backlog nothing. Never out of Validated or Closed; from Online or Answered, neither Blocked
nor Closed; out of Blocked, at least to the status it was blocked in. Seven days
(`tickets::validate_after`) Online or Answered since the status or the client's last comment give
Validated.

### 4.8 The second door — k0 Mobile (Rust only)

`server/src/mobile.rs`, `docs/mobile/README.md`. Off, and not spoken of, until `"mobile"` is in
`config.json`.

On the first door, for this Mac alone:

| | |
|---|---|
| `GET /api/mobile` | `{shown, on, address, port, problem, voice, devices:[{id, name, kind, added, seen}]}`; `shown` is whether the line is in `config.json`, `problem` why it is on and not reachable |
| `POST /api/mobile` | `{on}`: written to `config.json`, the door opened or closed; answers as the `GET` |
| `POST /api/mobile/code` | a new code: `{code, until, address, link, qr:[rows of "#" and " "]}`; 409 while it is off |
| `DELETE /api/mobile/device/:id` | that device is out, and its streams end |

The second door listens on `127.0.0.1:<port + 1>` and `tailscale serve --bg` carries it, on 443 or,
when that is taken by somebody else, 8443 or 10443. `Host` has to be the address Tailscale gives,
`Origin` (when present) that address, and a request come through Funnel is refused: `403`. Outside
`/api/` it serves the files of `web-mobile/`, with an `etag` and a policy that lets the page load
nothing from elsewhere. Under `/api/` everything but `pair` needs the device's secret, as
`authorization: Bearer` or in the `k0` cookie: `401` without. `K0_MOBILE_ALONE=1` leaves Tailscale
out, for tests and simulators.

| | |
|---|---|
| `POST /api/pair` | `{code, name, kind: iphone\|android\|web}` → `{device, name, secret}`, or for `web` a cookie (`HttpOnly`, `SameSite=Strict`, `Secure`) and no secret; 403 with the reason |
| `GET /api/me`, `DELETE /api/me` | who this is, and whether the Mac can write down what is said; out |
| `GET /api/home?since=<stamp>` | `{stories, repos, open, stamp, now}`, or `{same: true, stamp, now}`. A story has `stand` (`stopped ask approve turn work planning none`), `note` (the same words: the colour of its note on the board, kept while its session sleeps), `wants` (one line, worked out in code), `here` (false when it is open in a Terminal), `next`, `planned`. With `car=<language>` (`en`, `it`), asked by k0 Car, a session waiting on the person also has `spoken`: one or two sentences to read aloud, written once by Claude on the Mac (no tools, the small model, the subscription) and `null` until they are ready |
| `GET /api/session/:id/stream` | as §4.6 |
| `GET /api/session/:id/history` | `{lines, cut, cwd, recent}`: the end of the transcript, only what is shown of it; `recent` as in `/api/commands/recent` |
| `POST /api/session/:id/send` | `{op}`; where the session runs is k0's to say. Pictures are dropped |
| `POST /api/story` | `{title, text, repo_path, type?}`; a `type` that is not one of k0's is left out |
| `POST /api/story/:id/start` | `{command}` (`k0-discuss`, `k0-plan`, `k0-work`, `k0-ultrawork`, `k0-verify`) or `{resume: true}` |
| `POST /api/voice`, `…/:id?at=<byte>`, `…/:id/end?lang=<it\|en>`, `DELETE …/:id` | a recording begun (`{id, rate}`); a piece of its sound (16-bit mono) from byte `at` → `{have}`, what was already there kept once, `409 {have}` when something before it is missing; its text (`{text, ms, lang}`; `lang` in the address is used only for a phrase under two and a half seconds, whose language Whisper cannot tell); thrown away. One waits an hour for its device. What fails is written in `<k0 home>/logs/mobile.log` |
| `POST /api/drive`, `DELETE /api/drive` | somebody begins to drive: Whisper and the Claude to talk with are woken; they stopped |
| `POST /api/drive/turn` | `{said, lang, state}` → `{say, lang, do: {kind, key?, text?, title?, repo?, type?}}`: what a small Claude with no tools makes of what was said, on the subscription (`server/src/mobile/drive.rs`). It does nothing: the core decides. `504` after six seconds, and the car goes on without it |
| `POST /api/log` | `{what}`: a line in `<k0 home>/logs/mobile.log`, with the device's name: what went wrong with the sound, above all |

## 5. Shapes (A)

- **States**: a story is `Backlog, Discussed, Planned, Working, Review, Done, Postponed,
  Discarded`; an epic `Open, Done, Postponed, Discarded`. `Postponed` and `Discarded` are *put
  aside*: they carry `state_reason` (never empty; null in every other state), are never picked by
  `next`, have no `next_step`, and count neither in `done` nor in `total` of an epic's progress.
  Rust only.
- **Decision kinds**: `kind` is `rule` (default), `out` (something deliberately not done;
  `later_story_id` may point at the story it went to) or `theme` (`theme` is `costs`, `alarms` or
  `privacy`). Every decision row the API answers carries `kind, theme, later_story_id` and the
  resolved `later_key, later_state` (null without a later story). Rust only.
- **Type and module** (Rust only, K1273): every story has a `type` — `Bug, Feature, Change,
  Question, Chore` or one its project adds, or `""` for none — and a `module`, one of the names of the modules of the
  project its repository is in (§12 of the schema, `GET /api/spaces`), or `""`. A module its
  project later drops stays on the story. The modules are matched to a repository by what the
  cloud sync has already learnt about it; it never runs `git` to find out.
- **publicStory**: `id, key, title, description, body, prompt, state, state_reason, starred (bool), keep_alive
  (bool), lang, color, type, module, epic_key, epic_title, parent_key, project_path, project_name, deps, blocked,
  decisions_total, decisions_open, checks_total, checks_passed, violations_open, session, git
  (null), sort_hint, created_at, updated_at, completed_at, status_since, state_since, next_step`.
- **session (public)**: `id, session_id, alive, status, work_path, terminal_window_id, auto_send,
  auto_closed, started_at, ended_at, opened_with, close_asked_at, close_asked_by` or null.
- **publicEpic**: `id, key, title, body, state, state_reason, lang, project_path, project_name,
  sort_hint, round {n, estimated_total}|null, decisions_total, decisions_open, progress {done,
  total}` (top-level stories only, put-aside ones not counted).
- **ticketHead** (Rust only): `id, key, title, status, source, requester, requested_at, type, module,
  blocking (bool), blocking_scope, project_path, space_uid, story {id, key, title, state} | null, links
  [{url, label}], comments (how many), last_comment {voice, author, text, at} | null, updated_at`.
- **ticketView** (Rust only): ticketHead with `original`, `comments` as the list, `attachments [{name,
  mime, size, at, local_path, trouble}]`, `events [{kind (status, validated, reopened,
  closed, close_refused, edited), status, by (client, owner, api, ai, k0), who, at}]` and `times {first_reply,
  taken_on, closed}`, each `{at, after (ms from the request)}` or null.
- **uat**: `story_id, title, intro, risks, risks_accepted_at, restore, state (draft, ready, running, waiting: only steps for a person are left, finished), counts, parts [{id, n,
  title, about, restore, done, steps [{id, n, label ("1.2"), action, expect, actor, touches, state, by, note, shot, at}]}], pictures
  (the folder), updated_at`. `counts`: `state, total, passed, failed, blocked, skipped, doing, todo, next` (the label of the first
  step left, or else of the first one for a person). It stays on this computer: the three tables `uat, uat_part, uat_step` are not synced.
- **storyView**: in Rust also `tickets [ticketHead]` and `uat` (its `counts`, or null); `story, epic, rounds [{n, estimated_total, question, answer, at}], decisions [{id,
  n, label, owner, text, source, kind, theme, later_key, later_state, superseded_by, at}] (effective: epic's first, labelled
  K7·D3), epic_rounds, checks (rows), runs [{run, at, kept, violated, na}] newest first,
  latest_run, violations [{decision_id, label, text, evidence}], blocks [{id,key,title,state}], plan,
  log [{at, session_id, text}], sessions (rows), session`.
- **epicView**: `epic, rounds, decisions (labelled), stories [publicStory]`.
- **epicLive**: `state, round, decisions (standing count), stories (count), updated_at`.
- **liveView**: `state, round, decisions, checks_passed, latest_run, session, updated_at`.
- **linkedView**: `story {id,key,title}, edges [{from: key, to: key}], stories [{id, key, title,
  repo, repo_name, state, status, session_alive, downstream, last_log}]`.
- **roadmap**: `{repo, repo_name, epics [stage], out {epics [{id, key, title, state, reason}],
  stories [{id, key, title, state, reason, epic_key|null}]}}`. `epics`: the repo's `Open` epics by
  `sort_hint, id`, each `{id, key, title, why (body), state, sort_hint, progress {done, total},
  stories [{id, key, title, tldr, state, deps [keys it waits on, any repo], blocked (a dep not
  Done), session_status (null when it never had a session), session_alive}], out [{id, label
  (K7·D3), text, later_key, later_state}], themes [{theme, decisions [{label, text}]}]}`.
  `stories` are the epic's top-level ones not put aside, each after the stories of the same list it
  waits on, otherwise in `sort_hint, id` order. `tldr`: the text after a leading `TLDR:` line of
  the body (bold allowed), or the line under a `# TLDR` heading, else the body's first line that
  is neither blank nor a heading (the description's when the body is empty), at most 200
  characters. `out`/`themes`: the
  epic's standing (not superseded) decisions of that kind; `themes` always lists `costs, alarms,
  privacy` in that order, empty lists included. Top-level `out`: every Postponed/Discarded epic and
  story of the repo, `reason` = `state_reason`.
- **whereabouts** (with `uat`, as in storyView): `{story {id, key, title, state, state_reason, project_path}, repo_name, epic {id,
  key, title, why, state, progress {done, total}}|null, before [stories it waits on], after
  [stories waiting on it], handovers {from, to}, out [as the roadmap's out, [] without an epic]}`; `before`/`after`
  items are `{id, key, title, state, project_path, repo_name}` and may be in other repositories.
  `handovers`: `from` is the story that handed this one over (or null), `to` those it handed over,
  the ones still open first; the same items. Read from the `- From:` line (§8), with or
  without an arrow; `before`/`after` are not changed by it.
- **next_step** (`nextStep`): null when the session is alive, the state is Done/Review/Postponed/Discarded, or Working
  with no session; `Resume` when a session id exists; Planned→`k0-work`; Discussed→`k0-plan`;
  Backlog→`k0-plan` if anything standing was decided (own or epic) else `k0-discuss`.
- **next(repo)**: `{enabled, story, why, waiting_for, blocked}`; Done, Postponed and Discarded
  stories are never candidates; ranking: alive, Review (oldest
  status first), not split, not blocked, starred, readiness (Planned, Discussed, Backlog), sort_hint,
  id. Empty repo: `{enabled:true, story:null, waiting_for:[], blocked:[], why:"There is nothing open
  in <name>."}`.
- **mayFinish**: `{ok, why, violations [{decision_id,label,text}], closed_since [{key,title}]}`.

## 6. The database (A)

The schema, triggers and migrations are `db.js`'s, reproduced statement by statement in
`core/src/db.rs`; `~/k0/docs/database.md` explains every column. In order, on open:

1. `PRAGMA journal_mode = WAL`.
2. `card` → `story`; `session_event.card_id` → `story_id`; drop index `idx_event_card`.
3. `CREATE TABLE IF NOT EXISTS` for `epic, story, session, decision, decision_check, check_item,
   dependency, round, story_log, key_seq, session_event, pref, dev_server, usage_file,
   usage_session, usage_hour, usage_event, usage_account, usage_limit` and their indexes.
4. Additive columns on `story` (`state_reason`, and `type`, `module` as `TEXT NOT NULL DEFAULT ''`,
   among them, Rust only), `epic.state_reason`,
   `session_event.kind`, `session.opened_with, pid, proc_start, close_asked_at, close_asked_by`.
5. `pref(chiave, valore)` → `(key, value)`; colour `giallo` → `yellow`.
6. `decision`/`round` rebuilt with `epic_id` and the owner CHECK, `decision_check` rebuilt with
   `story_id` (foreign keys off, `legacy_alter_table` on, one transaction).
7. Additive columns on `decision` (Rust only): `kind TEXT NOT NULL DEFAULT 'rule'`, `theme TEXT`,
   `later_story_id INTEGER REFERENCES story(id) ON DELETE SET NULL`. Indexes
   `idx_decision_story/epic`, `idx_round_story/epic`. The cloud keeps rows as documents, so the new
   columns travel with no change there; `later_story_id` travels as `later_story_id_uid`.
8. `sessions-split` (once, recorded as pref `schema.sessions-split`).
9. `PRAGMA foreign_keys = ON`.
10. Cloud: `uid` on the nine synced tables, `outbox`, `sync_flag` (applying reset to 0), uids
    filled, unique indexes `idx_<t>_uid`, triggers `sync_<t>_insert|update|delete` — the SQL text
    is identical to Node's so `sqlite_master` is the same whichever program created the file.
11. Missing keys allocated (`key_num = 0`, in `created_at, id` order).
12. Rust only: `space (uid PRIMARY KEY, name, repos JSON, modules JSON, types JSON, validate_days, changed_at)` — the projects
    as they came down from k0 Cloud. Not a synced table: no `uid` trigger, no outbox; a row is
    replaced only by a change at least as recent (`changed_at`), and deleted when the cloud says
    so.
13. Rust only: `ticket`, `ticket_comment`, `ticket_link`, `ticket_attachment`, `ticket_event`, synced
    like the nine. `ticket.story_id` is set to null when the story goes. `settled_at` is null on a
    row a client wrote until this machine has applied the rules to it; `held_status` is what a
    Blocked ticket was. `ticket_attachment.local_path, tried_at, trouble` never leave the machine.
    `ticket_early (kind, uid, seq, record, PRIMARY KEY (kind, uid))` is this machine's own, with no
    trigger and no outbox: rows that came down before the one they point at, as they came. For a
    ticket, which is written all the same, it is the link to its story that waits.
    Old k0 neither reads nor changes these tables.

Ticket keys: `T<n>`, `T~<n>`, counted by `key_seq['~tickets']` and `['~provisional-tickets']`, or by
k0 Cloud.

Keys: `K<n>`, `K~<n>` for provisional (negative) numbers. Without the cloud the next key is
`max(key_seq[''], highest key + 1)`, and `key_seq['']` moves past it; never reused.

## 7. config.json (A)

Written on first start as `JSON.stringify({"//": NOTE, closeIdleTerminalsAfterHours: 12,
backlog: true, updateCheck: true, dictation: false, dictationEngine: ""}, null, 2) + "\n"`; re-read
when its mtime changes. Normalised: hours (≤0 → 0, else ≥1, junk → 12), `backlog`/`updateCheck`
(only `false, 0, off, no` turn them off), `dictation` (only `true`, `"true"`, `"on"`),
`dictationEngine` (`apple`/`whisper`/``), `terminal` (`system`/`k0-desk`, not written by default).

## 8. The `.k0/` mirror (A, byte-identical)

In `<repo>/.k0/` only when the backlog is on, the repo is a directory with a `.git`, and `.k0` is
not a symbolic link: `README.md` (written once), `epics/K<n>-<slug>.md`, `stories/K<n>-<slug>.md`
(slug: lowercase, non-alnum runs → `-`, trimmed, 40 chars). A story file is front matter (`key,
order, epic, parent, state, color, type and module (only when set; Rust only), starred, keep_alive (only when on), depends_on [..], tickets [T12 Online, ..] (only when there are any; Rust only),
sessions [..], lang, created, updated, completed`, then hand-written keys), `# K<n> · <title>`, the
description, kept lead paragraphs, `## Why`, `## Prompt`, `## Discussion` (`### Round n of t`,
`**Q**`, `**A**`), `## Decisions` (`- **D1** text *(from K7)* *(superseded by D3)*`; rules only), `## Out` (`- **D2**
text *(later K12)*`), `## Themes` (`- **D3** costs — text`), `## Plan`,
`## Verification` (`### Run n`, `- **D1** kept — evidence`, then the checklist `- [x] 1. text`),
`## UAT` (Rust only, only when there is one: `- **Risks** …`, then `### 1. part` and `- [x] 1.1 what to do` with `expect`,
`as`, `touches`, `by`, `note` under it; `x` passed, `!` failed, `?` blocked, `-` skipped; never the pictures),
`## Log` (`- YYYY-MM-DD · session <id> — text`), then hand-written sections. Headings inside prose
go one level down. Epic files: `key, order, state, reason, lang, created, updated`, `## Why`,
`## Discussion`, `## Decisions`, `## Out`, `## Themes`, `## Stories` (`d/t done` without the
put-aside stories, and `- **K1** · title — State`, `— Postponed: reason`). A story's front matter
has `reason` after `state` when it is Postponed/Discarded (Rust only; Out, Themes and reason are
read back too). Files
are renamed when the title changes, removed when the item is deleted or moves repository, and
read back by `importRepo` into an empty repository.

A story handed over from another repository (`/k0-handover`) is an ordinary story whose `body`
carries a `## Handover` section (`- From: <folder> · <key> · session <name>`), one level down in
the file like any heading in prose, plus an arrow from the sender's story to it. The skills read
it, and the server reads the key on the `From:` line, for `whereabouts`. The k0 app's `settings.json` has `handover_autostart` (default
`false`): when true, `/k0-handover` starts the new story's session in Plan. The same file has
`closing_summary` (default `true`): new conversations are started with the closing rule
(`engine/src/closing.rs`). And `weekends` (default `true`): Saturday and Sunday count among the days
the week's allowance is shared over, in Context.

## 9. Background loops

| Loop | What it does | Phase |
|---|---|---|
| Watching round (`tick`), every 2 s while a session is live or the board was looked at in the last 15 s, else every 60 s; immediately after any non-GET API request | per story: follow `/clear` (`followTerminal` → `rebindSession`), derive status, record pid/proc start, `applyDerivedStatus` (moves Backlog/Discussed/Planned → Working for a working session), adopt `work_path` | **A** for the database part, with live sessions = the k0 app's held windows; reading `~/.claude/sessions` and transcripts is **B** |
| — finish waiting, every round | closes stories whose session asked (`finishDue`), or puts them in Review with a log line when a decision is broken | **A** (closing the terminal is B) |
| — session names (`names.keep`, renameSession, `renameDue`) | window titles, transcript names, `/rename` | B |
| — git marks (`git.watch`) | `status`/`rev-list` per repository, 30 s/60 s | B |
| — power guard, every minute | `mode.guard()` | B |
| — idle sweep, every minute (offset 30 s) | closes terminals idle past `closeIdleTerminalsAfterHours` | B |
| — update check, hourly (asks npm at most daily) | | B |
| — tickets, hourly (Rust only) | validates the ones no client has answered for the days their project says, seven when it says nothing; with k0 Cloud, only within two minutes of a round that brought everything down. A machine whose tickets were ever numbered by k0 Cloud (pref `cloud.tickets`) and that is signed out validates none until it signs in again: a client may have answered there | |
| Usage reader (`usage.start`) | reads transcripts into `usage_*` | B |
| Cloud sync (`sync.start`, every 5 s) | outbox → Supabase, pull; in Rust also the repositories as `project` rows (read once a minute, sent when they change) and `space` rows brought down, and stories left from outside (`deposits.rs`, [cloud-api.md](cloud-api.md)) written in Backlog; and tickets (`tickets.rs`): their rows wait in the outbox until `k0_reserve_tickets` answers, then everything is read once more from the start and numbers are given; a ticket the cloud already has keeps the number it has there. Rows that come before their ticket wait in `ticket_early`, for as many rounds as it takes. A ticket that comes before its story is written without it, and until the story comes its `story_id_uid` goes up as the cloud had it, never null, unless `story_key` is changed here. When a round has brought everything down, what can be tied is tied and what clients wrote is settled. Their files (25 MB at most) come last | B |
| Machine and dev-server sampling (3–4 s while watched) | process table, listeners | B |
| Writer jobs | `claude -p` for ChangeLog and What's New | B |
| Desk long-poll | holds `GET /api/desk/next` up to 25 s | **A** |

## 10. Checking the contract

- `cargo test -p k0-core -p k0-server -- --include-ignored` — the rules of `~/k0/test/` (db,
  migration, states, decisions, arrows, backlog, recency, mirror, finish, settings, names, guard,
  desk, JSON, and for phase B clear, usage, prices, mode, idle, windows, knife, command, worktree,
  servers, machine, files, refs, changelog, writer, update, cloud, dictate), each service against
  the `Fake` runner, and the server over a real socket. The only real program a test may run is
  `git` in a scratch directory (`testing::GitOnly`). 188 tests (12 December 2026).
- `node scripts/contract/diff.mjs` — old k0 and the Rust server, one after the other on the same
  scratch paths, replay the same sequence of calls: the phase A sequence (epics, stories, tasks,
  rounds, decisions, checklists, counter-checks, arrows, next, order, finish, attach, imports, the
  dashboard's door, deletes, the board and its stamp, the desk, the guard, the switch, a restore
  from `.k0/`) and the phase B routes (sessions to import from a scratch `~/.claude`, files, file,
  raw, save, reveal, site, changelog and its writer, usage, cloud, `/auth/callback`, dictate,
  modes, dev servers, relayout, the knife, focus/close/start/resume, the backlog starts, worktree,
  What's New). Old k0 runs behind `sandbox.mjs`, the Rust server with `K0_RUNNER=sandbox`: both see
  every process fail as `/usr/bin/false` would, no signal, no network. Answers are compared after
  timestamps, uids, file mtimes, pids and freshly made session ids are set aside, `.k0/` files after
  ISO dates are; the schema is compared; old k0 then opens the database the Rust engine wrote.
  Last run: 179 calls identical (1 after its expected difference), 7 `.k0/` files identical (1
  after old k0's repeated description), schema identical, 5/5 cross reads identical.
- `node scripts/contract/diff.mjs --real <copy of k0.db>` — every read route (phase B ones
  included: usage, sessions, cloud, dictate, the month's recap) over a copy of a real board, its
  repositories rewritten to scratch folders before either server opens it. Last run, on a fresh
  `sqlite3 -readonly ~/.k0/k0.db ".backup …"` copy deleted afterwards: 6239 read calls identical.

Not compared in the board: `platform`, `update`, `stamp` and the living half except `urgent`
(they depend on the machine), and the order of `projects` among repositories touched in the same
round.

### The differences on purpose

- **A story's description is written once.** Old k0's `storyFile` prints the description under the
  title and then keeps every paragraph under the title as hand-written (`keptLead(prev)` is called
  without its `printed` argument), so the copy grew by one paragraph per write. The Rust engine
  passes `printed` (true when the description is not empty; always false for an epic), as the
  comment in mirror.js intends: the previous file's first paragraph is the standfirst and is not
  kept again; notes written under it still are. `diff.mjs` takes old k0's extra copies out of its
  files before comparing and counts the files where it had to. Importing a `.k0/` folder is
  unaffected: the description is the first paragraph either way.
- **Types and modules** (K1273) exist only here: old k0 has no `type` or `module` on a story and no
  `types` or `modules` lists on the board. `diff.mjs` sets them aside before comparing. A `.k0/`
  story file carries `type:` and `module:` only when the story has them, so files of stories
  nobody labelled are unchanged.
- **Tickets** (K1274) exist only here: five tables with their triggers and indexes, `/api/tickets`,
  `tickets` in storyView and the `tickets:` line of a `.k0/` file, written only when a story has some.
  `diff.mjs` sets them aside.
- **The engine says it is Rust**: the `x-k0-engine: rust` header and `engine` in `/api/status`
  (§2). `diff.mjs` sets the field aside.
- **Attach takes any slash command** (`/branch-commit-push`, `/k0-plan K42` → `k0-plan`): the k0
  app opens sessions for any skill. A bare word that is not one of k0's ten, and a missing command, are
  refused as before (the harness checks `rm -rf`).
- **Versions and updates.** The version is the constant `0.14.0`, continuing old k0's numbering on
  the shared database so neither program sees a jump. `POST /api/update/check` answers
  `{latest: null, version}` and the hourly check does nothing — npm makes no sense for the app;
  story K1698 (automatic versioning and self-update) replaces it. What's New reads `CHANGELOG.md`
  from `K0_ROOT` (none yet in this repository), so its `entries` differ from old k0's own; the
  harness sets them aside.
- **Dictate's helper is the app's.** Old k0 built the helper from source and ran launchctl; the
  server here builds and registers nothing (`platform/dictate.rs`): the k0 app ships the helper in
  its bundle and registers it itself (docs/mac.md). `enable`/`disable` record the setting.
- **Threads, not promises.** What Node did without awaiting (idle sweep, finish-waiting, renames,
  window titles, git and machine sampling, the usage reader, sync, writer jobs, whisper) runs on
  latched threads that end with `Handle::shutdown`; the database lock is never held across a
  process, a wait for a window or a request. Window titles are queued and set from the loop's
  thread after the database is let go (names.rs).

## 11. Embedding, and the one way out to the machine

- `k0_server::start(Config) -> io::Result<Handle>` opens and migrates the database, writes
  `config.json` if missing, runs the start-up of the services (dev servers reconciled, usage
  reader, cloud sync, the power mode restored), starts the watching loop and serves on
  `127.0.0.1:<port>` on threads of its own. Port `0` picks a free one: `Handle::port()`. A port in
  use or a database that cannot be opened is the `Err`. `start_with(cfg, runner)` takes the runner.
- `Handle::shutdown()` (also on drop; idempotent): no new request, the loop ends, the power mode is
  released (caffeinate stopped, the lid flag put back), writer jobs, sync and whisper stopped, the
  socket closed. `Handle::wait()` blocks until then. `k0-server` (the binary) does exactly this on
  SIGTERM/SIGINT/SIGHUP. `Config::from_env()`, `Config::scratch(dir)`.
- Every effect — a process run or spawned, a signal, an HTTP request — goes through `app.run`, one
  `Runner` (`server/src/services/run.rs`): `Real` (the machine), `Sandbox` (`K0_RUNNER=sandbox`,
  what sandbox.mjs does to old k0), `Fake` (tests: records calls, answers from scripts).
  `k0_server::testing::scratch(name)` gives an app on a scratch home with a `Fake`, and
  `Scratch::call(method, url, body)` calls a route without a socket.

## 12. Not ported

- The installer and the OS service (`platform/darwin/service.js`, `extras.js`, `bin/`): the k0
  app owns its start; the sudoers rule `sudo -n pmset` relies on is still put there by old
  k0's installer.
- Linux and Windows adapters (`platform/linux`, `platform/win32`, `shared/tmux.js`): macOS only for
  now; elsewhere every capability reads false with a note, as old k0's `unsupported` adapter.
- The web board and its static files (`web/`): anything outside `/api/` and `/auth/callback` is
  `404 Not found`, with one exception. `GET /api/file/pdf` prints `/files.html?repo=&f=&pdf=1`,
  and this server answers that one address with a page of its own (`services/print.rs`): the
  document alone, self-contained (no script, styles inline, pictures through `/api/file/raw`),
  markdown laid out in GitHub's flavour (raw HTML shown as text), any other text file in a
  monospaced block that wraps, on A4 with 22/18/24 mm margins and `page / pages` at the foot. It
  sits behind the same guard as the file routes. It is not old k0's viewer page, so a PDF made by
  the two programs does not look the same.
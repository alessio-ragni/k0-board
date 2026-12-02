import http from 'node:http'
import fs from 'node:fs'
import path from 'node:path'
import crypto from 'node:crypto'
import zlib from 'node:zlib'
import * as db from './db.js'
import { allowed } from './guard.js'
import { ROOT, LOG_DIR } from './paths.js'
import {
  readLiveSessions,
  deriveStatus,
  followTerminal,
  forgetSession,
  forgetDeadSessions,
  renameSession,
  busy,
  resumeFindsItRunning,
  conversationSaved,
} from './watcher.js'
import {
  launch,
  focusWindow,
  sessionName,
  closeTerminal,
  titleName,
  renameDue,
  renameLive,
  applyModeToWindows,
  relayoutWindows,
  forgetRenameAttempts,
} from './launcher.js'
import * as mode from './mode.js'
import * as settings from './settings.js'
import { dueForClose } from './idle.js'
import { finishDue, whenToFinish, sessionOfPid } from './finish.js'
import { listProjects, onDisk, projectName, rootOf } from './projects.js'
import { scanSessions } from './sessions.js'
import * as git from './git.js'
import * as changelog from './changelog.js'
import * as writer from './writer.js'
import * as files from './files.js'
import * as pdf from './pdf.js'
import * as machine from './machine.js'
import * as servers from './servers.js'
import * as backlog from './backlog.js'
import * as mirror from './mirror.js'
import * as worktree from './worktree.js'
import * as update from './update.js'
import * as usage from './usage.js'
import * as cloud from './cloud.js'
import * as sync from './sync.js'
import * as names from './names.js'
import * as dictate from './dictate.js'
import { report as platformReport, capabilities, why, dictate as dictateApp, metrics } from '../platform/index.js'
// The same front-matter reader the viewer uses: the PDF has to be called what the page is
// called, and two different readings of the same header would give two different names.
import { matter, titleOf } from '../web/md.js'
// The knife's rule, shared with the board so the number on the button is what actually closes.
import { closable } from '../web/knife.js'

const WEB = path.join(ROOT, 'web')
const PORT = Number(process.env.K0_PORT || 4319)

// ── The watching loop ────────────────────────────────────────────────────────
// Runs with the tab closed too, so the history of statuses has no holes — but at the pace the
// work in front of it deserves rather than always flat out. See `schedule`, below.
function tick() {
  const live = readLiveSessions()
  const dirs = new Set()
  // The directories of the sessions actually running, which is the shorter list git falls back to
  // when nobody is looking at the board. See the call to `git.watch` below.
  const working = new Set()
  for (let story of db.listStories()) {
    // `/clear` or `/resume` inside the story's terminal: same process, another conversation. The
    // story follows its terminal before anything below asks whether the session is still there —
    // otherwise the answer would be no, and everything that follows from a session ending would.
    const moved = followTerminal(story, live, db.storyOfSession)
    if (moved) {
      forgetSession(story.session_id)
      db.rebindSession(story.session_row_id, moved)
      story = db.getStory(story.id)
      mirrorStory(story.id)
    }
    const { status, alive } = deriveStatus(story, live)
    // The process behind a live session, kept so the story can find its terminal again after the
    // conversation in it has changed id. Written only when it changed: see `setSessionProcess`.
    const proc = alive ? live.get(story.session_id) : null
    if (proc && (Number(proc.pid) !== story.session_pid || (proc.procStart ?? null) !== story.session_proc_start)) {
      db.setSessionProcess(story.session_row_id, Number(proc.pid), proc.procStart ?? null)
    }
    // The session has just gone out: now that nobody is rewriting the transcript any more, we
    // put in it the name the story has today. That is how a rename made while the session was
    // running still reaches the list of sessions you can resume.
    if (story.session_id && story.session_alive && !alive) {
      renameSession(story, sessionName(story))
    }
    // The name every one of its sessions should have — key and title — wherever that changed.
    names.keep(story, live)
    // Still running under the old name, and sitting idle: the rename goes in as a `/rename`
    // typed into its window — the first time that window is the one in front of you, since
    // nothing is ever raised to type into it. Not awaited, for the same reason `sweepIdle` is not.
    if (alive && renameDue(story, live.get(story.session_id))) renameNow(story)
    // The row goes with it: it already carries the current session's columns, so this round asks
    // the database nothing extra for the stories where nothing has changed — which is most of them.
    db.applyDerivedStatus(story.id, status, alive, story)

    // Where it is really working: with an isolated worktree that is not the repository, and a
    // worktree has a working tree of its own. Claude Code's session file tells us, the same
    // source the statuses come from. It is kept after the session ends too: if the worktree is
    // still sitting there with work in it, the story has to be able to say so.
    //
    // Only when k0 has nothing better, and that condition is the whole of it. `worktree.js`
    // writes `work_path` itself the moment it opens one, and the cwd Claude Code reports is the
    // directory the TERMINAL was started in — the repository. Adopting it unconditionally meant
    // this loop overwrote a worktree one second after it was made, and then the merge at the end
    // would have committed in the base repository instead. Two writers, one column, once a
    // second. A path that is no longer on disk is not better than nothing, so that one is
    // replaced: a worktree removed by hand leaves the story free to learn where it is now.
    const cwd = story.session_id ? live.get(story.session_id)?.cwd : null
    const stale = story.work_path && !fs.existsSync(story.work_path)
    if (cwd && cwd !== story.work_path && cwd !== story.project_path && (!story.work_path || stale)) {
      db.setWorkPath(story.id, cwd)
    }
    dirs.add(story.project_path)
    dirs.add(cwd || story.work_path)
    if (alive) working.add(cwd || story.work_path || story.project_path)
  }
  // The git marks, and the one place k0 was spending most of its day.
  //
  // Every story's repository was being asked `status` and `rev-list` every five seconds, awake or
  // not, looked at or not: on a board covering a couple of dozen repositories that is nine git
  // processes a second, for ever, and the dead ones piled up faster than they could be buried.
  //
  // So the same rule `machine.js` and `servers.js` have always followed applies here too: the full
  // list only while somebody is in front of the board. Away from it, the only repositories worth
  // asking about are the ones a session is working in — their mark is on a post-it that is moving.
  // With neither, nothing is asked at all.
  // What is kept is always the full list, so a glance at the board is answered out of what is
  // already known rather than by reading two dozen repositories from cold. What is asked about is
  // the narrow one: see `watch`.
  const watched = Date.now() - lastBoard < ATTENTION
  git.watch([...dirs], watched ? listProjects().map((p) => p.path) : [], watched ? [...dirs] : [...working])

  // The power levers are checked once a minute rather than every round: reading the power
  // state costs processes, and the things it has to follow — the mains plugged in or out, the
  // battery going down — do not change from one second to the next.
  if (due('power', MINUTE)) mode.guard()
  // The forgotten terminals, on the same cadence but half a minute off it, so the two jobs that
  // only run once a minute never land in the same round as each other.
  if (due('sweep', MINUTE)) sweepIdle(live)
  // A close asked for from inside a session, now that the session has finished: every round, not
  // once a minute, because the window is waiting to go and somebody is watching it.
  finishWaiting(live)
  // The one request k0 makes. Once an hour is how often it is OFFERED: `check` asks npm at most
  // once a day and answers out of what it already knows the rest of the time, and it never
  // rejects — a laptop with no network simply leaves the board saying nothing about updates.
  if (due('update', HOUR)) update.check()

  // What the sessions that have ended left behind. Nothing else ever cleared it: a session only
  // gets a goodbye when a story is deleted or a terminal is closed on purpose, and most of them
  // simply end.
  forgetDeadSessions(live)
  forgetRenameAttempts(live)
  names.roundDone()

  // Handed back so the pace of the next round can follow what is actually running.
  return live
}

const MINUTE = 60_000
const HOUR = 3_600_000

/**
 * The jobs that ride inside the loop without being the loop's business, each on a clock of its own.
 *
 * They used to count rounds, and a round used to be a second, so counting rounds and reading the
 * clock were the same thing. They stopped being the same thing the moment the loop learnt to slow
 * down: at a round a minute, `rounds % 3600` would come round once every two and a half days. The
 * clock is what these three always meant.
 *
 * Seeded so they keep the spacing they were written with: the power levers on the first round, the
 * idle sweep half a minute behind them so the two never land together, and the update offered
 * three quarters of a minute in.
 */
const lastRun = new Map([
  ['sweep', Date.now() - MINUTE / 2],
  ['update', Date.now() - HOUR + 45_000],
])
function due(job, every) {
  const at = Date.now()
  if (at - (lastRun.get(job) ?? 0) < every) return false
  lastRun.set(job, at)
  return true
}

/**
 * Gives back the memory of the windows you have stopped using.
 *
 * It does exactly what the `Close` link on a post-it does, and on purpose the same three moves
 * and not a path of its own: stop the session, shut the window, forget the window. The story
 * stays where it is with the status it had, the session is untouched, and `Resume` picks the
 * conversation up where it was — a closed terminal is not a lost session.
 *
 * Deliberately not awaited by `tick`: closing a terminal waits up to two seconds for the process
 * to go, and the watching loop must not be held up by it. Hence the latch, the same one
 * `machine.js` and `servers.js` keep for their own sampling — `setInterval` will happily start a
 * second round on top of the first.
 */
let sweeping = false
async function sweepIdle(live) {
  if (sweeping) return
  const hours = settings.read().closeIdleTerminalsAfterHours
  const due = dueForClose({ stories: db.listStories(), live, hours })
  if (!due.length) return
  sweeping = true
  try {
    for (const story of due) {
      try {
        await closeTerminal({ winId: story.terminal_window_id, pid: live.get(story.session_id)?.pid })
        db.setTerminalWindow(story.id, null) // that window is gone; Resume opens a new one
        db.setAutoClosed(story.id, true)
        console.log(`k0 — "${story.title}" sat still for ${hours}h: its terminal is closed, Resume picks it up`)
      } catch (err) {
        // One window that refuses to go must not take the others with it, and must certainly not
        // take the server: nothing is awaiting this, so a rejection escaping here would end the
        // process outright. It runs unattended — the next round is the retry.
        console.error(`k0 — could not close the terminal of "${story.title}": ${String(err?.message || err)}`)
      }
    }
  } finally {
    sweeping = false
  }
}

/**
 * Closes the stories whose own session asked for it, once that session has finished its turn.
 *
 * The same door as the post-it's Done, the refusal over a broken decision included: a decision
 * broken since the ask is just as broken. Refused, the story is handed back — Review, the window
 * left open, and the reason in its Log — rather than left waiting for a close that is not coming.
 * Not awaited by `tick`, and latched, for the same reasons as `sweepIdle`.
 */
let finishing = false
async function finishWaiting(live) {
  if (finishing) return
  const due = finishDue({ stories: db.listStories(), live })
  if (!due.length) return
  finishing = true
  try {
    for (const story of due) {
      const by = story.close_asked_by || 'a session'
      try {
        const may = backlog.enabled() ? backlog.mayFinish(story.id) : { ok: true }
        if (!may.ok) {
          db.cancelClose(story.id)
          db.setState(story.id, 'Review')
          db.addLogEntry(story.id, { text: `Not closed: ${by} asked for it, but ${may.why}` })
          mirrorStory(story.id)
          console.log(`k0 — "${story.title}" was not closed: a decision is broken. It is in Review.`)
          continue
        }
        await finishStory(story)
        db.addLogEntry(story.id, { text: `Closed by ${by} when its session had finished.` })
        mirrorStory(story.id)
        console.log(`k0 — "${story.title}" is done: ${by} asked, and its session has finished`)
      } catch (err) {
        console.error(`k0 — could not close "${story.title}": ${String(err?.message || err)}`)
      }
    }
  } finally {
    finishing = false
  }
}

/**
 * Types the story's name into its live session, and says in the log what came of it. Never
 * rejects: it runs from the watching loop with nobody awaiting it, and a rename that fails is a
 * line in the log, not the end of the server.
 */
async function renameNow(story) {
  try {
    const res = await renameLive(story)
    if (res.sent) console.log(`k0 — "${story.title}": its session is now called ${res.name}`)
    return res
  } catch (err) {
    console.error(`k0 — could not rename the session of "${story.title}": ${String(err?.message || err)}`)
    return { sent: false, why: String(err?.message || err) }
  }
}

/**
 * A story's name is its sessions' name: when the title or the key changes — a move to another
 * repository can hand out a new key — it has to change over there too. Both doors an edit comes
 * through pass here, the post-it's dialog and the skills' route, so the window's title bar and
 * the closed transcripts follow at once instead of at the next round of the loop, which at rest
 * is a minute away. The live session itself is renamed by the loop, through `/rename` typed into
 * its window the first time that window is in front of you and sitting idle — not here, because
 * you have just pressed Save on the board and the keyboard is yours. See names.js.
 */
function followName(before, after) {
  if (!after.session_id || sessionName(after) === sessionName(before)) return
  names.follow(after)
}

/** When somebody last looked at the board. */
let lastBoard = 0

// ── The pace of the loop ─────────────────────────────────────────────────────
/**
 * How long until the next round, and why it is not always the same.
 *
 * The loop is here to watch live sessions: while one is running, the post-it has to change colour
 * as soon as the model stops and turns to you, and the menu bar's notification rides on that same
 * round. So with a session open, or with somebody in front of the board, it runs flat out.
 *
 * With neither, there is nothing it could possibly see change. A story only ever starts through
 * the API, and that wakes the loop by hand — so at rest it drops to a round a minute, and k0 stops
 * costing anything at all on a machine nobody is using. It used to run the whole round, git and
 * all, once a second for ever, through the night.
 *
 * Two seconds rather than one even when busy: nothing on a board moves fast enough for the
 * difference to be visible, and it halves everything a round does.
 *
 * `unref` for the reason `machine.js` and `servers.js` have it — this timer must never be the
 * thing keeping the process alive.
 */
const BUSY = 2000
const RESTING = MINUTE
const ATTENTION = 15_000

let timer = null
let nextAt = 0
/** The gap the loop last chose for itself, which the machine chip shows as it is. */
let pace = BUSY
function schedule(ms) {
  if (timer) clearTimeout(timer)
  nextAt = Date.now() + ms
  timer = setTimeout(round, ms)
  timer.unref()
}

function round() {
  let live = null
  try {
    live = tick()
  } catch (err) {
    // A round that throws must not be the last one: the loop is unattended, and the next round is
    // the retry. Anything else here would leave k0 alive but blind.
    console.error(`k0 — the watching loop stumbled: ${String(err?.message || err)}`)
  } finally {
    pace = live?.size || Date.now() - lastBoard < ATTENTION ? BUSY : RESTING
    schedule(pace)
  }
}

/**
 * Something the loop could not have seen coming — a session started, resumed or closed, or the
 * board was just asked for.
 *
 * It only ever brings the next round forward, never pushes it back. `/api/board` calls it several
 * times a second while somebody is watching, and a wake that reset the timer each time would be a
 * round on every request: worse than the once a second this was written to get rid of.
 */
function wake(within = BUSY) {
  if (nextAt - Date.now() <= within) return
  schedule(within)
}

// ── API ──────────────────────────────────────────────────────────────────────
const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.json': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.woff2': 'font/woff2',
  '.woff': 'font/woff',
  '.ttf': 'font/ttf',
}

// Below this, compressing costs more than it saves: the header alone is twenty bytes and the
// round trip through zlib is not free. The short board answer lands well under it and goes out
// as it is; the full one is a hundred times this and comes back about six times smaller.
const COMPRESS_OVER = 4096

const send = (res, code, body) => {
  const json = JSON.stringify(body)
  const headers = {
    'content-type': 'application/json; charset=utf-8',
    // These replies carried no cache instruction at all, and a browser given none falls back on a
    // heuristic of its own. Nothing here should ever be reused: the board asks once a second and
    // every answer is different, so an answer kept is only an answer that could come back stale.
    'cache-control': 'no-store',
  }
  // `mayZip` is set once per request, where the request's headers are — see the server below.
  // Gzip is in the runtime, so this is still a program with no dependencies.
  if (res.mayZip && Buffer.byteLength(json) >= COMPRESS_OVER) {
    const zipped = zlib.gzipSync(json)
    res.writeHead(code, { ...headers, 'content-encoding': 'gzip', 'content-length': zipped.length })
    return res.end(zipped)
  }
  res.writeHead(code, headers)
  res.end(json)
}

const clamp = (raw, fallback, min, max) => {
  const n = Math.floor(Number(raw))
  return Number.isFinite(n) && n > 0 ? Math.min(max, Math.max(min, n)) : fallback
}

const readBody = (req) =>
  new Promise((resolve, reject) => {
    let raw = ''
    req.on('data', (c) => {
      raw += c
      if (raw.length > 1e6) reject(new Error('Request body too large'))
    })
    req.on('end', () => {
      try {
        resolve(raw ? JSON.parse(raw) : {})
      } catch (e) {
        reject(e)
      }
    })
  })

/** The list of unpushed commits is only needed in here: the board just wants the count. */
const publicGit = (s) => (s ? { branch: s.branch, dirty: s.dirty, unpushed: s.unpushed, remote: s.remote } : null)

/**
 * A story's git state. A session with a worktree of its own has a working tree of its own, and
 * that is its truth; the others share the repository's working tree, which belongs to
 * everybody — there, the only thing that really belongs to the session is the commits made
 * since it started, and those are counted from `head_at_start`.
 */
function storyGit(story) {
  const own = story.work_path && story.work_path !== story.project_path ? git.stateOf(story.work_path) : null
  if (own) return { ...publicGit(own), own: true, where: path.basename(story.work_path), mine: own.unpushed }
  const repo = git.stateOf(story.project_path)
  if (!repo) return null
  return { ...publicGit(repo), own: false, where: null, mine: git.sessionShare(repo.shas, story.head_at_start) }
}

/**
 * What the backlog adds to a post-it: which epic it belongs to, whether anything it is waiting
 * for is still open, and the one thing to do with it next.
 *
 * The key, the star and the live session are not here because they are already on the row —
 * `db.listStories` flattens the session onto the story so the board draws the same dot it has
 * always drawn — and one fact under two names is two facts that will one day disagree. What is
 * added is only what somebody would otherwise have to count.
 */
function backlogPart(story, epics, decided, depsByStory) {
  const epic = story.epic_id ? epics.get(story.epic_id) : null
  // Handed in, counted once for the whole board — see `dependenciesByStory`. Asked story by
  // story this was a statement per post-it per round, which is the same trap `decided` below
  // was already pulled out of.
  const deps = depsByStory.get(story.id) ?? []
  return {
    epic_key: epic?.key ?? null,
    epic_title: epic?.title ?? null,
    deps: deps.map((d) => ({ id: d.id, key: d.key, title: d.title, state: d.state })),
    blocked: deps.some((d) => d.state !== 'Done'),
    // The one thing to do with it next: the button on the post-it and the one at the end of every
    // list row. Worked out where everything else on this row is worked out — it is the same
    // function `publicStory` calls, so a post-it, a row and the story's own panel cannot suggest
    // two different things about the same story. `decided` is counted once for the whole board and
    // handed in, because otherwise this is four queries per story, once a second, per open tab.
    next_step: backlog.nextStep(story, { decided: decided.has(story.id) }),
  }
}

/**
 * A story as the browser needs it, and not one field more.
 *
 * The row `listStories` builds is the row the watching loop works on: it carries the session's
 * whole life, the columns the status is derived from, and the two long texts a story can hold.
 * All of that is the server's business. The board draws none of it — and it was going out over
 * the wire, in full, for every story, once a second, for as long as a tab stayed open. Six
 * hundred stories of it came to two thirds of a megabyte a second, which is fifty-six gigabytes
 * a day to draw some post-its that had not moved.
 *
 * `body` and `plan` are the two that made the difference: whole markdown documents, and the one
 * place that shows them — the panel you get when you open a story in the list — fetches the story
 * again from `/api/backlog/story/:id` and reads them from there. It never looked at these.
 *
 * `load` is deliberately absent: it changes every second and belongs with the living half of the
 * answer, not with the part that decides whether anything has to be redrawn. See `board`.
 */
const publicStory = (s) => ({
  id: s.id,
  key: s.key,
  title: s.title,
  description: s.description,
  prompt: s.prompt,
  status: s.status,
  state: s.state,
  starred: s.starred,
  keep_alive: s.keep_alive,
  sort_hint: s.sort_hint,
  parent_story_id: s.parent_story_id,
  project_path: s.project_path,
  project_name: s.project_name,
  work_path: s.work_path,
  session_id: s.session_id,
  session_alive: s.session_alive,
  auto_closed: s.auto_closed,
  // A session that asked for its own story to be closed, and is finishing the turn it asked in.
  close_asked: !!s.close_asked_at,
  close_asked_by: s.close_asked_by ?? null,
  // What the session was opened to do: the post-it of `/k0-ultracode` driving an epic says so.
  opened_with: s.opened_with ?? null,
  completed_at: s.completed_at,
  created_at: s.created_at,
  updated_at: s.updated_at,
  status_since: s.status_since,
  git: s.git,
  // Only with the backlog on, and then they are already flat on the row — see `backlogPart`.
  ...(s.epic_key === undefined
    ? null
    : {
        epic_key: s.epic_key,
        epic_title: s.epic_title,
        deps: s.deps,
        blocked: s.blocked,
        next_step: s.next_step,
      }),
})

function board() {
  // Looking at the board is the only thing that switches the load measurement on: reading the
  // process table costs, and with the tab closed nobody would be looking. See machine.js.
  machine.touch()
  lastBoard = Date.now()
  // Somebody is in front of the board: the loop goes back to its working pace if it had gone to
  // sleep, so the first look after a quiet night is not a minute out of date.
  wake()
  const live = readLiveSessions()

  // With the backlog switched off the board is the board it has always been: not a story here
  // carries a field it did not carry before, and there is no lane to enter. The switch is read
  // once, here, rather than left to each of the three places below to remember.
  const on = backlog.enabled()
  const all = db.listStories()
  const allEpics = on ? db.listEpics() : []
  const epicById = new Map(allEpics.map((e) => [e.id, e]))
  // Which stories anything has been decided about, for the whole board in one question. It is the
  // one fact `nextStep` needs that is not on the row it is handed, and asking it story by story is
  // what turns "what do I do next" into four hundred statements a second.
  const decided = on ? db.decidedStories() : new Set()
  // And what waits on what, likewise: one question for the board rather than one per story.
  const depsByStory = on ? db.dependenciesByStory() : new Map()

  const rows = onDisk(all).map((s) => ({
    ...s,
    project_name: projectName(s.project_path),
    git: storyGit(s),
    ...(on ? backlogPart(s, epicById, decided, depsByStory) : null),
  }))
  const stories = rows.map(publicStory)

  // What each live session weighs, kept apart from the stories themselves.
  //
  // It is the one number on a post-it that really does move every second, and left among the
  // stories it would make the whole board look different on every round — which is the whole
  // thing this answer is now arranged to avoid. Only a session with a process has a weight, so
  // this is a handful of entries beside six hundred stories.
  const loads = {}
  for (const s of rows) {
    const l = machine.loadOf(live.get(s.session_id)?.pid)
    if (l) loads[s.id] = l
  }

  const paths = [...new Set(stories.map((s) => s.project_path))]
  // And the same for the dev servers: looking at the board is what makes k0 ask the machine
  // who is listening, and it asks only about the repositories in front of you.
  servers.touch(paths)

  // Live sessions no story claims: they weigh the same, and if the computer is struggling it is
  // fair to know there are three of them open outside here.
  const onBoard = new Set(stories.map((s) => s.session_id).filter(Boolean))
  const outside = [...live.keys()].filter((sid) => !onBoard.has(sid)).length

  // Everything that only changes when you change something. This is the half that is hashed, and
  // the half that is not sent again when the hash says it would be the same answer twice.
  const settled = {
    // The columns are the projects with at least one story — and that still exist: a story is
    // kept alive by its directory (see `onDisk` in projects.js).
    columns: paths
      .map((p) => ({
        path: p,
        name: projectName(p),
        git: publicGit(git.stateOf(p)),
        // Null where the repository has no way to start a server: then there is no globe at
        // all, rather than one that would do nothing.
        server: servers.stateOf(p),
      }))
      .sort((a, b) => a.name.localeCompare(b.name)),
    stories,
    // The repositories for the last column, the one you go through to reach the files of a
    // directory that has no stories at all. Real projects only: the directories under your home
    // that are just installed software do not belong (see `known` in projects.js).
    projects: listProjects()
      .filter((p) => p.known)
      .map((p) => ({ ...p, git: publicGit(git.stateOf(p.path)) })),
    // After how long a forgotten terminal is closed, so the machine chip can say that it is
    // watching and after how long. Zero means it is switched off, and then the chip says nothing
    // rather than saying "0h" — a number that would read as "closes immediately".
    closeIdleAfterHours: settings.read().closeIdleTerminalsAfterHours,
    // What this machine can and cannot do, so the board greys out the rest and says why
    // instead of offering a button that quietly does nothing.
    platform: platformReport(),
    // Whether the discreet mark next to `k0` should be there, and nothing more than that: the
    // version the user had, the one running, and what npm last said. The board never opens the
    // What's New page by itself — it puts a dot beside the name and waits to be clicked.
    //
    // `jump()` is what makes the mark appear after an upgrade; it also writes the running version
    // down the first time, so a fresh install is not told it has jumped from nowhere. The npm
    // half is whatever the last daily answer was: nothing is asked of the network from in here,
    // and with the check switched off `latest()` is null and the mark says nothing about it.
    update: { version: update.version(), jump: update.jump(), latest: update.latest() },
    // Whether there is a backlog at all. The board has to be told rather than work it out from
    // what is missing: an empty `epics` is a repository nobody has made one in yet, and drawing
    // the lanes and the state columns for somebody who switched the whole thing off would be the
    // one thing the switch promises not to do.
    backlog: on,
    // Every epic k0 knows, flat, the way the stories are flat: each carries the repository it
    // belongs to and the board groups them itself. They are listed whether or not a story of
    // theirs is on the board — an epic with nothing under it yet is exactly the one you are about
    // to put something in — but only from the repositories that are still on this machine, which
    // is the same rule the stories are held to.
    // The same trim as `publicStory`, for the same reason: `publicEpic` is written for the panel
    // that opens when you click one, and carries the epic's whole "Why" text. The board draws a
    // label and a progress bar. The panel fetches the epic again and gets the rest from there.
    epics: onDisk(allEpics)
      .map((e) => backlog.publicEpic(e))
      .map(({ body, lang, ...rest }) => rest),
  }

  // And everything that moves on its own, whether or not you touch anything. It is small, it is
  // sent every time, and it is deliberately outside the hash: the weight of a session and the
  // pressure on the machine change every second and have never been a reason to redraw a board.
  const living = {
    loads,
    machine: { ...machine.overview([...live.values()].map((s) => s.pid)), alive: live.size, outside },
    // What k0 costs to run, which until now was the one thing the chip never said. The three
    // numbers beside the weight are the three that were wrong: how often git is asked, how many
    // queries had to be compiled rather than reused, and how hard the loop is currently running.
    k0: { ...(machine.self() ?? {}), pace, git: git.recent(), sql: db.sqlCost() },
    // What colour the icon in the tab should be: the same thing /api/status tells the icon in
    // the menu bar.
    urgent: attention(stories).urgent,
    // Which mode we are in. It travels in here rather than on an address of its own because
    // the board already makes this round every second: a second address to poll would only be
    // another way of finding out the same thing later.
    //
    // `mode` is what you want; `lid` is what the machine is actually doing. They are two
    // different things — a mode can be on without the lid block holding — and the board has to
    // be able to tell you both.
    mode: mode.current(),
    lid: mode.lid(),
    reason: mode.reason(),
    now: Date.now(),
  }

  return { settled, living }
}

/**
 * The board, answered only if it would say something new.
 *
 * The browser sends back the stamp it was given last time. The stamp is a hash of the settled
 * half — every field whose changing is a reason to draw the board again — so when it matches,
 * there is provably nothing to draw and the answer is the living half alone: a couple of
 * kilobytes instead of seven hundred.
 *
 * Hashing the answer rather than guessing at a cheaper signal is the whole point. A hand-built
 * stamp made of "the newest updated_at and a few counters" would have been cheaper still and
 * would eventually have missed something — a git mark, a dev server coming up, a directory
 * disappearing — and a board that silently stops updating is a far worse fault than a board that
 * costs too much. What is hashed is exactly what is sent.
 */
function boardAnswer(since) {
  const { settled, living } = board()
  const json = JSON.stringify(settled)
  const stamp = crypto.createHash('sha1').update(json).digest('base64url')
  if (since && since === stamp) return { same: true, stamp, ...living }
  return { ...settled, stamp, ...living }
}

// Attention order, most urgent first. These five are everything a live session can be doing.
//
// `BACKLOG` and `COMPLETED` used to sit at the end of this list and they never belonged in it:
// they are not things a session does, they are what the board calls a story with no session and a
// story you have ticked off. Neither can be waiting for you, and `attention` never sees one — it
// looks only at stories whose session is alive and which are not finished. The story's own six
// states are the other axis entirely and are not sorted here at all.
const ORDER = ['ASK', 'PLANNED', 'IDLE', 'WORKING', 'PLANNING']
const WAITING = new Set(['ASK', 'PLANNED', 'IDLE'])

/**
 * The little the menu bar icon needs: what is waiting for you, and what colour it should turn.
 * It is separate from /api/board because it is asked for every two seconds.
 */
function status() {
  const { urgent, waiting } = attention(onDisk(db.listStories()))
  return {
    urgent,
    waiting: waiting.map((c) => ({
      id: c.id,
      title: c.title,
      project: projectName(c.project_path),
      status: c.status,
      window: c.terminal_window_id,
    })),
    // Which of the four entries to tick in the menu. It lives here and not in the icon's own
    // preferences, unlike notifications: it is the same control that is on the board, and two
    // separate copies of the same thing would end up disagreeing. The menu only needs the
    // tick: why a mode is not holding with the lid closed is the board's story to tell, which
    // has the room to say it in words.
    mode: mode.current(),
  }
}

/**
 * What is waiting for you, most urgent first. It is the rule that decides the colour of the
 * icon, and the icon is now in two places — the menu bar and the browser tab. So the rule is
 * written once.
 */
function attention(all) {
  const live = all.filter((s) => s.session_id && s.session_alive && !s.completed_at)
  const waiting = live
    .filter((s) => WAITING.has(s.status))
    .sort((a, b) => ORDER.indexOf(a.status) - ORDER.indexOf(b.status) || (a.status_since ?? 0) - (b.status_since ?? 0))
  // If nothing is waiting but something is running, the icon still stays lit.
  const busy = live.find((s) => s.status === 'WORKING' || s.status === 'PLANNING')
  return { urgent: waiting[0]?.status ?? busy?.status ?? null, waiting }
}

/**
 * A file served with its real path in the address, so that whatever the page asks for next to
 * itself is actually found. The repository is the first piece, with its slashes disguised, and
 * from there on it is the path inside the repository.
 */
function site(req, res, seg) {
  let repo, rel
  try {
    repo = decodeURIComponent(seg[2] || '')
    rel = seg.slice(3).map(decodeURIComponent).join('/')
  } catch {
    return send(res, 400, { error: 'That address does not mean anything' })
  }
  const root = rootOf(repo)
  const abs = root && rel ? files.safePath(root, rel) : null
  if (!abs) return send(res, 400, { error: 'That file is outside the repository' })
  if (!fs.existsSync(abs) || !fs.statSync(abs).isFile()) return send(res, 404, { error: 'File not found' })

  const head = {
    'content-type': files.mimeOf(abs),
    'content-length': fs.statSync(abs).size,
    'cache-control': 'no-store',
  }
  if (files.isPage(abs)) head['content-security-policy'] = SANDBOX
  res.writeHead(200, head)
  return fs.createReadStream(abs).pipe(res)
}

// A page that comes off the disk is text nobody has read, and letting it run would make it a
// resident here: from inside it could call k0's own API, which opens terminals and starts
// sessions. Shut like this it executes nothing and has an origin of its own, so from in there
// it touches nothing. It shows — which is what is wanted — but it does not act.
//
// The cost is fonts. Inside the sandbox the page's origin is opaque, so anything it loads from
// this server is a cross-origin request, and without a CORS header the browser refuses it. k0
// used to send `access-control-allow-origin: *` for exactly that reason, and that header also
// let any site on the internet read files out of your repositories. A web font that falls back
// is a much smaller loss than that, so the header is gone.
const SANDBOX = 'sandbox'

// How much a save is allowed to carry. Well under the megabyte the body reader stops at, which
// would otherwise refuse a large file with a message about requests instead of about the file —
// and far above anything you would actually edit in a browser tab: k0's own README is 56 KB.
const MAX_SAVE = 1 << 18

// ── The recap of a window ────────────────────────────────────────────────────
// Held for a minute, and not as a saved result: the page asks for the facts, then asks for the
// write-up to start, then asks every second whether it is done. Reading every repository's git
// history once a second to answer "not yet" would be absurd. Nothing is written down, and a
// minute later the same question is asked of git again from scratch.
const RECAP_TTL = 60000
let recap = null

async function recapFor(raw, { fresh = true } = {}) {
  const period = changelog.PERIODS.includes(raw) ? raw : 'last'
  // The page asks about the write-up once a second until it is done, and a model can take
  // longer than a minute: those questions must reuse whatever window is already open, or a
  // slow answer would mean a full sweep of every repository's git, every second, while waiting.
  if (recap && recap.period === period && (!fresh || Date.now() - recap.at < RECAP_TTL)) return recap
  const data = await changelog.facts(period)
  recap = {
    period,
    at: Date.now(),
    // The window is part of the name: at midnight "yesterday" becomes a different day, and a
    // summary written for the old one must not be handed over as if it were the new one.
    key: `${data.period}:${data.from}:${data.to}`,
    public: data,
    payload: JSON.stringify(
      {
        period: data.period,
        from: new Date(data.from).toISOString(),
        to: new Date(data.to).toISOString(),
        totals: data.totals,
        repositories: data.repos.map((r) => ({
          name: r.name,
          commits: r.commits.map(({ at, subject, body, online }) => ({ at, subject, body, online })),
          unpushed_total: r.unpushedTotal,
          uncommitted_files: r.dirty.map((f) => f.path),
          unreleased_changelog: r.unreleased,
          stories: r.stories,
        })),
      },
      null,
      2
    ),
  }
  return recap
}

// ── What changed in k0 ───────────────────────────────────────────────────────
// Nothing is stored and nothing is asked of the network here: the entries come out of the
// `CHANGELOG.md` this copy of k0 shipped with, between the version the user last had and the one
// running now. The model's job is to say what they mean in the reader's language; working out
// which entries those are is arithmetic, and arithmetic is not a model's job.

const CHANGELOG_SKILL = 'k0-changelog'
const WHATSNEW_SKILL = 'k0-whatsnew'
const LEVELS = ['plain', 'normal', 'nerd']

/** A language tag, or nothing. It goes into a job key and into a prompt, so it is not free text. */
const language = (raw) => (/^[a-z]{2,3}$/.test(String(raw ?? '').toLowerCase()) ? String(raw).toLowerCase() : 'en')

/**
 * `asked` is the version the page is already showing, and it is only ever the page's own answer
 * handed back: reading the page moves `update.last_seen` to the version running, so a second
 * question about the same visit — another language, another level — would otherwise be answered
 * about a shorter span than the entries the reader has in front of him. It is not taken on trust;
 * it counts only if the changelog really has a version by that name.
 */
function whatsNew(asked = null) {
  const to = update.version()
  // Read before `jump()`, which writes the running version down the first time it is asked: on a
  // fresh install there is no earlier version, and the page has to be able to say so rather than
  // be handed the one that has just been recorded.
  const seen = db.getPref('update.last_seen', null)
  const known = asked ? update.parseChangelog().some((e) => e.version === asked) : false
  const from = (known ? asked : null) ?? update.jump()?.from ?? seen
  // With a span, the entries in it. Without one — the page opened on purpose rather than after an
  // upgrade — the version that is running and nothing older: the whole changelog since 0.1.0 is
  // not "what's new", it is the changelog, and it is already on the page underneath.
  const span = from && from !== to
  // Exactly what the parser gives back — the version, its date, the paragraph it opens with and
  // its sections keyed by heading — because that is the shape the page draws and the shape the
  // skill is handed. There is nothing here worth reshaping, and a reshaping is a second place for
  // a heading to go missing.
  const entries = span ? update.entriesBetween(from, to) : update.entriesBetween(null, to).slice(0, 1)
  return {
    from: from ?? null,
    to: to ?? null,
    latest: update.latest()?.version ?? null,
    entries,
    writer: writer.capability(WHATSNEW_SKILL),
  }
}

/**
 * Opening a Claude Code session on a story: the button on the post-it, and the same thing a skill
 * asks for when it finds a story that has never been started.
 *
 * Written once because there are two doors to it now. `/k0-work` reaches a story that was planned
 * on the board and picked up in a terminal the user opened himself, which has no session at all —
 * and a worktree is recorded against a session, so without this it had nothing to do but refuse.
 * A second copy of forty lines that attach a session, mark HEAD and open a terminal would be a
 * second place for the undo on a failed launch to be forgotten.
 *
 * A story that is Done is reopened by it. A terminal open on a finished story is a state the board
 * has no way to draw: with Done hidden there is no note to show it on, and the watching loop takes
 * every finished story for dead, so the window went on working where nobody could see it. Pressing
 * Resume — on the card, or on the row in ⌘K — is the user saying the work is not over after all.
 */
async function startSession(res, id, body = {}, { resume = false, prompt = null, command = null } = {}) {
  const story = db.getStory(id)
  if (!story) return send(res, 404, { error: 'Story not found' })
  const asked = backlog.permissionMode(body.permission_mode)
  if (asked.error) return send(res, 400, { error: asked.error })
  let resuming = resume && !!story.session_id
  const wasDone = !!story.completed_at
  // Resumed once already while it was Done: the terminal is still there, and a second
  // `claude --resume` on the same conversation would be one window too many. The story comes back
  // and the window it already has is brought up front instead.
  if (resumeFindsItRunning(story, readLiveSessions(), resuming)) {
    db.setCompleted(id, false)
    tick()
    const note = mirrorStory(id)
    const shown = await focusWindow(story.terminal_window_id, sessionName(story))
    if (shown.handle && String(shown.handle) !== String(story.terminal_window_id)) {
      db.setTerminalWindow(id, shown.handle)
    }
    const answer = { name: sessionName(story), up: true, focused: !!shown.ok, reopened: true }
    return wrote(res, { ...answer, story: db.getStory(id), session: db.currentSession(id) }, note)
  }
  // Nothing was ever said in that session, so there is nothing to resume: it opens anew, prompt
  // and all, exactly as the first time. See `conversationSaved`.
  const restarted = resuming && !conversationSaved(story)
  if (restarted) resuming = false
  const sessionId = resuming ? story.session_id : crypto.randomUUID()
  // Whether the prompt is sent by itself belongs to the session that is about to start, so it is
  // taken here, before there is a session, and lands on the row `attachSession` makes.
  if ('auto_send' in body) db.setAutoSend(id, !!body.auto_send)
  if (typeof body.prompt === 'string' && body.prompt.trim()) db.patchStory(id, { prompt: body.prompt })
  if (!resuming) {
    if (story.session_id) forgetSession(story.session_id)
    // The command goes on the session and not on the story: it is what THIS conversation was
    // opened to do, and the answer to "is the work under way" is different for `/k0-work` and for
    // `/k0-discuss`. See `applyDerivedStatus`.
    db.attachSession(id, sessionId, command)
  }
  // From here on, this repository's commits belong to this session. Resuming does not rewrite it:
  // the starting mark stays the first one, otherwise the commits of the first run would lose their
  // owner. It goes before `launch`, which can be away for as long as forty-five seconds.
  if (!resuming || !story.head_at_start) db.setHeadAtStart(id, await git.head(story.project_path))
  try {
    // `prompt` is a command the interface asked for — `/k0-plan K42` — and it is handed to the
    // launcher instead of being written to the story first. The story's prompt is what somebody
    // typed on the post-it and it has to survive the session: saving over it would mean pressing
    // a suggestion once and losing what the note said for ever.
    const row = db.getStory(id)
    // `auto_send` with it, and not the story's own: k0 composed this line itself out of a button
    // the user pressed, so there is nothing on it for anybody to read over before sending. A story
    // made from the board has `auto_send` off — the field is not even in the dialog — which left
    // every suggestion opening a window with `/k0-plan K42` sitting unsent under the cursor.
    const opening = prompt ? { ...row, prompt, auto_send: true } : row
    // A close asked for before the window went is withdrawn: somebody reopening the story wants it
    // open, and the first turn they take in it would otherwise be the one that closes it.
    if (resuming) db.cancelClose(id)
    const out = await launch({ story: opening, sessionId, mode: resuming ? 'resume' : 'start', permissionMode: asked.mode })
    db.setTerminalWindow(id, out.winId)
    db.setAutoClosed(id, false) // there is a window again: whoever shut the last one is history
    // Reopened only now that the terminal is really there: a launch that fails leaves the story
    // Done, as it was, with nothing to put back.
    if (wasDone) db.setCompleted(id, false)
    // After `tick`, not before it: the round is what notices the session has gone live and — where
    // it was opened to do the work rather than to talk about it — moves the story to `Working`, and
    // the `.k0/` file has both that state and the session's id in its header. Written here rather
    // than from the watching loop, which runs once a second on every story there is and has no
    // business touching a disk.
    tick()
    const note = mirrorStory(id)
    return wrote(res, { ...out, reopened: wasDone, restarted, story: db.getStory(id), session: db.currentSession(id) }, note)
  } catch (err) {
    // The terminal did not open: the story must not stay attached to a session that was never
    // born, or it would offer a "resume" that cannot work.
    if (!resuming) db.detachSession(id, story.session_id)
    return send(res, 500, { error: String(err.message || err) })
  }
}

// ── The backlog's own addresses ──────────────────────────────────────────────
// Split off from `api()` because it is a resource with a tree under it rather than one more
// endpoint, and reading `/api/backlog/story/12/decision` off the same four-name destructuring the
// flat endpoints use would be a puzzle every time somebody added one. `rest` here is everything
// after `/api/backlog`.

/**
 * The `.k0/` file follows the row — and when it cannot, the request still succeeds.
 *
 * By the time any of this runs the edit is already in the database, and the database is the truth.
 * A read-only checkout, a full disk, a repository somebody moved out from under k0: none of them
 * may turn a story that WAS created into an error saying it was not, because the next thing the
 * user does is create it again. So the failure comes back as a sentence to put beside the answer
 * instead — `mirror.js` writes one, meant for a screen — and whoever asked can say the readable
 * copy is behind without anybody wondering whether the work was lost.
 *
 * The throw is caught as well as the returned error. `mirror.js` refuses outright, loudly, for a
 * path it will not touch, and that refusal is the same kind of news as a disk that is full.
 */
const mirroring = (fn) => {
  try {
    return fn().error
  } catch (err) {
    return `The .k0/ copy could not be written: ${String(err?.message ?? err)}`
  }
}

const mirrorStory = (id) => mirroring(() => mirror.writeStory(id))

const mirrorEpic = (id) => mirroring(() => mirror.writeEpic(id))

/** The answer, carrying whatever the readable copy had to say about itself — and nothing when it went. */
const wrote = (res, body, note) => send(res, 200, note ? { ...body, mirror: note } : body)

/**
 * What a request may say when it makes a story or an epic, and nothing else. The repository, the
 * epic and the parent are not here: they arrive as keys and are resolved to ids first.
 *
 * `key_num` is the reason this exists. `db.createStory` takes one so that `.k0/` can be read back
 * into an empty database carrying the numbers it was written with — and a request that could send
 * one would give two stories in a repository the same name, after which every skill that resolves
 * a key addresses whichever sorts first and `wt-K3` collides on the branch. The key is the
 * server's to hand out. `state`, `starred` and `completed_at` are left out for a quieter reason:
 * a story is born in the backlog, the star is something the user puts on afterwards, and both are
 * one PATCH away, where they go through the checks that mean something.
 */
const NEW_STORY = ['title', 'description', 'body', 'prompt', 'lang', 'color']
const NEW_EPIC = ['title', 'body', 'lang']

const only = (allowed, body) => Object.fromEntries(Object.entries(body).filter(([k]) => allowed.includes(k)))

/**
 * Whether a request is closing a story, read once so the check and the act agree.
 *
 * `completed` arrives inside a JSON body from a skill's `curl`, and `1`, `true` and `"yes"` all
 * mean the same thing to whoever typed them. Testing `=== true` here and acting on `!!` further
 * down is how a story reaches `Done` with a broken decision standing: the refusal never runs, and
 * `setCompleted` has no check of its own.
 */
const closing = (body) => ('completed' in body ? !!body.completed : false)

/**
 * The number of the round being written, or null when there is not one.
 *
 * `round.n` is `INTEGER NOT NULL`, and `Number(undefined)` is `NaN`, which SQLite stores as NULL:
 * without this a body that forgot `n` comes back as a 500 with a constraint message in it. Every
 * other write on this resource says what is missing; this one used to be the exception.
 */
function roundNumber(body) {
  const n = Number(body?.n)
  return Number.isInteger(n) && n > 0 ? n : null
}

/**
 * A story and everything that was split out of it, parents first.
 *
 * `db.deleteStory` walks the tasks under a story and deletes them too, and every one of them has
 * a `.k0/` file of its own. Removing only the parent's leaves those files on disk for ever — and
 * they are not litter: `importRepo` reads the folder back, their `parent:` names a story that is
 * gone, and the pieces of work somebody deleted come alive again as top-level stories. `seen` is
 * the guard `deleteStory` keeps for the same reason: a database can hold a story that is its own
 * ancestor, and this must not go round for ever over it.
 */
function family(story, seen = new Set()) {
  if (!story || seen.has(story.id)) return []
  seen.add(story.id)
  return [story, ...db.childStories(story.id).flatMap((child) => family(child, seen))]
}

/**
 * A repository is swept once per run of the server, the first time anything asks for its backlog.
 *
 * `importRepo` is the way back into the database; this is the way back out, and without it the
 * folder is only ever as complete as the edits that have happened since it appeared. A board that
 * was filled before this feature existed, a database restored from a backup, a row somebody wrote
 * with `sqlite3`: all of them are stories with no readable copy at all, and a database rebuilt
 * from `.k0/` would lose exactly those. Once per repository and not on every listing — the list
 * asks for this address every thirty seconds, and a sweep rewrites every file in the folder.
 */
const swept = new Set()
function sweepRepo(repo) {
  if (swept.has(repo)) return
  swept.add(repo)
  mirror.syncRepo(repo)
}

// ── A story and what it waits for, together ───────────────────────────────────
/** Stops a story's session and shuts its window, and forgets the window: Resume opens a new one. */
async function closeStorySession(story) {
  const pid = readLiveSessions().get(story.session_id)?.pid
  const out = await closeTerminal({ winId: story.terminal_window_id, pid })
  db.setTerminalWindow(story.id, null)
  db.setAutoClosed(story.id, false) // this one was you: the post-it must not say otherwise
  return out
}

/**
 * Does one thing to every story downstream of `id`, and keeps the two lists the answer needs:
 * which it was done to, and which were walked past and why. `act` answers with a reason to skip,
 * with `false` for a story there was nothing to do to, or with nothing at all when it did it.
 */
async function overDownstream(id, act) {
  const done = []
  const skipped = []
  for (const n of backlog.downstreamOf(id)) {
    const s = db.getStory(n)
    if (!s) continue
    const why = await act(s)
    if (why === false) continue
    if (why) skipped.push({ key: s.key, title: s.title, why })
    else done.push({ key: s.key, title: s.title })
  }
  return { done, skipped }
}

async function closeLinked(s) {
  if (!s.session_id || !(s.session_alive || s.terminal_window_id)) return false
  if (busy(s.status)) return 'it is working'
  await closeStorySession(s)
}

async function finishLinked(s) {
  if (s.completed_at) return false
  if (backlog.enabled()) {
    const may = backlog.mayFinish(s.id)
    if (!may.ok) return 'its last counter-check found a decision broken'
  }
  if (s.session_id && busy(s.status)) return 'it is working'
  await finishStory(s)
}

/**
 * Done asked for by a skill or the command line. From inside the story's own session it cannot be
 * done there and then — Done shuts that terminal, and it is still writing — so the ask is written
 * down and the watching loop closes the story when the session has finished. Anywhere else it is
 * the post-it's button. Either way the refusal over a broken decision comes first, and the answer
 * says whether a counter-check has looked at the story and still holds: said, never required.
 */
async function finishRequest(res, story, body, asker) {
  const id = story.id
  const check = backlog.verification(id, await git.lastChange(story.project_path))
  const out = (extra) => ({ ...extra, verified: check === 'fresh', stale: check === 'stale', key: story.key, title: story.title })
  if (story.completed_at) return send(res, 200, out({ done: true, already: true }))
  const may = backlog.mayFinish(id)
  // Asking without doing: which story this is, whether it could be closed, whether its
  // counter-check is missing or out of date. `/k0-done` reads this to decide whether to run the counter-check first.
  if (body.dry) return send(res, 200, out({ dry: true, ok: may.ok, id, error: may.why ?? undefined }))
  if (!may.ok) return send(res, 409, out({ error: may.why, violations: may.violations }))
  const by = String(body.by ?? '').trim().slice(0, 80) || null
  const when = whenToFinish(story, { when: body.when, asker })
  if (when === 'idle') {
    if (!story.session_id) return send(res, 400, out({ error: 'This story has no session to wait for' }))
    db.askClose(id, by)
    return wrote(res, out({ scheduled: true }), mirrorStory(id))
  }
  await finishStory(story)
  if (by) db.addLogEntry(id, { text: `Closed by ${by}.` })
  return wrote(res, out({ done: true }), mirrorStory(id))
}

/**
 * Done, once the refusal has been asked and answered: the terminal shut first — finished work must
 * not leave behind a window k0 has stopped watching — then the story marked, and any close still
 * waiting withdrawn, since this is it.
 */
async function finishStory(s) {
  if (s.session_id) await closeStorySession(s)
  db.cancelClose(s.id)
  db.setCompleted(s.id, true)
  mirrorStory(s.id)
  tick()
}

async function backlogApi(req, res, url, seg) {
  // Switched off, every door answers the same way and none of them answers with an empty backlog:
  // "there is nothing here" and "you turned this off" look identical to a skill and read identically
  // to a person, and the wrong one of the two sends somebody looking for work they cannot find. The
  // sentence comes from the model rather than from here so there is one wording and not two.
  if (!backlog.enabled()) return send(res, 200, backlog.off())
  const rest = seg.slice(2) // ['story', '12', 'decision']
  const [kind, second, third] = rest
  const id = Number(second)
  const body = req.method === 'POST' || req.method === 'PATCH' ? await readBody(req) : {}

  // ── The listing ──────────────────────────────────────────────────────────
  // The first call every skill and every page makes, and the one place the way back from a lost
  // database belongs. `.k0/` is committed, so a new machine — or a `~/.k0` that went with the old
  // one — still has every story of this repository written down, and this is the moment they are
  // needed: before anybody reads an empty answer as "there is nothing here to do".
  //
  // What to restore and whether to restore at all is `importRepo`'s to decide, not this line's. It
  // refuses a repository that already has work in it, because importing twice does not merge, it
  // duplicates — and with nothing to read it costs one look at the disk.
  if (!kind && req.method === 'GET') {
    const repo = backlog.backlogRepo(url.searchParams.get('repo'))
    if (!repo) return send(res, 400, { error: 'That is not a repository k0 can put a backlog in.' })
    const back = mirror.importRepo(repo)
    sweepRepo(repo)
    const listing = backlog.listing(repo, url.searchParams.get('epic'))
    const restored = back.stories || back.epics || back.error ? back : null
    return send(res, 200, restored ? { ...listing, restored } : listing)
  }

  // Done from a skill in any repository, without it knowing which story it is on: it sends `pid`,
  // the number of its own shell, and the story is the one whose session that shell runs inside.
  // A key with its repository names one outright, from anywhere.
  if (kind === 'finish' && !second && req.method === 'POST') {
    let story = null
    let asker = body.session_id ?? null
    if (body.key) {
      const repo = backlog.backlogRepo(body.repo)
      story = repo ? backlog.storyByKey(repo, body.key) : null
      if (!story) return send(res, 404, { error: `There is no ${body.key} in ${body.repo || 'that repository'}`, nothing: true })
    }
    if (body.pid) {
      const found = sessionOfPid({ pid: body.pid, procs: await metrics.processes(), live: readLiveSessions() })
      asker = asker ?? found
      if (!story) {
        const id = found ? db.storyOfSession(found) : null
        story = id ? db.getStory(id) : null
        // Only the story this session is the CURRENT session of: an old row from before a /clear
        // names a conversation that has since moved on, and closing from it would close blind.
        if (story && story.session_id !== found) story = null
        if (!story) {
          return send(res, 404, {
            error: found
              ? 'This session is not on any story of the board.'
              : 'This is not running inside a Claude Code session k0 can see.',
            nothing: true,
          })
        }
      }
    }
    if (!story) return send(res, 400, { error: 'Say which story: `key` with `repo`, or `pid`.' })
    return await finishRequest(res, story, body, asker)
  }

  if (kind === 'next' && req.method === 'GET') {
    const repo = backlog.backlogRepo(url.searchParams.get('repo'))
    if (!repo) return send(res, 400, { error: 'That is not a repository k0 can put a backlog in.' })
    return send(res, 200, backlog.next(repo))
  }

  // ── Epics ────────────────────────────────────────────────────────────────
  if (kind === 'epic' && !second && req.method === 'POST') {
    // The same guard the stories go through, and for the same reason: an epic is a folder inside
    // one repository, and `mirror.js` writes its file into that repository. A path that is not a
    // checkout would make an epic nothing could ever write down.
    const repo = backlog.backlogRepo(body.project_path)
    if (!body.title?.trim() || !repo) return send(res, 400, { error: 'Title and a known repository are required' })
    const epic = db.createEpic({
      ...only(NEW_EPIC, body),
      title: body.title.trim(),
      project_path: repo,
      cloud_key: await cloud.nextKey(),
    })
    return wrote(res, backlog.publicEpic(epic), mirrorEpic(epic.id))
  }

  // An epic told rather than typed: a session running `/k0-epic` in a repository, and not a row
  // anywhere. That is the point of it — there is nothing to write down until the discussion has
  // decided what the epic is, and the skill creates it itself when it knows. Which is also why it
  // cannot go through `startSession`: that attaches a session to a story, and here there is none.
  if (kind === 'epic' && second === 'start' && req.method === 'POST') {
    const repo = backlog.backlogRepo(body.project_path)
    if (!repo) return send(res, 400, { error: 'That is not a repository k0 can put a backlog in.' })
    const { prompt } = backlog.commandPrompt('k0-epic')
    // The launcher takes a story, so it is handed the shape of one and nothing more: a name for the
    // window, the repository to open in, and the line to say. None of it is written down anywhere.
    // `auto_send` is on where a story's is the user's to choose — there is no post-it to go back
    // and read here, so a prompt left sitting unsent under the cursor is a window that did nothing.
    const standIn = { title: `New epic in ${projectName(repo)}`, project_path: repo, prompt, auto_send: true }
    try {
      const out = await launch({ story: standIn, sessionId: crypto.randomUUID() })
      return send(res, 200, { ...out, project_path: repo })
    } catch (err) {
      return send(res, 500, { error: String(err.message || err) })
    }
  }

  if (kind === 'epic' && id) {
    const epic = db.getEpic(id)
    if (!epic) return send(res, 404, { error: 'Epic not found' })

    // The whole epic, which is what a discussion re-reads before every round rather than trusting
    // its memory of a conversation it may have been compacted out of. The shape is `backlog.js`'s,
    // not this line's: it was written out here once, and a hand-composed `K7·D3` beside the one in
    // `db.epicDecisions` is the separator written in two places, waiting for the day it changes.
    if (!third && req.method === 'GET') return send(res, 200, backlog.epicView(id))
    // The cheap half of it, on the same address a story has one on and for the same reason: the
    // panel beside the list follows an epic's discussion while `/k0-epic` is running it, and asking
    // for the whole epic once a second would re-read every story under it to draw a line of text.
    if (third === 'live' && req.method === 'GET') return send(res, 200, backlog.epicLive(id))

    // A command told to run on the whole epic — `/k0-ultracode K7` — and there is no session row
    // to hold it against, exactly as there is none for the epic that has not been told yet. It is
    // not `POST /api/backlog/epic/start` with a key bolted on: that one is the `+` menu, it runs
    // before the epic exists and its command is written into it. Here the epic exists, its key is
    // the whole point of the line, and the command arrives with the request and is checked against
    // the list like every other.
    if (third === 'start' && req.method === 'POST') {
      const { prompt, error } = backlog.commandPrompt(body.command, epic.key)
      if (error) return send(res, 400, { error })
      const standIn = { title: `${epic.key} ${epic.title}`, project_path: epic.project_path, prompt, auto_send: true }
      // A conductor has no plan of its own to approve — it starts sessions, merges and reports —
      // so it does not begin inside a plan it would only have to be let out of. The sessions it
      // starts get plan mode or not as the user chose; see `/k0-ultracode`.
      const permissionMode = prompt.startsWith('/k0-ultracode') ? 'bypassPermissions' : 'plan'
      try {
        const out = await launch({ story: standIn, sessionId: crypto.randomUUID(), permissionMode })
        return send(res, 200, { ...out, epic: backlog.publicEpic(epic) })
      } catch (err) {
        return send(res, 500, { error: String(err.message || err) })
      }
    }

    if (!third && req.method === 'PATCH') {
      const after = db.patchEpic(id, body)
      return wrote(res, backlog.publicEpic(after), mirrorEpic(id))
    }
    if (!third && req.method === 'DELETE') {
      // The stories stay and lose their epic, so every one of their files has a line to change:
      // the epic they name is gone.
      const orphans = db.storiesOfEpic(id).map((s) => s.id)
      db.deleteEpic(id)
      // The first complaint and not the last: one of these failing means the folder is read-only
      // or gone, so the rest will say the same thing in the same words, and a screen showing it
      // eleven times says nothing an eleventh time.
      const gone = mirroring(() => mirror.removeEpic(epic.key, epic.project_path))
      const rewritten = orphans.map(mirrorStory).find(Boolean)
      return wrote(res, { ok: true }, gone ?? rewritten)
    }
    // An epic's own discussion. It happens before a single story of it exists, which is exactly
    // why these two exist at all — see the CHECK on `decision` and `round` in db.js.
    if (third === 'round' && req.method === 'POST') {
      if (!roundNumber(body)) return send(res, 400, { error: 'A round is numbered: send `n`, one or more.' })
      return wrote(res, db.addEpicRound(id, body), mirrorEpic(id))
    }
    if (third === 'decision' && req.method === 'POST') {
      if (!String(body.text ?? '').trim()) return send(res, 400, { error: 'A decision has to say something' })
      // The row id comes back with the number, and it is the id every supersede is sent with: `D2`
      // exists on this epic and on every story under it, so the number alone names four different
      // decisions depending on who is reading it.
      return wrote(res, db.addEpicDecision(id, body), mirrorEpic(id))
    }
  }

  // ── Stories ──────────────────────────────────────────────────────────────
  if (kind === 'story' && !second && req.method === 'POST') {
    const repo = backlog.backlogRepo(body.project_path)
    if (!body.title?.trim() || !repo) return send(res, 400, { error: 'Title and a known repository are required' })
    // Skills hold keys, because a key is what the user says out loud. Everything below this line
    // holds ids, and a key that names nothing is refused rather than quietly dropped: a story
    // silently born outside its epic is one nobody notices until the epic's progress is wrong.
    const epic = body.epic_key ? backlog.epicByKey(repo, body.epic_key) : null
    if (body.epic_key && !epic) return send(res, 400, { error: `There is no ${body.epic_key} here` })
    const parent = body.parent_key ? backlog.storyByKey(repo, body.parent_key) : null
    if (body.parent_key && !parent) return send(res, 400, { error: `There is no ${body.parent_key} here` })
    const story = db.createStory({
      ...only(NEW_STORY, body),
      title: body.title.trim(),
      project_path: repo,
      cloud_key: await cloud.nextKey(),
      // A task takes its parent's epic unless it was given one of its own. Not tidiness: a
      // story's effective decisions are its own plus its EPIC's, so a task left outside the epic
      // its parent sits in would be planned and counter-checked blind to every rule that shaped
      // the whole thing. It stays a task — it still hangs off its parent — and the epic's
      // progress still counts stories and not their pieces.
      epic_id: epic?.id ?? parent?.epic_id ?? null,
      parent_story_id: parent?.id ?? null,
    })
    return wrote(res, backlog.publicStory(db.getStory(story.id)), mirrorStory(story.id))
  }

  if (kind === 'story' && id) {
    const story = db.getStory(id)
    if (!story) return send(res, 404, { error: 'Story not found' })

    if (!third && req.method === 'GET') return send(res, 200, backlog.storyView(id))
    if (third === 'live' && req.method === 'GET') return send(res, 200, backlog.liveView(id))
    if (third === 'linked' && req.method === 'GET') return send(res, 200, backlog.linkedView(id))

    if (!third && req.method === 'PATCH') {
      const fields = { ...body }
      if ('epic_key' in fields) {
        const epic = fields.epic_key ? backlog.epicByKey(story.project_path, fields.epic_key) : null
        if (fields.epic_key && !epic) return send(res, 400, { error: `There is no ${fields.epic_key} here` })
        fields.epic_id = epic?.id ?? null
        delete fields.epic_key
      }
      if ('parent_key' in fields) {
        const parent = fields.parent_key ? backlog.storyByKey(story.project_path, fields.parent_key) : null
        if (fields.parent_key && !parent) return send(res, 400, { error: `There is no ${fields.parent_key} here` })
        fields.parent_story_id = parent?.id ?? null
        delete fields.parent_key
      }
      // The one refusal in the whole feature. A story cannot be called finished while the last
      // counter-check says a decision it was held to is broken and nothing has answered it since
      // — otherwise the discussion that produced those decisions was worth nothing.
      const done = closing(fields)
      if (fields.state === 'Done' || done) {
        const may = backlog.mayFinish(id)
        if (!may.ok) return send(res, 409, { error: may.why, violations: may.violations })
      }
      db.patchStory(id, fields)
      if ('completed' in fields) db.setCompleted(id, done)
      // A story that has moved to another repository leaves a file behind in the old one, and
      // that file is not litter: `importRepo` reads it back, so a database rebuilt from `.k0/`
      // would resurrect the story where it no longer lives. It also carried a key that repository
      // has since handed to something else — see `patchStory`, which renumbers on the move.
      const after = db.getStory(id)
      followName(story, after)
      const left =
        after.project_path === story.project_path
          ? null
          : mirroring(() => mirror.removeStory(story.key, story.project_path))
      // The epic it has just left, or joined, counts its stories in its own file: without this the
      // progress line says `3/11` on a list that now has ten names under it.
      for (const epicId of new Set([story.epic_id, after.epic_id].filter(Boolean))) mirrorEpic(epicId)
      return wrote(res, backlog.publicStory(after), mirrorStory(id) ?? left)
    }

    if (!third && req.method === 'DELETE') {
      // The story and the tasks it was split into: `deleteStory` takes all of them, so all of
      // their files have to go and all of their sessions have to be let go of.
      const going = family(story)
      for (const s of going) if (s.session_id) forgetSession(s.session_id)
      db.deleteStory(id)
      names.forget(id)
      const gone = going.map((s) => mirroring(() => mirror.removeStory(s.key, s.project_path))).find(Boolean)
      // The epic is rewritten whether or not the files went, and not inside a `??`: its list still
      // has the deleted story's name on it, and a `??` that short-circuits would leave it there
      // precisely on the day something else had already gone wrong.
      const epics = new Set(going.map((s) => s.epic_id).filter(Boolean))
      const counted = [...epics].map(mirrorEpic).find(Boolean)
      return wrote(res, { ok: true }, gone ?? counted)
    }

    // Starting a session on a story, which is what the button on the post-it does. It is here as
    // well because a story planned on the board and picked up in a terminal has no session, and
    // a worktree is recorded against one: without this, `/k0-work` had nowhere to go but a
    // refusal. Same path, same launcher — `story` below is the flat endpoint.
    if (third === 'start' && req.method === 'POST') {
      // With no `command` this is the button it has always been and the prompt is the story's own.
      // With one it is the interface saying what to do next out loud — `/k0-plan K42` — and the
      // name is held against a closed list before it goes anywhere near a command line.
      const asked = body.command == null || body.command === '' ? null : backlog.commandPrompt(body.command, story.key)
      if (asked?.error) return send(res, 400, { error: asked.error })
      return await startSession(res, id, body, { prompt: asked?.prompt ?? null, command: asked?.name ?? null })
    }

    // A session that is already running, put on this story without a window being opened for it:
    // `/k0-ultracode` driving an epic makes a post-it for itself, and it is its own terminal. From
    // here on the watching loop follows it like any other, by its id.
    if (third === 'attach' && req.method === 'POST') {
      const asked = backlog.attachRequest(id, body)
      if (asked.error) return send(res, asked.status, { error: asked.error })
      if (!asked.already) {
        if (story.session_id) forgetSession(story.session_id)
        db.attachSession(id, asked.sessionId, asked.command)
        tick()
      }
      return wrote(res, { ok: true, story: db.getStory(id), session: db.currentSession(id) }, mirrorStory(id))
    }

    // ── The discussion, the decisions, the plan and the log ────────────────
    // Every one of these is written before the next question is asked, which is the whole point of
    // their being separate calls: a terminal that dies at round three does not take the first three
    // with it. So each one answers on its own, and none of them waits for the rest of a discussion.
    if (third === 'round' && req.method === 'POST') {
      if (!roundNumber(body)) return send(res, 400, { error: 'A round is numbered: send `n`, one or more.' })
      return wrote(res, db.addRound(id, body), mirrorStory(id))
    }
    if (third === 'decision' && req.method === 'POST') {
      if (!String(body.text ?? '').trim()) return send(res, 400, { error: 'A decision has to say something' })
      // The row's own id comes back beside its number, and it is the id a supersede is sent with:
      // `D2` is a name inside one owner, and this story's epic has a D2 of its own.
      return wrote(res, db.addDecision(id, body), mirrorStory(id))
    }
    if (third === 'check' && req.method === 'POST') {
      // The whole list or nothing. `setCheckItems` deletes before it writes — that is what
      // replacing means — so a body that misspelled `items` would empty a checklist somebody had
      // ticked off by hand, answer 200 as though that had been asked for, and print the empty
      // list into the `.k0/` file in the same breath. An empty array is still a way to clear it.
      if (!Array.isArray(body.items)) {
        return send(res, 400, {
          error:
            'The checklist is sent whole, as `items`: [{ "text": "…" }]. ' +
            'An empty list clears it; sending nothing does not.',
        })
      }
      // The list as it now stands, under the same name the request sent it under. It replaces the
      // whole checklist, so every id in the answer is a row that did not exist a moment ago and
      // the caller has to read them back before it patches one.
      return wrote(res, { items: db.setCheckItems(id, body.items) }, mirrorStory(id))
    }
    if (third === 'verify' && req.method === 'POST') {
      // The run number is the caller's to send and the server's to sanity-check: a run that
      // would overwrite the one before it is refused rather than silently renumbered, because a
      // counter-check whose earlier run quietly disappeared is worse than no counter-check.
      const run = Number(body.run)
      const latest = db.latestRun(id)
      if (!Number.isInteger(run) || run <= latest) {
        return send(res, 409, { error: `Run ${latest} is already recorded. The next one is ${latest + 1}.` })
      }
      // A run is the whole set or it is not a run. A run that answers nine decisions of ten is
      // refused here rather than written: the tenth would keep whatever verdict it was last given,
      // the counter-check would report a clean sweep of what it happened to look at, and the story
      // would go to Done with a broken rule nobody had mentioned. The labels it left out come back
      // with the refusal, because that is the one thing the caller cannot work out for itself.
      const missing = db.unanswered(id, body.results)
      if (missing.length) {
        return send(res, 409, {
          error:
            `A run answers every decision that is still standing. This one says nothing about ` +
            `${missing.map((d) => d.label).join(', ')}. Look at ${missing.length === 1 ? 'it' : 'them'} and ` +
            'send the whole run again — `na` is a verdict, silence is not.',
          missing: missing.map((d) => ({ decision_id: d.id, label: d.label, text: d.text })),
        })
      }
      // `written` is not decoration: `recordRunChecks` drops a verdict that names no decision of
      // this story and one that is not `kept`, `violated` or `na`, and fewer than were sent is the
      // caller's only sign that some of what it wrote said nothing.
      const written = db.recordRunChecks(id, run, body.results)
      return wrote(res, { run, written, violations: backlog.mayFinish(id).violations }, mirrorStory(id))
    }
    // Done from a skill or the command line, by id. See `finishRequest`.
    if (third === 'finish' && req.method === 'POST') return await finishRequest(res, story, body, body.session_id)
    if (third === 'plan' && req.method === 'POST') {
      db.setPlan(id, body.text)
      return wrote(res, backlog.publicStory(db.getStory(id)), mirrorStory(id))
    }
    if (third === 'log' && req.method === 'POST') {
      if (!String(body.text ?? '').trim()) return send(res, 400, { error: 'A log entry has to say something' })
      return wrote(res, { log: db.addLogEntry(id, body) }, mirrorStory(id))
    }
  }

  // ── One decision, one check row ──────────────────────────────────────────
  // The id is the row's, never the per-owner number: D2 exists on the epic and on every story
  // under it, so a number here would point at four different decisions depending on who read it.
  if (kind === 'decision' && id && req.method === 'PATCH') {
    const decision = db.getDecision(id)
    if (!decision) return send(res, 404, { error: 'Decision not found' })
    // The mistake every skill is warned about, caught where it can still be said out loud: `n` sent
    // where the row id belongs. In a young database both are small integers, so `3` meant as D3
    // lands on some other story's rule — which drops out of the plan, out of what `/k0-work` holds
    // itself to and out of the violations that stand between a story and Done, while its `.k0/`
    // file goes on printing it as though it were still in force. Nothing anywhere would say so.
    const by = body.superseded_by
    if (by != null && by !== '' && !db.maySupersede(id, by)) {
      return send(res, 400, {
        error:
          '`superseded_by` is the row `id` of the decision that replaces this one, and it has to ' +
          'belong to the same story or epic. It is not `D3` and it is not the 3 in `D3`: use the ' +
          '`id` the new decision came back with when it was created.',
      })
    }
    const after = db.supersedeDecision(id, by)
    // An epic's decision is superseded on the epic, and every story under it sees the change at
    // once — which is why it belongs there. Only the epic's own file has anything to redraw.
    const note = decision.story_id ? mirrorStory(decision.story_id) : mirrorEpic(decision.epic_id)
    return wrote(res, after, note)
  }

  // A check row knows which story it is on and nothing above it does. There is no helper in db.js
  // that reads one — nothing else has ever needed to — so the story is asked for directly rather
  // than guessed from the request, which does not carry it.
  if (kind === 'check' && id && req.method === 'PATCH') {
    const before = db.default.prepare('SELECT story_id FROM check_item WHERE id = ?').get(id)
    if (!before) return send(res, 404, { error: 'That line is not on any checklist' })
    const after = db.patchCheckItem(id, body)
    return wrote(res, after, mirrorStory(before.story_id))
  }

  // ── What waits on what ───────────────────────────────────────────────────
  if (kind === 'dependency' && req.method === 'POST') {
    // By id from the board, which drew the post-its and has them; by key from a skill, which has
    // what the user said out loud — and a key is looked for in every repository, because the
    // point of an arrow is that it may leave the one it starts in.
    const named = (id, key) => (id != null ? db.getStory(Number(id)) : backlog.storyAnywhere(key))
    const from = named(body.story_id, body.story_key)
    const on = named(body.depends_on, body.depends_on_key)
    const done = backlog.link(from, on, { remove: !!body.remove, flip: !!body.flip })
    if (!done.ok) return send(res, done.code, { error: done.error })
    // Both files: `depends_on` is written on the story that waits, and a flip changes which that is.
    const note = mirrorStory(from.id)
    if (body.flip) mirrorStory(on.id)
    return wrote(res, backlog.publicStory(db.getStory(from.id)), note)
  }

  // ── The worktree ─────────────────────────────────────────────────────────
  // `session` is the row id and not the Claude Code session string, and it is called `session`
  // for exactly that reason: the two were both called `session_id` once and the endpoint was
  // handed whichever one the caller happened to have. The text id is still accepted, under its
  // own name, because that is the one a session knows about itself. The row is read here rather
  // than through a helper because there is none: everything else in k0 reaches a session through
  // the story it belongs to, and this is the one request that arrives holding the session itself.
  if (kind === 'worktree' && req.method === 'POST') {
    const row = body.session
      ? db.default.prepare('SELECT * FROM session WHERE id = ?').get(Number(body.session))
      : body.session_id
        ? db.getSessionByClaudeId(String(body.session_id))
        : null
    if (!row) {
      return send(res, 404, {
        error: 'k0 does not know that session. Send { "session": <the id of the session block> }.',
      })
    }
    if (body.action === 'open') {
      const out = await worktree.open(row)
      return send(res, out.ok ? 200 : 409, out)
    }
    if (body.action === 'merge') {
      const out = await worktree.merge(row)
      return send(res, out.ok ? 200 : 409, out)
    }
    if (body.action === 'state' || !body.action) return send(res, 200, await worktree.state(row))
    return send(res, 400, { error: 'A worktree can be opened or merged, and nothing else.' })
  }

  return send(res, 404, { error: 'No such endpoint' })
}

async function api(req, res, url) {
  const seg = url.pathname.split('/').filter(Boolean) // ['api', 'story', '3', 'start']
  const [, named, idRaw, action] = seg
  const id = Number(idRaw)
  // `card` is what a story used to be called, and the menu bar icon on macOS is a COMPILED binary
  // that still says so: an installed copy keeps posting to /api/card/<id>/focus until somebody
  // rebuilds and ships it. That is the whole reason this line exists, and the only one — the
  // Linux and Windows trays are scripts in this repository, read fresh on every run, so they were
  // simply renamed. Leaving them on the alias would have kept it alive long after the one thing
  // that needs it was rebuilt.
  const resource = named === 'card' ? 'story' : named

  if (resource === 'board' && req.method === 'GET')
    return send(res, 200, boardAnswer(url.searchParams.get('since')))
  if (resource === 'status' && req.method === 'GET') return send(res, 200, status())

  // ── k0 Cloud: who is signed in, and the way in and out ─────────────────────
  if (resource === 'cloud') return cloudApi(req, res, url, idRaw)

  // ── The dictation trial: Apple and Whisper against Wispr Flow ──────────────
  if (resource === 'dictate') return dictateApi(req, res, seg)
  if (resource === 'projects' && req.method === 'GET') return send(res, 200, listProjects())

  // ── What you have been doing ───────────────────────────────────────────────
  // Two halves, deliberately apart. The facts come back straight away and the page can already
  // show them; the write-up takes a model half a minute, so it is started and then asked
  // about, the same once-a-second poll the board and the viewer already live on.
  if (resource === 'changelog' && !idRaw && req.method === 'GET') {
    const data = await recapFor(url.searchParams.get('period'))
    return send(res, 200, { ...data.public, writer: writer.capability(CHANGELOG_SKILL) })
  }
  if (resource === 'changelog' && idRaw === 'write') {
    const data = await recapFor(url.searchParams.get('period'), { fresh: false })
    if (req.method === 'POST') return send(res, 200, writer.run(CHANGELOG_SKILL, data.key, data.payload))
    if (req.method === 'GET') return send(res, 200, writer.state(data.key))
  }

  // ── What changed in k0 itself ──────────────────────────────────────────────
  // The same two halves as the ChangeLog, and deliberately the same runner underneath: the two
  // pages can be open at once, so the jobs are keyed and neither cancels the other. The key
  // carries the language and the level, because a page asked for in Italian must not be handed
  // the English one that was already finished.
  // ── What the sessions consumed ─────────────────────────────────────────────
  // Straight out of the database: the reading happens in the background, see `usage.start`.
  // The span is the page's to choose, because only the browser knows where your week begins.
  if (resource === 'usage' && req.method === 'GET') {
    const to = Number(url.searchParams.get('to')) || Date.now()
    const from = Number(url.searchParams.get('from')) || to - 7 * 86_400_000
    if (!(from < to) || to - from > 366 * 86_400_000) return send(res, 400, { error: 'A span of up to a year, please.' })
    const account = url.searchParams.has('account') ? url.searchParams.get('account') : null
    return send(res, 200, usage.report({ from, to, account }))
  }

  if (resource === 'whatsnew' && !idRaw && req.method === 'GET') {
    return send(res, 200, whatsNew())
  }
  if (resource === 'whatsnew' && idRaw === 'write') {
    const facts = whatsNew(url.searchParams.get('from'))
    const lang = language(url.searchParams.get('lang'))
    const level = LEVELS.includes(url.searchParams.get('level')) ? url.searchParams.get('level') : 'normal'
    const key = `whatsnew:${facts.from ?? ''}:${facts.to ?? ''}:${lang}:${level}`
    if (req.method === 'GET') return send(res, 200, writer.state(key))
    if (req.method === 'POST') {
      const payload = JSON.stringify({ from: facts.from, to: facts.to, lang, level, entries: facts.entries }, null, 2)
      return send(res, 200, writer.run(WHATSNEW_SKILL, key, payload))
    }
  }
  // The reader has read it: the mark on the board goes out. It is not the tab closing that does
  // this — closing a tab is not the same as having read what was in it.
  if (resource === 'whatsnew' && idRaw === 'seen' && req.method === 'POST') {
    return send(res, 200, { version: update.seen() })
  }

  // Asking npm now rather than waiting for the day to turn over. It is the one request k0 makes,
  // it is switched off by a preference, and it never throws: `check` answers null and the board
  // simply says nothing.
  if (resource === 'update' && idRaw === 'check' && req.method === 'POST') {
    return send(res, 200, { latest: await update.check({ force: true }), version: update.version() })
  }

  // ── The knife: close the terminals sitting still in one repository ─────────
  // `Close` on every post-it the knife counted, one after the other. Counted again here rather than
  // trusted from the board, which is a second behind; and each story is looked at once more just
  // before its window goes, because closing the one before it took a moment and this one may have
  // started thinking meanwhile. Nothing that is working is stopped from here.
  if (resource === 'projects' && idRaw === 'close-terminals' && req.method === 'POST') {
    const b = await readBody(req).catch(() => ({}))
    if (!b?.project_path) return send(res, 400, { error: 'Which repository?' })
    const closed = []
    const skipped = []
    for (const s of closable(db.listStories(), b.project_path, { all: !!b.all })) {
      const now = db.getStory(s.id)
      if (!now?.session_alive || busy(now.status)) {
        skipped.push({ key: s.key, title: s.title, why: 'it started working' })
        continue
      }
      try {
        await closeStorySession(now)
        closed.push({ key: s.key, title: s.title })
      } catch (err) {
        // One window that refuses to go must not keep the others open.
        skipped.push({ key: s.key, title: s.title, why: String(err?.message || err) })
      }
    }
    tick()
    return send(res, 200, { closed, skipped })
  }

  // ── The backlog ────────────────────────────────────────────────────────────
  if (resource === 'backlog') return await backlogApi(req, res, url, seg)

  // ── The four modes ─────────────────────────────────────────────────────────
  // One control, with two handles: the row of buttons on the board and the four entries in the
  // menu bar. Terminals that are already open change STRAIGHT AWAY — text and window size both,
  // not only the ones you open next — otherwise, to be able to read anything, you would have to
  // close everything and start again.
  //
  // The answer does not only say which mode we are in: it says whether it is holding. Whoever
  // clicked has to know now whether the lid is covered, not in a second's time.
  //
  // A pass over the windows that fails says so in the log. It used to fail in silence, which is
  // how driving mode could stop working for days without anybody being able to say when.
  if (resource === 'mode' && req.method === 'POST') {
    const b = await readBody(req)
    await mode.setMode(b.mode)
    const windows = await applyModeToWindows(db.listStories().map((s) => s.terminal_window_id))
    if (windows.error) console.log(`k0 — the terminals did not follow the mode: ${windows.error}`)
    return send(res, 200, { mode: mode.current(), lid: mode.lid(), reason: mode.reason() })
  }

  // ── The dev server of a repository ─────────────────────────────────────────
  // The globe in the column heading. One address for the three gestures, because they are the
  // same gesture with different endings — and `restart` really is stop-then-start, not a third
  // path through the same code.
  //
  // The repository is not taken on trust. It arrives from the page as a plain path and it is a
  // path k0 is about to RUN something in, so it goes through the same allowlist the file viewer
  // uses: a directory k0 already knows as a project, or nothing at all.
  if (resource === 'server' && req.method === 'POST') {
    const b = await readBody(req)
    const repo = rootOf(b.path)
    if (!repo) return send(res, 404, { error: 'k0 does not know that repository.' })
    const action = b.action
    if (action === 'start') return send(res, 200, await servers.start(repo))
    if (action === 'stop') return send(res, 200, await servers.stop(repo))
    if (action === 'restart') return send(res, 200, await servers.restart(repo))
    return send(res, 400, { error: 'That is not something a server can be asked to do.' })
  }

  // The screen changed under the windows: a monitor plugged in or unplugged, a different
  // resolution. This puts them all back in the middle of what is there now, as they were the
  // day they were born. The menu bar icon calls it, being the one piece of k0 that sees that
  // news arrive.
  if (resource === 'windows' && idRaw === 'relayout' && req.method === 'POST') {
    return send(res, 200, await relayoutWindows(db.listStories().map((s) => s.terminal_window_id)))
  }

  // ── A page as a page ───────────────────────────────────────────────────────
  // An `.html` is looked at, not read as source, and to really look at it, it has to bring its
  // things along: the stylesheet next to it, the images in the directory below. Those are
  // written as relative paths, and they resolve against the address — which is why here the
  // file's path is the address's path, and not a parameter on the end as it is for everything
  // else. The repository goes in front, packed into one piece, and goes through the same guard
  // as all the rest.
  if (resource === 'site' && req.method === 'GET') return site(req, res, seg)

  // ── Sessions that already happened ─────────────────────────────────────────
  // The ones opened outside k0, or before k0 existed: they can be looked at and imported.
  if (resource === 'sessions' && idRaw === 'candidates' && req.method === 'GET') {
    const days = clamp(url.searchParams.get('days'), 14, 1, 365)
    const perRepo = clamp(url.searchParams.get('per_repo'), 10, 1, 100)
    return send(
      res,
      200,
      scanSessions({
        days,
        perRepo,
        exclude: new Set(db.sessionIds()),
        live: new Set(readLiveSessions().keys()),
      })
    )
  }

  if (resource === 'sessions' && idRaw === 'import' && req.method === 'POST') {
    const b = await readBody(req)
    const items = Array.isArray(b.items) ? b.items : []
    // Duplicates are dropped here and not in the database: `session.session_id` has no
    // uniqueness constraint, and this is not the moment to add one to a database with data in it.
    const taken = new Set(db.sessionIds())
    const stories = []
    const skipped = []
    // The first complaint and not the last: whatever stops one file being written stops the rest
    // in the same words, and twenty copies of one sentence say nothing the first did not.
    let note = null
    for (const it of items) {
      const raw = String(it.title || '').trim()
      const sessionId = String(it.session_id || '')
      if (!sessionId || !it.project_path || !raw) {
        skipped.push({ session_id: sessionId || null, why: 'session, repository and title are all required' })
        continue
      }
      // The same normalisation as the title field on the dashboard: a story's title is the
      // session's name, and importing must not create one of a different shape.
      const title = titleName(raw)
      if (taken.has(sessionId)) {
        skipped.push({ session_id: sessionId, why: 'already on the board' })
        continue
      }
      taken.add(sessionId)
      const made = db.importStory({
        title,
        description: String(it.description || '').trim(),
        project_path: it.project_path,
        session_id: sessionId,
        started_at: it.started_at,
        ended_at: it.ended_at,
        cloud_key: await cloud.nextKey(),
      })
      stories.push(made)
      // The readable copy is written here as it is at every other door. An imported story that
      // never got one exists on the board and nowhere else, and a database rebuilt from `.k0/`
      // would come back without it — which is the one thing the folder is there to prevent.
      const said = mirrorStory(made.id)
      note ??= said
    }
    // A session that is still running takes on the colour of what it is doing right away.
    tick()
    return wrote(res, { created: stories.length, skipped, stories }, note)
  }

  // ── A repository's files ───────────────────────────────────────────────────
  // The whole listing is big and changes slowly; what changes quickly is the files that have
  // been touched. Which is why `only=changed` exists: that is what the page asks for every
  // three seconds, while it re-reads the complete listing rarely.
  //
  // Which of the names written down in a text are real files. Both the links inside a document
  // and the pasted chat come here, and only for the ones the listing does not already have — most
  // of the time it does not run at all. It is needed because a generated directory gives the
  // listing only what is finished, and an ignored one gives it nothing, while a text naming a
  // file names it whole.
  if (resource === 'files' && idRaw === 'exist' && req.method === 'POST') {
    const b = await readBody(req)
    const root = rootOf(b.repo)
    if (!root) return send(res, 400, { error: 'Unknown repository' })
    // Two shapes of one answer, from one source: the links inside a document only need the
    // names, the paste window draws the rows.
    const found = files.exist(root, b.paths)
    return send(res, 200, { paths: found.map((f) => f.p), files: found })
  }

  if (resource === 'files' && req.method === 'GET') {
    const root = rootOf(url.searchParams.get('repo'))
    if (!root) return send(res, 400, { error: 'Unknown repository' })
    // The story is only there to say where the session started from, and it can be missing:
    // from a column you open the repository's files and that is all. `card` is still read as
    // well as `story`: the viewer's address is one somebody can have bookmarked.
    const storyId = Number(url.searchParams.get('story') || url.searchParams.get('card'))
    const story = Number.isInteger(storyId) && storyId > 0 ? db.getStory(storyId) : null
    // Searching inside the files: the page asks for it as you type, and it needs neither the
    // listing nor git's state.
    // `nerd` is the switch in the page: with it on, the configuration files are listed, so the
    // search inside the text has to look in them too.
    const nerd = url.searchParams.get('nerd') === '1'
    if (url.searchParams.get('only') === 'text') {
      return send(res, 200, { hits: await files.grep(root, url.searchParams.get('q') || '', nerd) })
    }
    const changed = await files.changed(root, story?.head_at_start)
    if (url.searchParams.get('only') === 'changed') return send(res, 200, { changed, now: Date.now() })
    const all = await files.list(root)
    return send(res, 200, {
      root,
      name: projectName(root),
      title: story?.title ?? null,
      git: all.git,
      truncated: all.truncated,
      changed,
      files: all.files,
      // What this machine can do about a file, so the viewer greys the buttons out and says why
      // rather than offering something that would quietly do nothing.
      can: {
        reveal: capabilities.revealInFileManager,
        open: capabilities.openInFileManager,
        whyNot: why('revealInFileManager') || why('openInFileManager'),
      },
      now: Date.now(),
    })
  }

  if (resource === 'file') {
    // `reveal` carries the path in its body the way the other two carry it in the query: it is
    // read from wherever it arrives and then they all go through the same guard.
    const body = req.method === 'POST' ? await readBody(req) : null
    const repo = body ? body.repo : url.searchParams.get('repo')
    const rel = body ? body.path : url.searchParams.get('path')
    const root = rootOf(repo)
    const abs = root && rel ? files.safePath(root, rel) : null
    if (!abs) return send(res, 400, { error: 'That file is outside the repository' })
    if (!fs.existsSync(abs)) return send(res, 404, { error: 'File not found' })

    // The bytes as they are: that is how images and PDFs get seen. With `dl`, the same bytes
    // but announced to the browser as an attachment: the button that carries the file away
    // exactly as it is.
    if (idRaw === 'raw' && req.method === 'GET') {
      const size = fs.statSync(abs).size
      const head = { 'content-type': files.mimeOf(abs), 'content-length': size, 'cache-control': 'no-store' }
      if (url.searchParams.get('dl')) head['content-disposition'] = files.attachment(path.basename(abs))
      else if (files.isPage(abs)) head['content-security-policy'] = SANDBOX
      res.writeHead(200, head)
      return fs.createReadStream(abs).pipe(res)
    }

    // The document laid out on paper. Not the browser's print dialog: a finished file, which
    // lands in your downloads and can be sent to somebody.
    if (idRaw === 'pdf' && req.method === 'GET') {
      const file = files.read(abs)
      if (file.kind !== 'markdown' && file.kind !== 'text') {
        return send(res, 400, { error: 'Only documents come out on paper' })
      }
      const page = `http://127.0.0.1:${PORT}/files.html?${new URLSearchParams({ repo: root, f: rel, pdf: '1' })}`
      let out
      try {
        out = await pdf.render(page)
      } catch (e) {
        return send(res, 500, { error: e.message })
      }
      // The same name the viewer puts on the page: the title written in the front matter, and
      // only failing that the file's name — without its extension, which here is `.pdf`, and
      // nobody wants two extensions stuck together.
      const named = file.kind === 'markdown' ? titleOf(matter(file.text).data) : null
      const base = path.basename(abs, path.extname(abs))
      res.writeHead(200, {
        'content-type': 'application/pdf',
        'content-length': out.length,
        'cache-control': 'no-store',
        'content-disposition': files.attachment(`${named || base}.pdf`),
      })
      return res.end(out)
    }

    // One button, two neighbouring things: a file is pointed at inside its folder, a folder is
    // opened. Which of the two is decided here rather than in the page, because the page would
    // have to guess and the disk already knows.
    if (idRaw === 'reveal' && req.method === 'POST') {
      if (fs.statSync(abs).isDirectory()) await files.openFolder(abs)
      else await files.reveal(abs)
      return send(res, 200, { ok: true })
    }

    // The first thing k0 writes into one of your repositories. Only configuration and notes, only
    // a file that is already there, and only if nobody has touched it since the page read it.
    if (idRaw === 'save' && req.method === 'POST') {
      if (!files.isEditable(rel)) return send(res, 400, { error: 'This kind of file is not edited here' })
      if (typeof body.text !== 'string') return send(res, 400, { error: 'Nothing to save' })
      if (Buffer.byteLength(body.text) > MAX_SAVE) return send(res, 400, { error: 'That is too big to save from here' })
      try {
        return send(res, 200, files.write(abs, body.text, Number(body.mtime)))
      } catch (e) {
        return send(res, e.conflict ? 409 : 500, { error: e.message })
      }
    }
    if (!idRaw && req.method === 'GET') return send(res, 200, { path: rel, ...files.read(abs) })
  }

  // The `+` on the dashboard. It stays where it is and answers with the flat row the board has
  // always drawn — the backlog's own door is `/api/backlog/story`, which resolves keys and writes
  // the `.k0/` file. What it does take from over there is the closed set: a key is the server's to
  // hand out, whichever door the story comes in by.
  if (resource === 'story' && req.method === 'POST' && !idRaw) {
    const b = await readBody(req)
    if (!b.title?.trim() || !b.project_path) return send(res, 400, { error: 'Title and repository are required' })
    const story = db.createStory({
      ...only(NEW_STORY, b),
      title: b.title.trim(),
      project_path: b.project_path,
      cloud_key: await cloud.nextKey(),
    })
    return wrote(res, story, mirrorStory(story.id))
  }

  if (resource === 'story' && id) {
    const story = db.getStory(id)
    if (!story) return send(res, 404, { error: 'Story not found' })

    if (req.method === 'PATCH') {
      const b = await readBody(req)
      // The `Done` button on a post-it is this request, so the one refusal the whole feature
      // exists for has to live here as well as on `/api/backlog/story/:id` — a rule that the most
      // used button in k0 walks straight past is not a rule. With the backlog switched off there
      // are no decisions to have broken and nothing here ever says no.
      const done = closing(b)
      if ((done || b.state === 'Done') && backlog.enabled()) {
        const may = backlog.mayFinish(id)
        if (!may.ok) return send(res, 409, { error: may.why, violations: may.violations })
      }
      let updated = db.patchStory(id, b)
      // Done closes the terminal too, and it does it BEFORE marking the story: finished work
      // must not leave behind a window k0 has stopped watching.
      if (done && story.session_id) {
        await closeTerminal({ winId: story.terminal_window_id, pid: readLiveSessions().get(story.session_id)?.pid })
      }
      if ('completed' in b) {
        // Whatever you pressed, it is the answer: a close a session asked for stops waiting.
        db.cancelClose(id)
        updated = db.setCompleted(id, done)
      }
      // Done asked for the stories this one was waiting for as well. Each is put through the same
      // door — the refusal over a broken decision, the terminal closed first — and one that is
      // refused does not stop the others: it is named in the answer.
      const group = done && b.downstream ? await overDownstream(id, finishLinked) : null
      if (group) updated = { ...updated, ...group }
      followName(story, updated)
      // The readable copy follows an edit made on the board exactly as it follows one made by a
      // skill: the title in the file's name is the title, and a story renamed here would otherwise
      // leave `K42-fix-api.md` sitting next to `K42-fix-the-api.md` with nothing to say which is
      // the story. A move to another repository leaves its old file behind, and that file is not
      // litter — `importRepo` reads it back, and the story would come alive where it no longer is.
      const left =
        updated.project_path === story.project_path
          ? null
          : mirroring(() => mirror.removeStory(story.key, story.project_path))
      for (const epicId of new Set([story.epic_id, updated.epic_id].filter(Boolean))) mirrorEpic(epicId)
      return wrote(res, updated, mirrorStory(id) ?? left)
    }

    if (req.method === 'DELETE') {
      // The same family as the backlog's own door: the tasks go with the story, and so do their
      // files, or `importRepo` brings them back as work of their own the next time it reads.
      const going = family(story)
      for (const s of going) if (s.session_id) forgetSession(s.session_id)
      db.deleteStory(id)
      names.forget(id)
      const gone = going.map((s) => mirroring(() => mirror.removeStory(s.key, s.project_path))).find(Boolean)
      const epics = new Set(going.map((s) => s.epic_id).filter(Boolean))
      const counted = [...epics].map(mirrorEpic).find(Boolean)
      return wrote(res, { ok: true }, gone ?? counted)
    }

    // Bringing this session's window back to the front: the double click on the post-it.
    //
    // Two answers were one before: a window that has gone and a session that has gone are not the
    // same thing at all, and saying "that window is gone" about a session still thinking in a
    // terminal somebody closed was the board telling him something untrue. So the window is looked
    // for by name before anything is declared, the id that worked is written down — otherwise the
    // next double click would go through the same search — and when there really is no window
    // left, whether the session is still alive is part of the answer, because it decides what he
    // can do about it.
    if (req.method === 'POST' && action === 'focus') {
      const out = await focusWindow(story.terminal_window_id, sessionName(story))
      if (out.handle && String(out.handle) !== String(story.terminal_window_id)) {
        db.setTerminalWindow(id, out.handle)
      }
      if (out.ok) return send(res, 200, { ok: true })
      const alive = !!story.session_id && readLiveSessions().has(story.session_id)
      return send(res, 200, {
        ...out,
        error: alive ? 'Its window was closed, but the session is still running.' : out.error,
        resumable: !!story.session_id,
      })
    }

    // Closing the terminal without closing the work: the same two moves as Done — stop the
    // session, shut its window — and none of the marking. The story stays where it is, with the
    // status it had, and Resume picks the conversation up where it was.
    if (req.method === 'POST' && action === 'close') {
      const b = await readBody(req).catch(() => ({}))
      if (!story.session_id) return send(res, 400, { error: 'This story has no session' })
      // The board is up to a second behind, so a story that was idle when it was clicked may have
      // started thinking since. Nothing that is working gets stopped from here.
      if (busy(story.status)) return send(res, 409, { error: 'It is working: let it finish' })
      const out = await closeStorySession(story)
      // Close is not Done: a close the session had asked for is withdrawn with its window.
      db.cancelClose(id)
      // Asked from the story the arrows leave: what it waits for is closed with it. The ones that
      // are working are walked past and named, for the same reason this one would have been.
      const group = b?.downstream ? await overDownstream(id, closeLinked) : null
      tick() // so the answer already carries the closed story, without waiting for the loop
      return send(res, 200, { ...out, ...(group ?? {}), story: db.getStory(id) })
    }

    if (req.method === 'POST' && (action === 'start' || action === 'resume')) {
      const b = await readBody(req).catch(() => ({}))
      return await startSession(res, id, b, { resume: action === 'resume' })
    }
  }

  return send(res, 404, { error: 'No such endpoint' })
}

// ── k0 Cloud ─────────────────────────────────────────────────────────────────

// ── Dictation, and the trial that chose its engine ───────────────────────────
// The app (dictate/) says hello and posts each phrase; the page reads the lot and adds Wispr's
// answer. Once an engine is chosen and dictation switched on, the app asks here for Whisper's
// text and keeps its last ten phrases here. Everything stays on this Mac — see the top of
// server/dictate.js for the one download.
async function dictateApi(req, res, seg) {
  const [, , what, id, extra] = seg
  const available = capabilities.dictation === true
  if (!what && req.method === 'GET') return send(res, 200, { available, why: why('dictation'), ...dictate.state() })
  if (!available) return send(res, 400, { error: why('dictation') || 'Dictation is not available on this machine.' })

  if (what === 'hello' && req.method === 'POST') return send(res, 200, dictate.hello(await readBody(req)))
  if (what === 'trial' && !id && req.method === 'POST') {
    const trial = dictate.addTrial(await readBody(req))
    return send(res, trial.error ? 400 : 200, trial)
  }
  if (what === 'trial' && !id && req.method === 'DELETE') {
    dictate.clear()
    return send(res, 200, { ok: true })
  }
  if (what === 'trial' && id && !extra && req.method === 'POST') {
    const trial = dictate.update(id, await readBody(req))
    return trial ? send(res, 200, trial) : send(res, 404, { error: 'No such trial.' })
  }
  if (what === 'trial' && id && extra === 'audio' && req.method === 'GET') {
    const file = dictate.audio(id)
    if (!file) return send(res, 404, { error: 'No recording for that trial.' })
    res.writeHead(200, { 'content-type': 'audio/wav', 'cache-control': 'no-store' })
    return fs.createReadStream(file).pipe(res)
  }
  // Not awaited: the page asks again every second and shows how far it has got.
  if (what === 'model' && req.method === 'POST') {
    dictate.downloadModel()
    return send(res, 200, dictate.state().whisper)
  }
  // The verdict of the trial, and the switch it unlocks.
  if (what === 'engine' && req.method === 'POST') {
    const done = dictate.choose((await readBody(req)).engine)
    return done.error ? send(res, 400, done) : send(res, 200, dictate.state().dictation)
  }
  if (what === 'switch' && req.method === 'POST') {
    const on = (await readBody(req)).on === true
    try {
      if (on) {
        const reason = dictate.whyNotOn(settings.read().dictationEngine)
        if (reason) return send(res, 400, { error: reason })
        settings.write({ dictation: true })
        await dictateApp.enable({ source: path.join(ROOT, 'dictate'), out: dictate.DIR, port: PORT, logDir: LOG_DIR })
      } else {
        settings.write({ dictation: false })
        await dictateApp.disable()
      }
    } catch (err) {
      return send(res, 500, { error: `k0 Dictate did not start: ${String(err.stderr || err.message || err).trim()}` })
    }
    return send(res, 200, dictate.state().dictation)
  }
  if (what === 'transcribe' && req.method === 'POST') {
    const heard = await dictate.transcribeLive(await readBody(req))
    return send(res, heard.error ? 400 : 200, heard)
  }
  if (what === 'history' && req.method === 'GET') return send(res, 200, dictate.history())
  if (what === 'history' && req.method === 'POST') {
    const list = dictate.remember(await readBody(req))
    return send(res, list.error ? 400 : 200, list)
  }
  if (what === 'app' && req.method === 'POST') {
    try {
      return send(res, 200, await dictateApp.launch({ source: path.join(ROOT, 'dictate'), out: dictate.DIR }))
    } catch (err) {
      return send(res, 500, { error: `k0 Dictate did not start: ${String(err.stderr || err.message || err).trim()}` })
    }
  }
  return send(res, 404, { error: 'No such endpoint' })
}

/** Where the browser comes back to after signing in: this machine, on the name it used to get here. */
const callbackFor = (req) => `http://${req.headers.host}/auth/callback`

async function cloudApi(req, res, url, action) {
  if (!action && req.method === 'GET') {
    return send(res, 200, { ...sync.status(), providers: cloud.enabled() ? await cloud.providers() : [] })
  }
  if (action === 'login' && req.method === 'POST') {
    const body = await readBody(req)
    if (!cloud.enabled()) return send(res, 400, { error: 'k0 Cloud is switched off on this machine.' })
    try {
      return send(res, 200, { url: cloud.loginUrl(String(body.provider || ''), callbackFor(req)) })
    } catch (err) {
      return send(res, 400, { error: err.message })
    }
  }
  if (action === 'logout' && req.method === 'POST') {
    sync.detach()
    return send(res, 200, await cloud.logout())
  }
  if (action === 'sync' && req.method === 'POST') return send(res, 200, await sync.round())
  // Moving a board that existed before its owner signed in: the preview, and then the move.
  if (action === 'move' && req.method === 'GET') {
    try {
      return send(res, 200, await sync.movePlan())
    } catch (err) {
      return send(res, 503, { error: err.message })
    }
  }
  if (action === 'move' && req.method === 'POST') {
    try {
      return send(res, 200, await sync.move())
    } catch (err) {
      return send(res, 400, { error: err.message })
    }
  }
  return send(res, 404, { error: 'No such endpoint' })
}

/**
 * The page the browser lands on after GitHub or Google. It is not under `/api/` because it is a
 * page somebody sees, for a moment: it trades the code for a session and sends them to the board,
 * or says in a sentence what went wrong.
 */
async function authCallback(req, res, url) {
  const page = (title, line) => {
    res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' })
    res.end(`<!doctype html><meta charset="utf-8"><title>${title}</title>
<link rel="stylesheet" href="/base.css"><body class="auth-page"><main><h1>${title}</h1><p>${line}</p>
<p><a href="/">Back to the board</a></p></main></body>`)
  }
  const escape = (t) => String(t).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c])
  const failed = url.searchParams.get('error_description') || url.searchParams.get('error')
  if (failed) return page('Not signed in', escape(failed))
  const code = url.searchParams.get('code')
  if (!code) return page('Not signed in', 'The sign-in came back without anything to sign in with. Start it again from the board.')
  try {
    await cloud.finishLogin(code)
    sync.attach()
    sync.round()
    res.writeHead(302, { location: '/' }).end()
  } catch (err) {
    page('Not signed in', escape(err.message || err))
  }
}

// ── Static files ─────────────────────────────────────────────────────────────
function serveStatic(res, pathname) {
  const rel = pathname === '/' ? 'index.html' : pathname.replace(/^\/+/, '')
  const file = path.join(WEB, rel)
  if (!file.startsWith(WEB) || !fs.existsSync(file)) {
    res.writeHead(404).end('Not found')
    return
  }
  // Nothing here is cached, and that is deliberate. These files have no version in their names
  // and nothing rebuilds them, so with no instruction at all the browser decides for itself how
  // long to keep them — and a tab left open all day keeps the stylesheet it loaded that morning.
  // That turns "change a file, reload the page" into a promise k0 does not keep, and it does the
  // same after an update: the new app on disk, the old interface on screen. They are a few
  // kilobytes over loopback; there is nothing to save here and a whole class of confusion to
  // avoid.
  res.writeHead(200, {
    'content-type': MIME[path.extname(file)] || 'application/octet-stream',
    'cache-control': 'no-cache, no-store, must-revalidate',
  })
  fs.createReadStream(file).pipe(res)
}

http
  .createServer(async (req, res) => {
    if (!allowed(req.headers, PORT)) {
      res.writeHead(403, { 'content-type': 'text/plain; charset=utf-8' })
      res.end('k0 only answers to its own address on this machine.')
      return
    }
    const url = new URL(req.url, `http://${req.headers.host}`)
    // Whether this caller can read a compressed answer, noted here because `send` is handed the
    // response and never the request. Everything local goes through a loopback socket, so this is
    // not about the network: it is about how much there is to hand to the browser at the other
    // end, which was two thirds of a megabyte a second.
    res.mayZip = /\bgzip\b/.test(req.headers['accept-encoding'] || '')
    try {
      if (url.pathname.startsWith('/api/')) return await api(req, res, url)
      if (url.pathname === '/auth/callback' && req.method === 'GET') return await authCallback(req, res, url)
      serveStatic(res, url.pathname)
    } catch (err) {
      send(res, 500, { error: String(err.message || err) })
    } finally {
      // Anything that was not a read may have changed what the loop is watching: a session
      // started, resumed or closed, a story deleted. Afterwards, not before — the round has to
      // see the new state, not the one the request was about to replace. One line here instead
      // of a call at the end of every route that starts or stops something.
      if (req.method !== 'GET' && url.pathname.startsWith('/api/')) wake(0)
    }
  })
  .listen(PORT, '127.0.0.1', () => {
    // The settings file, written out with everything in it the first time k0 runs: it is the only
    // list of what can be changed, so it has to exist before anybody goes looking for it.
    settings.ensure()
    // The dev servers k0 started and then lost track of: the rows pointing at processes that died
    // while k0 was not running go now, before anything reads them. See `reconcile`.
    servers.reconcile()
    // What the sessions consumed, read out of their transcripts at its own pace: quickly while
    // there is history to catch up on, once a minute after that.
    usage.start()
    // The cloud's copy of the board, kept up to date every few seconds while somebody is signed
    // in and let in. Nothing happens here for a board that is not linked to an account.
    sync.start()
    // The first round, and the one that sets the loop going: `round` is `tick` plus the decision
    // of when to come back. Deliberately here and not at import time — the first round reads the
    // settings file, which the line above has only just made sure of.
    round()
    // The mode is remembered, and at startup it puts the machine back as it was: the sleep
    // levers and, where needed, the size of the text and of the terminals left open. The server
    // restarts often — just working on k0's own code is enough — and the windows from before do
    // not notice: applying the mode REPAIRS that mismatch instead of adopting it.
    mode.start().then(async () => {
      const windows = await applyModeToWindows(db.listStories().map((s) => s.terminal_window_id))
      if (windows.error) console.log(`k0 — the terminals were left as they were: ${windows.error}`)
    })
    console.log(`k0 — dashboard on http://localhost:${PORT}`)
  })

// ── On the way out ───────────────────────────────────────────────────────────
// The first and only orderly shutdown this server has ever had, and it exists for one reason:
// a sleep block is system state, not something of ours held in memory. If k0 goes away while
// it is on, the machine never sleeps again — forever, with nobody knowing why. So whichever
// road the exit takes, it is released; the preference is left as it is and next time
// `mode.start()` puts everything back.
//
// `exit` alone is not enough: a service manager stops the server with a SIGTERM, which without
// a handler of its own skips the orderly exit and never comes through here.
process.on('exit', mode.stopNow)
for (const signal of ['SIGTERM', 'SIGINT', 'SIGHUP']) {
  process.on(signal, () => {
    mode.stopNow()
    // A summary being written when the server goes down has nobody left to give it to.
    writer.stop()
    sync.stop()
    process.exit(0)
  })
}

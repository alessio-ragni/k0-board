import fs from 'node:fs'
import path from 'node:path'
import { run, which } from '../platform/shared/run.js'
// The same reading of `status --porcelain=v2 -z` the viewer already does. One parser for one
// output format: two would drift, and the day they disagreed nobody would notice.
import { parseChanged } from './files.js'

// ── Git ───────────────────────────────────────────────────────────────────────
// The only place that talks to git. It exists to answer one question: is what is in here
// safe, or is it still hanging somewhere?
//
// k0 does NOT fetch. It only looks at what the local git already knows about the remotes: for
// "did I push it?" that is exact and instant — pushing updates the remote reference by itself
// — and in exchange it never touches the network, your credentials, or your patience.

/**
 * Where git is on this machine, or null when it is nowhere k0 knows to look.
 *
 * Exported because `worktree.js` shells out to the same git. A second copy of this list is a
 * second thing to remember on the day a layout nobody thought of has to be added to it, and the
 * half that was forgotten does not fail loudly — it reports that the machine has no git at all.
 */
export const gitPath = () =>
  which('git', ['/usr/bin/git', '/usr/local/bin/git', 'C:\\Program Files\\Git\\cmd\\git.exe'])

const available = () => !!gitPath()

const OPTS = { timeout: 4000, maxBuffer: 1 << 20 }

// How long a reading is worth before it is taken again. Five seconds was a guess about how fast a
// repository changes, and the answer is: far slower than that. Nothing here moves except when you
// commit, and a mark half a minute old has never been wrong about whether there is work in the
// tree. At five seconds the loop was spawning a couple of git processes per repository per round,
// which on a real board was the single biggest thing k0 did all day — see the call in `index.js`,
// which now also stops asking at all when nobody is looking.
const TTL = 30000
// The last column of the board lists every repository, which is dozens of them and none of
// them working: those are looked at rarely and a few at a time. At five seconds it would be
// eighty git processes every round, on a machine that is already struggling.
const SLOW_TTL = 60000
const SLOW_BATCH = 4
const MAX_UNPUSHED = 200 // past that there is no point knowing: the big number is the alarm

/** path → { at, running, value } */
const cache = new Map()
/** Remotes never change: read once per directory and kept. */
const remotes = new Map()

// ── Reading ───────────────────────────────────────────────────────────────────
/**
 * The branch and how many files are touched, from `status --porcelain=v2 --branch`.
 * Lines starting with `#` are branch information; everything else — `1`, `2`, `u`, `?` — is a
 * file: modified, conflicted, or never seen before.
 */
export function parseStatus(out) {
  let branch = null
  let dirty = 0
  for (const line of String(out ?? '').split('\n')) {
    if (!line) continue
    if (line[0] === '#') {
      const m = /^# branch\.head (.+)$/.exec(line)
      if (m && m[1] !== '(detached)') branch = m[1]
      continue
    }
    dirty++
  }
  return { branch, dirty }
}

/**
 * How many of those unpushed commits arrived AFTER the session started. The list is
 * newest-first, so they are the ones before `headAtStart`. If `headAtStart` is not in the list
 * it was already pushed, and all of them are the session's. Returns null when it cannot be
 * known, and then the post-it says nothing about it.
 */
export function sessionShare(shas, headAtStart) {
  if (!Array.isArray(shas) || !shas.length) return 0
  if (!headAtStart) return null
  const i = shas.indexOf(headAtStart)
  return i === -1 ? shas.length : i
}

async function hasRemote(dir) {
  if (remotes.has(dir)) return remotes.get(dir)
  const yes = await run(gitPath(), ['-C', dir, 'remote'], OPTS)
    .then((out) => !!out.trim())
    .catch(() => false)
  remotes.set(dir, yes)
  return yes
}

async function read(dir) {
  // No `.git` here: either it is not a repository, or it is a worktree that has been
  // destroyed. Costs nothing and saves launching git for nothing every five seconds.
  if (!fs.existsSync(path.join(dir, '.git'))) return null

  // Counted here and not where the reading was scheduled: most of a board's directories are
  // worktrees that no longer exist, and those turn back on the line above without ever reaching
  // git. A number that counted them too would put three figures in front of somebody on a machine
  // running almost no git at all.
  taken.push(Date.now())

  // The three in parallel: two processes in a queue would double the wait for nothing. After
  // the first round `hasRemote` answers from memory and it is back to two processes.
  const [st, list, remote] = await Promise.all([
    run(gitPath(), ['--no-optional-locks', '-C', dir, 'status', '--porcelain=v2', '--branch'], OPTS).catch(() => null),
    run(
      gitPath(),
      ['--no-optional-locks', '-C', dir, 'rev-list', `--max-count=${MAX_UNPUSHED}`, 'HEAD', '--not', '--remotes'],
      OPTS
    )
      .then((out) => out.split('\n').filter(Boolean))
      .catch(() => []), // a repository without a single commit
    hasRemote(dir),
  ])
  if (!st) return null

  // With no remote configured `--not --remotes` returns the whole history: that count means
  // nothing, and there is no question of pushing at all.
  const shas = remote ? list : []
  return { ...parseStatus(st), remote, unpushed: remote ? shas.length : null, shas }
}

// ── Cache ─────────────────────────────────────────────────────────────────────
// When each reading was taken, kept for a minute. Every reading is two git processes — three the
// first time, before `hasRemote` knows — and this number, which used to be in the hundreds, is the
// one worth putting where somebody can see it.
const taken = []

/** Readings started in the last minute. */
export function recent() {
  const since = Date.now() - 60000
  while (taken.length && taken[0] < since) taken.shift()
  return taken.length
}

function schedule(dir) {
  const e = cache.get(dir) ?? { at: 0, running: false, value: null }
  e.running = true
  cache.set(dir, e)
  read(dir)
    .then(
      (value) => (e.value = value),
      () => (e.value = null)
    )
    .finally(() => {
      e.at = Date.now()
      e.running = false
    })
}

/**
 * The directories that matter right now. Refreshes the stale ones and forgets the ones no
 * longer needed — a destroyed worktree disappears by itself. Waits for nothing: whoever asks
 * for the state gets what is there, and the board never stalls on git.
 *
 * `eager` is which of them to actually ask about, and it is a separate question from which to
 * keep: away from the board only the repositories a session is working in are worth asking, but
 * dropping the rest out of the cache would mean re-reading every one of them the moment you looked
 * again — a burst of a couple of hundred readings for a glance. What is kept and what is refreshed
 * are two lists, and only the second one shrinks.
 */
export function watch(dirs, slow = [], eager = dirs) {
  if (!available()) return
  const hot = new Set(dirs.filter(Boolean))
  const cold = new Set(slow.filter(Boolean).filter((d) => !hot.has(d)))
  const wanted = new Set([...hot, ...cold])
  for (const dir of [...cache.keys()]) if (!wanted.has(dir)) cache.delete(dir)

  for (const dir of new Set(eager.filter(Boolean))) if (hot.has(dir)) due(dir, TTL)
  // The repositories that are only in the list: a few per round, so within ten seconds they
  // are all done and then it stays quiet for a minute.
  let budget = SLOW_BATCH
  for (const dir of cold) {
    if (budget <= 0) break
    if (due(dir, SLOW_TTL)) budget--
  }
}

/** Reads again if it is time. Returns whether it really started something, to count the budget. */
function due(dir, ttl) {
  const e = cache.get(dir)
  if (e?.running || (e && Date.now() - e.at < ttl)) return false
  schedule(dir)
  return true
}

/** What is known about this directory right now, or null if nothing is known yet. */
export function stateOf(dir) {
  return (dir && cache.get(dir)?.value) || null
}

/** Where HEAD is at this moment. Needed once, when a session starts. */
export async function head(dir) {
  if (!available()) return null
  return run(gitPath(), ['--no-optional-locks', '-C', dir, 'rev-parse', 'HEAD'], OPTS)
    .then((out) => out.trim() || null)
    .catch(() => null)
}

// ── The history ───────────────────────────────────────────────────────────────
// Everything above answers "is what is in here safe right now". What follows answers a
// different question — "what did I do, and did it get out" — and it is the only part that
// reads the commits themselves instead of counting them.
//
// Still no fetch. `--not --remotes` compares against the remote references this machine
// already holds, and those are written by the push itself: for "did it leave here" that is
// exact, and it costs nothing.

const LOG_OPTS = { timeout: 15000, maxBuffer: 1 << 24 } // a month of a busy repository
const MAX_LOG = 400 // past that nobody reads the list, and the count already tells the story
const MAX_DIRTY = 60

// Two separators git will never find inside a commit message, so a subject with a quote in it
// or a body with a tab still comes out in one piece.
const FIELD = '\x1f'
const RECORD = '\x1e'
const FORMAT = `%H${FIELD}%aI${FIELD}%s${FIELD}%b${RECORD}`

/**
 * The commits out of `log --format=…`, newest first, in the order git gave them.
 * An empty body is not a failure: most commits here are a single line and nothing else.
 */
export function parseLog(out) {
  const commits = []
  for (const record of String(out ?? '').split(RECORD)) {
    const r = record.replace(/^\s+/, '')
    if (!r) continue
    const [sha, at, subject, body] = r.split(FIELD)
    if (!sha || !subject) continue
    commits.push({ sha, at, subject, body: stripTrailers(body) })
  }
  return commits
}

// The lines at the foot of a commit that are addressed to git and to nobody else. On a machine
// where the commits are written with help there is one of these on almost every commit, and
// left in they are the bulk of what gets read: a signature repeated four hundred times says
// nothing about what anybody did.
const TRAILER = /^(co-authored-by|signed-off-by|claude-session|reviewed-by|acked-by|change-id):\s/i
const GENERATED = /^(🤖\s*)?generated with \[/i

/** The part of a commit message a person wrote for another person. */
export function stripTrailers(body) {
  const kept = []
  for (const line of String(body ?? '').split('\n')) {
    const l = line.trim()
    if (TRAILER.test(l) || GENERATED.test(l)) continue
    // The bare session link that follows the signature, on a line of its own.
    if (/^https:\/\/claude\.ai\/code\/session_\S+$/.test(l)) continue
    kept.push(line)
  }
  return kept.join('\n').trim()
}

/**
 * The email git commits with in this directory, wanted for one thing only: as the argument of
 * `--author`, so that a repository shared with other people still tells you about YOUR day.
 *
 * It must never travel further than that argument — not into an answer, not onto disk. It is a
 * personal detail that is not k0's to keep, and `test/clean.test.mjs` is in the build to catch
 * exactly that kind of leak.
 */
const authors = new Map()
export async function authorEmail(dir) {
  if (authors.has(dir)) return authors.get(dir)
  const email = await run(gitPath(), ['-C', dir, 'config', 'user.email'], OPTS)
    .then((out) => out.trim())
    .catch(() => '')
  authors.set(dir, email)
  return email
}

/**
 * What you committed inside a window, and whether each one is out.
 *
 * `--branches` rather than `HEAD`, for a reason this repository runs into every day: a
 * worktree is a branch of the same repository, so work done in one is invisible from HEAD
 * alone. `--no-merges` is the other half of it — closing a worktree leaves a merge commit
 * that repeats what its own commits already said, and counting both shows every piece of work
 * twice.
 */
export async function history(dir, { from, to }) {
  if (!available()) return null
  if (!fs.existsSync(path.join(dir, '.git'))) return null

  const email = await authorEmail(dir)
  const args = [
    '--no-optional-locks',
    '-C',
    dir,
    'log',
    '--branches',
    '--no-merges',
    `--max-count=${MAX_LOG}`,
    `--since=${new Date(from).toISOString()}`,
    `--until=${new Date(to).toISOString()}`,
    `--format=${FORMAT}`,
  ]
  if (email) args.push(`--author=${email}`)

  const [log, list, remote] = await Promise.all([
    run(gitPath(), args, LOG_OPTS).catch(() => ''), // a repository without a single commit
    run(
      gitPath(),
      ['--no-optional-locks', '-C', dir, 'rev-list', `--max-count=${MAX_UNPUSHED}`, '--branches', '--not', '--remotes'],
      OPTS
    )
      .then((out) => out.split('\n').filter(Boolean))
      .catch(() => []),
    hasRemote(dir),
  ])

  // With no remote there is nowhere for anything to have gone, so nothing here is "waiting to
  // be pushed": it is simply here. Saying otherwise would turn every local experiment into a
  // list of things you had forgotten to do.
  const unpushed = new Set(remote ? list : [])
  const commits = parseLog(log).map((c) => ({ ...c, online: remote ? !unpushed.has(c.sha) : null }))
  // The total counts the ones from before the window too: a commit made on Tuesday and still
  // sitting here on Friday is exactly the kind of thing you opened this page to be told.
  return { commits, remote, unpushedTotal: remote ? unpushed.size : 0 }
}

/** The files left hanging in the working tree, by path, relative to the repository. */
export async function dirtyFiles(dir) {
  if (!available()) return []
  if (!fs.existsSync(path.join(dir, '.git'))) return []
  return run(gitPath(), ['--no-optional-locks', '-C', dir, 'status', '--porcelain=v2', '-z'], OPTS)
    .then((out) => parseChanged(out).slice(0, MAX_DIRTY))
    .catch(() => [])
}

/**
 * When the repository last moved, in milliseconds: its newest commit, or a file edited since and
 * not committed. `.k0/` is left out of both — k0 rewrites it on every verdict, and counting it
 * would make every counter-check out of date the moment it was recorded. 0 when there is no git.
 */
export async function lastChange(dir) {
  if (!available()) return 0
  const committed = await run(gitPath(), [
    '--no-optional-locks', '-C', dir, 'log', '-1', '--format=%ct', '--', '.', ':(exclude).k0',
  ], OPTS).then((out) => Number(out.trim()) * 1000 || 0).catch(() => 0)
  let newest = committed
  for (const f of await dirtyFiles(dir)) {
    if (f === '.k0' || f.startsWith('.k0/')) continue
    const full = path.join(dir, f)
    try {
      newest = Math.max(newest, fs.statSync(full).mtimeMs)
    } catch {
      // A deleted file has no time of its own: its folder's moved when it went.
      try {
        newest = Math.max(newest, fs.statSync(path.dirname(full)).mtimeMs)
      } catch {}
    }
  }
  return newest
}

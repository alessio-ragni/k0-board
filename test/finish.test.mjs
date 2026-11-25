import { check, section, after } from './harness.mjs'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

// `db.js` opens the database the moment it is imported, and `backlog.js` imports it. `K0_DB` and
// `HOME` first, the imports after — with a plain `import` at the top it would already be too late.
const FAKE_HOME = fs.mkdtempSync(path.join(os.tmpdir(), 'k0-home-'))
process.env.HOME = FAKE_HOME
process.env.USERPROFILE = FAKE_HOME
process.env.K0_DB = path.join(os.tmpdir(), `k0-finish-test-${process.pid}.db`)

const db = await import('../server/db.js')
const git = await import('../server/git.js')
const backlog = await import('../server/backlog.js')
const { GRACE, whenToFinish, finishDue, checkState, sessionOfPid } = await import('../server/finish.js')

// Closing a story from a skill. The one thing that must never happen is the session that asked
// having its own window shut halfway through its last answer — which is what Done does — so the
// rules below are mostly about waiting: until it has finished, and not a moment before.

const REPO = '/tmp/k0-finish-test'
const NOW = 1_700_000_000_000

// ── Now, or when the session has finished ────────────────────────────────────
section('Now, or when the session has finished')
{
  const story = { session_id: 's1', session_alive: 1 }
  check('asked from inside its own live session, it waits', whenToFinish(story, { asker: 's1' }), 'idle')
  check('asked from another session, it is the button', whenToFinish(story, { asker: 's2' }), 'now')
  check('asked by nobody in particular, it is the button', whenToFinish(story, {}), 'now')
  check('a session that has gone cannot be waited for', whenToFinish({ ...story, session_alive: 0 }, { asker: 's1' }), 'now')
  check('saying now is now, even from inside', whenToFinish(story, { asker: 's1', when: 'now' }), 'now')
  check('saying idle is idle, from anywhere', whenToFinish(story, { when: 'idle' }), 'idle')
  check('a word that is neither is ignored', whenToFinish(story, { asker: 's1', when: 'soon' }), 'idle')
}

// ── Which waiting stories close this round ───────────────────────────────────
section('Which waiting stories close this round')
{
  /** The story that must close: asked long enough ago, idle on the board and in the session file. */
  const story = (over = {}) => ({
    id: 1,
    session_id: 's1',
    status: 'IDLE',
    completed_at: null,
    close_asked_at: NOW - GRACE - 1,
    ...over,
  })
  const live = (status = 'idle') => new Map([['s1', { pid: 100, status }]])
  const due = (s, l = live()) => finishDue({ stories: [s], live: l, now: NOW }).length

  check('finished, asked a while ago: it closes', due(story()), 1)
  check('nobody asked: it does not', due(story({ close_asked_at: null })), 0)
  check('already done: nothing to close', due(story({ completed_at: NOW - 1 })), 0)
  // The session asked in the middle of a tool call; a session file read a moment before that call
  // began still says idle, and closing then would take the answer still to come with it.
  check('asked a moment ago: it waits out the grace', due(story({ close_asked_at: NOW - 1000 })), 0)
  check('still working: it waits', due(story({ status: 'WORKING' }), live('busy')), 0)
  check('a question on screen is not finished', due(story({ status: 'ASK' }), live('waiting')), 0)
  check('a command still running behind the turn is not finished', due(story({ status: 'WORKING' }), live('shell')), 0)
  check('the board says idle but the file does not yet: it waits', due(story(), live('busy')), 0)
  check('the session is gone altogether: it closes', due(story(), new Map()), 1)
}

// ── Verified, or never looked at ─────────────────────────────────────────────
section('Verified, or never looked at')
{
  check('no decisions: nothing to verify', checkState({ decisions: 0, checks: 0, changedAt: 9 }), 'fresh')
  check('decisions and no checks', checkState({ decisions: 3, checks: 0 }), 'missing')
  check('a run and nothing since', checkState({ decisions: 3, checks: 3, checkedAt: 5, changedAt: 4 }), 'fresh')
  check('something changed since', checkState({ decisions: 3, checks: 3, checkedAt: 5, changedAt: 6 }), 'stale')

  const story = db.createStory({ project_path: REPO, title: 'The export' })
  check('a story with no decisions counts as verified', backlog.verification(story.id), 'fresh')
  const d = db.addDecision(story.id, { text: 'The export finishes without asking anything.' })
  check('one decision and no run: not verified', backlog.verification(story.id), 'missing')
  db.recordRunChecks(story.id, 1, [{ decision_id: d.id, verdict: 'kept', evidence: 'server/pdf.js:1' }])
  check('after a run: verified', backlog.verification(story.id), 'fresh')
  check('code touched after the run: out of date', backlog.verification(story.id, Date.now() + 1000), 'stale')
}

// ── When the repository last moved ───────────────────────────────────────────
section('When the repository last moved')
{
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'k0-last-'))
  const run = (...args) => execFileSync('git', ['-C', dir, '-c', 'user.name=t', '-c', 'user.email=t@example.com', ...args], {
    env: { ...process.env, GIT_COMMITTER_DATE: '2026-01-01T00:00:00Z', GIT_AUTHOR_DATE: '2026-01-01T00:00:00Z' },
  })
  const COMMIT = Date.parse('2026-01-01T00:00:00Z')
  check('no repository at all', await git.lastChange(dir), 0)
  run('init', '-q')
  fs.writeFileSync(path.join(dir, 'a.txt'), 'one')
  run('add', '-A')
  run('commit', '-q', '-m', 'one')
  check('its newest commit', await git.lastChange(dir), COMMIT)
  fs.mkdirSync(path.join(dir, '.k0'))
  fs.writeFileSync(path.join(dir, '.k0', 'x.md'), 'x')
  check('what k0 writes does not count', await git.lastChange(dir), COMMIT)
  fs.writeFileSync(path.join(dir, 'a.txt'), 'two')
  check('an uncommitted edit does', (await git.lastChange(dir)) > COMMIT, true)
  run('checkout', '-q', 'a.txt')
  fs.rmSync(path.join(dir, 'a.txt'))
  check('and so does a deleted file', (await git.lastChange(dir)) > COMMIT, true)
  fs.rmSync(dir, { recursive: true, force: true })
}

// ── The session a shell is running inside ────────────────────────────────────
section('The session a shell is running inside')
{
  // claude (100) → its shell (200) → the skill's curl or node (300). Another session on 900.
  const procs = new Map([
    [300, { ppid: 200 }],
    [200, { ppid: 100 }],
    [100, { ppid: 1 }],
    [901, { ppid: 900 }],
    [900, { ppid: 1 }],
    [400, { ppid: 1 }],
  ])
  const live = new Map([
    ['session-a', { pid: 100 }],
    ['session-b', { pid: 900 }],
  ])
  check('a grandchild finds its session', sessionOfPid({ pid: 300, procs, live }), 'session-a')
  check('the session process itself is its own session', sessionOfPid({ pid: 100, procs, live }), 'session-a')
  check('another tree finds its own', sessionOfPid({ pid: 901, procs, live }), 'session-b')
  check('a process outside any session finds none', sessionOfPid({ pid: 400, procs, live }), null)
  check('an unknown number finds none', sessionOfPid({ pid: 12345, procs, live }), null)
  const loop = new Map([
    [7, { ppid: 8 }],
    [8, { ppid: 7 }],
  ])
  check('a table that loops does not hang', sessionOfPid({ pid: 7, procs: loop, live }), null)
}

// ── The ask, written on the session ──────────────────────────────────────────
section('The ask, written on the session')
{
  const story = db.createStory({ project_path: REPO, title: 'Close me later' })
  db.attachSession(story.id, 'ask-1111')
  check('nothing asked to begin with', db.getStory(story.id).close_asked_at, null)
  const asked = db.askClose(story.id, '/k0-done')
  check('the ask is written', typeof asked.close_asked_at, 'number')
  check('with who asked', asked.close_asked_by, '/k0-done')
  check('and the backlog says so on the session', backlog.publicStory(asked).session.close_asked_by, '/k0-done')
  check('the story stays where it was', asked.completed_at, null)
  const withdrawn = db.cancelClose(story.id)
  check('withdrawn, the ask is gone', withdrawn.close_asked_at, null)
  check('and so is who asked', withdrawn.close_asked_by, null)
  const bare = db.createStory({ project_path: REPO, title: 'No session' })
  check('a story with no session has nothing to write it on', db.askClose(bare.id, 'x').close_asked_at ?? null, null)
}

after(() => {
  db.close()
  for (const suffix of ['', '-wal', '-shm']) fs.rmSync(process.env.K0_DB + suffix, { force: true })
  fs.rmSync(FAKE_HOME, { recursive: true, force: true })
})

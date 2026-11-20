import { check, section } from './harness.mjs'
import { closable } from '../web/knife.js'

// ── The knife ────────────────────────────────────────────────────────────────
// One repository with a terminal open in every state there is, and the question asked twice: what
// does a plain click close, and what does the click with ⌘ held close. The number on the button and
// the windows that actually go are both this function, so this is the whole rule.

const REPO = '/repo/site'
let n = 0
const story = (status, over = {}) => ({
  id: ++n,
  key: `K${n}`,
  project_path: REPO,
  status,
  session_id: `s${n}`,
  session_alive: true,
  ...over,
})
const keys = (list) => list.map((s) => s.status).join(' ')

const stories = [
  story('IDLE'),
  story('ASK'),
  story('PLANNED'),
  story('WORKING'),
  story('PLANNING'),
  story('IDLE', { keep_alive: 1 }),
  story('IDLE', { session_alive: false }),
  story('IDLE', { completed_at: 1 }),
  story('IDLE', { session_id: null }),
  story('BACKLOG', { session_id: null, session_alive: false }),
  story('IDLE', { project_path: '/repo/other' }),
]

section('A plain click')
{
  const got = closable(stories, REPO)
  check('takes only the terminals at your turn', keys(got), 'IDLE')
  check('and only the one that is really open, unmarked and unfinished', got[0].id, 1)
}

section('With ⌘ held')
{
  const got = closable(stories, REPO, { all: true })
  check('takes the questions and the plans waiting as well', keys(got), 'IDLE ASK PLANNED')
  check('never anything working or planning', got.some((s) => s.status === 'WORKING' || s.status === 'PLANNING'), false)
  check('never what you marked always active', got.some((s) => s.keep_alive), false)
}

section('Only this repository')
{
  check('another column is not touched', closable(stories, '/repo/other').length, 1)
  check('a repository with nothing open has nothing to close', closable(stories, '/repo/none', { all: true }).length, 0)
  check('an empty board neither', closable([], REPO).length, 0)
}

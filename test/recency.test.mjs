import { check, section } from './harness.mjs'
import { lastTouched, busy, cutoff, split, DAY } from '../web/recency.js'

// ── Which repositories are still warm ────────────────────────────────────────
// The story these all tell is one working week. A dozen repositories are open, three of them are
// today's, and the board has to show those three without being asked. The interesting cases are
// the ones where "recent" is not the same thing as "recent according to the clock".
//
// Every timestamp below is absolute and made up. Nothing in here reads the real clock — that is
// the point of the module: what folds a column away is your own last piece of work, not the time
// of day, so the same input has to give the same answer whenever the test happens to run.

const H = 3600e3
const FRI = 1_000_000_000_000 // Friday, late afternoon, as far as these tests are concerned
const MON = FRI + 3 * DAY // three days later: nothing happened over the weekend

// Every story here has its terminal open, unless a test says otherwise: what holds a column is a
// session going on, and the cases below are about which statuses count.
const story = (path, at, status = 'COMPLETED', alive = true) => ({
  project_path: path,
  updated_at: at,
  status,
  session_id: alive ? `s-${path}-${at}` : null,
  session_alive: alive,
})
const list = (a) => a.join(' ')

// ── An ordinary day ──────────────────────────────────────────────────────────
section('An ordinary day')
{
  const stories = [story('/repo/board', FRI), story('/repo/api', FRI - 2 * H), story('/repo/site', FRI - 30 * H)]
  const paths = ['/repo/api', '/repo/board', '/repo/site']
  const { open, old } = split({ paths, stories })
  check('the ones you have been on today stay', list(open), '/repo/api /repo/board')
  check('the one from the day before yesterday folds', list(old), '/repo/site')
  check('the order they came in is kept', list(split({ paths, stories }).open), '/repo/api /repo/board')
}

// ── Monday morning ───────────────────────────────────────────────────────────
// The case the whole design turns on. Measured from the clock, every column would be older than
// a day and the entire board would fold on the one morning you most need to see where you left
// off. Measured from your last piece of work, Monday shows you Friday.
section('Monday morning')
{
  const stories = [story('/repo/board', FRI), story('/repo/api', FRI - H), story('/repo/site', FRI - 9 * H)]
  const { open, old } = split({ paths: ['/repo/api', '/repo/board', '/repo/site'], stories })
  check('friday is still on the board on monday', list(open), '/repo/api /repo/board /repo/site')
  check('and nothing has folded', old.length, 0)
  check('the cutoff is a day back from the work, not from now', cutoff(lastTouched(stories)), FRI - DAY)
  check('which is well before monday', cutoff(lastTouched(stories)) < MON, true)
}

// ── A session alive in there ─────────────────────────────────────────────────
section('A session alive in there')
{
  const stale = FRI - 30 * H
  const PAIR = ['/repo/board', '/repo/site']
  check(
    'a question waiting in an old column keeps it open',
    list(split({ paths: PAIR, stories: [story('/repo/board', FRI), story('/repo/site', stale, 'ASK')] }).old),
    ''
  )
  check(
    'so does a plan waiting for approval',
    list(split({ paths: ['/repo/site'], stories: [story('/repo/site', stale, 'PLANNED')] }).open),
    '/repo/site'
  )
  // You asked for it out of sight, and out of sight it stays: in `Old`, where the board draws it red.
  const putAway = split({
    paths: ['/repo/site'],
    stories: [story('/repo/site', stale, 'WORKING')],
    folded: new Set(['/repo/site']),
  })
  check('but a column you put away by hand stays away, session or not', list(putAway.old), '/repo/site')
  check('and split still says it is alive, so Old can say so', putAway.alive.has('/repo/site'), true)
  // The column in the screenshot that started this: a story still red, its terminal long closed.
  check(
    'a question whose terminal is closed does not hold its column',
    list(split({ paths: PAIR, stories: [story('/repo/board', FRI), story('/repo/site', stale, 'ASK', false)] }).old),
    '/repo/site'
  )
  check(
    'and a column you put away with nothing open in it stays away, whatever its statuses say',
    list(
      split({
        paths: ['/repo/site'],
        stories: [story('/repo/site', FRI, 'ASK', false), story('/repo/site', FRI, 'PLANNED', false)],
        folded: new Set(['/repo/site']),
      }).old
    ),
    '/repo/site'
  )
  check(
    'a finished story is not a session going on, even with a stale flag',
    busy([{ ...story('/x', FRI, 'WORKING'), completed_at: FRI }]).size,
    0
  )
  check(
    'a column with nothing but backlog in it is not alive',
    list(split({ paths: PAIR, stories: [story('/repo/board', FRI), story('/repo/site', stale, 'BACKLOG')] }).old),
    '/repo/site'
  )
  // The one debatable line, and the reason the feature works at all: `IDLE` is the resting state
  // of every terminal left open, so letting it hold a column would mean nothing ever folds.
  check(
    'a terminal left open weeks ago does not hold its column',
    list(split({ paths: PAIR, stories: [story('/repo/board', FRI), story('/repo/site', stale, 'IDLE')] }).old),
    '/repo/site'
  )
  check(
    'but your turn from an hour ago is on the board like anything else',
    list(split({ paths: PAIR, stories: [story('/repo/board', FRI), story('/repo/site', FRI - H, 'IDLE')] }).old),
    ''
  )
}

// ── Put away by hand ─────────────────────────────────────────────────────────
section('Put away by hand')
{
  const stories = [story('/repo/board', FRI), story('/repo/api', FRI - H)]
  const paths = ['/repo/api', '/repo/board']
  const { open, old } = split({ paths, stories, folded: new Set(['/repo/api']) })
  check('it folds although you were on it an hour ago', list(old), '/repo/api')
  check('and the others are untouched', list(open), '/repo/board')
}

// ── Fetched back for this visit ──────────────────────────────────────────────
section('Fetched back for this visit')
{
  const stories = [story('/repo/board', FRI), story('/repo/site', FRI - 30 * H)]
  const paths = ['/repo/board', '/repo/site']
  check('an old column held open stays open', list(split({ paths, stories, held: new Set(['/repo/site']) }).old), '')
  check(
    'holding it beats having put it away',
    list(split({ paths, stories, folded: new Set(['/repo/site']), held: new Set(['/repo/site']) }).open),
    '/repo/board /repo/site'
  )
}

// ── Boards with nothing much on them ─────────────────────────────────────────
section('Boards with nothing much on them')
{
  const { open, old } = split({ paths: [], stories: [] })
  check('an empty board opens nothing', open.length, 0)
  check('and folds nothing', old.length, 0)
  const only = (at) => list(split({ paths: ['/repo/board'], stories: [story('/repo/board', at)] }).open)
  check('a board of one repository always shows it', only(FRI), '/repo/board')
  check('a story with no timestamp at all does not fold the board', only(null), '/repo/board')
  check('with nothing touched there is no line to draw', cutoff(new Map()), 0)
}

// ── The pieces on their own ──────────────────────────────────────────────────
section('The pieces on their own')
{
  const stories = [story('/repo/board', FRI - 5 * H), story('/repo/board', FRI), story('/repo/api', FRI - H, 'WORKING')]
  const touched = lastTouched(stories)
  check('a repository is as fresh as its freshest story', touched.get('/repo/board'), FRI)
  check('one story is enough for the others', touched.get('/repo/api'), FRI - H)
  check('work under way counts', busy(stories).has('/repo/api'), true)
  check('finished work does not', busy(stories).has('/repo/board'), false)
  check('nor does a terminal sitting at your turn', busy([story('/x', FRI, 'IDLE')]).size, 0)
  const { alive } = split({ paths: ['/repo/api'], stories })
  check('and split says who is alive as well', list([...alive]), '/repo/api')
}

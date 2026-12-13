#!/usr/bin/env node
// The conductor's eyes. `/k0-ultracode` runs this under Claude Code's Monitor, and every line it
// prints arrives in the conductor's conversation as an event — so it prints a line only when
// something the conductor has to act on has changed, and stays silent while the sessions work.
// Silence is the point: a conductor that read every status of every window would fill its own
// context with "still working" and run out before the epic did.
//
//   node watch.mjs <conductor story id> [seconds between looks, default 3]
//
// It asks k0 one question per round — the chain of arrows around the conductor's post-it — and
// compares it with the last answer. No dependencies, nothing written anywhere.

const [idArg, everyArg] = process.argv.slice(2)
const id = Number(idArg)
if (!Number.isInteger(id) || id <= 0) {
  console.log('watch: give the id of the conductor story (a number, not its key)')
  process.exit(2)
}
const every = Math.max(1, Number(everyArg) || 3) * 1000
const base = `http://127.0.0.1:${process.env.K0_PORT || 4319}`

// The statuses a person or the conductor has to answer. WORKING and PLANNING are not news.
const NEEDS = new Set(['ASK', 'PLANNED', 'IDLE'])
// The conductor writes its own protocol into each story's Log, and so do the sessions it drives;
// every other Log line is the session talking to itself and stays out of here.
const OURS = /^\[ultracode\]/

const seen = new Map()
let unreachable = false

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

async function look() {
  const res = await fetch(`${base}/api/backlog/story/${id}/linked`)
  if (!res.ok) throw new Error(`k0 answered ${res.status}`)
  const data = await res.json()
  const me = data.story?.key
  const driven = new Set((data.edges ?? []).filter((e) => e.from === me).map((e) => e.to))
  return (data.stories ?? []).filter((s) => driven.has(s.key))
}

function report(s) {
  const was = seen.get(s.key)
  const now = { state: s.state, status: s.status, alive: s.session_alive, log: s.last_log ?? '' }
  seen.set(s.key, now)
  const where = s.repo_name && s.repo_name !== 'k0' ? ` (${s.repo_name})` : ''
  const name = `${s.key}${where}`
  if (!was) {
    // The first look is the roll call: where every story stands when the watch begins, which is
    // also what a conductor picked up cold needs to hear before anything else.
    const session = s.session_alive ? `session ${s.status ?? 'open'}` : 'no session'
    return [`${name} ${s.state} · ${session}`]
  }
  const lines = []
  if (was.state !== now.state) lines.push(`${name} moved ${was.state} → ${now.state}`)
  if (was.alive && !now.alive) lines.push(`${name} session ended`)
  else if (!was.alive && now.alive) lines.push(`${name} session started`)
  else if (now.alive && was.status !== now.status && NEEDS.has(now.status)) lines.push(`${name} ${now.status}`)
  if (was.log !== now.log && OURS.test(now.log)) lines.push(`${name} ${now.log.slice(0, 300)}`)
  return lines
}

for (;;) {
  try {
    const stories = await look()
    if (unreachable) console.log('watch: k0 answers again')
    unreachable = false
    const lines = stories.flatMap(report)
    if (lines.length) console.log(lines.join('\n'))
    // Every driven story is past the point where a session works on it: the run is over, and so
    // is the watch. A post-it with no arrows yet is not over — it has not begun. A story put aside
    // mid-run (Postponed, Discarded) is not waiting for a session either.
    const over = ['Review', 'Done', 'Postponed', 'Discarded']
    if (stories.length && stories.every((s) => over.includes(s.state))) {
      console.log('watch: every driven story is in Review or Done, or put aside')
      process.exit(0)
    }
  } catch (err) {
    if (!unreachable) console.log(`watch: k0 does not answer (${err.message}) — is k0-board running?`)
    unreachable = true
  }
  await sleep(every)
}

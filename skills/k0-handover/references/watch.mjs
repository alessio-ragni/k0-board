#!/usr/bin/env node
// A session's ear on its own story. `/k0-handover` runs it in the background on both sides of a
// handover: it stays silent until the other side writes a line in THIS story's Log, prints the
// new lines, and exits, which is what wakes the session.
//
//   node watch.mjs <my story id> [since, in ms: only lines after it; default now] [seconds, default 3]
//
// Only lines the other side wrote count: `[handover] from K42 · …`. It reads k0 and writes nothing.

const [idArg, sinceArg, everyArg] = process.argv.slice(2)
const id = Number(idArg)
if (!Number.isInteger(id) || id <= 0) {
  console.log('watch: give the id of your own story (a number, not its key)')
  process.exit(2)
}
const since = Number(sinceArg) || Date.now()
const every = Math.max(1, Number(everyArg) || 3) * 1000
const base = `http://127.0.0.1:${process.env.K0_PORT || 4319}`
const THEIRS = /^\[handover\] from K\d+ · /

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

for (;;) {
  try {
    const res = await fetch(`${base}/api/backlog/story/${id}`)
    if (res.status === 404) {
      console.log('watch: this story is no longer on the board')
      process.exit(1)
    }
    if (res.ok) {
      const { log = [] } = await res.json()
      const news = log.filter((l) => l.at > since && THEIRS.test(l.text))
      if (news.length) {
        for (const l of news) console.log(l.text)
        console.log(`next: ${Math.max(...news.map((l) => l.at))}`)
        process.exit(0)
      }
    }
  } catch {
    // k0 is being restarted or updated: it comes back, and the Log with it.
  }
  await sleep(every)
}

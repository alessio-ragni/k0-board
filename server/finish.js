/**
 * Closing a story from somewhere other than its post-it — `k0-board done`, `/k0-done`, a skill
 * of somebody's own project that ends its round by calling one of them.
 *
 * The post-it's Done is immediate and shuts the terminal before it marks the story. Asked for
 * from inside the story's own session that would be the session killing itself halfway through
 * its last answer, so that ask is written down instead and the story stays where it is until the
 * session has finished; then it closes the way the button would have closed it. Closed from
 * anywhere else, it is the button.
 *
 * Only the deciding lives here, like `idle.js`: nothing in this file closes, writes or reads a
 * disk, which is what lets every rule below be proved without a terminal to prove it on.
 */

/**
 * How long an ask stands before the loop may act on it. The session that asked is in the middle
 * of a tool call when it does, and a round that read the session file a moment before that call
 * began would find it idle — and close the window on the answer still to come. A few seconds is
 * enough for the file to say busy.
 */
export const GRACE = 5000

/**
 * Now, or when the session has finished. `asker` is the Claude Code session id of whoever asked,
 * when it is known; `when` is what they said they wanted, and wins when it is one of the two.
 */
export function whenToFinish(story, { when, asker } = {}) {
  if (when === 'now' || when === 'idle') return when
  return asker && story.session_id === asker && story.session_alive ? 'idle' : 'now'
}

/**
 * The stories whose session has finished the turn it asked for the close in.
 *
 * Finished is `IDLE` on the board and `idle` in the session file — the ball in your court — or the
 * process gone altogether. A question or a plan on screen is not finished: the session is waiting
 * for you, and closing its window would throw away what it is showing.
 */
export function finishDue({ stories, live, now = Date.now() }) {
  return stories.filter((story) => {
    if (!story.close_asked_at || story.completed_at) return false
    if (now - story.close_asked_at < GRACE) return false
    const session = story.session_id ? live.get(story.session_id) : null
    if (!session) return true
    return story.status === 'IDLE' && session.status === 'idle'
  })
}

/**
 * Where the counter-check stands: `fresh`, `stale` — something changed after the last one — or
 * `missing`. Not a condition for closing: it is what `/k0-done` reads to know whether to run it
 * first, and what is said in one line when somebody closes anyway. A story with no decisions has
 * nothing to check, and is always fresh.
 *
 * `checkedAt` is when the last run was recorded, `changedAt` when a decision, a commit or a file
 * left uncommitted last moved; both in milliseconds.
 */
export function checkState({ decisions, checks, checkedAt = 0, changedAt = 0 }) {
  if (decisions === 0) return 'fresh'
  if (checks === 0) return 'missing'
  return changedAt > checkedAt ? 'stale' : 'fresh'
}

/**
 * The Claude Code session a process is running inside, found by walking up its parents until one
 * of them is a session's own process. This is how a skill in any repository closes "this story"
 * without knowing anything about it: it sends the number of its own shell, and the shell is a
 * child of the session that ran it.
 *
 * `procs` is the process table as the platform adapter reads it (pid → { ppid }); `live` is
 * Claude Code's session files as the watcher reads them (session id → { pid }). Bounded, because
 * a table read while processes come and go can hold a loop.
 */
export function sessionOfPid({ pid, procs, live }) {
  const byPid = new Map()
  for (const [sessionId, s] of live) if (s?.pid) byPid.set(Number(s.pid), sessionId)
  let p = Number(pid)
  for (let hop = 0; hop < 40 && p > 1; hop++) {
    if (byPid.has(p)) return byPid.get(p)
    p = Number(procs.get(p)?.ppid)
  }
  return null
}

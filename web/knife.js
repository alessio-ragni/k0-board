// ── The knife: which terminals of one repository can go in one click ─────────
// The button beside a column's `+` closes the terminals sitting still in that repository, the same
// gesture as `Close` on each of their post-its: the session stops, the window shuts, the story stays
// where it is and Resume picks the conversation up. The board counts with this and the server
// decides with it, so the number on the button and what actually closes cannot drift apart. It is
// here, in a file with no DOM in it, for that reason and the one docs/testing.md gives.

/** Somebody mid-thought: never closed from here, whichever click it was. */
const WORKING = new Set(['WORKING', 'PLANNING'])

/**
 * The stories of `project` whose terminal the knife would close.
 *
 * A plain click takes only the yellow ones — `IDLE`, your turn — because those are the ones that
 * lose nothing: a question or a finished plan is drawn by the terminal and is not in the transcript
 * yet. `all` (the click with ⌘ held) takes those as well, everything that is not working.
 *
 * Whatever you marked always active is left alone either way. It sits at the prompt between one
 * wake-up and the next and looks forgotten, but you told k0 it is not.
 */
export function closable(stories, project, { all = false } = {}) {
  return stories.filter(
    (s) =>
      s.project_path === project &&
      s.session_id &&
      s.session_alive &&
      !s.completed_at &&
      !s.keep_alive &&
      !WORKING.has(s.status) &&
      (all || s.status === 'IDLE')
  )
}

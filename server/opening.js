/**
 * What a story's session is opened with.
 *
 * With a dozen windows open, a session that begins with `/k0-plan K42` says nothing about what it
 * is for. So the first message carries the story's own sentence — visible even where Claude Code
 * shows only the last answer of a turn — and asks for the rest: why, and who wanted it.
 *
 * Pure text in, text out: the story's stored prompt is never rewritten by any of this.
 */

const TLDR = /^\s*tl;?dr\s*:\s*/i

const firstLine = (text) => String(text ?? '').split('\n').map((l) => l.trim()).find(Boolean) ?? ''

/** The one sentence a story goes by: its `TLDR:` line, or the prompt's first line, or the title. */
export function storySentence(story) {
  const top = firstLine(story?.body)
  if (TLDR.test(top)) {
    const said = top.replace(TLDR, '').trim()
    if (said) return said
  }
  const asked = firstLine(String(story?.prompt ?? '').split('\n').filter((l) => !l.trim().startsWith('/')).join('\n'))
  return asked.replace(TLDR, '') || String(story?.title ?? '').trim()
}

/** Enough of a body to hold its reason and its author, and not a page pasted into a terminal. */
const CONTEXT_MAX = 1500

/**
 * The rest of the body: where the why and the who are written. It goes in with the sentence because
 * a session that has only the sentence can answer neither, and can only guess or say it was not told.
 */
function context(story) {
  const lines = String(story?.body ?? '').split('\n')
  const at = lines.findIndex((l) => l.trim())
  if (at >= 0 && TLDR.test(lines[at])) lines.splice(0, at + 1)
  const text = lines.join('\n').trim()
  if (!text) return ''
  return `From the story:\n${text.length > CONTEXT_MAX ? `${text.slice(0, CONTEXT_MAX).trimEnd()}…` : text}`
}

const keyOf = (story) => {
  const n = Number(story?.key_num)
  return Number.isInteger(n) && n > 0 ? `K${n}` : ''
}

const tldrLine = (story) => `TLDR${keyOf(story) ? ` ${keyOf(story)}` : ''}: ${storySentence(story)}`

const language = (story) => (story?.lang ? `in the story's language (${story.lang})` : 'in my language')

const ask = (story) =>
  `Before anything else tell me, ${language(story)}, in two or three plain lines with no jargon and no file names: ` +
  'what this story is about, why it is needed, and who asked for it if the story says so (never guess). ' +
  'If you then ask me something, put the same lines at the top of the first question.'

/**
 * The first message of a new session. `prompt` is the story's own, or the command a button stands
 * for. A command stays first, because that is the only place Claude Code reads one.
 */
export function startMessage(story, prompt = story?.prompt) {
  const own = String(prompt ?? '').trim()
  if (own.startsWith('/')) {
    const [command, ...rest] = own.split('\n')
    return [command, tldrLine(story), context(story), ask(story), rest.join('\n').trim()].filter(Boolean).join('\n\n')
  }
  // `/k0-story` writes the sentence as the prompt's first line: said once, not twice.
  const lines = own.split('\n')
  const said = lines[0].trim().replace(TLDR, '') === storySentence(story)
  const rest = said ? lines.slice(1).join('\n').trim() : own
  return [tldrLine(story), context(story), ask(story), rest].filter(Boolean).join('\n\n')
}

/** What a reopened session is told: to say where things stand, and then to wait. */
export function resumeMessage(story) {
  return [
    tldrLine(story),
    context(story),
    `This session has just been reopened. Tell me, ${language(story)}, in two or three plain lines: what this ` +
      'story is about, why it is needed, who asked for it if the story says so, and where we had got to. ' +
      'Then stop and wait for me: use no tools and do not continue the work.',
  ].filter(Boolean).join('\n\n')
}

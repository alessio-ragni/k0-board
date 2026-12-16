// The rules of the requests page, with nothing of the page in them: which tab a request is in, in
// what order, what a filter leaves, how long things take, where the links in a text are.

export const TABS = [['open', 'Open'], ['validate', 'To validate'], ['done', 'Done']]
const TAB_OF = { Online: 'validate', Answered: 'validate', Validated: 'done', Closed: 'done' }
export const tabOf = status => TAB_OF[status] || 'open'

// What may be done to a request from where it is. k0 Cloud decides again when it is asked.
const CLOSABLE = ['New', 'Needs info', 'In evaluation', 'Accepted', 'Blocked']
export const canClose = status => CLOSABLE.includes(status)
export const canValidate = status => tabOf(status) === 'validate'
export const canReopen = status => tabOf(status) !== 'open'

export const waitsForYou = r => r.status === 'Needs info'

// Those that wait for an answer first, then the newest.
export function inOrder(requests) {
  return [...requests].sort((a, b) => waitsForYou(b) - waitsForYou(a) || b.requested_at - a.requested_at)
}

// `filter`: { status, type, module, requester, text }, each empty when it does not filter.
export function passes(r, filter) {
  for (const k of ['status', 'type', 'module', 'requester']) {
    if (filter[k] && r[k] !== filter[k]) return false
  }
  const words = (filter.text || '').toLowerCase().split(/\s+/).filter(Boolean)
  if (!words.length) return true
  const all = [r.key, r.title, r.requester, r.type, r.module, r.status, r.last_comment && r.last_comment.text,
    ...(r.links || []).flatMap(l => [l.label, l.url])].filter(Boolean).join('\n').toLowerCase()
  return words.every(w => all.includes(w))
}

// The values a filter can offer: those that some request has, by name.
export function valuesOf(requests, field) {
  return [...new Set(requests.map(r => r[field]).filter(Boolean))].sort((a, b) => a.localeCompare(b))
}

const NINETY_DAYS = 90 * 86400000

export function median(list) {
  if (!list.length) return null
  const s = [...list].sort((a, b) => a - b)
  const half = s.length >> 1
  return s.length % 2 ? s[half] : (s[half - 1] + s[half]) / 2
}

// Over the requests of the last 90 days that the person sees. `null` where nothing was measured: no
// figure is not the same as zero.
export function medians(requests, now) {
  const recent = requests.filter(r => r.requested_at >= now - NINETY_DAYS)
  const of = k => median(recent.map(r => r.times && r.times[k] && r.times[k].after).filter(n => typeof n === 'number'))
  return { first_reply: of('first_reply'), taken_on: of('taken_on'), closed: of('closed') }
}

export function duration(ms) {
  if (ms === null || ms === undefined) return '–'
  const minutes = Math.round(ms / 60000)
  if (minutes < 1) return 'under a minute'
  if (minutes < 60) return minutes + ' min'
  const hours = Math.round(ms / 3600000)
  if (hours < 48) return hours + (hours === 1 ? ' hour' : ' hours')
  return Math.round(ms / 86400000) + ' days'
}

// Who did something, in words for the client: the name when there is one, or which side it was.
// What moves by itself says nothing.
export function whoIs(by, who) {
  if (who) return who
  return { client: 'You or a colleague', ai: 'AI', owner: 'The team', api: 'The team' }[by] || ''
}

// The history of a request, oldest first. A status is a line with how long it stayed there (`lasted`;
// none once the request is over); `note` is a line that moved nothing. What somebody has just asked
// for is there at once, before the computer with the board has read it.
export function history(request, now) {
  const events = [...request.events].sort((a, b) => a.at - b.at)
  const lines = []
  let last = null
  const status = (name, e) => {
    if (last) last.lasted = e.at - last.at
    last = { status: name, at: e.at, who: whoIs(e.by, e.who), by: e.by, lasted: null, going: false }
    lines.push(last)
  }
  for (const e of events) {
    if (e.kind === 'status') status(e.status, e)
    else if (e.kind === 'close_refused') lines.push({ note: (e.who || 'The client') + ' asked to close it, but the work had started', at: e.at })
    else if (e.kind === 'edited') lines.push({ note: whoIs(e.by, e.who) + ' corrected it', at: e.at })
  }
  if (last && last.status !== request.status) {
    const asked = events.filter(e => ['validated', 'reopened', 'closed'].includes(e.kind)).at(-1)
    if (asked) status(request.status, asked)
  }
  if (last && tabOf(last.status) !== 'done') { last.lasted = now - last.at; last.going = true }
  return lines
}

// A name that says what the file is: the type is checked when it goes up, the name is whatever somebody
// wrote. k0_file_name in supabase/migrations does the same as it arrives; this is for the others.
const ENDS = { 'image/png': ['png'], 'image/jpeg': ['jpg', 'jpeg'], 'image/webp': ['webp'], 'image/gif': ['gif'], 'image/heic': ['heic'], 'application/pdf': ['pdf'] }
export function fileName(name, type) {
  const plain = String(name || '').replace(/[\p{C}/\\]/gu, '').trim() || 'file', ends = ENDS[type] || ['bin']
  return ends.includes(plain.split('.').pop().toLowerCase()) && plain.includes('.') ? plain : plain + '.' + ends[0]
}

// A text cut into plain pieces and web addresses: [{ text, url? }]. The punctuation of the sentence
// around an address is not part of it, as in links_in (core/src/tickets.rs).
export function pieces(text) {
  const out = []
  let from = 0
  for (const m of text.matchAll(/\bhttps?:\/\/[^\s<>"'`«»“”]+/gi)) {
    let url = m[0]
    const more = (a, b) => url.split(a).length > url.split(b).length
    while (/[.,;:!?*…]$/.test(url) || (url.endsWith(')') && more(')', '(')) ||
      (url.endsWith(']') && more(']', '[')) || (url.endsWith('}') && more('}', '{'))) url = url.slice(0, -1)
    try { if (!new URL(url).hostname) continue } catch { continue }
    if (m.index > from) out.push({ text: text.slice(from, m.index) })
    out.push({ text: url, url })
    from = m.index + url.length
  }
  if (from < text.length) out.push({ text: text.slice(from) })
  return out
}

export const linksIn = text => [...new Set(pieces(text).filter(p => p.url).map(p => p.url))]

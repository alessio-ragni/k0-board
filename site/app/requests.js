// The requests of a client: the list, one request, and the form for a new one. Three views of one page,
// told apart by the address after the #: `#<project>`, `#<project>/<request>`, `#<project>/new`. So the
// browser's Back works, and a request can be sent to a colleague.
//
// Every door is in docs/client-api.md; the rules that need no page are in requests-model.js.
import { api, DRAFTS, el, fileAt, gate, header, SignedOut, upload } from './cloud.js?v=2'
import * as m from './requests-model.js?v=2'

const REFRESH_MS = 30_000
const ADDRESS = 'k0.cloud.requests' // where the person was going, while they are away signing in
const MAX_FILES = 20
const MAX_BYTES = 10 * 1024 * 1024
const KINDS = { png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', webp: 'image/webp', gif: 'image/gif', heic: 'image/heic', pdf: 'application/pdf' }
const COLORS = { New: 'IDLE', 'Needs info': 'ASK', 'In evaluation': 'PLANNING', Accepted: 'PLANNING', Blocked: 'ASK', 'In progress': 'WORKING',
  'In release': 'WORKING', Online: 'DONE', Answered: 'DONE', Validated: 'DONE', Closed: '' }

const root = document.getElementById('root')
let person = null
let projects = [] // k0_client_spaces
let people = [] // the people of the owner's projects: { space, account, name, email }
let requests = null // of the project in front; null until they have arrived
let whole = null // the request that is open, with everything on it
let form = null // the new request being written, with its own elements
let trouble = null
let doing = null // which question is open on the request: 'reopen' or 'close'
let busy = false
let tab = 'open'
const filter = { status: '', type: '', module: '', requester: '', text: '' }

const rpc = (name, body) => api('/rest/v1/rpc/' + name, { method: 'POST', body })
const day = ms => new Date(ms).toLocaleDateString()
const moment = ms => new Date(ms).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })
const store = {
  get (k) { try { return sessionStorage.getItem(k) } catch { return null } },
  set (k, v) { try { v ? sessionStorage.setItem(k, v) : sessionStorage.removeItem(k) } catch {} }
}

// ── Where we are ─────────────────────────────────────────────────────────────
const UUID = '[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}'
function here() {
  const at = new RegExp('^#(' + UUID + ')(?:/(' + UUID + '|new))?$').exec(location.hash)
  return at ? { space: at[1], request: at[2] || null } : { space: null, request: null }
}
const address = (space, request) => '#' + space + (request ? '/' + request : '')
const project = () => projects.find(p => p.space === here().space) || null

// Runs when the address changes: what belonged to the old one goes, and the new one is read.
let shown = null
async function go() {
  let at = here()
  if (!projects.some(p => p.space === at.space)) {
    const asked = at.space
    history.replaceState(null, '', address(projects[0].space))
    at = here()
    trouble = asked ? 'That address is of a project you are not in.' : null
  } else trouble = null
  if (!shown || shown.space !== at.space) { requests = null; Object.assign(filter, { status: '', type: '', module: '', requester: '', text: '' }); textBox.value = '' }
  shown = at
  whole = null
  doing = null
  render()
  scrollTo(0, 0)
  await Promise.all([loadList(at), at.request && at.request !== 'new' ? loadRequest(at) : null])
}
const still = at => shown === at

async function loadList(at) {
  try {
    const list = await rpc('k0_client_tickets', { space: at.space })
    if (!still(at)) return
    requests = list
    render()
  } catch (e) { if (still(at)) failed(e) }
}

// Reading a request is also what takes its dot away.
async function loadRequest(at) {
  try {
    const r = await rpc('k0_client_seen', { space: at.space, ticket: at.request })
    if (still(at)) keep(r)
  } catch (e) { if (still(at)) failed(e) }
}

// A request as the server has just given it: the open one, and its line in the list.
function keep(r) {
  whole = r
  if (requests) requests = requests.some(x => x.id === r.id) ? requests.map(x => (x.id === r.id ? headOf(r) : x)) : [headOf(r), ...requests]
  render()
}
// Only what the list has, so that the two can be compared (`refresh`).
const headOf = ({ original, attachments, events, ...r }) => ({ ...r, comments: r.comments.length, unread: false })

function failed(e) {
  if (e instanceof SignedOut) return leave()
  trouble = e.message
  render()
}
// Signing in again comes back here; what was being written is kept (`remembered`).
function leave() { store.set(ADDRESS, location.hash); location.reload() }

async function refresh() {
  if (document.visibilityState !== 'visible' || !shown || busy) return
  const at = shown
  try {
    const list = await rpc('k0_client_tickets', { space: at.space })
    if (!still(at) || busy) return
    if (JSON.stringify(list) !== JSON.stringify(requests)) { requests = list; render() }
    const mine = whole && list.find(x => x.id === whole.id)
    if (mine && JSON.stringify(mine) !== JSON.stringify(headOf(whole))) await loadRequest(at)
  } catch (e) {
    // A hiccup behind the person's back is not worth a word; being signed out is.
    if (e instanceof SignedOut) leave()
  }
}

// ── Small pieces ─────────────────────────────────────────────────────────────
const pill = status => el('span', { class: 'pill ' + (COLORS[status] || '') }, status)
// Addresses are opened only when they are http(s): `pieces` finds no others.
const outside = (url, words) => el('a', { href: url, target: '_blank', rel: 'noopener noreferrer' }, words)
const said = text => el('div', { class: 'said' }, m.pieces(text).map(p => (p.url ? outside(p.url, p.text) : p.text)))
const blocks = r => (!r.blocking ? '' : r.blocking_scope === 'everyone' ? 'Blocking everyone' : 'Blocking ' + (r.mine ? 'you' : r.requester || 'one person'))
const http = url => /^https?:\/\//i.test(url)

// A box whose words survive a reload of the page, under a name of their own and of who wrote them:
// another account in the same tab never finds them.
function remembered(name, attrs) {
  const box = el('textarea', attrs), key = DRAFTS + person.id + '.' + name
  box.value = store.get(key) || ''
  box.addEventListener('input', () => store.set(key, box.value))
  box.clear = () => { box.value = ''; store.set(key, '') }
  return box
}
// One box for each request, kept while the page is open: drawing the page again never empties it.
const boxes = new Map()
function boxOf(name, attrs) {
  if (!boxes.has(name)) boxes.set(name, remembered(name, { id: 'box-' + name.replace(/\W/g, '-'), ...attrs }))
  return boxes.get(name)
}

// ── Files ────────────────────────────────────────────────────────────────────
const typeOf = file => (Object.values(KINDS).includes(file.type) ? file.type : KINDS[(file.name.split('.').pop() || '').toLowerCase()])
let pasted = 0
const named = file => (/^image\.\w+$/.test(file.name) ? 'Pasted image ' + ++pasted + '.' + file.name.split('.').pop() : file.name || 'file')

// A file chosen by the person: what it is, and why it cannot go if it cannot.
function chosen(file) {
  const type = typeOf(file)
  const why = !type ? 'Only images (PNG, JPEG, WebP, GIF, HEIC) and PDF.' : file.size > MAX_BYTES ? 'Too big: at most 10 MB.' : !file.size ? 'This file is empty.' : null
  return { id: crypto.randomUUID(), file, name: named(file), type, trouble: why, refused: !!why, state: 'waiting' }
}

async function send(at, f) {
  f.state = 'going'
  f.trouble = null
  try {
    await upload(await rpc('k0_client_upload_path', { space: at.space, ticket: at.request, file: f.id }), f.file, f.type)
    const r = await rpc('k0_client_attach', { space: at.space, ticket: at.request, file: f.id, name: f.name })
    f.state = 'there'
    return r
  } catch (e) {
    f.state = 'failed'
    f.trouble = e instanceof SignedOut ? 'You were signed out. Reload the page, sign in and add it again.' : e.message
    return null
  }
}

// Pasted, dropped or picked: every way in ends in `add`.
function takesFiles(node, add) {
  node.addEventListener('paste', e => {
    const files = [...(e.clipboardData ? e.clipboardData.files : [])]
    if (files.length) { e.preventDefault(); add(files) }
  })
  const over = yes => e => { if (e.dataTransfer && [...e.dataTransfer.types].includes('Files')) { e.preventDefault(); node.classList.toggle('over', yes) } }
  node.addEventListener('dragover', over(true))
  node.addEventListener('dragleave', over(false))
  node.addEventListener('drop', e => { over(false)(e); if (e.dataTransfer.files.length) add([...e.dataTransfer.files]) })
  return node
}
function picker(words, add) {
  const input = el('input', { type: 'file', multiple: true, hidden: true, accept: Object.values(KINDS).join(',') + ',.heic',
    onchange: () => { add([...input.files]); input.value = '' } })
  return [input, el('button', { type: 'button', onclick: () => input.click() }, words)]
}

const addresses = new Map() // path → what `fileAt` answered, so a file is fetched once
const pictures = new Map() // file id → its element, so that drawing the page again does not blink
function fetched(path) {
  if (!addresses.has(path)) addresses.set(path, fileAt(path).catch(e => { addresses.delete(path); throw e }))
  return addresses.get(path)
}
function fileLink(f) {
  return el('button', { type: 'button', class: 'file', title: 'Download', onclick: async e => {
    const button = e.currentTarget
    try { el('a', { href: await fetched(f.path), download: m.fileName(f.name, f.mime) }).click() } catch { button.append(' — could not be read. Try again.') }
  } }, f.name, el('span', { class: 'meta' }, ' ' + (f.size > 1e6 ? (f.size / 1e6).toFixed(1) + ' MB' : Math.max(1, Math.round(f.size / 1000)) + ' KB')))
}
// A picture as a small one that opens; one the browser cannot show (HEIC, in most) as a file.
function picture(f) {
  if (!f.mime.startsWith('image/')) return fileLink(f)
  if (pictures.has(f.id)) return pictures.get(f.id)
  const box = el('span', { class: 'picture' }, el('span', { class: 'meta' }, f.name))
  pictures.set(f.id, box)
  fetched(f.path).then(src => {
    const img = el('img', { src, alt: f.name })
    img.addEventListener('error', () => box.replaceChildren(fileLink(f)))
    box.replaceChildren(el('button', { type: 'button', title: f.name, onclick: () => enlarge(f, src) }, img))
  }).catch(() => box.replaceChildren(fileLink(f)))
  return box
}
function enlarge(f, src) {
  const view = el('dialog', { class: 'large', 'aria-label': f.name, onclick: () => view.close(), onclose: () => view.remove() },
    el('img', { src, alt: f.name }), el('p', {}, f.name))
  document.body.append(view)
  view.showModal()
}

// ── The list ─────────────────────────────────────────────────────────────────
const textBox = el('input', { id: 'filter-text', type: 'search', placeholder: 'Find a word, a T number, a link…', 'aria-label': 'Find', oninput: e => { filter.text = e.target.value; render() } })

function picked(name, words, values) {
  // A value that nobody has any more, after a refresh, would hide everything without saying why.
  if (filter[name] && !values.includes(filter[name])) filter[name] = ''
  return el('select', { id: 'filter-' + name, 'aria-label': words, onchange: e => { filter[name] = e.target.value; render() } },
    el('option', { value: '' }, words), values.map(v => el('option', { value: v, selected: v === filter[name] }, v)))
}

function measured(own) {
  const t = m.medians(requests, Date.now())
  const one = (words, ms) => el('div', {}, el('dt', {}, words), el('dd', {}, m.duration(ms)))
  return el('div', { class: 'measured' },
    el('dl', { class: 'times' }, one('First reply', t.first_reply), one('Taken on', t.taken_on), one('Closed', t.closed)),
    el('p', { class: 'meta' }, (own ? 'From the moment they ask. The' : 'From the moment you ask. The') + ' median of the last 90 days: half took less, half took more.'))
}

function row(r, own) {
  const open = () => { location.hash = address(shown.space, r.id) }
  const cell = (label, ...body) => el('td', { 'data-label': label }, ...body)
  const last = r.last_comment
  return el('tr', { class: r.unread ? 'unread' : null, onclick: e => { if (!e.target.closest('a')) open() } },
    cell('No.', el('span', { class: 'dot' + (r.unread ? ' on' : ''), title: r.unread ? 'Changed since you last opened it' : null,
      role: r.unread ? 'img' : null, 'aria-label': r.unread ? 'Changed since you last opened it' : null }), el('span', { class: 'key' }, r.key || 'T…')),
    cell('Date', day(r.requested_at)),
    cell('Reported by', r.requester),
    el('td', { class: 'subject' }, el('a', { href: address(shown.space, r.id) }, r.title)),
    cell('Type', r.type), cell('Module', r.module),
    cell('Blocking', r.blocking ? el('span', { class: 'blocks' }, r.blocking_scope === 'everyone' ? 'Everyone' : r.mine ? 'You' : 'One person') : ''),
    cell('Status', pill(r.status), m.waitsForYou(r) && !own ? el('div', { class: 'waits' }, 'Waiting for you') : null),
    cell('Links', r.links.filter(l => http(l.url)).flatMap(l => [outside(l.url, l.label || 'Page'), ' '])),
    cell('Last comment', last ? [el('span', { class: 'meta' }, voice(last) + ' · ' + day(last.at)), el('div', { class: 'two' }, last.text)] : ''))
}

function listView(p) {
  if (!requests) return [el('p', { class: 'empty' }, 'Loading…')]
  const left = requests.filter(r => m.passes(r, filter))
  const on = m.inOrder(left.filter(r => m.tabOf(r.status) === tab))
  const tabs = m.TABS.map(([id, words]) => {
    const of = left.filter(r => m.tabOf(r.status) === id)
    return el('button', { type: 'button', role: 'tab', id: 'tab-' + id, 'aria-selected': String(id === tab), onclick: () => { tab = id; render() } },
      words, el('span', { class: 'count' }, ' ' + of.length), of.some(r => r.unread) ? el('span', { class: 'dot on', title: 'Something changed here' }) : null)
  })
  const filtered = Object.values(filter).some(Boolean)
  const nothing = filtered ? 'Nothing here passes the filters.' : { open: 'No open requests.', validate: 'Nothing is waiting to be validated.', done: 'Nothing here yet.' }[tab]
  return [
    measured(p.own),
    el('div', { class: 'tabs', role: 'tablist' }, tabs),
    el('div', { class: 'filters' }, textBox,
      picked('status', 'Every status', m.valuesOf(requests, 'status')), picked('type', 'Every type', m.valuesOf(requests, 'type')),
      picked('module', 'Every module', m.valuesOf(requests, 'module')), picked('requester', 'Everybody', m.valuesOf(requests, 'requester')),
      filtered ? el('button', { type: 'button', onclick: () => { for (const k in filter) filter[k] = ''; textBox.value = ''; render() } }, 'Clear') : null),
    tab === 'validate' ? el('p', { class: 'lead' }, (p.own ? 'Your client says whether these work. ' : 'Try these, and say whether they work. ') +
      'After ' + p.validate_days + (p.validate_days === 1 ? ' day' : ' days') + ' without a word, a request counts as validated.') : null,
    on.length
      ? el('table', { class: 'list requests' },
        el('thead', {}, el('tr', {}, ['No.', 'Date', 'Reported by', 'Subject', 'Type', 'Module', 'Blocking', 'Status', 'Links', 'Last comment'].map(h => el('th', {}, h)))),
        el('tbody', {}, on.map(r => row(r, p.own))))
      : el('p', { class: 'empty' }, nothing)]
}

// ── One request ──────────────────────────────────────────────────────────────
const voice = c => (c.voice === 'ai' ? 'AI' : c.author || (c.voice === 'owner' ? 'The team' : 'Client'))

async function act(name, body) {
  if (busy) return false
  const at = shown
  busy = true
  trouble = null
  render()
  try {
    const r = await rpc(name, { space: at.space, ticket: at.request, ...body })
    busy = false
    if (still(at)) { doing = null; keep(r) }
    else render() // on another request by now: its buttons waited too
    return true
  } catch (e) {
    busy = false
    if (still(at) || e instanceof SignedOut) failed(e)
    else render()
    return false
  }
}

function corrected(r, what, words, values) {
  const list = r[what] && !values.includes(r[what]) ? [...values, r[what]] : values
  if (!list.length) return null
  return el('label', {}, words + ' ', el('select', { id: 'edit-' + what, disabled: busy, onchange: e => act('k0_client_edit', { [what]: e.target.value }) },
    el('option', { value: '', selected: !r[what] }, 'None'), list.map(v => el('option', { value: v, selected: v === r[what] }, v))))
}

function actions(r) {
  const button = (words, kind, onclick) => el('button', { type: 'button', class: kind, disabled: busy, onclick }, words)
  const ask = what => () => { doing = what; render(); const box = document.getElementById('box-why-' + r.id); if (box) box.focus() }
  const back = button('Cancel', null, () => { doing = null; render() })
  if (doing === 'reopen') {
    const why = boxOf('why-' + r.id, { rows: 3, placeholder: 'What does not work?', 'aria-label': 'Why you are reopening it' })
    return el('div', { class: 'ask' }, el('p', {}, 'Say why: it stays in the comments.'), why, el('div', { class: 'actions' },
      button('Reopen', 'primary', async () => { if (await act('k0_client_reopen', { why: why.value })) why.clear() }), back))
  }
  if (doing === 'close') {
    return el('div', { class: 'ask' }, el('p', {}, 'Close this request because it is no longer needed? You can reopen it later.'),
      el('div', { class: 'actions' }, button('Close request', 'primary', () => act('k0_client_close')), back))
  }
  const all = [
    m.canValidate(r.status) ? button('It works', 'primary', () => act('k0_client_validate')) : null,
    m.canReopen(r.status) ? button(m.canValidate(r.status) ? 'It does not work' : 'Reopen', null, ask('reopen')) : null,
    m.canClose(r.status) ? button('Close request', null, ask('close')) : null].filter(Boolean)
  return all.length ? el('div', { class: 'actions' }, all) : null
}

const going = new Map() // request → the files being added to it
function filesOf(r) {
  const at = shown
  const list = going.get(r.id) || []
  const run = async f => {
    render()
    const now = await send(at, f)
    going.set(r.id, (going.get(r.id) || []).filter(x => x.state !== 'there'))
    if (now && still(at)) keep(now)
    else render()
  }
  const add = async files => {
    const some = files.map(chosen)
    going.set(r.id, [...(going.get(r.id) || []), ...some])
    render()
    for (const f of some) if (!f.refused) await run(f)
  }
  return { add, node: [
    r.attachments.length ? el('div', { class: 'pictures' }, r.attachments.map(picture)) : null,
    waitingFiles(list, f => { going.set(r.id, list.filter(x => x !== f)); render() }, run)] }
}
function waitingFiles(list, drop, retry) {
  const words = { waiting: 'Ready', going: 'Sending…', there: 'Sent', failed: 'Not sent' }
  return list.length ? el('ul', { class: 'files' }, list.map(f => el('li', {},
    el('span', {}, f.name), el('span', { class: f.trouble ? 'error' : 'meta' }, f.trouble || words[f.state]),
    f.state === 'failed' && retry ? el('button', { type: 'button', onclick: () => retry(f) }, 'Try again') : null,
    f.state === 'going' || f.state === 'there' ? null : el('button', { type: 'button', 'aria-label': 'Remove ' + f.name, onclick: () => drop(f) }, 'Remove')))) : null
}

function timeline(r) {
  return el('ol', { class: 'timeline' }, m.history(r, Date.now()).map(l => (l.note
    ? el('li', { class: 'note' }, el('span', {}, l.note), el('span', { class: 'meta' }, moment(l.at)))
    : el('li', {}, pill(l.status), el('span', { class: 'meta' }, [l.status === 'New' && l.by === 'owner' ? 'opened by ' + l.who : l.who, moment(l.at)].filter(Boolean).join(' · ')),
      l.lasted === null ? null : el('span', { class: 'lasted' }, l.going ? 'for ' + m.duration(l.lasted) + ' so far' : m.duration(l.lasted))))))
}

function requestView(p) {
  const back = el('a', { class: 'back', href: address(p.space) }, '‹ All requests')
  const r = whole
  if (!r) return [back, trouble ? null : el('p', { class: 'empty' }, 'Loading…')]
  const files = filesOf(r)
  const box = boxOf('comment-' + r.id, { rows: 3, placeholder: m.waitsForYou(r) ? 'Answer the question…' : 'Write a comment…', 'aria-label': 'Comment' })
  const t = r.times
  const took = [['First reply', t.first_reply], ['Taken on', t.taken_on], ['Closed', t.closed]].filter(x => x[1]).map(([w, x]) => w + ' in ' + m.duration(x.after))
  const main = takesFiles(el('div', { class: 'what' },
    el('h3', {}, 'What was asked'), said(r.original),
    r.links.length ? [el('h3', {}, 'Links'), el('ul', { class: 'links' }, r.links.filter(l => http(l.url)).map(l => el('li', {}, el('b', {}, l.label || 'Page'), ' ', outside(l.url, l.url))))] : null,
    el('h3', {}, 'Files'), files.node, el('div', {}, picker('Add files', files.add)),
    el('h3', {}, 'Comments'),
    r.comments.length ? r.comments.map(c => el('article', { class: 'comment ' + c.voice },
      el('p', { class: 'meta' }, el('b', {}, voice(c)), ' · ' + moment(c.at)), said(c.text))) : el('p', { class: 'empty' }, 'Nobody has written yet.'),
    p.own ? el('p', { class: 'empty' }, 'You run this project: your comments are written from k0 on your computer.')
      : el('div', { class: 'comments-box' }, box, el('div', { class: 'actions' }, el('button', { type: 'button', class: 'primary', disabled: busy, onclick: async () => {
        if (!box.value.trim()) return box.focus()
        // The same words sent again, after an answer that never came, are the same comment.
        if (box.sent !== box.value) { box.sent = box.value; box.key = crypto.randomUUID() }
        if (await act('k0_client_comment', { comment: box.key, said: box.value })) box.clear()
      } }, 'Send')))), files.add)
  return [back,
    el('div', { class: 'head' }, el('h1', {}, el('span', { class: 'key' }, r.key || 'T…'), ' ', r.title), pill(r.status)),
    m.waitsForYou(r) && !p.own ? el('p', { class: 'waits' }, 'Waiting for you: answer in the comments.') : null,
    el('p', { class: 'facts' }, 'Reported by ' + r.requester + ' · ' + moment(r.requested_at), blocks(r) ? [' · ', el('span', { class: 'blocks' }, blocks(r))] : null),
    el('div', { class: 'labels' }, corrected(r, 'type', 'Type', p.types), corrected(r, 'module', 'Module', p.modules)),
    actions(r),
    el('div', { class: 'two-parts' }, main, el('div', { class: 'when' }, el('h3', {}, 'History'), timeline(r),
      took.length ? el('p', { class: 'meta' }, took.join(' · ')) : null))]
}

// ── A new request ────────────────────────────────────────────────────────────
// Its elements are made once and kept: what is being written is never drawn again under the person.
function newForm(p) {
  const f = { space: p.space, id: crypto.randomUUID(), files: [], sent: null, going: false }
  const text = remembered('new-' + p.space, { id: 'new-text', rows: 9, maxlength: 20000, placeholder: 'Write it as you would in a message. Paste a screenshot here, or drop a file.', 'aria-label': 'What you need' })
  const found = el('div', { class: 'found' })
  const links = () => found.replaceChildren(...m.linksIn(text.value).map(u => el('span', { class: 'link' }, u)))
  text.addEventListener('input', links)
  const list = el('div')
  const module = p.modules.length ? el('select', { id: 'new-module' }, el('option', { value: '' }, p.own ? 'Not said' : 'I do not know'), p.modules.map(x => el('option', { value: x }, x))) : null
  const choice = (name, value, words, checked) => el('label', {}, el('input', { type: 'radio', name, value, checked, onchange: () => { scope.hidden = !blocking() } }), ' ', words)
  const blocking = () => f.node.querySelector('[name=blocking]:checked').value === 'yes'
  const scope = el('fieldset', { hidden: true }, el('legend', {}, p.own ? 'For everyone, or only for them?' : 'For everyone, or only for you?'),
    choice('scope', 'everyone', 'For everyone', true), choice('scope', 'requester', p.own ? 'Only for them' : 'Only for me'))
  const name = el('input', { type: 'text', hidden: true, maxlength: 200, placeholder: 'Their name', 'aria-label': 'The name of whoever asked' })
  const who = p.own ? el('select', { id: 'new-who', onchange: () => { name.hidden = who.value !== 'other'; if (!name.hidden) name.focus() } },
    people.filter(x => x.space === p.space && !x.removed_at).map(x => el('option', { value: x.account }, x.name || x.email)),
    el('option', { value: 'other' }, 'Somebody else…'), el('option', { value: '' }, 'Me')) : null
  if (who && who.value === 'other') name.hidden = false
  const problem = el('p', { class: 'error', role: 'alert' })
  const draw = () => {
    list.replaceChildren(...[waitingFiles(f.files, x => { f.files = f.files.filter(y => y !== x); draw() }, f.sent ? x => push([x]) : null)].filter(Boolean))
    ask.disabled = f.going
    ask.textContent = f.going ? 'Sending…' : 'Send request'
  }
  const add = files => {
    f.files.push(...files.map(chosen))
    problem.textContent = f.files.length > MAX_FILES ? 'A request holds at most ' + MAX_FILES + ' files.' : ''
    draw()
  }
  // The request is in by now: each file goes by itself, and only those that did not arrive are tried again.
  const push = async some => {
    const at = { space: p.space, request: f.id }
    f.going = true
    for (const x of some) { const job = send(at, x); draw(); await job; draw() }
    f.going = false
    draw()
    if (f.files.every(x => x.state === 'there' || x.refused)) return done()
    body.replaceChildren(el('h1', {}, 'Your request is in'), el('p', {}, (f.sent.key ? f.sent.key + ' is in the list. ' : '') + 'Some files did not arrive: only those are sent again.'),
      list, el('div', { class: 'actions' }, el('button', { type: 'button', class: 'primary', onclick: () => push(f.files.filter(x => x.state === 'failed')) }, 'Send them again'),
        el('button', { type: 'button', onclick: done }, 'Open the request without them')))
  }
  const done = () => {
    if (form === f) form = null
    if (shown.space === p.space && shown.request === 'new') location.replace(address(p.space, f.id))
  }
  const ask = el('button', { type: 'submit', class: 'primary' }, 'Send request')
  const onsubmit = async e => {
    e.preventDefault()
    if (f.going) return
    const ok = f.files.filter(x => !x.refused)
    const wrong = !text.value.trim() ? 'Write what you need.' : ok.length > MAX_FILES ? 'A request holds at most ' + MAX_FILES + ' files.'
      : who && who.value === 'other' && !name.value.trim() ? 'Write the name of whoever asked for it.' : ''
    problem.textContent = wrong
    if (wrong) return
    f.going = true
    draw()
    const b = blocking()
    const body = { space: p.space, request: f.id, original: text.value, blocking: b, module: module && module.value ? module.value : null }
    if (b) body.blocking_scope = f.node.querySelector('[name=scope]:checked').value
    if (who && who.value === 'other') body.requester = name.value
    else if (who && who.value) body.requester_id = who.value
    try {
      f.sent = await rpc('k0_client_ask', body)
    } catch (x) {
      f.going = false
      draw()
      problem.textContent = x instanceof SignedOut ? 'You were signed out. Reload the page and sign in: your text is kept, the files have to be added again.' : x.message
      return
    }
    text.clear()
    await push(ok)
  }
  const body = takesFiles(el('form', { class: 'new', onsubmit },
    el('h1', {}, 'New request'),
    who ? el('div', { class: 'field' }, el('label', { for: 'new-who' }, 'Reported by'), el('div', { class: 'side' }, who, name)) : null,
    el('div', { class: 'field' }, el('label', { for: 'new-text' }, p.own ? 'What do they need?' : 'What do you need?'), text, found),
    el('div', { class: 'field' }, el('div', { class: 'side' }, picker('Add files', add), el('span', { class: 'meta' }, 'Images and PDF, 10 MB each. You can also paste or drop them here.')), list),
    module ? el('div', { class: 'field' }, el('label', { for: 'new-module' }, 'Which part is it about? (optional)'), el('div', {}, module)) : null,
    el('fieldset', {}, el('legend', {}, 'Is it blocking?'), choice('blocking', 'no', p.own ? 'No' : 'No, I can go on', true), choice('blocking', 'yes', 'Yes')),
    scope, problem, el('div', { class: 'actions' }, ask, el('a', { class: 'button', href: address(p.space) }, 'Cancel'))), add)
  f.node = body
  links()
  draw()
  return f
}

function newView(p) {
  if (!form || form.space !== p.space) form = newForm(p)
  return [el('a', { class: 'back', href: address(p.space) }, '‹ All requests'), form.node]
}

// ── The page ─────────────────────────────────────────────────────────────────
// Drawn whole each time, around the boxes that hold what a person writes: whoever had the cursor
// gets it back where it was.
function render() {
  const p = project()
  if (!p) return
  const was = document.activeElement
  const at = was && was.id && root.contains(was) ? { id: was.id, from: was.selectionStart, to: was.selectionEnd } : null
  const inNew = shown.request === 'new'
  const view = inNew ? newView(p) : shown.request ? requestView(p) : listView(p)
  const which = projects.length > 1
    ? el('select', { id: 'which', 'aria-label': 'Project', onchange: e => { location.hash = address(e.target.value) } }, projects.map(x => el('option', { value: x.space, selected: x === p }, x.name)))
    : null
  document.title = (whole ? (whole.key || '') + ' ' + whole.title : inNew ? 'New request' : p.name + ' — requests')
  const main = el('main', { class: 'admin requests' },
    shown.request ? null : el('div', { class: 'head' }, which || el('h1', {}, p.name), el('a', { class: 'button primary', href: address(p.space, 'new') }, 'New request')),
    trouble ? el('p', { class: 'error', role: 'alert' }, trouble) : null, view)
  // The form stays where it is: taking it out and back would move what is being written.
  if (inNew && form.node.isConnected && root.contains(form.node)) return
  root.replaceChildren(header(person), main)
  const back = at && document.getElementById(at.id)
  if (back && back !== document.activeElement) {
    back.focus({ preventScroll: true })
    if (typeof at.from === 'number' && back.setSelectionRange) try { back.setSelectionRange(at.from, at.to) } catch {}
  }
}

async function start() {
  if (here().space) store.set(ADDRESS, location.hash)
  person = await gate(root, { clients: true, about: 'Your requests, and where each one stands.' })
  if (!person) return
  const asked = store.get(ADDRESS)
  store.set(ADDRESS, '')
  if (!here().space && asked) history.replaceState(null, '', location.pathname + asked)
  try {
    projects = person.projects || []
    if (!projects.length) {
      return root.replaceChildren(header(person), el('main', { class: 'gate' }, el('h1', {}, 'No projects yet'),
        el('p', {}, 'Requests belong to a project. ', el('a', { href: 'projects.html' }, 'Make one'), ', then invite its people.')))
    }
    if (person.workspace && projects.some(p => p.own)) people = (await rpc('k0_people', { ws: person.workspace })).people
  } catch (e) {
    if (e instanceof SignedOut) return leave()
    return root.replaceChildren(header(person), el('main', { class: 'gate' }, el('h1', {}, 'Could not load'), el('p', { class: 'error' }, e.message)))
  }
  addEventListener('hashchange', () => { go() })
  setInterval(refresh, REFRESH_MS)
  document.addEventListener('visibilitychange', refresh)
  await go()
}

start()

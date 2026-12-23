// Keys: what a program of yours needs to leave a story on your board from outside. A key is shown
// once, when it is made; the cloud keeps only its hash, so a lost one is revoked and made again.
// The keys for a client's requests belong to their project and are on its page (connect.js).
import { api, el, gate, header, URL_BASE } from './cloud.js?v=2'

const root = document.getElementById('root')
let person = null
let keys = []
let made = null // { name, key }: the one just made, until the page is left or it is dismissed
let message = null

async function load() {
  keys = await api('/rest/v1/api_keys?select=id,name,hint,created_at,last_used_at,revoked_at' +
    '&scope=eq.stories:deposit&workspace_id=eq.' + encodeURIComponent(person.workspace) + '&order=created_at.desc')
}

const day = t => t ? new Date(t).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : 'Never'

async function create(name, button) {
  message = null
  if (!name) { message = { error: 'A key needs a name.' }; return render() }
  button.disabled = true
  try {
    const r = await api('/rest/v1/rpc/k0_new_api_key', { method: 'POST',
      body: { ws: person.workspace, key_name: name } })
    made = { name, key: r.key }
    await load()
  } catch (e) {
    message = { error: e.message }
  }
  render()
}

async function revoke(k) {
  if (!confirm('Revoke the key “' + k.name + '”? Whatever uses it stops working at once.')) return
  message = null
  try {
    await api('/rest/v1/rpc/k0_revoke_api_key', { method: 'POST', body: { key_id: k.id } })
    if (made && made.key.startsWith(k.hint)) made = null
    message = { ok: 'Revoked “' + k.name + '”.' }
    await load()
  } catch (e) {
    message = { error: e.message }
  }
  render()
}

function madeCard() {
  const copy = el('button', { type: 'button', class: 'primary', onclick: async () => {
    try {
      await navigator.clipboard.writeText(made.key)
      copy.textContent = 'Copied'
    } catch {
      copy.textContent = 'Select it and copy'
    }
  } }, 'Copy')
  return el('section', { class: 'project' },
    el('p', { class: 'ok' }, 'This is the key “' + made.name + '”. Copy it now: it is not shown again.'),
    el('code', { class: 'secret' }, made.key),
    el('div', { class: 'actions' }, copy,
      el('button', { type: 'button', onclick: () => { made = null; render() } }, 'Done')))
}

function table() {
  return el('table', { class: 'list' },
    el('thead', {}, el('tr', {}, ['Name', 'Key', 'Made', 'Last used', ''].map(h => el('th', {}, h)))),
    el('tbody', {}, keys.map(k => el('tr', {},
      el('td', {}, k.name),
      el('td', {}, el('code', {}, k.hint + '…')),
      el('td', {}, day(k.created_at)),
      el('td', {}, day(k.last_used_at)),
      el('td', {}, k.revoked_at
        ? 'Revoked ' + day(k.revoked_at)
        : el('button', { type: 'button', onclick: () => revoke(k) }, 'Revoke'))))))
}

function render() {
  const name = el('input', { type: 'text', name: 'name', maxlength: 80, placeholder: 'What will use it, e.g. Assistant',
    'aria-label': 'Key name' })
  const add = el('button', { type: 'submit', class: 'primary' }, 'New key')
  root.replaceChildren(header(person), el('main', { class: 'admin projects' },
    el('div', { class: 'head' }, el('h2', {}, 'Keys · ' + keys.filter(k => !k.revoked_at).length)),
    el('p', { class: 'lead' }, 'With a key, a program of yours leaves a story on your board, even while your ' +
      'computer is off: it waits here and lands in Backlog when k0 starts. A key can leave stories, ask what ' +
      'became of them and list the names of your repositories. It cannot read your board or start a session.'),
    el('form', { class: 'newkey', onsubmit: e => { e.preventDefault(); create(name.value.trim(), add) } }, name, add),
    message && message.error ? el('p', { class: 'error' }, message.error) : null,
    message && message.ok ? el('p', { class: 'ok' }, message.ok) : null,
    made ? madeCard() : null,
    keys.length ? table() : el('p', { class: 'empty' }, 'No keys yet.'),
    el('p', { class: 'lead' }, 'Stories are sent to ', el('code', {}, URL_BASE + '/rest/v1/rpc/k0_deposit_story'), '. ',
      el('a', { href: 'https://github.com/alessio-ragni/k0-releases/blob/main/docs/cloud-api.md' }, 'How to send one'))))
}

async function start() {
  person = await gate(root)
  if (!person) return
  try {
    await load()
    render()
  } catch (e) {
    root.replaceChildren(header(person), el('main', { class: 'gate' },
      el('h1', {}, 'Could not load'), el('p', { class: 'error' }, e.message)))
  }
}

start()

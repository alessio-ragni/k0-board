// API & webhooks: the part of a project for programs. Its keys open, read and change the project's
// requests from outside, and its webhooks tell an address when something happens to one. Both are
// made and stopped at once, not with the project's Save. docs/tickets-api.md is the manual.
//
// It draws itself again on its own, so that nothing being written elsewhere on the page is lost.
import { api, el } from './cloud.js?v=2'

const MANUAL = 'https://github.com/alessio-ragni/k0-releases/blob/main/docs/tickets-api.md'
const EVENTS = {
  'ticket.created': 'New request',
  'ticket.status': 'Status',
  'ticket.updated': 'Corrections',
  'ticket.comment': 'Comments',
  'ticket.attachment': 'Files'
}

let ws = null
let keys = [] // { id, space_uid, name, hint, created_at, last_used_at }
let hooks = [] // { id, space, url, events, on, last_at, last_ok, last_said, waiting, gave_up }
let trouble = null
const parts = new Map() // project uid → what its section holds between one drawing and the next

const part = uid => {
  if (!parts.has(uid)) parts.set(uid, { box: null, said: null, made: null, name: '', url: '', events: new Set(Object.keys(EVENTS)) })
  return parts.get(uid)
}
const call = (name, body) => api('/rest/v1/rpc/' + name, { method: 'POST', body })
const when = t => t ? new Date(t).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : 'Never'

// A project can be changed even when this cannot be read.
export async function loadConnect(workspace) {
  ws = workspace
  try {
    [keys, hooks] = await Promise.all([
      api('/rest/v1/api_keys?select=id,space_uid,name,hint,created_at,last_used_at&scope=eq.tickets&revoked_at=is.null' +
        '&workspace_id=eq.' + encodeURIComponent(ws) + '&order=created_at.asc'),
      call('k0_webhooks', { ws })
    ])
    trouble = null
  } catch (e) {
    trouble = e.message
  }
}

export function connectSection(p) {
  const s = part(p.uid)
  s.box = el('div', { class: 'connect' })
  draw(p)
  return s.box
}

function draw(p) {
  part(p.uid).box.replaceChildren(...content(p).flat().filter(Boolean))
}

async function act(p, work, done) {
  const s = part(p.uid)
  for (const b of s.box.querySelectorAll('button')) b.disabled = true
  try {
    await work(s)
    s.said = done ? { ok: done } : null
  } catch (e) {
    s.said = { error: e.message }
  }
  await loadConnect(ws)
  draw(p)
}

// A key or a secret, there until it is dismissed or the page is left.
function madeCard(p, s) {
  const copy = el('button', { type: 'button', class: 'primary', onclick: async () => {
    try {
      await navigator.clipboard.writeText(s.made.secret)
      copy.textContent = 'Copied'
    } catch {
      copy.textContent = 'Select it and copy'
    }
  } }, 'Copy')
  return el('div', { class: 'made' },
    el('p', { class: 'ok' }, s.made.words + ' Copy it now: it is not shown again.'),
    el('code', { class: 'secret' }, s.made.secret),
    el('div', { class: 'actions' }, copy,
      el('button', { type: 'button', onclick: () => { s.made = null; draw(p) } }, 'Done')))
}

function keyRow(p, k) {
  return el('tr', {},
    el('td', {}, k.name),
    el('td', {}, el('code', {}, k.hint + '…')),
    el('td', {}, 'Made ' + when(k.created_at)),
    el('td', {}, k.last_used_at ? 'Used ' + when(k.last_used_at) : 'Never used'),
    el('td', {}, el('button', { type: 'button', class: 'danger', onclick: () => {
      if (!confirm('Revoke the key “' + k.name + '”? Whatever uses it stops working at once.')) return
      act(p, async s => {
        await call('k0_revoke_api_key', { key_id: k.id })
        if (s.made && s.made.id === k.id) s.made = null
      }, 'Revoked “' + k.name + '”.')
    } }, 'Revoke')))
}

const howItWent = h => [
  !h.on ? 'Off' : !h.last_at ? 'Nothing sent yet' : h.last_said + ' ' + when(h.last_at),
  h.waiting ? h.waiting + ' waiting to go' : null,
  h.gave_up ? h.gave_up + ' given up in the last 7 days' : null
].filter(Boolean).join(' · ')

// The answer comes a moment after the test goes: ask for it until it is there.
async function test(p, h) {
  await act(p, async s => {
    await call('k0_test_webhook', { webhook: h.id })
    const from = h.last_at
    for (let i = 0; i < 14; i++) {
      await new Promise(r => setTimeout(r, 1000))
      const now = (await call('k0_webhooks', { ws })).find(x => x.id === h.id)
      if (!now || now.last_at !== from) {
        if (now && !now.last_ok) throw new Error('The test did not arrive. ' + now.last_said)
        return
      }
    }
    throw new Error('The test has no answer yet. Open this page again in a minute.')
  }, 'The test arrived.')
}

function hookRow(p, h) {
  const row = el('div', { class: 'hook' + (h.on ? '' : ' off') },
    el('code', {}, h.url),
    el('span', { class: 'meta' }, h.events.map(e => EVENTS[e] || e).join(', ')),
    el('span', { class: h.on && h.last_at && !h.last_ok ? 'meta error' : 'meta' }, howItWent(h)),
    el('div', { class: 'does' },
      h.on ? el('button', { type: 'button', onclick: () => test(p, h) }, 'Send test') : null,
      el('button', { type: 'button', onclick: () => act(p, () => call('k0_set_webhook', { webhook: h.id, is_on: !h.on }),
        h.on ? 'Off: nothing is sent to it, and what was waiting is let go.' : 'On again, from now on.') }, h.on ? 'Turn off' : 'Turn on'),
      el('button', { type: 'button', class: 'danger', onclick: () => {
        if (confirm('Remove the webhook to ' + h.url + '? Its secret goes with it.')) {
          act(p, () => call('k0_remove_webhook', { webhook: h.id }), 'Removed.')
        }
      } }, 'Remove')))
  return row
}

function content(p) {
  if (p.fresh) return [el('p', { class: 'empty' }, 'Save the project, then make it a key.')]
  if (trouble) return [el('p', { class: 'error' }, 'Keys and webhooks could not be read: ' + trouble)]
  const s = part(p.uid)
  const mine = keys.filter(k => k.space_uid === p.uid)
  const ears = hooks.filter(h => h.space === p.uid)
  return [
    el('p', { class: 'lead' }, 'For programs of yours. A key opens, reads, comments and corrects the requests of this ' +
      'project, and sees who asked: keep it on a server, never in a web page. ',
      el('a', { href: MANUAL }, 'How to use it')),
    mine.length ? null : el('p', { class: 'meta' }, 'Before the first key, update k0 on every computer that has this board: an older one ' +
      'would undo what a program corrects or closes.'),
    s.said && s.said.error ? el('p', { class: 'error' }, s.said.error) : null,
    s.said && s.said.ok ? el('p', { class: 'ok' }, s.said.ok) : null,
    s.made ? madeCard(p, s) : null,
    mine.length ? el('table', { class: 'list' }, el('tbody', {}, mine.map(k => keyRow(p, k)))) : null,
    el('form', { class: 'newkey', onsubmit: e => {
      e.preventDefault()
      const name = s.name.trim()
      act(p, async () => {
        if (!name) throw new Error('A key needs a name.')
        const r = await call('k0_new_ticket_key', { space: p.uid, key_name: name })
        s.made = { id: r.id, secret: r.key, words: 'This is the key “' + name + '”.' }
        s.name = ''
      })
    } },
      el('input', { type: 'text', maxlength: 80, value: s.name, placeholder: 'What will use it, e.g. Notifier', 'aria-label': 'Key name',
        oninput: e => { s.name = e.target.value } }),
      el('button', { type: 'submit' }, 'New key')),
    ears.map(h => hookRow(p, h)),
    el('form', { class: 'newhook', onsubmit: e => {
      e.preventDefault()
      act(p, async () => {
        const r = await call('k0_new_webhook', { space: p.uid, url: s.url.trim(), events: [...s.events] })
        s.made = { id: r.id, secret: r.secret, words: 'This is the secret that signs what is sent to ' + s.url.trim() + '.' }
        s.url = ''
      })
    } },
      el('input', { type: 'url', maxlength: 500, value: s.url, placeholder: 'https://… is told when something happens',
        'aria-label': 'Webhook address', oninput: e => { s.url = e.target.value } }),
      el('button', { type: 'submit' }, 'New webhook'),
      el('div', { class: 'events' }, Object.entries(EVENTS).map(([id, words]) => el('label', {},
        el('input', { type: 'checkbox', checked: s.events.has(id), onchange: e => {
          if (e.target.checked) s.events.add(id)
          else s.events.delete(id)
        } }), ' ' + words))))
  ]
}

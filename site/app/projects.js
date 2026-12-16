// Projects: a client's bucket of repositories, with its list of modules. A project is a `space`
// row in `records`; the repositories offered are the `project` rows each computer sends up, by
// name and git address only. Computers bring projects down and never write them.
//
// Its people and its invite links are not part of that row: each change to them is made at once, and
// leaves what is being written in the project as it is.
import { api, el, gate, header } from './cloud.js?v=2'
import { connectSection, loadConnect } from './connect.js?v=2'

const root = document.getElementById('root')
let person = null
let projects = [] // { uid, name, repos: [uid], modules: [{ name, hint }], types: [text], days, kept, fresh }
                  // `kept` is the row as it came, so that saving loses nothing this page does not know of
let repos = [] // { uid, name, remote }
let people = [] // { space, account, name, email, sees, joined_at, removed_at }
let invites = [] // { space, id, code, sees, expires_at, joined }
let peopleTrouble = null
let leaving = null // { space, account }: who is about to be removed, while a link that is on is decided
const sees = new Map() // project uid → what the next link will show
let message = null

const ws = () => encodeURIComponent(person.workspace)

const SEES = { all: 'Everything', own: 'Only their own' }
const day = iso => new Date(iso).toLocaleDateString()
const linkOf = i => location.origin + '/app/join.html#' + i.code

// Projects can be changed even when their people cannot be read.
async function loadPeople() {
  try {
    ({ people, invites } = await api('/rest/v1/rpc/k0_people', { method: 'POST', body: { ws: person.workspace } }))
    peopleTrouble = null
  } catch (e) {
    peopleTrouble = e.message
  }
}

async function change(call, body, done) {
  try {
    await api('/rest/v1/rpc/' + call, { method: 'POST', body })
    message = done ? { ok: done } : null
    await loadPeople()
  } catch (e) {
    message = { error: e.message }
  }
  render()
}

const linksOf = space => invites.filter(i => i.space === space)

// Removing shuts an account out, and a link lets in whoever has it: so what is said at the end comes
// from the links that are on after it, not from the ones that were asked to go off.
async function removePerson(p, m, who, links) {
  const call = (name, body) => api('/rest/v1/rpc/' + name, { method: 'POST', body })
  let problem = null
  try {
    await call('k0_set_person', { space: p.uid, account: m.account, removed: true })
    leaving = null
    for (const i of links) await call('k0_revoke_invite', { invite: i.id })
  } catch (e) {
    problem = e.message
  }
  await loadPeople()
  const out = people.some(x => x.space === p.uid && x.account === m.account && x.removed_at)
  if (!out || peopleTrouble) message = problem ? { error: problem } : { ok: who + ' is out.' }
  else {
    const said = who + ' is out' + (linksOf(p.uid).length
      ? ' with this account, but an invite link is still on: whoever has it can come in with another account.'
      : ', and no invite link is on. To invite somebody else, make a new one.') + ' What they wrote is kept.'
    message = problem ? { error: said + ' ' + problem } : { ok: said }
  }
  render()
}

async function load() {
  const asked = Promise.all([loadPeople(), loadConnect(person.workspace)])
  const rows = await api('/rest/v1/records?select=kind,uid,data&deleted=is.false&kind=in.(space,project)' +
    '&workspace_id=eq.' + ws() + '&order=seq.asc')
  repos = rows.filter(r => r.kind === 'project')
    .map(r => ({ uid: r.uid, name: (r.data && r.data.name) || r.uid, remote: (r.data && r.data.remote) || '' }))
    .sort((a, b) => a.name.localeCompare(b.name))
  projects = rows.filter(r => r.kind === 'space').map(r => ({
    uid: r.uid,
    name: (r.data && r.data.name) || '',
    repos: Array.isArray(r.data && r.data.repos) ? r.data.repos : [],
    modules: Array.isArray(r.data && r.data.modules) ? r.data.modules : [],
    types: Array.isArray(r.data && r.data.types) ? r.data.types : [],
    days: (r.data && r.data.validate_days) || '',
    kept: r.data || {}
  })).sort((a, b) => a.name.localeCompare(b.name))
  await asked
}

// Which project a repository is in already, other than `except`.
function takenBy(repo, except) {
  const p = projects.find(x => x.uid !== except && x.repos.includes(repo))
  return p ? (p.name || 'another project') : null
}

// Everybody's types: `STORY_TYPES` in core/src/db.rs.
const TYPES = ['Bug', 'Feature', 'Change', 'Question', 'Chore']

// The types a project adds: each word once, and none that everybody has already.
function ownTypes(list) {
  const seen = new Set(TYPES.map(t => t.toLowerCase()))
  return list.map(t => String(t).trim()).filter(t => t && !seen.has(t.toLowerCase()) && seen.add(t.toLowerCase()))
}

function documentOf(p) {
  const { validate_days, ...kept } = p.kept || {}
  return {
    ...kept,
    ...(p.days ? { validate_days: Number(p.days) } : {}),
    types: ownTypes(p.types),
    name: p.name.trim(),
    repos: p.repos,
    modules: p.modules.map(m => ({ name: m.name.trim(), hint: (m.hint || '').trim() })).filter(m => m.name)
  }
}

async function save(p, button) {
  if (!p.name.trim()) { message = { error: 'A project needs a name.' }; return render() }
  if (p.days !== '' && !(Number.isInteger(Number(p.days)) && p.days >= 1 && p.days <= 365)) {
    message = { error: 'The days before a request is validated by itself go from 1 to 365.' }
    return render()
  }
  button.disabled = true
  const body = { data: documentOf(p), changed_at: Date.now(), deleted: false }
  try {
    if (p.fresh) {
      await api('/rest/v1/records', { method: 'POST',
        body: { workspace_id: person.workspace, kind: 'space', uid: p.uid, ...body } })
    } else {
      await api('/rest/v1/records?workspace_id=eq.' + ws() + '&kind=eq.space&uid=eq.' + p.uid,
        { method: 'PATCH', body })
    }
    message = { ok: 'Saved “' + p.name.trim() + '”. Your computer picks it up within a few seconds.' }
    await load()
  } catch (e) {
    message = { error: e.message }
  }
  render()
}

async function remove(p) {
  if (p.fresh) { projects = projects.filter(x => x !== p); return render() }
  if (!confirm('Delete the project “' + p.name + '”? Its repositories and stories stay as they are. Its people can no longer come in; what they wrote is kept.')) return
  try {
    await api('/rest/v1/records?workspace_id=eq.' + ws() + '&kind=eq.space&uid=eq.' + p.uid,
      { method: 'PATCH', body: { deleted: true, changed_at: Date.now() } })
    message = { ok: 'Deleted “' + p.name + '”.' }
    await load()
  } catch (e) {
    message = { error: e.message }
  }
  render()
}

function repoList(p) {
  if (!repos.length) {
    return el('p', { class: 'empty' },
      'No repositories yet: they appear here once k0 on your computer is signed in to k0 Cloud.')
  }
  return el('div', { class: 'repos' }, repos.map(r => {
    const other = takenBy(r.uid, p.uid)
    const box = el('input', {
      type: 'checkbox',
      checked: p.repos.includes(r.uid),
      disabled: !!other,
      onchange: e => {
        p.repos = e.target.checked ? [...p.repos, r.uid] : p.repos.filter(u => u !== r.uid)
      }
    })
    return el('label', { class: 'repo' + (other ? ' taken' : ''), title: r.remote || 'No git remote' },
      box, el('span', {}, r.name), other ? el('span', { class: 'meta' }, 'in ' + other) : null)
  }))
}

function moduleList(p) {
  const rows = p.modules.map((m, i) => el('div', { class: 'module' },
    el('input', { type: 'text', value: m.name, placeholder: 'Module, e.g. Search', 'aria-label': 'Module name',
      oninput: e => { m.name = e.target.value } }),
    el('input', { type: 'text', value: m.hint || '', placeholder: 'What this area of the application covers (optional)',
      'aria-label': 'What the module covers', oninput: e => { m.hint = e.target.value } }),
    el('button', { type: 'button', 'aria-label': 'Remove module',
      onclick: () => { p.modules.splice(i, 1); render() } }, 'Remove')))
  return el('div', { class: 'modules' }, rows,
    el('button', { type: 'button', onclick: () => { p.modules.push({ name: '', hint: '' }); render() } },
      'Add module'))
}

function typeList(p) {
  return el('div', { class: 'modules' },
    el('p', { class: 'empty' }, 'Every project has ' + TYPES.slice(0, -1).join(', ') + ' and ' + TYPES.at(-1) + '.'),
    p.types.map((t, i) => el('div', { class: 'module type' },
      el('input', { type: 'text', value: t, placeholder: 'Type, e.g. Content', 'aria-label': 'Type name', maxlength: 40,
        oninput: e => { p.types[i] = e.target.value } }),
      el('button', { type: 'button', 'aria-label': 'Remove type',
        onclick: () => { p.types.splice(i, 1); render() } }, 'Remove'))),
    el('button', { type: 'button', onclick: () => { p.types.push(''); render() } }, 'Add type'))
}

function daysField(p) {
  return el('label', { class: 'days' },
    el('input', { type: 'number', min: 1, max: 365, step: 1, value: p.days, placeholder: '7',
      'aria-label': 'Days before a request is validated by itself', oninput: e => { p.days = e.target.value } }),
    el('span', {}, 'days without a word from the client, once a request is online or answered. Seven if you leave it empty.'))
}

function seesPicker(value, label, onpick) {
  return el('select', { 'aria-label': label, onchange: e => onpick(e.target.value) },
    Object.entries(SEES).map(([v, words]) => el('option', { value: v, selected: v === value }, words)))
}

function personRow(p, m) {
  const who = m.name || m.email || 'Somebody'
  const links = linksOf(p.uid)
  const asked = leaving && leaving.space === p.uid && leaving.account === m.account && !m.removed_at
  const row = el('tr', { class: m.removed_at ? 'gone' : null },
    el('td', {}, m.name || ''),
    el('td', {}, m.email || ''),
    el('td', {}, m.removed_at ? 'Removed ' + day(m.removed_at) : 'Since ' + day(m.joined_at)),
    el('td', {}, m.removed_at ? null : seesPicker(m.sees, 'What ' + who + ' sees',
      v => change('k0_set_person', { space: p.uid, account: m.account, sees: v }))),
    el('td', {}, m.removed_at
      ? el('button', { type: 'button', onclick: () => change('k0_set_person',
        { space: p.uid, account: m.account, removed: false }, who + ' can come in again.') }, 'Let back in')
      : el('button', { type: 'button', class: 'danger', disabled: asked, onclick: () => {
        if (!links.length) return removePerson(p, m, who, [])
        leaving = { space: p.uid, account: m.account }
        render()
      } }, 'Remove')))
  return asked ? [row, leavingRow(p, m, who, links)] : row
}

// Asked only while a link is on: turning it off also stops those who have it and did not come in yet.
function leavingRow(p, m, who, links) {
  const one = links.length === 1
  const button = (words, kind, onclick) => {
    const b = el('button', { type: 'button', class: kind }, words)
    b.addEventListener('click', () => {
      for (const x of b.parentNode.children) x.disabled = true
      onclick()
    })
    return b
  }
  return el('tr', { class: 'leaving' }, el('td', { colspan: 5 },
    el('p', {}, 'Removing ' + who + ' shuts out this account. ' +
      (one ? 'The invite link is' : links.length + ' invite links are') +
      ' still on: with another account, ' + (one ? 'it lets' : 'they let') + ' them back in.'),
    el('p', {}, 'Turned off, ' + (one ? 'it stops' : 'they stop') + ' working for everybody who has not come in yet; ' +
      'whoever is in stays in.'),
    el('div', { class: 'actions' },
      button('Remove and turn off the link' + (one ? '' : 's'), 'danger', () => removePerson(p, m, who, links)),
      button('Remove, leave the link' + (one ? '' : 's') + ' on', null, () => removePerson(p, m, who, [])),
      button('Cancel', null, () => { leaving = null; render() }))))
}

function inviteRow(i) {
  const copy = el('button', { type: 'button' }, 'Copy')
  copy.addEventListener('click', async () => {
    try { await navigator.clipboard.writeText(linkOf(i)); copy.textContent = 'Copied' } catch { copy.textContent = 'Select it and copy' }
  })
  return el('div', { class: 'invite' },
    el('code', { class: 'secret' }, linkOf(i)),
    el('span', { class: 'meta' }, SEES[i.sees] + ' · until ' + day(i.expires_at) + ' · ' +
      (i.joined === 1 ? '1 person came in' : i.joined + ' people came in')),
    copy,
    el('button', { type: 'button', class: 'danger', onclick: () => change('k0_revoke_invite', { invite: i.id },
      'The link is off. Whoever came in with it stays.') }, 'Turn off'))
}

function peopleList(p) {
  if (p.fresh) return el('p', { class: 'empty' }, 'Save the project, then invite its people.')
  if (peopleTrouble) return el('p', { class: 'error' }, 'The people could not be read: ' + peopleTrouble)
  const mine = people.filter(m => m.space === p.uid)
  const links = linksOf(p.uid)
  return el('div', { class: 'people' },
    mine.length
      ? el('table', { class: 'list' },
        el('thead', {}, el('tr', {}, ['Name', 'Email', '', 'Sees', ''].map(h => el('th', {}, h)))),
        el('tbody', {}, mine.flatMap(m => personRow(p, m))))
      : el('p', { class: 'empty' }, 'Nobody yet. Whoever opens an invite link, signs in with Google and joins is in at once.'),
    links.map(inviteRow),
    el('div', { class: 'invite-new' },
      el('button', { type: 'button', onclick: () => change('k0_new_invite',
        { space: p.uid, sees: sees.get(p.uid) || 'all' },
        'The link is ready to send. It lasts 30 days and lets in whoever has it.') }, 'New invite link'),
      el('label', {}, 'Whoever comes in sees ', seesPicker(sees.get(p.uid) || 'all', 'What whoever comes in sees', v => sees.set(p.uid, v)))))
}

function projectCard(p) {
  const saveButton = el('button', { type: 'button', class: 'primary' }, 'Save')
  saveButton.addEventListener('click', () => save(p, saveButton))
  return el('section', { class: 'project' },
    el('input', { type: 'text', class: 'name', value: p.name, placeholder: 'Project name, e.g. the client',
      'aria-label': 'Project name', oninput: e => { p.name = e.target.value } }),
    el('h3', {}, 'Repositories'),
    repoList(p),
    el('h3', {}, 'Modules'),
    moduleList(p),
    el('h3', {}, 'Extra types'),
    typeList(p),
    el('h3', {}, 'Days before a request is validated by itself'),
    daysField(p),
    el('h3', {}, 'People'),
    peopleList(p),
    el('h3', {}, 'API & webhooks'),
    connectSection(p),
    el('div', { class: 'actions' }, saveButton,
      el('button', { type: 'button', class: 'danger', onclick: () => remove(p) }, p.fresh ? 'Discard' : 'Delete')))
}

function render() {
  const add = el('button', { type: 'button', class: 'primary', onclick: () => {
    projects.unshift({ uid: crypto.randomUUID(), name: '', repos: [], modules: [], types: [], days: '', fresh: true })
    message = null
    render()
  } }, 'New project')
  root.replaceChildren(header(person), el('main', { class: 'admin projects' },
    el('div', { class: 'head' }, el('h2', {}, 'Projects · ' + projects.filter(p => !p.fresh).length), add),
    el('p', { class: 'lead' }, 'A project is one client: the repositories its requests can land in, and the ' +
      'areas of the application it talks about. A repository belongs to one project only.'),
    message && message.error ? el('p', { class: 'error' }, message.error) : null,
    message && message.ok ? el('p', { class: 'ok' }, message.ok) : null,
    projects.length ? projects.map(projectCard) : el('p', { class: 'empty' }, 'No projects yet.')))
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

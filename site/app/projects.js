// Projects: a client's bucket of repositories, with its list of modules. A project is a `space`
// row in `records`; the repositories offered are the `project` rows each computer sends up, by
// name and git address only. Computers bring projects down and never write them.
import { api, el, gate, header } from './cloud.js'

const root = document.getElementById('root')
let person = null
let projects = [] // { uid, name, repos: [uid], modules: [{ name, hint }], fresh }
let repos = [] // { uid, name, remote }
let message = null

const ws = () => encodeURIComponent(person.workspace)

async function load() {
  const rows = await api('/rest/v1/records?select=kind,uid,data&deleted=is.false&kind=in.(space,project)' +
    '&workspace_id=eq.' + ws() + '&order=seq.asc')
  repos = rows.filter(r => r.kind === 'project')
    .map(r => ({ uid: r.uid, name: (r.data && r.data.name) || r.uid, remote: (r.data && r.data.remote) || '' }))
    .sort((a, b) => a.name.localeCompare(b.name))
  projects = rows.filter(r => r.kind === 'space').map(r => ({
    uid: r.uid,
    name: (r.data && r.data.name) || '',
    repos: Array.isArray(r.data && r.data.repos) ? r.data.repos : [],
    modules: Array.isArray(r.data && r.data.modules) ? r.data.modules : []
  })).sort((a, b) => a.name.localeCompare(b.name))
}

// Which project a repository is in already, other than `except`.
function takenBy(repo, except) {
  const p = projects.find(x => x.uid !== except && x.repos.includes(repo))
  return p ? (p.name || 'another project') : null
}

function documentOf(p) {
  return {
    name: p.name.trim(),
    repos: p.repos,
    modules: p.modules.map(m => ({ name: m.name.trim(), hint: (m.hint || '').trim() })).filter(m => m.name)
  }
}

async function save(p, button) {
  if (!p.name.trim()) { message = { error: 'A project needs a name.' }; return render() }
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
  if (!confirm('Delete the project “' + p.name + '”? Its repositories and stories stay as they are.')) return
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
    el('div', { class: 'actions' }, saveButton,
      el('button', { type: 'button', class: 'danger', onclick: () => remove(p) }, p.fresh ? 'Discard' : 'Delete')))
}

function render() {
  const add = el('button', { type: 'button', class: 'primary', onclick: () => {
    projects.unshift({ uid: crypto.randomUUID(), name: '', repos: [], modules: [], fresh: true })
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

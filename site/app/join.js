// Coming into a project with an invite link. The code is in the part of the address after the #, which
// no server is ever sent, and waits in this tab while the person is away signing in with Google.
// Opening the link only shows what it opens: whoever runs the project reads the name and email of who
// joins, so joining is a click, also for somebody who is signed in already.
import { api, clientOf, el, emailIn, handleReturn, header, invitation, LABELS, me, signIn, SignedOut, token } from './cloud.js'

const root = document.getElementById('root')
const KEPT = 'k0.cloud.invite'
let kept = null // where there is no storage, until the page is left

function codeOf() {
  const there = /^#([0-9a-f]{40})$/.exec(location.hash)
  try {
    if (there) sessionStorage.setItem(KEPT, there[1])
    else kept = sessionStorage.getItem(KEPT)
  } catch {}
  return there ? there[1] : kept
}
function forget() {
  try { sessionStorage.removeItem(KEPT) } catch {}
  history.replaceState(null, '', location.pathname)
}

const show = (person, ...body) => root.replaceChildren(header(person), el('main', { class: 'gate' }, ...body))
const trouble = (person, words) => show(person, el('h1', {}, 'You cannot come in'), el('p', { class: 'error' }, words))

const WHO_READS = 'The other people of the project read your name and what you write. '
const privacy = () => el('a', { href: '/privacy.html' }, 'Privacy')

async function join(code) {
  try {
    const joined = await api('/rest/v1/rpc/k0_join', { method: 'POST', body: { code } })
    forget()
    const person = await me()
    if (joined.own) {
      return show(person, el('h1', {}, 'This is your own project'),
        el('p', {}, 'The link works. Send it to the people of “' + joined.name + '”.'))
    }
    show(person, ...clientOf(person.projects))
  } catch (e) {
    if (e instanceof SignedOut) return start()
    // Who they are is asked only of somebody who is in: k0 takes it for a request to be let in.
    trouble({}, e.message)
  }
}

function askToJoin(code, about, email) {
  const yes = el('button', { class: 'primary' }, 'Join the project')
  yes.addEventListener('click', () => { yes.disabled = true; join(code) })
  show({ email }, el('h1', {}, about.name),
    el('p', {}, 'Whoever sent you this link is inviting you to this project' +
      (email ? ', and you are signed in as ' + email : '') + '. Nobody has to approve you.'),
    el('p', {}, 'If you join, whoever runs the project reads your name and your email address. ' + WHO_READS, privacy()),
    el('div', { class: 'providers' }, yes),
    el('p', { class: 'empty' }, 'You did not expect it? Close this page: nobody is told that you opened it.'))
}

async function start() {
  const code = codeOf()
  const problem = await handleReturn()
  if (!code) return trouble(null, 'This address has no invitation in it. Open the whole link you were sent.')

  let about
  try { about = await invitation(code) } catch (e) { return trouble(null, e.message) }
  const t = await token()
  // A link that no longer works lets nobody new in, so asking tells nobody anything: somebody who is
  // in already still is, and anybody else reads why not.
  if (t) return about.trouble ? join(code) : askToJoin(code, about, emailIn(t))
  if (about.trouble) return trouble(null, about.trouble)
  show(null, el('h1', {}, about.name),
    el('p', {}, 'Whoever sent you this link is inviting you to this project. Sign in, then say whether you join: ' +
      'nobody has to approve you.'),
    problem ? el('p', { class: 'error' }, problem) : null,
    el('div', { class: 'providers' },
      el('button', { class: 'primary', onclick: () => signIn('google') }, LABELS.google)),
    el('p', { class: 'empty' }, 'If you join, whoever runs the project reads your name and your email address. ' + WHO_READS, privacy()))
}

// Another link opened in the same tab changes only what is after the #.
addEventListener('hashchange', () => { if (/^#[0-9a-f]{40}$/.test(location.hash)) location.reload() })
start().catch(e => trouble(null, e.message))

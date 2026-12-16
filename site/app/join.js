// Coming into a project with an invite link. The code is in the part of the address after the #, which
// no server is ever sent, and waits in this tab while the person is away signing in with Google.
import { api, clientOf, el, handleReturn, header, invitation, LABELS, me, signIn, SignedOut, token } from './cloud.js'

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

async function start() {
  const code = codeOf()
  const problem = await handleReturn()
  if (!code) return trouble(null, 'This address has no invitation in it. Open the whole link you were sent.')

  if (await token()) {
    try {
      const joined = await api('/rest/v1/rpc/k0_join', { method: 'POST', body: { code } })
      forget()
      const person = await me()
      if (joined.own) {
        return show(person, el('h1', {}, 'This is your own project'),
          el('p', {}, 'The link works. Send it to the people of “' + joined.name + '”.'))
      }
      return show(person, ...clientOf(person.projects))
    } catch (e) {
      // Who they are is asked only of somebody who is in: k0 takes it for a request to be let in.
      if (!(e instanceof SignedOut)) return trouble({}, e.message)
    }
  }

  let about
  try { about = await invitation(code) } catch (e) { return trouble(null, e.message) }
  if (about.trouble) return trouble(null, about.trouble)
  show(null, el('h1', {}, about.name),
    el('p', {}, 'You are invited to this project. Sign in and you are in: nobody has to approve you.'),
    problem ? el('p', { class: 'error' }, problem) : null,
    el('div', { class: 'providers' },
      el('button', { class: 'primary', onclick: () => signIn('google') }, LABELS.google)),
    el('p', { class: 'empty' }, 'The people of the project read your name and what you write, and whoever invited you ' +
      'your email address too. ', el('a', { href: '/privacy.html' }, 'Privacy')))
}

// Another link opened in the same tab changes only what is after the #.
addEventListener('hashchange', () => { if (/^#[0-9a-f]{40}$/.test(location.hash)) location.reload() })
start().catch(e => trouble(null, e.message))

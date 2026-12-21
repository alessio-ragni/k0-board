// ── The emails k0 Cloud sends ────────────────────────────────────────────────
// Four moments, and nothing else: somebody leaves their address on k0-board.com, somebody opens k0
// and waits to be let in, somebody comes into a project with an invite, and somebody reports a problem
// with k0. The first gets a line
// saying they are on the list; the person who runs k0 gets told about the first two, so nobody waits
// for an approval nobody knows is pending. The third goes to the owner of that project, and asks
// nothing of them. The fourth goes to whoever runs k0, once for each problem. A client is never written to.
//
// The database calls this (see the migration that adds `k0_notify`) with a shared secret, so it is
// deployed without JWT verification and checks that secret instead. The address that receives the
// notices (K0_NOTIFY_EMAIL, and K0_REPORTS_EMAIL for the problems when it is another one) and the Resend
// key are Supabase secrets: none of them is in this repository.

const RESEND = 'https://api.resend.com/emails'
const FROM = 'k0 <hello@mail.k0-board.com>'
const REPLY_TO = 'hello@k0-board.com'

const escape = (t) => String(t ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c])

async function send(to, subject, text, html) {
  const res = await fetch(RESEND, {
    method: 'POST',
    headers: { authorization: `Bearer ${Deno.env.get('RESEND_API_KEY')}`, 'content-type': 'application/json' },
    body: JSON.stringify({ from: FROM, to: [to], reply_to: REPLY_TO, subject, text, html }),
  })
  if (!res.ok) throw new Error(`Resend said ${res.status}: ${await res.text()}`)
}

const page = (body) => `<div style="font-family:system-ui,sans-serif;font-size:16px;line-height:1.55;color:#2b2b2b;max-width:560px">${body}
<p style="color:#7d7869;font-size:13px">k0 — the board that knows which Claude Code session needs you · <a href="https://k0-board.com" style="color:#7d7869">k0-board.com</a></p></div>`

Deno.serve(async (req) => {
  if (req.method !== 'POST') return new Response('POST only', { status: 405 })
  if (req.headers.get('x-k0-hook') !== Deno.env.get('K0_HOOK_SECRET')) return new Response('no', { status: 401 })
  const { kind, email, note, name, provider, project, owner: projectOwner, key, from, address } = await req.json().catch(() => ({}))
  const owner = Deno.env.get('K0_NOTIFY_EMAIL')
  const reports = Deno.env.get('K0_REPORTS_EMAIL') || owner
  try {
    if (kind === 'access_request' && email) {
      await send(
        email,
        'You are on the k0 list',
        'Thanks for asking for k0. Accounts open one at a time while k0 Cloud grows, and you will hear from us when yours is ready.\n\n— k0, https://k0-board.com',
        page('<p>Thanks for asking for k0.</p><p>Accounts open one at a time while k0 Cloud grows, and you will hear from us when yours is ready.</p>'),
      )
      if (owner) {
        await send(owner, `k0: ${email} asked for early access`, `${email} asked for early access.\n\n${note || '(no note)'}\n\nhttps://k0-board.com/app/admin.html`,
          page(`<p><strong>${escape(email)}</strong> asked for early access.</p><p>${escape(note) || '<em>No note.</em>'}</p><p><a href="https://k0-board.com/app/admin.html">Open the admin page</a></p>`))
      }
    } else if (kind === 'account' && owner) {
      await send(owner, `k0: ${email || name} signed in and is waiting to be let in`,
        `${name || ''} <${email}> signed in with ${provider || 'a provider'} and is waiting for approval.\n\nhttps://k0-board.com/app/admin.html`,
        page(`<p><strong>${escape(name)}</strong> &lt;${escape(email)}&gt; signed in with ${escape(provider)} and is waiting for approval.</p><p><a href="https://k0-board.com/app/admin.html">Approve on the admin page</a></p>`))
    } else if (kind === 'joined' && projectOwner) {
      const who = name || email
      await send(projectOwner, `k0: ${who} joined ${project}`,
        `${name || ''} <${email}> joined the project ${project} with your invite link.\n\nhttps://k0-board.com/app/projects.html`,
        page(`<p><strong>${escape(name)}</strong> &lt;${escape(email)}&gt; joined the project <strong>${escape(project)}</strong> with your invite link.</p><p><a href="https://k0-board.com/app/projects.html">See who is in it</a></p>`))
    } else if (kind === 'problem' && reports) {
      const who = name || email
      const link = `https://k0-board.com/app/requests.html#${address}`
      await send(reports, `k0: ${key}, a problem reported by ${who}`,
        `${name || ''} <${email}> reported a problem from ${from}.\n\n${note || '(no note)'}\n\n${key}: ${link}`,
        page(`<p><strong>${escape(name)}</strong> &lt;${escape(email)}&gt; reported a problem from ${escape(from)}.</p><p style="white-space:pre-wrap">${escape(note) || '<em>No note.</em>'}</p><p><a href="${escape(link)}">Open ${escape(key)}</a></p>`))
    }
    return new Response('ok')
  } catch (err) {
    return new Response(String(err.message || err), { status: 502 })
  }
})

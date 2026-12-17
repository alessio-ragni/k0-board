// ── Where webhooks leave from ────────────────────────────────────────────────
// The database writes and signs what a webhook sends (k0_webhook_send), and this carries it to the
// address. Not the database itself, for two reasons: its own HTTP client follows redirects, so an
// address could pass a signed message on to a place nobody checked; and it would be calling, from
// inside its own network, wherever somebody outside told it to.
//
// What goes back is the number of the answer and nothing else. Called with the same shared secret as
// `notify`, so it is deployed without JWT verification too.

const PATIENCE = 5000

Deno.serve(async (req) => {
  if (req.method !== 'POST') return new Response('POST only', { status: 405 })
  const secret = Deno.env.get('K0_HOOK_SECRET')
  if (!secret || req.headers.get('x-k0-hook') !== secret) return new Response('no', { status: 401 })
  const { url, headers, body } = await req.json().catch(() => ({}))
  if (!url || typeof body !== 'string') return new Response('url and body', { status: 400 })
  try {
    const res = await fetch(url, { method: 'POST', headers, body, redirect: 'manual', signal: AbortSignal.timeout(PATIENCE) })
    await res.body?.cancel()
    return Response.json({ status: res.status })
  } catch (err) {
    return Response.json({ problem: err?.name === 'TimeoutError' ? 'timeout' : 'unreachable' })
  }
})

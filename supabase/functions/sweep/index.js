// ── The logs of the problems reported, seven days later ──────────────────────
// A file goes only through Storage's own API: with SQL its row would go and the file would stay. So
// the database says which are due (k0_sweep_reports, every hour), this takes them away, and then tells
// the database (k0_reports_swept), which lets every computer know. When anything goes wrong in between
// nothing is told, and the next hour asks for them again.
//
// Called with the same shared secret as `notify`, so it is deployed without JWT verification too.

Deno.serve(async (req) => {
  if (req.method !== 'POST') return new Response('POST only', { status: 405 })
  const secret = Deno.env.get('K0_HOOK_SECRET')
  if (!secret || req.headers.get('x-k0-hook') !== secret) return new Response('no', { status: 401 })
  const { paths } = await req.json().catch(() => ({}))
  if (!Array.isArray(paths) || !paths.length) return new Response('paths', { status: 400 })
  const url = Deno.env.get('SUPABASE_URL')
  const key = Deno.env.get('SUPABASE_SERVICE_ROLE_KEY')
  const headers = { apikey: key, authorization: `Bearer ${key}`, 'content-type': 'application/json' }
  // One that never arrived is not an error for Storage: it only is not in the answer.
  const gone = await fetch(`${url}/storage/v1/object/ticket-attachments`, {
    method: 'DELETE', headers, body: JSON.stringify({ prefixes: paths }),
  })
  if (!gone.ok) return new Response(`Storage said ${gone.status}`, { status: 502 })
  await gone.body?.cancel()
  const told = await fetch(`${url}/rest/v1/rpc/k0_reports_swept`, { method: 'POST', headers, body: JSON.stringify({ paths }) })
  return told.ok ? new Response('ok') : new Response(`the database said ${told.status}`, { status: 502 })
})

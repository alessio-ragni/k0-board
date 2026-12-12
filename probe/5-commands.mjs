// Which built-in commands do something without a terminal. Each one is sent as a message, and
// what comes back before the turn ends is written down.
import { Claude } from './claude.mjs'
import { randomUUID } from 'node:crypto'
import { writeFileSync } from 'node:fs'
const cwd = process.argv[2], id = randomUUID()
const c = new Claude({ cwd, args: ['--allow-dangerously-skip-permissions', '--permission-mode', 'default', '--session-id', id, '-n', 'k0-desk-commands', '--model', 'haiku'], log: new URL('./out/5-commands.jsonl', import.meta.url).pathname })
c.onRequest = (r) => (r.subtype === 'can_use_tool' ? { behavior: 'deny', message: 'probe' } : null)
const init = await c.control({ subtype: 'initialize', hooks: {} })
const known = new Set((init?.response?.commands ?? []).map((x) => x.name))
const tries = ['help', 'status', 'context', 'cost', 'usage', 'model', 'model sonnet', 'effort', 'fast', 'rename k0-desk-renamed', 'config', 'doctor', 'mcp', 'agents', 'memory', 'permissions', 'hooks', 'output-style', 'color', 'focus', 'recap', 'reload-skills', 'reload-plugins', 'autocompact', 'export', 'add-dir /tmp', 'resume', 'login', 'logout', 'theme', 'vim', 'ide', 'terminal-setup', 'list-agents', 'extra-usage', 'usage-credits', 'compact', 'clear', 'exit']
const rows = []
c.say('Reply with exactly: ready')
let from = (await c.until((m) => m.type === 'result'))?.i + 1
for (const t of tries) {
  if (t === 'logout') { rows.push({ cmd: t, skipped: 'would log out' }); continue }
  const before = c.msgs.length
  const at = c.say(`/${t}`)
  const r = await c.until((m) => m.type === 'result', 45000, from)
  const between = c.msgs.slice(before, r ? r.i : c.msgs.length).map(({ m }) => m)
  const said = between.filter((m) => m.type === 'assistant').flatMap((m) => m.message.content).filter((b) => b.type === 'text').map((b) => b.text).join(' ')
  const sys = between.filter((m) => m.type === 'system').map((m) => m.subtype)
  const locals = between.filter((m) => m.type === 'user' && typeof m.message?.content === 'string').map((m) => m.message.content.slice(0, 300))
  rows.push({ cmd: t, listed: known.has(t.split(' ')[0]), ms: r ? Math.round(r.at - at) : null, subtype: r?.m.subtype, is_error: r?.m.is_error, result: String(r?.m.result ?? '').slice(0, 300), said: said.slice(0, 200), sys, locals, exited: c.code !== undefined })
  console.log(JSON.stringify(rows.at(-1)))
  if (!r) break
  from = r.i + 1
}
writeFileSync(new URL('./out/5-commands.json', import.meta.url).pathname, JSON.stringify(rows, null, 1))
await c.close()
console.log('ID', id)

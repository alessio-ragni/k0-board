// How big the context really is, and whether the commands that take a value work without a
// terminal. It needs a folder to run in and a scratch CLAUDE_CONFIG_DIR: `/autocompact` writes in
// the settings it finds. No message reaches a model.
//   CLAUDE_CONFIG_DIR=$(mktemp -d) node probe/6-context.mjs <folder>
import { Claude } from './claude.mjs'
import { randomUUID } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
const home = process.env.CLAUDE_CONFIG_DIR
if (!home) throw new Error('A scratch CLAUDE_CONFIG_DIR, please: this changes settings.')
const settings = () => (existsSync(home + '/settings.json') ? readFileSync(home + '/settings.json', 'utf8') : 'none')
const c = new Claude({ cwd: process.argv[2], args: ['--session-id', randomUUID(), '--model', 'opus'] })
const init = await c.control({ subtype: 'initialize', hooks: {} })
console.log('commands', JSON.stringify(init?.response?.commands?.filter((x) => ['autocompact', 'effort', 'model'].includes(x.name))))
const usage = async (when) => {
  const a = await c.control({ subtype: 'get_context_usage', detail: 'summary' })
  const r = a?.response ?? {}
  console.log(when, a?.subtype, a?.error ?? '', JSON.stringify(Object.fromEntries(Object.entries(r).filter(([, v]) => typeof v !== 'object'))), Object.keys(r).join(' '))
}
await usage('at start')
let from = 0
for (const said of ['/autocompact 500k', '/autocompact 1m', '/autocompact 50k', '/autocompact auto', '/autocompact', '/effort high']) {
  c.say(said)
  const r = await c.until((m) => m.type === 'result', 30000, from)
  if (!r) { console.log(said, 'no answer', c.err.slice(0, 300)); break }
  from = r.i + 1
  console.log(said, '→', r.m.subtype, r.m.is_error, String(r.m.result).slice(0, 300), '| settings:', settings().replace(/\s+/g, ' '))
  await usage('after')
}
await c.close()

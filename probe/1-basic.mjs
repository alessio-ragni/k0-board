import { Claude, sleep } from './claude.mjs'
import { randomUUID } from 'node:crypto'
import { readFileSync, existsSync } from 'node:fs'
import { homedir } from 'node:os'
const cwd = process.argv[2], id = randomUUID()
const c = new Claude({ cwd, args: ['--allow-dangerously-skip-permissions', '--permission-mode', 'plan', '--chrome', '--session-id', id, '-n', 'k0-desk-probe', '--model', 'haiku'], log: new URL('./out/1-basic.jsonl', import.meta.url).pathname })
c.onRequest = (r) => { console.log('REQUEST', r.subtype, r.tool_name); return null }
const init = await c.control({ subtype: 'initialize', hooks: {} })
console.log('initialize', Math.round(performance.now() - c.t0), 'ms', init?.subtype, Object.keys(init?.response ?? {}))
const f = `${homedir()}/.claude/sessions/${c.p.pid}.json`
console.log('session file', existsSync(f) ? readFileSync(f, 'utf8') : 'NONE')
const s1 = c.say('Reply with exactly: one')
const d1 = await c.until((m) => m.type === 'stream_event' && m.event?.type === 'content_block_delta'); console.log('first delta after', Math.round(d1?.at - s1), 'ms')
const r1 = await c.until((m) => m.type === 'result'); console.log('result1', r1?.m.result, Math.round(r1?.at - s1))
console.log('session file', existsSync(f) ? readFileSync(f, 'utf8') : 'NONE')
const s2 = c.say('And what did you just say? One word.')
const r2 = await c.until((m) => m.type === 'result', 60000, r1.i + 1); console.log('result2', r2?.m.result, Math.round(r2?.at - s2))
await sleep(3000); console.log('footprint idle', c.footprint(), 'MB')
console.log('types', [...new Set(c.msgs.map(({ m }) => [m.type, m.subtype, m.event?.type].filter(Boolean).join('/')))])
const t = performance.now(); console.log('exit', await c.close(), Math.round(performance.now() - t), 'ms'); console.log(c.err.slice(0, 500)); console.log('ID', id)

import { Claude, sleep } from './claude.mjs'
import { randomUUID } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { deflateSync, crc32 } from 'node:zlib'
const cwd = process.argv[2], id = randomUUID()
const c = new Claude({ cwd, args: ['--allow-dangerously-skip-permissions', '--permission-mode', 'plan', '--session-id', id, '-n', 'k0-desk-probe-2', '--model', 'sonnet', '--strict-mcp-config'], log: new URL('./out/2-cards.jsonl', import.meta.url).pathname })
const status = () => { const s = JSON.parse(readFileSync(`${homedir()}/.claude/sessions/${c.p.pid}.json`, 'utf8')); return `${s.status}/${s.waitingFor ?? ''}` }
let pending = []
c.onRequest = (r, rid) => { pending.push([rid, r]); console.log('  REQUEST', r.subtype, r.tool_name, JSON.stringify(r).slice(0, 700)); return null }
const ask = async () => { const x = await c.until((m) => m.type === 'control_request' && !m.seen); if (!x) return null; x.m.seen = 1; await sleep(1200); console.log('  session file says', status()); return [x.m.request_id, x.m.request] }
let from = 0
const result = async (ms) => { const r = await c.until((m) => m.type === 'result' && !m.seen, ms); if (r) { r.m.seen = 1; console.log('RESULT', r.m.subtype, JSON.stringify(r.m.result ?? r.m.errors)?.slice(0, 250), 'denials', r.m.permission_denials?.length) } else console.log('NO RESULT'); return r }
await c.control({ subtype: 'initialize', hooks: {} })

console.log('--- question')
c.say('Use the AskUserQuestion tool now to ask me one question: which colour, with options Red and Blue. Then just repeat my answer.')
let [rid, r] = await ask()
c.answer(rid, { behavior: 'allow', updatedInput: { ...r.input, answers: { [r.input.questions[0].question]: 'a free text: turchese, però scuro' } } })
await result()

console.log('--- plan')
c.say('sum.js has a bug: add subtracts. Write a two-line plan for fixing it and present it with ExitPlanMode. Do not ask questions.')
for (;;) { const a = await ask(); if (!a) break; [rid, r] = a; if (r.tool_name === 'ExitPlanMode') break; c.answer(rid, { behavior: 'allow', updatedInput: r.input }) }
console.log('  plan input keys', Object.keys(r.input))
c.answer(rid, { behavior: 'allow', updatedInput: r.input })
// after approval: edits ask for permission
const t = (async () => { for (;;) { const a = await ask(); if (!a) return; c.answer(a[0], { behavior: 'allow', updatedInput: a[1].input }) } })()
await result()
console.log('  sum.js:', readFileSync(cwd + '/sum.js', 'utf8').trim())
console.log('  mode now', [...c.msgs].reverse().find(({ m }) => m.permissionMode)?.m.permissionMode)

console.log('--- set mode'); console.log(JSON.stringify(await c.control({ subtype: 'set_permission_mode', mode: 'bypassPermissions' })).slice(0, 300))
console.log('--- image')
const W = 64, raw = Buffer.alloc((W * 3 + 1) * W); for (let y = 0; y < W; y++) for (let x = 0; x < W; x++) raw.set([20, 160, 40], y * (W * 3 + 1) + 1 + x * 3)
const chunk = (t, d) => { const b = Buffer.concat([Buffer.from(t), d]), l = Buffer.alloc(4), k = Buffer.alloc(4); l.writeUInt32BE(d.length); k.writeUInt32BE(crc32(b)); return Buffer.concat([l, b, k]) }
const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(W, 0); ihdr.writeUInt32BE(W, 4); ihdr.set([8, 2, 0, 0, 0], 8)
const png = Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]).toString('base64')
c.say([{ type: 'image', source: { type: 'base64', media_type: 'image/png', data: png } }, { type: 'text', text: 'What colour is this image? One word.' }]); await result()

console.log('--- interrupt')
c.say('Write a 2000 word essay about sand.'); await c.until((m) => m.type === 'stream_event' && m.event?.delta?.type === 'text_delta' && !m.seen && (m.seen = 1), 60000, c.msgs.length)
await sleep(800); let t0 = performance.now(); console.log(JSON.stringify(await c.control({ subtype: 'interrupt' })).slice(0, 300), Math.round(performance.now() - t0), 'ms'); await result(20000)

console.log('--- message while working')
c.say('Run `sleep 4` in Bash, then say: done sleeping.'); await sleep(3000); c.say('Also add the word PINEAPPLE to your final answer.'); await result(); await result(8000)

console.log('--- background')
c.say('Start `sleep 25` with Bash run_in_background true, then say: started. Do not wait for it.'); await result(); await sleep(1500)
console.log('  session file', status(), 'state msgs', JSON.stringify(c.msgs.filter(({ m }) => /task|background|state/.test(m.subtype ?? '')).map(({ m }) => m.subtype + ':' + (m.status ?? m.state ?? ''))))
await c.until((m) => m.type === 'result' && !m.seen, 45000); await result(3000)
console.log('kinds', [...new Set(c.msgs.map(({ m }) => [m.type, m.subtype].filter(Boolean).join('/')))].join(' '))
console.log('footprint', c.footprint()); console.log('exit', await c.close()); console.log('ID', id); process.exit(0)

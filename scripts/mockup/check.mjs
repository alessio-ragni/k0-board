// Is the mockup (docs/mockup) still k0? Compares the two, word for word and colour for colour, and
// says what parts them. `cargo test` runs it (app/tests/mockup.rs), and so does /release-dev.
//
//   node scripts/mockup/check.mjs [--root <repository>]
//
// It sees a screen nobody drew, a name, a key or a colour that changed, and a feature that does not
// say what becomes of it on one of the devices. It cannot see whether a drawing looks like k0: for
// that, put k0's own photographs beside it (K0_DESK_SHOTS, README).
import fs from 'node:fs'
import path from 'node:path'
import vm from 'node:vm'
import { fileURLToPath } from 'node:url'

const at = process.argv.indexOf('--root')
const root = at > 0 ? path.resolve(process.argv[at + 1]) : path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..')
const read = f => fs.readFileSync(path.join(root, f), 'utf8').replace(/\r\n/g, '\n')
const wrong = []
const same = (what, k0, mockup) => { if (JSON.stringify(k0) !== JSON.stringify(mockup)) wrong.push(`${what}: k0 has ${JSON.stringify(k0)}, the mockup ${JSON.stringify(mockup)}`) }
const part = (text, from, to, where) => { const a = text.indexOf(from), z = a < 0 ? -1 : text.indexOf(to, a); if (z < 0) { wrong.push(`${where}: “${from}” is not there any more. Change scripts/mockup/check.mjs with it.`); return '' } return text.slice(a, z) }

const { K0, FEATURES, LEFT_OUT } = vm.runInNewContext(`${read('docs/mockup/k0.js')}\n${read('docs/mockup/features.js')}\n;({ K0, FEATURES, LEFT_OUT })`)
const look = read('app/src/look.rs'), boardLook = read('board/src/look.rs'), logic = read('board/src/logic.rs'), wire = read('engine/src/wire.rs'), desk = read('app/src/desk.rs'), view = read('app/src/session_view.rs')
const ahead = new Set(K0.ahead.map(a => a.id))
// Something the mockup does before k0. While k0 has not caught up it has to be on the list, and
// once it has the line is taken away.
const waits = (id, done, what) => {
  if (!done && !ahead.has(id)) wrong.push(`${what}: the mockup has it and k0 does not. If that is on purpose, say so in K0.ahead (${id}).`)
  if (done && ahead.has(id)) wrong.push(`${what}: k0 has it now. Take “${id}” out of K0.ahead in docs/mockup/k0.js.`)
}

// ── States ─────────────────────────────────────────────────────────────────
const BOARD = { ask:'ASK', approve:'PLANNED', turn:'IDLE', work:'WORKING', planning:'PLANNING' }, PHASE = { stopped:'Stopped', ask:'Answer', approve:'Approval', turn:'Idle', work:'Working', off:'Off' }
const status = part(boardLook, 'pub fn status_colour(', '\n}', 'board/src/look.rs'), label = part(logic, 'pub fn label', '\n}', 'board/src/logic.rs')
const stand = part(look, 'pub fn status(', '\n}', 'app/src/look.rs'), stateName = part(look, 'pub fn state_name', '\n}', 'app/src/look.rs')
// One table of colours, the board's. `"POSTPONED" | "OUT" => 0x…`: a line may hold more than one.
const colourOf = s => '#' + status.split('\n').find(l => l.includes(`"${s}"`) && l.includes('=> 0x'))?.match(/0x(\w{6})/)?.[1]
for (const [k, s] of Object.entries(BOARD)) {
  same(`the colour for ${s}`, colourOf(s), K0.states[k].colour)
  same(`the board's name for ${s}`, label.match(new RegExp(`"${s}" => "([^"]+)"`))?.[1], K0.states[k].name)
}
for (const [k, s] of Object.entries({ done:'COMPLETED', postponed:'POSTPONED', discarded:'DISCARDED' })) same(`the colour of a note ${k}`, colourOf(s), K0.notes[k])
same('the colour of a session that stopped', colourOf('STOPPED'), K0.states.stopped.colour)
same('the colour of a story nobody began', '#' + status.match(/_ => 0x(\w{6})/)?.[1], K0.states.off.colour)
for (const [k, p] of Object.entries(PHASE)) {
  const says = stand.split('\n').find(l => l.includes(`Stand::${p} `))?.match(/=> "(\w+)"/)?.[1]
  same(`what a session's colour says when ${p}`, says, k === 'stopped' ? 'STOPPED' : k === 'off' ? 'BACKLOG' : BOARD[k])
  const name = stateName.match(new RegExp(`Stand::${p} => "([^"]+)"`))?.[1]
  if (k === 'ask') waits('needs-answer', name === K0.states.ask.name, 'one name for the red state')
  else if (k !== 'off') same(`a session's name when ${p}`, name, K0.states[k].name)
}
waits('approval-colour', colourOf('PLANNED') === K0.states.approve.colour, 'orange for plans and permissions in a session')

// ── Paper, days, modes ─────────────────────────────────────────────────────
const paint = part(look, 'pub fn paint', '\n}\n', 'app/src/look.rs').split('} else {'), hex = v => '0x' + v.slice(1)
for (const [ix, theme] of [[0, 'dark'], [1, 'light']]) for (const [k, v] of Object.entries(K0.paper[theme])) {
  if (k.startsWith('note')) { if (!look.includes(hex(v))) wrong.push(`the ${theme} ${k}: the mockup has ${v}, and app/src/look.rs does not`); continue }
  same(`${theme} ${k}`, '#' + paint[ix]?.match(new RegExp(`c\\.${k} = rgb\\(0x(\\w{6})\\)`))?.[1], v)
}
for (const [k, v] of Object.entries(K0.days)) same(`the colour of a day ${k}`, '#' + look.match(new RegExp(`pub fn ${k}\\(\\)[^}]*?0x(\\w{6})`))?.[1], v)
const darkBoard = part(boardLook, 'if dark {', '} else {', 'board/src/look.rs').match(/bg: c\(0x(\w{6})\)/)?.[1]
waits('dark-board', ['background', 'title_bar'].some(k => K0.paper.dark[k] === '#' + darkBoard), 'a dark board in the colours of the sessions')
const MODE = { plan:'Plan', ask:'Ask', edits:'Edits', free:'Free' }, modeColour = part(look, 'pub fn mode(', '\n}', 'app/src/look.rs')
same('how many modes there are', +(wire.match(/ALL: \[Mode; (\d+)\]/)?.[1] ?? 0), Object.keys(K0.modes).length)
for (const [k, m] of Object.entries(MODE)) {
  const c = modeColour.match(new RegExp(`Mode::${m} => Some\\(rgb\\(0x(\\w{6})\\)`))?.[1]
  same(`mode ${m}`, [wire.match(new RegExp(`Mode::${m} => "(\\w+)"`))?.[1], [...wire.matchAll(new RegExp(`Mode::${m} => "([^"]+)"`, 'g'))][1]?.[1], c ? '#' + c : null], [K0.modes[k].flag, K0.modes[k].name, K0.modes[k].colour])
}
same('the types of a story', [...part(read('core/src/db.rs'), 'pub const STORY_TYPES', ';\n', 'core/src/db.rs').replace(/^[^=]*=/, '').matchAll(/"(\w+)"/g)].map(m => m[1]), [...K0.types])
const tcolour = Object.fromEntries(Object.entries({ ...BOARD, done:'COMPLETED', out:'OUT' }).map(([k, v]) => [v, k])), pills = part(read('board/src/tickets.rs'), 'fn pill(', '};', 'board/src/tickets.rs')
const rest = tcolour[pills.match(/_ => "(\w+)"/)?.[1]], coloured = Object.fromEntries([...pills.matchAll(/^\s+("[^=]+) => "(\w+)"/gm)].flatMap(m => [...m[1].matchAll(/"([^"]+)"/g)].map(x => [x[1], tcolour[m[2]]])))
same('the states of a ticket', [...part(read('core/src/tickets.rs'), 'pub const STATUSES', ';\n', 'core/src/tickets.rs').replace(/^[^=]*=/, '').matchAll(/"([^"]+)"/g)].map(m => [m[1], coloured[m[1]] ?? rest]).sort(), Object.entries(K0.tickets).sort())
// How many words a title has, wherever it is counted.
const words = +read('core/src/names.rs').match(/TITLE_WORDS: usize = (\d+)/)?.[1]
for (const [where, n] of Object.entries({
  'board/src/logic.rs': read('board/src/logic.rs').match(/TITLE_WORDS: usize = (\d+)/)?.[1],
  'mobile/app/lib/home.dart': read('mobile/app/lib/home.dart').match(/words\.take\((\d+)\)/)?.[1],
  'docs/mockup/page.js': read('docs/mockup/page.js').match(/\.slice\(0, (\d+)\)\.map\(w => w\[0\]/)?.[1],
  'docs/cloud-api.md': read('docs/cloud-api.md').match(/at most (\d+) words/)?.[1],
})) same(`the words of a title in ${where}`, words, +n)
same('the efforts', [...part(wire, 'pub const EFFORTS', ';\n', 'engine/src/wire.rs').replace(/^[^=]*=/, '').matchAll(/"(\w+)"/g)].map(m => m[1]), [...K0.efforts])

// ── Steps, keys, words ─────────────────────────────────────────────────────
same('the steps of a story', [...view.matchAll(/Step \{ number: "(\d)", name: "(\w+)", command: "[^"]+", key: "([^"]+)", optional: (\w+), about: "([^"]+)" \}/g)].map(m => [m[1], m[2], m[3], m[4] === 'true', m[5]]), K0.steps.map(s => [s.number, s.name, s.key, s.optional, s.about]))
const keys = [...part(desk, 'pub const SHORTCUTS', '\n];', 'app/src/desk.rs').matchAll(/^\s+\("([^"]+)", "/gm)].map(m => m[1])
for (const k of keys) if (!(k in K0.shortcuts)) wrong.push(`the key ${k} is new in k0: give it its word in K0.shortcuts, and its place in the mockup`)
for (const k of Object.keys(K0.shortcuts)) if (!keys.includes(k)) wrong.push(`the key ${k} is gone from k0, and is still in K0.shortcuts`)
const rust = dir => fs.readdirSync(path.join(root, dir), { recursive:true }).filter(f => String(f).endsWith('.rs')).map(f => read(path.join(dir, String(f)))).join('\n')
const source = rust('app/src') + rust('board/src'), drawn = fs.readdirSync(path.join(root, 'docs/mockup')).filter(f => f.endsWith('.js') && f !== 'k0.js').map(f => read('docs/mockup/' + f)).join('\n')
for (const w of K0.words) {
  if (!source.includes(w)) wrong.push(`“${w}” is not written anywhere in k0 any more: what does it say now?`)
  if (!drawn.includes(w)) wrong.push(`“${w}” is in K0.words, and the mockup does not show it`)
}
waits('filled-buttons', /\.label\("Next question[^"]*"\)\s*\.primary\(\)/.test(read('app/src/asks.rs')), 'a filled Next question')

// ── k0 Mobile ──────────────────────────────────────────────────────────────
const phone = read('mobile/app/lib/look.dart'), talk = read('mobile/app/lib/talk.dart'), app = fs.readdirSync(path.join(root, 'mobile/app/lib')).filter(f => f.endsWith('.dart')).map(f => read('mobile/app/lib/' + f)).join('\n')
for (const [k, s] of Object.entries(K0.states)) {
  const m = phone.match(new RegExp(`\\b${k}\\('([^']+)', Color\\(0xff(\\w{6})\\)`))
  same(`k0 Mobile's ${k}`, [m?.[1], '#' + m?.[2]], [k === 'off' ? 'Asleep' : s.name, s.colour])
}
for (const m of Object.values(K0.modes)) if (m.colour) same(`k0 Mobile's mode ${m.name}`, '#' + phone.match(new RegExp(`'${m.flag}': Color\\(0xff(\\w{6})\\)`))?.[1], m.colour)
const DART = { background:'background', foreground:'foreground', muted:'muted', muted_foreground:'mutedForeground', border:'border', accent:'accent', title_bar:'titleBar', note:'note', note_edge:'noteEdge' }
for (const theme of ['light', 'dark']) {
  const paper = part(phone, `static const ${theme} = Paper(`, ');', 'mobile/app/lib/look.dart')
  for (const [k, v] of Object.entries(K0.paper[theme])) if (DART[k]) same(`k0 Mobile's ${theme} ${k}`, '#' + paper.match(new RegExp(`\\b${DART[k]}: Color\\(0xff(\\w{6})\\)`))?.[1], v)
}
// The steps the mockup keeps to the Mac (`HERE`, docs/mockup/mobile.js) are not asked of the app.
const kept = read('docs/mockup/mobile.js').match(/const HERE = K0\.steps\.filter\(x => x\.name !== '(\w+)'\)/)?.[1]
for (const s of K0.steps) if (s.name === kept) { if (talk.includes(`'${s.name}'`)) wrong.push(`k0 Mobile has the step ${s.name}, which the mockup keeps to the Mac`) } else if (!talk.replace(/\s+/g, ' ').includes(`'${s.name}'`) || !talk.includes(s.about)) wrong.push(`k0 Mobile does not have the step ${s.name} as the mockup says it`)
for (const w of ['Write to Claude', 'Or answer in your own words', 'pick one', 'pick as many as you like', 'Next question', 'Claude wants to use', 'Allow from now on', "Go, don't ask", 'Go, edits allowed', 'or write below what should change', 'Queued — goes after you answer', 'Your Mac is writing it down…', 'Keep the screen on']) {
  if (!app.includes(w)) wrong.push(`“${w}” is in the mockup, and k0 Mobile does not say it`)
  if (!drawn.includes(w)) wrong.push(`“${w}” is in k0 Mobile, and the mockup does not show it`)
}

// ── Features and photographs ───────────────────────────────────────────────
const DEVICES = ['mac', 'phone', 'tablet', 'web', 'car'], ids = new Set(), placed = new Set(Object.keys(LEFT_OUT))
for (const f of FEATURES) {
  if (ids.has(f.id)) wrong.push(`two features are called ${f.id}`)
  ids.add(f.id)
  for (const d of DEVICES) if (!(f[d] ?? '').trim() || /^No\b/.test(f[d]) && !/^No: .{8}/.test(f[d])) wrong.push(`“${f.name}” does not say what becomes of it on: ${d} (or, when it is not there, “No: ” and why)`)
  if (!f.scene) wrong.push(`“${f.name}” has no scene to open`)
  for (const s of f.shots) { if (placed.has(s)) wrong.push(`the photograph “${s}” has two places`); placed.add(s) }
}
const taken = new Set()
for (const file of ['app/tests/window.rs', 'board/tests/board.rs']) for (const m of read(file).matchAll(/\.shot\((?:&format!\()?"((?:[^"\\]|\\.)*)"/g)) {
  const name = m[1].replace(/\{(sfx|)\}$/, '')
  if (!name.startsWith('live ')) taken.add(name)   // the same screens again, against a server of one's own
}
for (const s of taken) if (!placed.has(s)) wrong.push(`k0 has a screen the mockup knows nothing of: “${s}”. Draw it and put it in a feature's shots, or in LEFT_OUT with the reason (docs/mockup/features.js).`)
for (const s of placed) if (!taken.has(s)) wrong.push(`the photograph “${s}” is not taken any more: what became of that screen?`)

if (wrong.length) { console.error(`The mockup and k0 have parted ways (${wrong.length}):\n` + wrong.map(w => '- ' + w).join('\n') + '\n\ndocs/mockup/README.md says how to bring them together.'); process.exit(1) }
console.log(`The mockup is k0's: ${FEATURES.length} features on ${DEVICES.length} devices, ${taken.size} screens placed, ${K0.ahead.length} still to be done in k0.`)

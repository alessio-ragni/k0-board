'use strict'
// The pieces every device draws: a note, the strip, the conversation, the cards, the box.
// `d` is the device: mac, phone, tablet or web. What differs is said where it differs.

let awake = true
const fresh = () => {
  const one = (v, k) => ({ v, k, sheet:null, menu:null, voice:null, form:null, file:null })
  return { mac:{ ...one('session', 'K12'), panel:true, tab:'context', find:null, find_repo:null, types:[], module:null, tickets:false, ticket:null, uat:false, look:null, renaming:null, weekends:true, only:false, docs:false, off:[], stars:[], power:'Nerd' }, phone:one('home', null), tablet:one('home', 'K12'), web:{ ...one('home', 'K12'), wide:true } }
}
let nav = fresh()
const splits = d => d === 'tablet' || d === 'web' && nav.web.wide     // the list stays on the left
const big = d => d === 'mac' || splits(d)

const $ = (q, el = document) => el.querySelector(q)
const esc = t => String(t).replace(/[&<>"]/g, c => ({'&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;'}[c]))
const b = (a, label, o = {}) => `<button type="button" data-a="${a}"${o.d ? ` data-d="${o.d}"` : ''}${o.k ? ` data-k="${o.k}"` : ''}${o.x !== undefined ? ` data-x="${esc(o.x)}"` : ''} class="${o.c ?? 'btn'}"${o.off ? ' disabled' : ''}${o.aria ? ` aria-label="${esc(o.aria)}"` : ''} ${o.more || ''}>${label}</button>`
const svg = (path, w = 24) => `<svg class="i" viewBox="0 0 24 24" width="${w}" height="${w}" aria-hidden="true">${path}</svg>`
const icon = {
  star:svg('<path d="M12 2l3.09 6.26L22 9.27l-5 4.87 1.18 6.88L12 17.77l-6.18 3.25L7 14.14 2 9.27l6.91-1.01z"/>', 14),
  mic:svg('<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3"/>'), down:svg('<path d="M6 9l6 6 6-6"/>', 15),
  panel:svg('<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M15 4v16"/>', 19), copy:svg('<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a1 1 0 0 1 1-1h9"/>', 14),
  check:svg('<path d="M20 6L9 17l-5-5"/>', 14), term:svg('<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M7 11l3-3-3-3M12 15h5" transform="translate(0 2)"/>', 14),
  plus:svg('<path d="M12 5v14M5 12h14"/>'), list:svg('<rect x="4" y="5" width="16" height="3.4" rx="1"/><rect x="4" y="10.3" width="16" height="3.4" rx="1"/><rect x="4" y="15.6" width="16" height="3.4" rx="1"/>'), go:svg('<path d="M7 5l11 7-11 7z"/>'), run:svg('<path d="M3 12h4l3 7 4-14 3 7h4"/>'), again:svg('<path d="M4 12a8 8 0 1 1 2.5 5.8M4 19v-5h5"/>', 20),
}
const stripped = h => h.replace(/<[^>]+>/g, '')

// The icon of a type: board/src/glyph.rs `of_type`. Alone on the Mac, where the pointer says the word; with it elsewhere.
const TYPE_ICON = {
  Bug:'<path d="M16.5 14a4.5 6 0 1 1-9 0a4.5 6 0 1 1 9 0M12 11v9M9.8 6L8 3.5M14.2 6L16 3.5M7.5 12L4 10M16.5 12L20 10M7.5 15H3.5M16.5 15H20.5M8.2 17.5L5 20M15.8 17.5L19 20"/>',
  Feature:'<path d="M12 3Q12.8 11.2 21 12Q12.8 12.8 12 21Q11.2 12.8 3 12Q11.2 11.2 12 3Z"/>',
  Change:'<path d="M4 8h16M16 4l4 4-4 4M20 16H4M8 12l-4 4 4 4"/>',
  Question:'<path d="M21 12a9 9 0 1 1-18 0a9 9 0 1 1 18 0M9.3 9.5C9.3 6.2 14.7 6.2 14.7 9.5C14.7 11.6 12 11.8 12 13.8M12 17v.1"/>',
  Chore:'<path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76Z"/>',
}
const typeIcon = (t, size = 15) => svg(TYPE_ICON[t] || '<path d="M4 4h7.5L20 12.5L12.5 20L4 11.5Z"/>', size)
const labels = (s, d) => { const [t, m] = labelsOf(s); return t || m ? `<div class="labels">${t ? d === 'mac' ? `<span class="alone" role="img" aria-label="${t}" title="${t}">${typeIcon(t)}</span>` : `<span>${typeIcon(t, 13)}${t}</span>` : ''}${m ? `<span class="module">${m}</span>` : ''}</div>` : '' }
function note(s, d, o = {}) {
  const mic = o.mic && s.st === 'turn' && awake
  return `<div class="note-wrap ${mic ? 'has-mic' : ''}">${b('open', `<div class="l1"><b>${s.key}</b><span>${stateOf(s)}</span><span>${s.repo} · ${s.ago}</span></div><div class="t">${esc(s.title)}</div><div class="w">${esc(wantsOf(s))}</div>${o.labels ? labels(s, d) : ''}`, {d, k:s.key, c:`note n-${onBoard(s)} ${o.slim ? 'slim' : ''} ${splits(d) && !['new', 'pair'].includes(nav[d].v) && nav[d].k === s.key ? 'here' : ''}`})}${mic ? b('mic', icon.mic, {d, k:s.key, x:'draft', c:'say', aria:`Speak to ${name(s)}`}) : ''}</div>`
}

// Claude's text: links, lists whose lines can be answered, code with its copy icon, and Run on the Mac
// for a block of commands (`<pre data-sh>`): only there is a Terminal to run them in.
function claude(html, s, d) {
  html = html
    .replace(/<s>(K\d+)<\/s>/g, (_, k) => { const t = get(k); return t ? `<a role="link" tabindex="0" class="story" data-a="link" data-d="${d}" data-k="${k}">${esc(name(t))}<i class="dot n-${onBoard(t)}"></i></a>` : k })
    .replace(/<c>(.*?)<\/c>/g, (_, c) => `<a role="link" tabindex="0" data-a="cmd" data-d="${d}" data-k="${s.key}" data-x="${c}">${c}</a>`)
    .replace(/<f>(.*?)<\/f>/g, (_, f) => d === 'mac' ? `<a role="link" tabindex="0" data-a="file" data-d="mac" data-x="${f}">${f}</a>` : `<code>${f}</code>`)
    .replace(/<pre( data-sh)?>([\s\S]*?)<\/pre>/g, (_, sh, c) => `<div class="code"><pre>${c}</pre><span class="acts">${sh && d === 'mac' ? b('none', icon.term, {c:'copy', aria:'Run in Terminal', more:'title="Run in Terminal"'}) : ''}${b('copy', icon.copy, {c:'copy', x:c, aria:'Copy', more:'title="Copy"'})}</span></div>`)
  return html.replace(/<(ol|ul)(?: start="(\d+)")?>([\s\S]*?)<\/\1>/g, (_, kind, from, body) => {
    let n = +(from || 1) - 1
    return `<${kind} class="lines-of">${body.replace(/<li>([\s\S]*?)<\/li>/g, (_, t) => { n++; const mark = kind === 'ol' ? n + '.' : '•', quote = `role="button" tabindex="0" aria-label="Answer this line" data-a="quote" data-d="${d}" data-k="${s.key}" data-x="${esc(`> ${kind === 'ol' ? mark + ' ' : ''}${stripped(t)}`)}"`, finger = d === 'phone' || d === 'tablet'
      // With a mouse only the marker quotes, and the text is there to be selected; a finger has the whole line.
      return `<li ${awake && finger ? quote : ''}><span class="n ${kind}" ${awake && !finger ? quote : ''}>${mark}</span><span>${t}</span></li>` })}</${kind}>`
  })
}

function steps(i, ix, s, d) {
  const last = i.steps[i.steps.length - 1], n = i.steps.length, row = (t, out) => `<span class="dot ${i.live && t === last ? 'st-work' : 'ok-dot'}"></span><span>${t[0]}</span><span class="about">${esc(t[1])}</span>${out && t[2] ? `<span class="out">${esc(t[2])}</span>` : ''}`
  return `<div class="steps">${b('fold', `<span class="tri">${i.open ? '▾' : '▸'}</span>${row(last)}${n > 1 ? `<span>· ${n} steps</span>` : ''}`, {d, k:s.key, x:ix, c:'step', more:`aria-expanded="${!!i.open}"`})}${i.open ? `<div class="all">${i.steps.map(t => `<div class="step">${row(t, true)}</div>`).join('')}</div>` : ''}</div>`
}

// Folded, a message still shows the k0 action it ends with.
function yours(i) {
  const act = i.open ? null : (i.you.match(/(?:^|\s)(\/k0-[a-z-]+(?:\s+K\d+)?)\s*$/) || [])[1], words = act ? i.you.trimEnd().slice(0, -act.length).trimEnd() : i.you
  return `<span class="yours">${words ? `<span class="said">${esc(words)}</span>` : ''}${act ? `<span class="sent">${esc(act)}</span>` : ''}</span>`
}
function talk(s, d) {
  const item = (i, ix) => i.you !== undefined ? `<div class="you ${i.open ? 'open' : ''}">${yours(i)}${b('fold', '💬', {d, k:s.key, x:ix, c:'bubble', aria:i.open ? 'Fold the message' : 'Open the message'})}</div>`
    : i.from ? `<div class="you from ${i.open ? 'open' : ''}"><span class="quiet">From ${i.from}</span><span class="said">${esc(i.said)}</span>${b('fold', '💬', {d, k:s.key, x:ix, c:'bubble', aria:i.open ? 'Fold the message' : 'Open the message'})}</div>`
    : i.bad ? `<div class="red">${esc(i.bad)}</div>` : i.cl ? `<div class="cl">${claude(i.cl, s, d)}</div>` : i.steps ? steps(i, ix, s, d) : `<div class="card done">${i.done.map(l => `<div>${esc(l)}</div>`).join('')}</div>`
  return `<div class="scroll talk" data-s="${d}-${s.key}" data-talk>${s.items.map(item).join('') || '<div class="quiet">Say what you want done.</div>'}${s.ask ? card(s, d) : ''}</div>`
}

function words(d, s, target, value, hint) {
  return `<div class="words"><div class="pops" data-wpop="${d}:${target}">${wordsPop(s, d, target)}</div><textarea rows="1" data-f="${d}:${s.key}:${target}" aria-label="${hint}" placeholder="${hint}">${esc(value)}</textarea>${d === 'mac' ? '' : b('mic', icon.mic, {d, k:s.key, x:target, c:'mic s', aria:'Speak instead of writing', off:!awake})}</div>`
}

// The list under a slash or an @ in one's own words on a card, as in the box: under a slash only what
// Claude reads in an answer — no setting, nothing of k0's own.
function wordsPop(s, d, target) {
  const text = (target === 'no' ? s.ask.words : s.ask.qs[s.ask.at].words) || '', m = text.match(/(?:^|\s)(\/[\w-]*)$/), at = text.match(/(?:^|\s)@([\w-]*)$/)
  const line = (x, name, about, edge) => b('pick-word', `<span class="tick"></span><span>${name}</span><small>${esc(about)}</small>`, {d, k:s.key, x, c:`line ${edge ? 'edge' : ''}`, more:`data-into="${target}"`})
  if (at) { const all = others(s, at[1]); return all.length ? `<div class="pop">${all.map(o => line(`@${o.key}-${o.title}`, `<span class="dot st-${onBoard(o)}"></span> ${o.key}-${o.title}`, `${o.repo} · ${K0.states[o.st].name}`)).join('')}</div>` : '' }
  const rows = m ? byUse(s, m[1], COMMANDS.filter(c => c[0].startsWith(m[1]) && !VALUES[c[0]] && !OWN.includes(c[0]))) : []
  return rows.length ? `<div class="pop">${rows.map(c => line(c[0], c[0], [c[1], c[2]].filter(Boolean).join(' — '), c.edge)).join('')}</div>` : ''
}

function card(s, d) {
  const a = s.ask
  if (a.type === 'questions') {
    const n = a.qs.length, next = missing(a)
    const line = (p, i) => b('q', `<span>${i + 1}/${n}</span><span>${esc(p.q)}</span><b>${esc([p.picked.map(c => plainly(p.choices[c])).join(', '), p.words].filter(Boolean).join(' — '))}</b>`, {d, k:s.key, x:i, c:'prev'})
    const open = q => `<div class="ask"><h4>${n > 1 ? `${a.at + 1}/${n}&ensp;` : ''}${esc(q.q)}</h4><span class="hint">${q.many ? 'pick as many as you like' : 'pick one'}</span></div>
      ${q.choices.map((c, i) => b('pick', `<span class="box">${q.many ? (q.picked.includes(i) ? '☑' : '☐') : (q.picked.includes(i) ? '●' : '○')}</span><span>${esc(c[0])}<small>${esc(c[1])}</small></span>`, {d, k:s.key, x:i, c:'choice', off:!awake, more:`role="${q.many ? 'checkbox' : 'radio'}" aria-checked="${q.picked.includes(i)}"`})).join('')}
      ${words(d, s, 'words', q.words, 'Or answer in your own words')}`
    return `<section class="card st-${onBoard(s)}" data-card>${a.qs.map((q, i) => i === a.at ? open(q) : line(q, i)).join('')}${d === 'mac' ? '<span class="hint">↑↓ to move, Enter to choose — or click</span>' : ''}
      ${next >= 0 ? b('q', 'Next question <span aria-hidden="true">→</span>', {d, k:s.key, x:next, c:'btn p act', off:!awake}) : big(d) && answerable(s) ? b('answer', 'Answer', {d, k:s.key, c:'btn p act', off:!awake}) : ''}</section>`
  }
  if (a.type === 'plan') return `<section class="card st-${onBoard(s)}" data-card><h4>${esc(a.title)}</h4><div class="cl">${a.body}</div></section>`
  return `<section class="card st-${onBoard(s)}" data-card><h4>Claude wants to use ${a.tool}</h4><div>${esc(a.about)}</div><pre class="cmd">${esc(a.cmd)}</pre>
    <div class="go">${b('allow', 'Allow', {d, k:s.key, x:'once', c:'btn p', off:!awake})}${b('allow', 'Allow from now on', {d, k:s.key, x:'always', off:!awake})}${big(d) ? '' : b('allow', 'No', {d, k:s.key, x:'no', off:!awake})}</div>
    <div class="no">${words(d, s, 'no', a.words, 'Why not, or what to do instead')}${big(d) ? b('allow', 'No', {d, k:s.key, x:'no', off:!awake}) : ''}</div></section>`
}

// ── The box ────────────────────────────────────────────────────────────────
const draftOf = (s, d) => (s.draft || {})[d] || ''
// The list under a slash, for what is being typed: the commands, then what one can be set to. Under
// an @, the other sessions.
function slashList(s, d) {
  const text = draftOf(s, d), m = text.match(/(?:^|\s)(\/[\w-]*)$/), v = text.match(/^(\/\w+) (\w*)$/)
  if (v && VALUES[v[1]]) return VALUES[v[1]].filter(x => x[0].startsWith(v[2])).map(x => [v[1] + ' ' + x[0], x[0], x[1], inUse(s, v[1], x[0])])
  const at = text.match(/(?:^|\s)@([\w-]*)$/)
  if (at) return others(s, at[1]).map(o => [`@${o.key}-${o.title}`, `<span class="dot st-${onBoard(o)}"></span> ${o.key}-${o.title}`, `${o.repo} · ${K0.states[o.st].name}`])
  if (!m) return []
  return byUse(s, m[1], COMMANDS.filter(c => c[0].startsWith(m[1]) && (text.trim() === m[1] || !VALUES[c[0]]))).map(c => [c[0], c[0], [c[1], c[2]].filter(Boolean).join(' — '), false, c.edge])
}
function popup(s, d) {
  const n = nav[d]
  if (n.menu === 'steps' && big(d)) return `<div class="pop steps-pop">${stepList(s, d, d === 'mac' ? K0.steps : HERE)}<div class="quiet">Then Verify and Done, at the top right.</div></div>`
  const rows = n.menu === 'effort' || n.menu === 'model' ? VALUES['/' + n.menu].map(x => [`/${n.menu} ${x[0]}`, x[0], x[1], inUse(s, '/' + n.menu, x[0])]) : slashList(s, d)
  return rows.length ? `<div class="pop ${n.menu ? 'right' : ''}">${rows.map(r => b('pick-cmd', `<span class="tick">${r[3] ? '✓' : ''}</span><span>${r[1]}</span><small>${esc(r[2] || '')}</small>`, {d, k:s.key, x:r[0], c:`line ${r[3] ? 'in-use' : ''} ${r[4] ? 'edge' : ''}`})).join('')}</div>` : ''
}
const nextOn = (s, d) => d === 'mac' || nextOf(s) !== 'UAT' ? nextOf(s) : 'Work'     // the UAT is the Mac's
const stepList = (s, d, list) => list.map(x => b('step', `<i>${x.number}</i><span><b>${x.name}</b><em>${x.name === nextOn(s, d) ? 'next' : x.optional ? 'optional' : ''}</em><small>${x.about}</small></span>${d === 'mac' && x.key ? `<kbd>${keyOf(x.key)}</kbd>` : ''}`, {d, k:s.key, x:x.name, c:`stepbtn ${x.name === nextOn(s, d) ? 'next' : ''}`})).join('')

const ready = t => !!t && !/^>.*\s$/s.test(t)     // after a quoted line the box waits for the answer
function composer(s, d) {
  if (!awake && d !== 'mac') return `<div class="foot st-off"><div class="asleep" role="status"><b>Your Mac isn’t answering</b>You can read, but not write, until it is back.<br>${b('wake', 'Try again', {d})}</div></div>`
  const draft = draftOf(s, d), mac = d === 'mac', wide = big(d), a = s.ask, next = nextOn(s, d), kbd = k => mac ? ` <kbd>${keyOf(k)}</kbd>` : ''
  const pin = !a ? '' : a.type === 'plan' ? `<div class="go">${b('plan', "Go, don't ask", {d, k:s.key, x:'free', c:'btn p'})}${b('plan', 'Go, edits allowed', {d, k:s.key, x:'edits'})}${b('plan', wide ? 'Go, ask me each time' : 'Go, ask me', {d, k:s.key, x:'ask'})}${wide ? '<span class="quiet">or write below what should change</span>' : ''}</div>`
    : a.type === 'questions' ? `<div class="row">${answerable(s) ? b('answer', 'Answer', {d, k:s.key, c:'btn p'}) : ''}<span class="claude-asks">Claude asks: ${a.qs.length > 1 ? `${a.at + 1}/${a.qs.length} ` : ''}${esc(a.qs[a.at].q)}</span>${wide ? b('show', 'Show', {d, k:s.key, c:'plain'}) : ''}</div>` : ''
  const back = s.st === 'stopped' ? b('resume', 'Resume', {d, k:s.key, c:'btn p'}) : ''
  const hint = mac || !a ? 'Write to Claude' : a.type === 'plan' ? 'What should change' : 'Goes after you answer'
  const alive = s.st === 'work' ? `<div class="alive" role="status"><span class="pulse"></span><span>${esc(s.doing)} · <span data-since="${s.since}">${clock(s.since)}</span></span></div>` : ''
  const stopB = s.st === 'work' || a ? b('stop', 'Stop', {d, k:s.key, c:'btn red'}) : '', mode = K0.modes[s.mode]
  const modeB = b('mode', `Mode: ${mode.name}${kbd('m')}`, {d, k:s.key, c:'btn', more:mode.colour ? `style="background:${mode.colour};border-color:${mode.colour};color:#fff"` : ''})
  const nextB = `<span class="two">${b('step', `Next: ${next}${kbd(K0.steps.find(x => x.name === next).key)}`, {d, k:s.key, x:next, off:!!a})}${b('menu', icon.down, {d, k:s.key, x:'steps', off:!!a, aria:'Every step'})}</span>`
  return `<div class="foot st-${onBoard(s)} ${pin ? 'pin' : ''}">${pin}${back && !mac ? `<div class="go">${back}</div>` : ''}${s.queue ? `<div class="queued"><b>Queued — goes after you answer</b><span>${esc(s.queue)}</span>${b('unqueue', 'Cancel', {d, k:s.key, c:'plain'})}</div>` : ''}${wide ? '' : alive}${mac ? thumb(s) : ''}
    <div class="box"><div class="pops" data-pop="${d}">${popup(s, d)}</div><textarea rows="1" data-f="${d}:${s.key}:draft" aria-label="${hint}" placeholder="${hint}">${esc(draft)}</textarea>${mac ? '' : ready(draft) ? b('send', 'Send', {d, k:s.key, c:'btn p tall'}) : b('mic', icon.mic, {d, k:s.key, x:'draft', c:'mic', aria:'Speak instead of writing'})}</div>
    <div class="row">${mac ? b('send', `Send <kbd>${keyOf('enter')}</kbd>`, {d, k:s.key, c:'btn p'}) + back + stopB + modeB + nextB : modeB + nextB + stopB}${wide ? `<div class="grow">${alive}</div>${b('menu', `Effort: ${s.effort[0].toUpperCase() + s.effort.slice(1)}`, {d, k:s.key, x:'effort', c:'plain'})}${b('menu', `Model: ${s.model}`, {d, k:s.key, x:'model', c:'plain'})}` : ''}</div></div>`
}

function bar(s, d) {
  const on = `<span class="on">${s.repo}/${s.branch || 'main'}</span>${d === 'mac' && s.copy ? `<span class="copy">worktree: ${esc(s.copy)}</span>` : ''}`, state = stateOf(s) + (s.st === 'work' ? ` · <span data-since="${s.since}">${clock(s.since)}</span>` : ''), mac = d === 'mac'
  if (!big(d)) return `<header class="bar st-${onBoard(s)}"><div class="t">${esc(name(s))}</div><div class="s"><b>${state}</b>${on}</div></header>`
  const act = (x, k) => b('step', `${x}${mac ? ` <kbd>${keyOf(k)}</kbd>` : ''}`, {d, k:s.key, x, c:'in-bar', off:!mac && !awake || !!s.ask})
  return `<header class="bar wide st-${onBoard(s)}"><span class="t">${mac ? state : esc(name(s))}</span>${mac ? '' : `<span>${state}</span>`}${on}<span class="grow"></span>${act('Verify', 'shift-v')}${act('Done', 'shift-d')}${mac ? b('panel', icon.panel, {d, c:'icon-b', aria:nav.mac.panel ? 'Hide the side panel' : 'Show the side panel'}) : ''}</header>`
}
const session = (s, d) => bar(s, d) + talk(s, d) + composer(s, d)

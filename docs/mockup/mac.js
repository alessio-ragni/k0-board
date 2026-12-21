'use strict'
// k0 on the Mac, as its own tests photograph it: the sessions, the board and the search.

// The sessions as the Mac shows them: those with a star first, in the order they were given it, then
// the others by colour.
const starred = () => nav.mac.stars.map(get).filter(s => s && s.st !== 'none' && !rootsOf(s).length)
// The root whose tab is in front: the session itself, or the root it was gone to from.
function frontRoot() {
  const n = nav.mac, s = n.v === 'session' && get(n.k)
  if (!s) return null
  const roots = rootsOf(s)
  return roots.length ? roots.find(r => r.key === n.from) || roots[0] : s
}
function macStrip() {
  const n = nav.mac, front = frontRoot(), stars = starred()
  const tab = (s, i) => { const on = n.stars.includes(s.key); if (n.renaming === s.key) return `<span class="tab front st-${onBoard(s)}"><label class="naming">${s.key}-<input data-rename="${s.key}" value="${esc(s.title)}" aria-label="The name of ${s.key}"></label></span>`
    return `<span class="tab st-${onBoard(s)} ${s === front ? 'front' : ''}">${s === front ? b('star', icon.star, {d:'mac', k:s.key, c:'star ' + (on ? 'on' : ''), aria:on ? 'Remove the star' : 'Star: keep it next to k0', more:`title="${on ? 'Remove the star' : 'Star: keep it next to k0'}"`}) : ''}${b('open', `${s === front ? '' : `${on ? `<span class="starmark">${icon.star}</span>` : ''}<span class="dot st-${onBoard(s)}"></span>`}<span>${esc(name(s))}</span>${on && i < 9 ? `<kbd>⌘${i + 1}</kbd>` : ''}`, {d:'mac', k:s.key, c:'', aria:`${name(s)}, ${stateOf(s)}`})}${s === front ? b('untab', '×', {d:'mac', c:'x', aria:'Close the tab'}) : ''}</span>` }
  return `<nav class="strip" aria-label="Tabs">${b('home', `k0 <kbd>${keyOf('0')}</kbd>`, {d:'mac', c:'board', aria:'The board'})}${stars.length ? `<div class="tabs starred" data-s="mac-stars" data-tabs>${stars.map(tab).join('')}</div>` : ''}<div class="tabs" data-s="mac-tabs" data-tabs>${tabbed().filter(s => !n.stars.includes(s.key)).map(tab).join('')}</div>${b('find', '<span data-more></span>', {d:'mac', c:'more', aria:'Search every session'})}<span class="bug" role="img" aria-label="Report a Problem" title="Report a Problem">${typeIcon('Bug', 17)}</span></nav>${front ? '' : '<div class="board-line"></div>'}`
}

const heading = t => `<h6>${t}</h6>`
const thousands = k => k >= 1000 ? `${k / 1000}M` : `${k}k`
// What was left that morning over the days from then to the reset, with the weekend or without.
const weekend = i => i > 4
function share(i, all) {
  const t = WEEK.today, took = WEEK.days.map(x => x[1] ?? 0), sum = n => took.slice(0, n).reduce((a, b) => a + b, 0)
  const left = 100 - sum(Math.min(i, t)) - (i > t ? Math.max(took[t], share(t, all)) : 0), from = i > t ? t + 1 : i
  return Math.max(0, left) / Math.max(1, WEEK.days.filter((_, n) => n >= from && (all || weekend(i) || !weekend(n))).length)
}
const pace = (p, most) => p > most ? 'over' : p > 0 && p >= most * .7 ? 'near' : 'under'
function week() {
  const all = nav.mac.weekends, t = WEEK.today, pct = v => Math.round(v) + '%'
  const square = (x, i) => { const off = !all && weekend(i) && !x[1], most = share(i, all); return `<span class="${i === t ? 'today' : ''}"><i class="${off ? 'off' : x[1] === null ? 'ahead' : pace(x[1], most)}">${off ? '' : x[1] ?? Math.round(most)}</i>${x[0]}</span>` }
  const way = (x, words, on) => b('weekends', words, {d:'mac', x, c:'way' + (on ? ' on' : '')})
  return heading('THIS WEEK') + `<div class="figure"><b>${WEEK.left}%</b> left · ${WEEK.used}% used</div><div class="week">${WEEK.days.map(square).join('')}</div><div class="quiet">Today ${WEEK.days[t][1]} of ${pct(share(t, all))}</div><div class="quiet">${WEEK.resets}</div>${way('1', `${pct(share(t, true))} a day with the weekend`, all)}${way('', `${pct(share(t, false))} a day without it`, !all)}`
}
function contextTab(s) {
  const size = s.compacts === '1M' ? 1000 : parseInt(s.compacts), share = s.used / size, full = share >= .8
  const done = s.tasks.filter(t => t[0] === 'done').length
  return heading('CONTEXT') + (s.used ? `<div class="figure ${full ? 'hot' : ''}"><b>${thousands(s.used)}</b> of ${thousands(size)} tokens · ${Math.round(share * 100)}%</div><div class="meter"><i style="width:${Math.min(100, share * 100)}%" class="${full ? 'hot' : ''}"></i></div>${full ? '<div class="quiet">Nearly full: a summary is coming</div>' : ''}` : '<div class="quiet">Nothing said yet</div>')
    + `<div class="compacts">${b('menu', `Compacts at ${s.compacts} ▾`, {d:'mac', k:s.key, x:'compacts', c:'plain'})}${nav.mac.menu === 'compacts' ? `<div class="pop">${VALUES['/autocompact'].map(v => b('pick-cmd', `<span class="tick">${s.compacts === v[0] ? '✓' : ''}</span><span>${v[0]}</span>`, {d:'mac', k:s.key, x:'/autocompact ' + v[0], c:'line'})).join('')}</div>` : ''}</div>`
    + week()
    + heading('TASKS') + (s.tasks.length ? `<div class="quiet">${done} of ${s.tasks.length} done</div>${s.tasks.map(t => `<div class="task ${t[0]}"><i></i>${esc(t[1])}</div>`).join('')}` : '<div class="quiet">No tasks yet</div>')
}
function storyTab(s) {
  // The dot first, then the name as in a message; cut short, the whole name is under the pointer.
  const tone = x => get(x[0]) ? onBoard(get(x[0])) : { Done:'done', Postponed:'postponed', Discarded:'discarded' }[x[2]] || 'off'
  const row = x => `<div class="sits" title="${x[0]}-${esc(x[1])}"><span class="dot n-${tone(x)}"></span> ${get(x[0]) ? b('link', `${x[0]}-${esc(x[1])}`, {d:'mac', k:x[0], c:'plain story'}) : `<span class="story">${x[0]}-${esc(x[1])}</span>`}${x[3] ? `<div class="quiet">${x[3]}</div>` : ''}</div>`
  const hue = k => Math.round(k.slice(1) * 137.508 % 360)
  const handed = (t, l) => l ? heading(t) + l.map(row).join('') : ''
  return (s.uat ? heading('UAT') + b('uat', `<span>${uatSaid(s)}</span><small>${uatLeft(s).length ? 'Under way' : uatSteps(s).some(x => x.st === 'blocked') ? 'Waiting for you' : 'Finished'}</small>`, {d:'mac', x:'1', c:'file-row'}) + (shots(s).length ? b('ulook', `${shots(s).length} pictures`, {d:'mac', x:'0', c:'btn'}) : '') : '') + handed('HANDED OVER BY', s.handedBy) + handed('HANDED OVER TO', s.handedTo) + (s.epic ? heading('EPIC') + `<div class="sits" title="${s.epic[0]}-${esc(s.epic[1])}"><span class="dot epic" style="--h:${hue(s.epic[0])}"></span> <span class="story">${s.epic[0]}-${esc(s.epic[1])}</span><div class="quiet">${s.epic[2]} of ${s.epic[3]} done</div><div class="meter"><i class="good" style="width:${s.epic[2] / s.epic[3] * 100}%"></i></div></div>` : '<div class="quiet" style="margin-top:14px">No epic: this story stands on its own</div>')
    + (s.before.length ? heading('BEFORE IT') + s.before.map(row).join('') : '') + (s.after.length ? heading('AFTER IT') + s.after.map(row).join('') : '')
    + (s.not.length ? heading('NOT DOING') + s.not.map(t => `<div class="sits quiet"><s>${esc(t)}</s></div>`).join('') : '') + b('none', 'Open roadmap', {c:'btn roadmap', off:true, more:'title="The roadmap is not in the mockup"'})
}
const OTHERS = [['Cargo.toml', '', ''], ['README.md', '', ''], ['main.rs', 'app/src', ''], ['shortcuts.md', 'docs', '']]
function filesTab(s) {
  const n = nav.mac, q = (n.file_q || '').toLowerCase()
  const rows = [...s.files, ...(n.all ? OTHERS : [])].filter(f => (!n.docs || /\.(md|html|pdf|txt)$/.test(f[0])) && (f[1] + '/' + f[0]).toLowerCase().includes(q))
  return `<input class="files-q" data-f="mac:files:q" placeholder="Search files" aria-label="Search files" value="${esc(n.file_q || '')}"><div class="switches">${b('only', `${n.all ? '☐' : '☑'} Only modified`, {c:'plain'})}${b('docs', `${n.docs ? '☑' : '☐'} Only documents`, {c:'plain'})}</div>${rows.map(f => b('file', `<span>${f[0]}${f[2] ? ` <em class="${f[2]}">${f[2]}</em>` : ''}</span><small>${f[1] || '.'}</small>`, {d:'mac', x:(f[1] ? f[1] + '/' : '') + f[0], c:'file-row'})).join('') || '<div class="quiet">Nothing changed</div>'}`
}
function panel(s) {
  const t = nav.mac.tab
  return `<aside class="panel scroll" data-s="mac-panel"><div class="ptabs">${[['context', 'Context'], ['story', 'Story'], ['files', 'Files']].map(x => b('ptab', x[1], {d:'mac', x:x[0], c:t === x[0] ? 'on-tab' : '', more:`aria-pressed="${t === x[0]}"`})).join('')}</div>${t === 'story' ? storyTab(s) : t === 'files' ? filesTab(s) : contextTab(s)}</aside>`
}
const viewer = f => `<aside class="viewer"><header><b>${esc(f.split('/').pop())}</b><span class="grow"></span>${/\.(md|html)$/.test(f) ? b('none', 'Export PDF', {c:'plain', more:'title="Saves it in Downloads"'}) : ''}${b('file', 'Close', {d:'mac', x:'', c:'plain'})}</header><pre>${esc(f)}\n\nThe file opens here, beside the conversation.</pre></aside>`

// The UAT: opened from Story or by Next, half the width. What is done by Claude shows up by itself.
const uatSaid = s => { const l = uatSteps(s), n = f => l.filter(f).length, bad = n(x => x.st === 'fail'), you = n(x => x.st === 'blocked'); return `${n(x => x.st === 'pass')} of ${l.length}${bad ? ` · ${bad} failed` : ''}${you ? ` · ${you} for you` : ''}` }
// The steps with a picture: small under the step, and turned by hand with < and >. What to look at
// has a red number on it, and its words below.
const shots = s => uatSteps(s).filter(x => x.shot)
const picture = (x, small) => `<span class="pic" role="img" aria-label="The picture of ${x.n}"><i></i><i></i><i></i>${x.shot.map((m, i) => `<em class="${small ? 'dot' : 'zone'}" style="left:${m[0]}%;top:${m[1]}%;${small ? '' : `width:${m[2]}%;height:${m[3]}%`}"><b>${i + 1}</b></em>`).join('')}</span>`
function looked(s) {
  const l = shots(s), at = Math.min(+nav.mac.look, l.length - 1), x = l[at], bad = x.st === 'fail'
  const turn = (sign, to, aria) => b('ulook', sign, {d:'mac', x:to, c:'btn', aria, off:to < 0 || to >= l.length})
  return `<aside class="viewer uat show"><header>${turn('‹', at - 1, 'The one before')}<span class="count">${at + 1}/${l.length}</span>${turn('›', at + 1, 'The next one')}<span class="grow"></span>${b('ulook', 'All the steps', {d:'mac', x:'', c:'plain'})}</header>
    <div class="big">${picture(x)}</div><div class="told">${x.shot.map((m, i) => `<div class="say"><b class="num">${i + 1}</b>${esc(m[4])}</div>`).join('')}<div class="quiet">${x.n}&ensp;${esc(x.does)}</div>${bad ? `<div class="quiet">→ ${esc(x.sees)}</div>` : ''}<div><b class="${x.st}">${bad ? "✕ It doesn't" : '✓ It works'}</b> ${esc(x.note || '')}</div></div></aside>`
}
function uat(s) {
  if (nav.mac.look !== null && shots(s).length) return looked(s)
  const u = s.uat, left = uatLeft(s), doing = left.find(x => x.st === 'doing'), mark = { pass:'✓', fail:'✗', blocked:'?' }
  const how = x => x.st === 'pass' ? x.by : x.st === 'fail' ? `${x.by}: doesn't work` : x.st === 'blocked' ? 'For you' : x.st === 'doing' ? 'Claude is on it' : ''
  const step = x => `<div class="ustep ${x.st}">${b('utick', mark[x.st] || '', {d:'mac', k:s.key, x:x.n, c:'ubox', aria:`${x.n} works`})}${b('quote', x.n, {d:'mac', k:s.key, x:`> ${x.n} ${x.does}`, c:'unum', aria:`Write about ${x.n}`})}<div><div>${esc(x.does)}</div><div class="quiet">→ ${esc(x.sees)}</div><small>${x.test ? 'writes on test data&emsp;' : ''}${how(x) ? `<b>${how(x)}</b>&emsp;` : ''}${x.st === 'fail' ? '' : b('uwrong', "Doesn't work", {d:'mac', k:s.key, x:x.n, c:'btn tiny'})}</small>${x.note ? `<div class="unote">${esc(x.note)}</div>` : ''}${x.shot ? b('ulook', picture(x, true), {d:'mac', x:shots(s).indexOf(x), c:'ushot', aria:`The picture of ${x.n}`}) : ''}</div></div>`
  return `<aside class="viewer uat"><header><b>${esc(u.title)}</b><span class="grow"></span>${b('uat', 'Close', {d:'mac', x:'', c:'plain'})}</header><header><span class="quiet">${uatSaid(s)}</span>${left.length ? `<span>${doing ? 'Claude is at' : 'Next:'} ${left[0].n}</span>` : ''}<span class="grow"></span>${shots(s).length ? b('ulook', 'Pictures', {d:'mac', x:'0', c:'btn'}) : ''}${left.length && !doing ? b('udo', 'Claude does it', {d:'mac', k:s.key, c:'btn p'}) : ''}</header><div class="scroll ulist" data-s="mac-uat">
    <div class="urisks ${u.ok ? 'ok' : ''}"><b>Risks</b><p>${esc(u.risks)}</p>${u.ok ? '<span class="quiet">✓ Accepted</span>' : b('uyes', 'Accept the risks', {d:'mac', k:s.key, c:'btn p'})}</div>
    ${u.parts.map((p, i) => { const over = p.steps.every(x => x.st === 'pass'), open = p.open ?? !over; return `${b('ufold', `<i>${open ? '▾' : '▸'}</i><b>${i + 1}. ${esc(p.title)}</b><small>${over ? `✓ ${p.steps.length}` : `${p.steps.filter(x => x.st === 'pass').length} of ${p.steps.length}`}</small>`, {d:'mac', k:s.key, x:i, c:'upart'})}${open ? p.steps.map(step).join('') : ''}` }).join('')}</div></aside>`
}

// ── The board ──────────────────────────────────────────────────────────────
const round = (i, l) => `<span class="round" title="${l}">${svg(i, 19)}</span>`
const passes = s => { const [t, m] = labelsOf(s), n = nav.mac; return !n.types.includes(t) && (n.module === null || n.module === m) }
// A button of the bar with its menu under it. In States and Types more than one is switched, and the menu stays.
const barMenu = (x, label, rows, c = '') => `<span class="modules ${c}">${b('menu', `${label} <small>▾</small>`, {d:'mac', x, c:'chip solid', more:`aria-expanded="${nav.mac.menu === x}"`})}${nav.mac.menu === x ? `<span class="pop">${rows()}</span>` : ''}</span>`
const ticked = on => `<span class="tick">${on ? '✓' : ''}</span>`
function moduleMenu() {
  const n = nav.mac, rows = [[null, 'All modules'], ['', 'No module'], ...[...new Set(Object.values(MODULES).flat())].map(m => [m, m])]
  return barMenu('module', rows.find(r => r[0] === n.module)[1], () => rows.map((r, i) => b('module', r[1], {d:'mac', x:i ? 'm' + r[0] : '', c:'line ' + (r[0] === n.module ? 'chosen' : '')})).join(''))
}
function statesMenu() {
  const states = [...Object.entries(K0.states).filter(([k]) => k !== 'stopped').map(([k, v]) => [k, v.name]), ['done', 'Done'], ['out', 'Out']]
  const on = k => !(nav.mac.off.includes(k) || k === 'done' || k === 'out')
  return barMenu('states', `<span class="lit">${states.filter(([k]) => on(k)).map(([k]) => `<i class="dot n-${k}"></i>`).join('')}</span>States`, () => states.map(([k, l]) => b('filter', `${ticked(on(k))}<i class="dot n-${k}"></i><span>${l}</span>`, {d:'mac', x:k, c:'line', more:`aria-pressed="${on(k)}"`})).join(''))
}
function typesMenu() {
  const all = [...K0.types, ''], on = t => !nav.mac.types.includes(t), n = all.filter(on).length
  return barMenu('types', n === all.length ? 'Types' : `Types · ${n} of ${all.length}`, () => all.map(t => b('type', `${ticked(on(t))}<span class="ticon">${t ? typeIcon(t, 16) : ''}</span><span>${t || 'None'}</span>`, {d:'mac', x:t, c:'line', more:`aria-pressed="${on(t)}"`})).join(''))
}
const MODES = [['zᶻ', 'Sleep', 'let the machine fall asleep as it normally would'], ['⌂', 'Away', 'you are not here, but the machine keeps working'], ['◎', 'Nerd', 'the machine and the screen both stay on'], ['⛍', 'Driving', 'screen always on, and everything in large type']]
function modeMenu() {
  const now = MODES.find(m => m[1] === nav.mac.power)
  return barMenu('power', `<i class="sign">${now[0]}</i>`, () => MODES.map(m => b('power', `<i class="sign">${m[0]}</i><span><b>${m[1]}</b><br><small>${m[2]}</small></span>`, {d:'mac', x:m[1], c:'line ' + (m === now ? 'chosen' : '')})).join(''), 'power')
}
function board() {
  const off = nav.mac.off
  const top = `<div class="btop">${round('<path d="M12 5v14M5 12h14"/>', 'New')}<span class="seg">${b('tickets', 'Board', {d:'mac', x:'', c:'', more:`aria-pressed="${!nav.mac.tickets}"`})}<button type="button" disabled title="Not in the mockup">List</button><button type="button" disabled title="Not in the mockup">Roadmap</button>${b('tickets', 'Tickets', {d:'mac', x:'1', c:'', more:`aria-pressed="${nav.mac.tickets}"`})}</span>${statesMenu()}${typesMenu()}${moduleMenu()}<span class="grow"></span><span class="load" title="closes at 12h"><i></i>RAM 70% · CPU 23%</span>${modeMenu()}</div>`
  const small = s => b('open', `<div class="l1"><b>${s.key}</b><span>${s.mem || ''}</span><span>${s.ago}</span></div><div class="t">${esc(s.title)}</div>${labels(s, 'mac')}${s.arrow ? '<div class="arrow" title="Waits on K12">↘</div>' : ''}`, {d:'mac', k:s.key, c:`note small n-${onBoard(s)}`})
  if (nav.mac.tickets) return `<div class="bwrap">${top}${tickets()}</div>`
  return `<div class="bwrap">${top}<div class="scroll columns" data-s="mac-board">${REPOS.map(r => `<div><h5><span class="acts">＋ ⇥</span>${r}<span class="grow"></span><em>${EPICS[r]}</em><i class="${MARK[r][0]}" title="${MARK[r][2]}">${MARK[r][1]}</i></h5>${S.filter(s => s.repo === r && !off.includes(onBoard(s)) && passes(s)).sort((x, y) => (ORDER.indexOf(x.st) + 9) % 9 - (ORDER.indexOf(y.st) + 9) % 9).map(small).join('')}</div>`).join('')}<div class="rest"><h5>Old <small>2</small></h5><p>＋ notes</p><p>＋ old-tool</p></div><div class="rest"><h5>Others <small>3</small></h5><p>＋ dotfiles</p><p>＋ recipes</p><p>＋ scratch</p></div></div><span class="zoom">−&emsp;100%&emsp;＋</span></div>`
}

// ── Tickets ────────────────────────────────────────────────────────────────
const ticketPill = st => `<em class="tpill n-${K0.tickets[st]}">${st}</em>`
const ticketFacts = t => [t.when, t.who, t.type, t.module].filter(Boolean).join('  ·  ')
function tickets() {
  const n = nav.mac, on = TICKETS.filter(t => !n.types.includes(t.type) && (n.module === null || n.module === t.module)), t = TICKETS.find(t => t.key === n.ticket)
  const rows = on.map(t => b('ticket', `<code>${t.key}</code><span class="what"><b>${esc(t.title)}</b><small>${t.blocks ? `<i>${t.blocks}</i>` : ''}${esc(ticketFacts(t))}</small></span><span class="to">${t.links.map(l => `<u title="${esc(l[1])}">${l[0]}</u>`).join('')}</span>${ticketPill(t.st)}<code class="of">${t.story || ''}</code>`, {d:'mac', x:t.key, c:'trow ' + (t.key === n.ticket ? 'on' : '')})).join('')
  const side = t && `<aside class="tside scroll" data-s="mac-ticket">${b('ticket', '×', {d:'mac', x:t.key, c:'icon-b', aria:'Close the ticket'})}<p><code>${t.key}</code> ${ticketPill(t.st)} ${t.story ? b('open', t.story, {d:'mac', k:t.story, c:'plain'}) : ''}</p><h4>${esc(t.title)}</h4><div class="quiet">${esc(ticketFacts(t))}</div>${t.blocks ? `<i>${t.blocks}</i>` : ''}`
    + heading('WHAT THEY WROTE') + `<p class="wrote">${esc(t.wrote)}</p>` + (t.links.length ? heading('LINKS') + t.links.map(l => `<p><u>${l[0]}&emsp;${esc(l[1])}</u></p>`).join('') : '') + (t.files.length ? heading('FILES') + t.files.map(f => `<p>${esc(f)}</p>`).join('') : '')
    + heading('COMMENTS') + (t.said.map(c => `<div class="tsaid"><b>${esc(c[0])}</b><small>${c[1]}</small><p>${esc(c[2])}</p></div>`).join('') || '<div class="quiet">Nobody has written yet.</div>') + heading('HISTORY') + t.past.map(h => `<div class="tpast">${ticketPill(h[0])}<small>${h[1]}</small></div>`).join('') + `<div class="quiet">${t.times}</div></aside>`
  return `<div class="tickets"><div class="scroll" data-s="mac-tickets"><h5><span class="chip solid">All repositories <small>▾</small></span>— tickets<small>${on.length} ${on.length === 1 ? 'ticket' : 'tickets'}</small></h5>${rows || '<div class="quiet">Nothing here: the filters have put it all away.</div>'}</div>${side || ''}</div>`
}

// ── The search, ⌘K ─────────────────────────────────────────────────────────
function found() {
  const q = (nav.mac.find || '').toLowerCase(), on = S.filter(s => !nav.mac.find_repo || s.repo === nav.mac.find_repo).filter(s => (name(s) + ' ' + s.repo + ' ' + s.tldr).toLowerCase().includes(q))
  return on.sort((x, y) => (ORDER.indexOf(x.st) + 9) % 9 - (ORDER.indexOf(y.st) + 9) % 9).map(s => `<div class="hit"><span class="dot st-${onBoard(s)}"></span><span><b>${esc(name(s))}</b><small>${s.repo} · ${s.st === 'none' ? `${s.board} · a story` : `${stateOf(s)} · open in a tab`}</small></span>${b('hit', s.st === 'none' ? 'Open' : 'Show', {d:'mac', k:s.key, c:s.st === 'none' ? 'btn' : 'btn p'})}</div>`).join('') || '<div class="quiet" style="padding:14px 20px">Nothing by that name</div>'
}
// The repositories with sessions open, the most first: one pressed keeps only its lines.
function findRepos() {
  const n = {}; for (const s of S) if (s.st !== 'none') n[s.repo] = (n[s.repo] || 0) + 1
  return Object.entries(n).sort((x, y) => y[1] - x[1] || x[0].localeCompare(y[0])).map(([r, i]) => b('find-repo', `${esc(r)} (${i})`, {d:'mac', x:r, c:nav.mac.find_repo === r ? 'btn p' : 'btn', more:`aria-pressed="${nav.mac.find_repo === r}"`})).join('')
}
const search = () => nav.mac.find === null ? '' : `<div class="veil find" data-a="unfind" data-d="mac"><div class="sheet" role="dialog" aria-label="Search" data-a="stay"><div class="q"><input data-f="mac:find:q" placeholder="K42, a word of a title or of the notes, an epic, a repository, a session…" aria-label="Search" value="${esc(nav.mac.find)}">${b('none', 'Open a folder…', {})}</div><div class="repos">${findRepos()}</div><div class="hits" data-hits>${found()}</div><footer>↵ session&emsp;⌘↵ on the board&emsp;↑↓ move&emsp;esc close</footer></div></div>`

// Under the bar of a root, or of one linked to it: the root, then every session under it. A click
// brings one in front in the same tab; ✓ is its Done.
function linkedRow(s) {
  const root = frontRoot(), all = root ? [root, ...under(root)] : []
  if (all.length < 2) return ''
  const chip = m => `<span class="lchip ${m === s ? `front st-${onBoard(m)}` : ''}">${b('lopen', `${m === s ? '' : `<span class="dot st-${onBoard(m)}"></span>`}<span>${m === root ? `<b>${esc(name(m))}</b>` : esc(name(m))}</span>`, {d:'mac', k:m.key, x:root.key, c:'', aria:`${name(m)}, ${stateOf(m)}`})}${m === root ? '' : b('step', '✓', {d:'mac', k:m.key, x:'Done', c:'ldone', aria:`Done: close ${m.key}`})}</span>`
  return `<nav class="linked" aria-label="Linked sessions"><small>${all.length - 1} linked</small>${all.map(chip).join('')}</nav>`
}
// The first time k0 is opened: `n.first` lines are done, the next one has the button.
const FIRST = [
  ['Claude Code', 'It is on this computer.', 'Claude Code is not on this computer. k0 works through it, so it has to be there first: install it, and k0 goes on by itself as soon as it finds it.', 'How to install it'],
  ['Your Claude account', 'You are signed in.', 'A terminal opens, and from it your browser, where you sign in. It is the only time you need one.', 'Sign in'],
  ['Your k0 account', 'You are signed in, and your account is open.', 'Your board is kept with it, and found again on any computer. You sign in once, in the browser.', 'Sign in with GitHub', 'Sign in with Google'],
  ['Git', 'It is on this computer.', 'Git is not on this computer. With it k0 shows your branches and gives each story its own copy to work in.', 'Install Git'],
  ['Your projects', '', 'Choose the folder that has all your projects in it. Every folder inside becomes a project on the board, and k0 reads nothing outside it.', 'Choose the folder…'],
]
function firstPage(n) {
  const line = ([name, done, todo, ...go], i) => `<li class="${i < n.first ? 'done' : i === n.first ? 'now' : ''}"><i>${i < n.first ? '✓' : i + 1}</i><div><b>${name}</b><p>${i < n.first ? done : todo}</p>${i === n.first ? `<span class="ways">${go.map(x => b('first', x, {d:'mac', c:'btn p'})).join('')}</span>` : ''}</div></li>`
  return `<div class="first"><h2>Welcome to k0</h2><p>A few things have to be in place. k0 checks them by itself, and asks you only for what it cannot do.</p><ol>${FIRST.map(line).join('')}</ol></div>`
}
// A picture of the message, in the conversation's place, drawn on: each mark has its number, and a note when one wants.
const PENS = [['Red', '#e03131'], ['Blue', '#1c7ed6'], ['Green', '#2f9e44'], ['Yellow', '#f5c400'], ['Black', '#1f1f1f']]
const MARKS = () => [{ n:1, pen:0, x:30, y:9, line:'M30 9 C31 16 29 24 30 34 M27.5 29 L30 34 L32.5 29', says:'lower than this' }, { n:2, pen:0, x:78, y:20, says:'only the icon, like the others' }]
function drawing(s) {
  const w = nav.mac.drawing, dots = w.marks.map(m => `<span class="mark" style="left:${m.x}%;top:${m.y}%;--p:${PENS[m.pen][1]}">${b('mark', m.n, {d:'mac', k:s.key, x:m.n, c:PENS[m.pen][0] === 'Yellow' ? 'dark' : '', aria:`The note of ${m.n}`})}${w.note === m.n ? `<span class="mnote"><b>(${m.n})</b> ${esc(m.says) || '<i>A note, then Enter</i>'}</span>` : ''}</span>`).join('')
  return `<div class="drawing"><header><b>[Image 1]</b><span class="quiet">Draw, or click on a thing to point at it</span><span class="grow"></span>${PENS.map((p, i) => b('pen', `<i style="background:${p[1]}"></i>`, {d:'mac', x:i, c:'pen' + (w.pen === i ? ' on' : ''), aria:p[0]})).join('')}${b('unmark', 'Undo', {d:'mac', c:'plain', off:!w.marks.length})}${b('undraw', 'Close', {d:'mac', c:'plain'})}</header>
    <div class="paper"><div class="sheet-of" data-a="point" data-d="mac"><u></u><i></i><i></i><i></i><em></em><svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">${w.marks.filter(m => m.line).map(m => `<path d="${m.line}" stroke="${PENS[m.pen][1]}"/>`).join('')}</svg>${dots}</div></div></div>`
}
const thumb = s => nav.mac.drawing ? `<div class="thumbs"><span class="thumb">${b('redraw', '<small>(1)</small>', {d:'mac', k:s.key, c:'', aria:'[Image 1]: a double click opens it to be drawn on'})}${nav.mac.drawing.marks.length ? `<em>✎ ${nav.mac.drawing.marks.length}</em>` : ''}${b('drop-picture', '×', {d:'mac', k:s.key, c:'x', aria:'Take the picture out'})}</span></div>` : ''
function mac() {
  const n = nav.mac, s = n.v === 'session' && get(n.k)
  return `<div class="device mac">${macStrip()}${s ? `${bar(s, 'mac')}${linkedRow(s)}<div class="desk ${n.file || n.uat && s.uat ? 'reading' : n.panel ? 'with-panel' : ''}"><div class="right">${n.drawing && n.drawing.open !== false ? drawing(s) : talk(s, 'mac')}${composer(s, 'mac')}</div>${n.file ? viewer(n.file) : n.uat && s.uat ? uat(s) : n.panel ? panel(s) : ''}</div>` : n.first != null ? firstPage(n) : board()}${search()}</div>`
}

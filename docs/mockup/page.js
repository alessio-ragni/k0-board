'use strict'
// The page around the devices: which one is shown, what is said beside it, and what every button does.

let view = 'mac', theme = matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light', feature = null
const VIEWS = [['mac', 'Mac'], ['phone', 'Phone'], ['tablet', 'Tablet'], ['web', 'Web'], ['car', 'Car'], ['all', 'Together'], ['features', 'Features']]
const DEVICE = { mac:'Mac', phone:'Phone', tablet:'Tablet', web:'Web', car:'Car' }

// The colours, from k0.js and nowhere else.
const css = (o, p = '') => Object.entries(o).map(([k, v]) => `--${p}${k.replace(/_/g, '-')}:${v}`).join(';')
const stateCss = Object.entries(K0.states).map(([k, v]) => `--${k}:${v.colour}`).join(';')
document.head.insertAdjacentHTML('beforeend', `<style>:root{${stateCss};${css(K0.paper.light)};${css(K0.days, 'day-')}}:root[data-theme=dark]{${css(K0.paper.dark)}}${Object.keys(K0.states).map(k => `.st-${k},.n-${k}{--c:var(--${k})}:root[data-theme=dark] :is(.st-${k},.n-${k}){--c:hsl(from var(--${k}) h calc(s * .85) calc(l * .9))}`).join('')}.st-none,.n-none{--c:var(--off)}.n-done{--c:${K0.notes.done}}.n-postponed,.n-out{--c:${K0.notes.postponed}}.n-discarded{--c:${K0.notes.discarded}}:root[data-theme=dark] .dot.n-discarded{box-shadow:inset 0 0 0 1px var(--muted-foreground)}</style>`)

// ── Where a feature is shown, on each device ───────────────────────────────
const KEY = { ask:'K12', plan:'K14', permission:'K2', turn:'K4', working:'K16', stopped:'K16', list:'K17', queue:'K12', commands:'K4', drop:'K4', draw:'K4', mates:'K19', effort:'K4', steps:'K4', context:'K4', story:'K12', files:'K4', uat:'K19', stars:'K4', linked:'K30' }
const ONLY_MAC = ['linked', 'stars', 'drop', 'draw', 'context', 'story', 'files', 'uat', 'board', 'labels', 'tickets', 'search', 'first']
function scene(d, x) {
  const n = nav[d], k = KEY[x]
  if (x === 'linked' && !get('K30')) S = S.concat(LINKED())
  if (d !== 'mac' && ONLY_MAC.includes(x)) x = x === 'board' || x === 'labels' || x === 'tickets' ? 'stories' : 'waiting'
  Object.assign(n, { sheet:null, menu:null, voice:null, file:null }); if (d === 'mac') { n.find = null; n.first = null }
  if (k && !(d !== 'mac' && ONLY_MAC.includes(x))) {
    const now = get(k), first = seed().find(s => s.key === k), needs = ['ask', 'queue', 'plan', 'permission'].includes(x)
    if (!now || needs && !now.ask || ['working', 'stopped'].includes(x) && now.st !== 'work') { clearTimeout(timers[k]); S = S.filter(s => s.key !== k).concat(first) }
    const s = get(k); delete seen[`${d}-${k}`]
    if (x !== 'waiting' && x !== 'stories') go(d, splits(d) ? 'home' : 'session', k)
    if (x === 'stopped') fall(s)
    if (x === 'queue') s.queue = 'Run the tests too.'; else if (x === 'ask') s.queue = null
    if (x === 'commands') put(d, k, 'draft', '/'); else if (/^\/[\w-]*\s?$/.test(draftOf(s, d))) put(d, k, 'draft', '')
    if (x === 'mates') put(d, k, 'draft', 'Ask @'); else if (/^Ask @[\w-]*$/.test(draftOf(s, d))) put(d, k, 'draft', '')
    if (x === 'drop') put(d, k, 'draft', '[Agenda.pdf] '); else if (draftOf(s, d) === '[Agenda.pdf] ') put(d, k, 'draft', '')
    if (d === 'mac') n.drawing = x === 'draw' ? { pen:0, note:null, marks:MARKS() } : null
    if (x === 'draw') put(d, k, 'draft', '[Image 1] '); else if (draftOf(s, d) === '[Image 1] ') put(d, k, 'draft', '')
    if (x === 'effort') big(d) ? n.menu = 'effort' : put(d, k, 'draft', '/effort ')
    if (x === 'steps') big(d) ? n.menu = 'steps' : n.sheet = k
    if (d === 'mac' && ['context', 'story', 'files'].includes(x)) { n.panel = true; n.tab = x }
    if (d === 'mac') n.uat = x === 'uat'
    if (x === 'stars') n.stars = ['K4', 'K19']
    return
  }
  if (d === 'mac') { if (x === 'search') { n.find = ''; n.find_repo = null; return } if (x === 'pair') return; go('mac', 'home'); if (x === 'first') { n.first = 0; n.tickets = false; return } n.tickets = x === 'tickets'; n.ticket = n.tickets ? 'T12' : null; if (x === 'labels') n.menu = 'module'; return }
  if (x === 'pair') n.paired = false
  if (x === 'drive') return ACT.drive({ d })
  if (x === 'screen') n.paired = true
  go(d, { waiting:'home', screen:'pair' }[x] || x)
}
const SHOWN = d => FEATURES.filter(f => !f[d].startsWith('No: ') && !(d === 'mac' && ['reach', 'lock', 'screen'].includes(f.id)))
// The feature asked for or, once the person goes elsewhere on the device, the one in front of them.
function inFront(d) {
  const n = nav[d], s = get(n.k)
  if (d === 'mac' && n.find !== null) return 'search'
  if (d === 'mac' && n.v === 'home' && n.first != null) return 'first'
  if (n.v === 'drive') return 'driving'; if (n.v === 'new') return 'new'; if (n.v === 'pair') return n.paired === false ? 'reach' : 'screen'; if (n.v === 'lock') return 'lock'; if (n.v === 'stories') return 'board'
  if (n.v === 'home' && !splits(d)) return d === 'mac' ? n.tickets ? 'tickets' : 'board' : 'waiting'
  return !s ? 'waiting' : s.ask ? { questions:'question', plan:'plan', permission:'permission' }[s.ask.type] : s.st === 'stopped' ? 'stopped' : s.st === 'work' ? 'steps' : s.key === 'K17' ? 'line' : 'talk'
}
const current = d => { const l = SHOWN(d); return l.find(f => f.id === feature) || l.find(f => f.id === inFront(d)) || l[0] }

function beside(d) {
  const f = current(d), list = `<nav class="features" aria-label="Features">${SHOWN(d).map(x => b('feature', x.name, {d, x:x.id, c:'', more:`aria-pressed="${x === f}"`})).join('')}</nav>`
  const others = Object.keys(DEVICE).filter(x => x !== d).map(x => `<dt>${DEVICE[x]}</dt><dd>${f[x]}</dd>`).join('')
  return [list, `<div class="notes"><h2>${f.name}</h2><p class="here">${f[d]}</p><dl>${others}</dl></div>`]
}

const ahead = () => K0.ahead.length ? `<div class="notes"><h2>Decided here, still to be done in k0</h2><ul class="decide">${K0.ahead.map(x => `<li><b>${x.what}</b>${x.why}</li>`).join('')}</ul></div>` : ''
const carSide = () => `<div class="notes"><h2>In the car</h2><p class="here">${car.cont ? 'Continuous is on: k0 goes on by itself, one blocked session after the other, and you can still press whatever you like. Press Continuous again to turn it off.' : 'k0 opens in silence. Press a group, press Talk, or turn Continuous on and k0 talks to you for the whole drive.'}</p>
  <div class="jump">${Object.entries(TALKS).map(([i, t]) => b('car-talk', t.name, {x:i, c:'', more:`aria-pressed="${car.d === i}"`})).join('')}</div>
  <div class="play">${car.steps ? b('car-play', car.play ? 'Pause' : 'Play', {c:'btn p'}) + b('car-next', 'Next line') : ''}${b('sound', sound ? 'Turn the voice off' : 'Turn the voice on')}</div>
  <div class="lines" data-s="lines" data-talk aria-live="polite">${car.log.map((l, i) => `<div class="${l.you ? 'me' : l.note ? 'aside' : ''} ${i === car.log.length - 1 ? 'now' : ''}">${l.note ? '' : `<b>${l.you ? 'You' : 'k0'}</b>  `}${esc(l.k0 || l.you || l.note)}</div>`).join('') || '<div>Open k0 on the car’s screen, or pick a conversation above. What is said is written here, never in the car.</div>'}</div></div>`
const carRules = () => `<div class="notes"><h3>What holds everywhere in the car</h3><ul>${['It is a conversation. Say it in your own words, ask about the plan or the question, and k0 answers in a sentence or two. A small Claude on your Mac does the understanding, on your own subscription.', 'A number, a yes, a no and a stop are understood at once, without it.', 'You can speak over k0, or touch the wave: it stops in the middle of a word and listens.', 'Stop, said or pressed, turns Continuous off for good.', 'It speaks Italian or English, whichever you spoke last. Until you speak, the language of the session.', 'k0 says nothing until you press something. With Continuous on it speaks by itself, but only for who is blocked: a plan, a permission, a question, one that stopped halfway.', 'With no CarPlay, the same screens are the driving mode of the phone and the tablet: Drive, on the first screen.', 'It always begins with which session it is, and in which repository.', 'It never interrupts. You finish the session you are on, then comes the one that has waited longest.', 'Plans, permissions and closing a story need a clear yes to that very question, understood by k0 itself and never by Claude.', 'Answers and “go” are sent at once, and k0 repeats what it sent.', 'Apple wants the voice screen up while k0 speaks or listens: a title, two big buttons and the two corners. Lists and grids come before and after, and those scroll and can be pressed.', 'Apple does not allow the text of an answer on the car’s screen. Names, states and short choices are what is there.', 'The microphone is on only while k0 listens. In between, the music comes back. There are no warning sounds.', 'What is said is written down by Whisper on your Mac; k0 speaks with the phone’s own voice.'].map(x => `<li>${x}</li>`).join('')}</ul></div>`
const table = () => `<div class="notes"><h2>Every feature, on every device</h2><p class="here">Press one to see it. When k0 changes, this list changes with it.</p><div class="scroll-x"><table><thead><tr><th></th>${Object.values(DEVICE).map(x => `<th>${x}</th>`).join('')}</tr></thead><tbody>${FEATURES.map(f => `<tr><th>${f.name}</th>${Object.keys(DEVICE).map(d => { const no = f[d].startsWith('No: '), t = no ? f[d].slice(4) : f[d]; return `<td class="${no ? 'absent' : ''}">${no ? `<b>Not here.</b> ${t[0].toUpperCase() + t.slice(1)}` : d === 'car' || d === 'mac' && f.id === 'reach' ? t : `${t} ${b('see', 'See it', {d, x:f.id, c:'see'})}`}</td>` }).join('')}</tr>`).join('')}</tbody></table></div></div>${ahead()}`

function page() {
  if (view === 'features') return `<div class="four">${table()}</div>`
  if (view === 'car') return `<div class="with-notes"><div class="fit" data-car>${carScreen()}</div>${carSide()}</div>${carGallery()}${carRules()}`
  if (view === 'all') return `<div class="four"><p>All of these show the same sessions. Answer on one and look at the others.</p><div class="pair"><div class="fit" data-w>${mac()}</div><div class="fit" data-h>${phone()}</div></div><div class="pair2"><div class="fit" data-car>${carScreen()}</div>${carSide()}</div></div>`
  const [list, side] = beside(view)
  if (view === 'phone') return `<div class="with-list three">${list}<div class="fit" data-h>${phone()}</div>${side}</div>`
  const size = view === 'web' ? `<div class="seg small">${b('web-wide', 'Wide window', {x:'1', c:'', more:`aria-pressed="${nav.web.wide}"`})}${b('web-wide', 'Narrow window', {x:'', c:'', more:`aria-pressed="${!nav.web.wide}"`})}</div>` : ''
  return `<div class="with-list">${list}<div>${size}<div class="fit" data-w>${{ mac, tablet, web }[view]()}</div>${side}</div></div>`
}
function head() {
  const p = (a, x, l, on) => b(a, l, {x, c:'', more:`aria-pressed="${on}"`})
  return `<h1><span class="k0i">k0</span>The mockup</h1><nav class="seg" aria-label="Device">${VIEWS.map(([x, l]) => p('view', x, l, view === x)).join('')}</nav><span class="grow"></span><div class="seg" aria-label="Theme">${p('theme', 'light', 'Light', theme === 'light')}${p('theme', 'dark', 'Dark', theme === 'dark')}</div><div class="seg" aria-label="The Mac">${p('awake', '1', 'Mac awake', awake)}${p('awake', '', 'Mac asleep', !awake)}</div>${b('reset', 'Start over', {c:'flat'})}`
}

// ── Drawing: everything again, keeping the cursor and the scroll ───────────
const seen = {}
function draw() {
  const f = document.activeElement, fid = f && f.dataset && f.dataset.f, sel = fid && [f.selectionStart, f.selectionEnd], pos = {}
  document.querySelectorAll('[data-s]').forEach(e => { pos[e.dataset.s] = [e.scrollTop, e.scrollLeft] })
  document.documentElement.dataset.theme = theme
  $('#top').innerHTML = head(); $('#main').innerHTML = page(); fit()
  document.querySelectorAll('[data-s]').forEach(e => {
    const p = pos[e.dataset.s], c = $('[data-card]', e), n = e.childElementCount
    if (e.hasAttribute('data-talk')) {
      const grew = seen[e.dataset.s] !== n; seen[e.dataset.s] = n
      e.scrollTop = !p || grew ? (c ? Math.max(0, c.offsetTop - e.offsetTop - 10) : e.scrollHeight) : p[0]
    } else if (p) { e.scrollTop = p[0]; e.scrollLeft = p[1] }
  })
  if (fid) { const e = $(`[data-f="${CSS.escape(fid)}"]`); if (e) { e.focus({preventScroll:true}); try { e.setSelectionRange(...sel) } catch {} } }
  if (nav.mac.find !== null && !fid) { const e = $('[data-f="mac:find:q"]'); if (e) e.focus({preventScroll:true}) }
  tabs()
}
const grow = e => { e.style.height = 'auto'; e.style.height = Math.min(e.scrollHeight + 4, 260) + 'px'; e.style.overflowY = e.scrollHeight > 256 ? 'auto' : 'hidden'; e.scrollTop = e.scrollHeight }
// +N more: the tabs not wholly in sight, with a star or without. The one in front is brought into
// sight when it changes.
function tabs() {
  const all = [...document.querySelectorAll('[data-tabs]')], out = $('[data-more]'); if (!all.length) return
  const k = nav.mac.v === 'session' ? nav.mac.k : '', moved = seen.tab !== k
  const count = () => { const n = all.flatMap(t => [...t.children].filter(e => { const l = e.offsetLeft - t.scrollLeft; return l < -1 || l + e.offsetWidth > t.clientWidth + 1 })).length; out.textContent = n ? `+${n} more` : ''; out.parentElement.hidden = !n }
  count()                                          // first, because its own width takes room from the tabs
  if (moved) for (const t of all) { const front = $('.tab.front', t); if (!front) continue; const l = front.offsetLeft; if (l < t.scrollLeft || l + front.offsetWidth > t.scrollLeft + t.clientWidth) t.scrollLeft = l + front.offsetWidth - t.clientWidth; count() }
  seen.tab = k
  all.forEach(t => { t.onscroll = count })
}
function fit() {
  document.querySelectorAll('textarea[rows="1"]').forEach(grow)
  const small = innerWidth <= 1000, el = q => $(q + '>*'), set = (e, z) => { e.style.zoom = z; return e.offsetWidth * z }
  const p = el('[data-h]'), w = el('[data-w]'), c = el('[data-car]'), aside = $('.features'), room = $('#main').clientWidth - (small ? 56 : 80) - (aside && !small ? aside.offsetWidth + 24 : 0)
  document.querySelectorAll('.fit>*').forEach(e => e.style.zoom = 1)
  const tall = innerHeight - $('#top').offsetHeight - 80
  const pw = p && innerWidth <= 600 && view === 'phone' ? 0 : p ? set(p, Math.min(1, Math.max(.62, tall / p.offsetHeight), room / p.offsetWidth)) : 0
  if (w) set(w, view === 'all' ? Math.min(1.15, (small ? room : room - pw - 100) / w.offsetWidth) : Math.min(1.35, room / w.offsetWidth, small ? 1.35 : Math.max(.7, (tall - (view === 'web' ? 46 : 0)) / w.offsetHeight)))
  if (c) set(c, Math.min(1, (small ? room : room * .56) / c.offsetWidth))
  document.querySelectorAll('.shots figure').forEach(f => { f.querySelector('.car').style.zoom = f.clientWidth / 800 })
}

// ── What each button does ──────────────────────────────────────────────────
const PHRASE = { K4:'Go. And when the preview is up, give me the link.', K12:'Keep the state and the arrows, hide the rest.', K14:'Keep the dot on the tabs behind, and make it a bit bigger.', K17:'Twice as big as now.', K2:'Not today. Try it on a copy of the data first.', new:'On the site, the links in the footer don’t work on phones. I’d like them fixed.' }
let hearing
function listen(d, k, x) {
  clearTimeout(hearing); nav[d].voice = { k, x, text:PHRASE[k] || 'Go on, and tell me when you have finished.', writing:false }; draw()
}
function written(e) { const v = nav[e.d].voice; nav[e.d].voice = null; if (!v) return; const was = value(e.d, v.k, v.x); put(e.d, v.k, v.x, was ? was + (/\s$/.test(was) ? '' : ' ') + v.text : v.text); if (v.k === 'new') return compose(e.d); if (v.x === 'draft') go(e.d, splits(e.d) ? nav[e.d].v === 'stories' ? 'stories' : 'home' : 'session', v.k) }
function put(d, k, x, text) {                      // where what was written or said belongs
  if (k === 'find') return void (nav.mac.find = text)
  if (k === 'files') return void (nav.mac.file_q = text)
  if (k === 'new') return void (nav[d].form[x === 'title' ? 'title' : x === 'repo' ? 'repo' : 'text'] = text)
  const s = get(k); if (!s) return
  if (x === 'words' && s.ask && s.ask.qs) s.ask.qs[s.ask.at].words = text
  else if (x === 'no' && s.ask) s.ask.words = text
  else (s.draft = s.draft || {})[d] = text
}
const value = (d, k, x) => { if (k === 'new') return nav[d].form.text; const s = get(k); return x === 'words' ? s.ask.qs[s.ask.at].words : x === 'no' ? s.ask.words : draftOf(s, d) }
function go(d, v, k) { const n = nav[d]; n.v = v; n.sheet = n.voice = n.menu = n.file = null; if (d === 'mac') { n.uat = false; n.look = null } if (k !== undefined) n.k = k; if (v === 'new') n.form = { text:'', title:'', repo:'site' } }
const open = (d, k) => { const s = get(k); if (!s) return; if (s.st === 'none') return void (nav[d].sheet = k); delete seen[`${d}-${k}`]; splits(d) && nav[d].v === 'stories' ? (nav[d].k = k, nav[d].menu = null) : go(d, splits(d) ? 'home' : 'session', k) }
const toBox = (d, k) => setTimeout(() => { const t = $(`[data-f="${d}:${k}:draft"]`); if (t) { t.focus({preventScroll:true}); t.setSelectionRange(t.value.length, t.value.length) } })
// The repository named in what was said is the one picked; the longest name, when one holds another.
const flat = t => t.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '')
const namedRepo = t => REPOS.filter(r => flat(t).includes(flat(r))).sort((a, b) => b.length - a.length)[0]
function compose(d) { const f = nav[d].form; f.repo = namedRepo(f.text) || f.repo; f.title = /footer/i.test(f.text) ? 'Fix-Footer-Links' : f.text.replace(/[^\p{L}\p{N} ]/gu, '').split(/\s+/).filter(w => w.length > 2).slice(0, 6).map(w => w[0].toUpperCase() + w.slice(1)).join('-') || 'New-Story' }
// A command after what is written, which stays: never twice, and one without its story takes it.
function joined(was, cmd) {
  const end = [cmd, cmd.split(' ')[0]].find(c => was.trimEnd() === c || was.trimEnd().endsWith(c) && /\s$/.test(was.trimEnd().slice(0, -c.length)))
  const rest = end ? was.trimEnd().slice(0, -end.length) : was
  return rest.trim() ? rest + (/\s$/.test(rest) ? '' : ' ') + cmd : cmd
}
function doStep(d, k, x) { const s = get(k); nav[d].sheet = nav[d].menu = null; if (s.st === 'none') begin(s, x); else { const t = joined(draftOf(s, d), `/k0-${x.toLowerCase()} ${s.key}`); put(d, k, 'draft', ''); say(s, t) } splits(d) ? go(d, nav[d].v === 'stories' ? 'stories' : 'home', k) : go(d, 'session', k); if (d === 'mac' && x === 'UAT') nav.mac.uat = true }

const ACT = {
  view:e => { view = e.x; location.hash = e.x; scrollTo(0, 0); const f = nav[view] && SHOWN(view).find(f => f.id === feature); if (f) scene(view, f.scene) }, theme:e => { theme = e.x }, awake:e => { awake = !!e.x; if (!awake) { hush(); car.play = false } }, wake:() => { awake = true },
  reset:() => { Object.values(timers).forEach(clearTimeout); clearInterval(hearing); hush(); for (const k in seen) delete seen[k]; S = seed(); const w = nav.web.wide; nav = fresh(); nav.web.wide = w; awake = true; seq = 20; car = parked(); for (const k in LABELS) if (!S.some(s => s.key === k)) delete LABELS[k]; feature = null },
  feature:e => { feature = e.x; scene(e.d, FEATURES.find(f => f.id === e.x).scene) }, see:e => { view = e.d; location.hash = e.d; scrollTo(0, 0); ACT.feature(e) }, none:() => false, 'web-wide':e => { nav.web.wide = !!e.x; if (!nav.web.k) nav.web.k = (live()[0] || {}).key; if (['home', 'session'].includes(nav.web.v)) nav.web.v = e.x ? 'home' : 'session' },
  first:() => { nav.mac.first = nav.mac.first < FIRST.length - 1 ? nav.mac.first + 1 : null; if (nav.mac.first === null) feature = 'board' },
  home:e => go(e.d, 'home'), stories:e => go(e.d, 'stories'), new:e => go(e.d, 'new'), pair:e => go(e.d, 'pair'), unpair:e => { nav[e.d].paired = false }, paired:e => { nav[e.d].paired = true; go(e.d, 'home') },
  open:e => { nav.mac.from = null; open(e.d, e.k) }, lopen:e => { open(e.d, e.k); nav.mac.from = e.x }, link:e => open(e.d, e.k), untab:() => { nav.mac.stars = nav.mac.stars.filter(k => k !== nav.mac.k); go('mac', 'home') },
  star:e => { const l = nav.mac.stars; nav.mac.stars = l.includes(e.k) ? l.filter(k => k !== e.k) : [...l, e.k] },
  find:() => { nav.mac.find = ''; nav.mac.find_repo = null }, 'find-repo':e => { nav.mac.find_repo = nav.mac.find_repo === e.x ? null : e.x }, unfind:() => { nav.mac.find = null }, hit:e => { nav.mac.find = null; open('mac', e.k) },
  filter:e => { const o = nav.mac.off; nav.mac.off = o.includes(e.x) ? o.filter(x => x !== e.x) : [...o, e.x] },
  type:e => { const o = nav.mac.types; nav.mac.types = o.includes(e.x) ? o.filter(x => x !== e.x) : [...o, e.x] }, module:e => { nav.mac.module = e.x ? e.x.slice(1) : null; nav.mac.menu = null },
  power:e => { nav.mac.power = e.x; nav.mac.menu = null },
  tickets:e => { nav.mac.tickets = !!e.x; nav.mac.ticket = null }, ticket:e => { nav.mac.ticket = nav.mac.ticket === e.x ? null : e.x },
  panel:() => { nav.mac.panel = !nav.mac.panel }, ptab:e => { nav.mac.tab = e.x; nav.mac.menu = null }, only:() => { nav.mac.all = !nav.mac.all }, docs:() => { nav.mac.docs = !nav.mac.docs }, file:e => { nav.mac.file = e.x || null },
  pen:e => { nav.mac.drawing.pen = +e.x }, mark:e => { const w = nav.mac.drawing; w.note = w.note === +e.x ? null : +e.x }, unmark:() => { const w = nav.mac.drawing; w.marks.pop(); w.note = null }, undraw:() => { nav.mac.drawing.open = false },
  redraw:() => { nav.mac.drawing.open = true }, 'drop-picture':e => { nav.mac.drawing = null; put('mac', e.k, 'draft', draftOf(get(e.k), 'mac').replace('[Image 1] ', '')) },
  point:(e, el, ev) => { const w = nav.mac.drawing, r = el.getBoundingClientRect(), n = (w.given = Math.max(w.given || 0, ...w.marks.map(m => m.n)) + 1); w.marks.push({ n, pen:w.pen, x:(ev.clientX - r.left) / r.width * 100, y:(ev.clientY - r.top) / r.height * 100, says:'' }); w.note = n },
  weekends:e => { nav.mac.weekends = !!e.x },
  ulook:e => { nav.mac.uat = true; nav.mac.look = e.x === '' ? null : e.x }, uat:e => { nav.mac.uat = !!e.x; nav.mac.look = null }, uyes:e => { get(e.k).uat.ok = true }, ufold:e => { const p = get(e.k).uat.parts[+e.x]; p.open = !(p.open ?? !p.steps.every(x => x.st === 'pass')) },
  utick:e => { const x = uatSteps(get(e.k)).find(x => x.n === e.x); x.st = x.st === 'pass' ? 'todo' : 'pass'; x.by = 'You'; delete x.note }, uwrong:e => { const x = uatSteps(get(e.k)).find(x => x.n === e.x); x.st = 'fail'; x.by = 'You'; ACT.quote({ d:'mac', k:e.k, x:`> ${x.n} ${x.does}` }) },
  udo:e => { doStep('mac', e.k, 'UAT') },
  fold:e => { const i = get(e.k).items[+e.x]; i.open = !i.open }, copy:(e, el) => { navigator.clipboard && navigator.clipboard.writeText(el.closest('.code').querySelector('pre').textContent).catch(() => {}); el.innerHTML = icon.check; el.title = 'Copied'; setTimeout(() => { if (el.isConnected) { el.innerHTML = icon.copy; el.title = 'Copy' } }, 1500); return false },
  cmd:(e, el, ev) => { const s = get(e.k); if (ev.metaKey || ev.ctrlKey) return say(s, e.x); put(e.d, e.k, 'draft', joined(draftOf(s, e.d), e.x) + ' '); toBox(e.d, e.k) },
  pick:e => { const a = get(e.k).ask, q = a.qs[a.at], i = +e.x; if (q.many) q.picked = q.picked.includes(i) ? q.picked.filter(x => x !== i) : [...q.picked, i].sort(); else { q.picked = [i]; const next = missing(a); if (next >= 0) a.at = next } },
  q:e => { get(e.k).ask.at = +e.x }, show:e => { const c = $(`[data-s="${e.d}-${e.k}"] [data-card]`); if (c) c.scrollIntoView({block:'nearest'}); return false }, answer:e => answer(get(e.k)), plan:e => approvePlan(get(e.k), e.x), allow:e => { const s = get(e.k); permit(s, e.x, s.ask.words.trim()) },
  send:e => { const s = get(e.k), t = value(e.d, e.k, 'draft'); if (t.trim()) { put(e.d, e.k, 'draft', ''); say(s, t) } },
  quote:e => { const was = value(e.d, e.k, 'draft').trimEnd(); put(e.d, e.k, 'draft', (was ? was + '\n\n' : '') + e.x + '\n\n'); toBox(e.d, e.k) },
  'pick-word':(e, el) => { const x = el.dataset.into; put(e.d, e.k, x, (value(e.d, e.k, x) || '').replace(/[/@][\w-]*$/, '') + e.x + ' '); setTimeout(() => { const t = $(`[data-f="${e.d}:${e.k}:${x}"]`); if (t) { t.focus({preventScroll:true}); t.setSelectionRange(t.value.length, t.value.length) } }) },
  'pick-cmd':e => { const s = get(e.k), [c, v] = e.x.split(' '), t = draftOf(s, e.d); nav[e.d].menu = null; if (v) { setValue(s, c, v); if (t.startsWith(c)) put(e.d, e.k, 'draft', ''); return } put(e.d, e.k, 'draft', t.replace(/[/@][\w-]*$/, '') + c + ' '); toBox(e.d, e.k) },
  unqueue:e => { const s = get(e.k); put(e.d, e.k, 'draft', s.queue); s.queue = null }, stop:e => stop(get(e.k)), resume:e => resume(get(e.k)), mode:e => { const s = get(e.k); s.mode = s.mode === 'plan' ? 'free' : 'plan' },
  menu:e => { if (e.x === 'steps' && !big(e.d)) return void (nav[e.d].sheet = e.k); nav[e.d].menu = nav[e.d].menu === e.x ? null : e.x }, close:e => { nav[e.d].sheet = null }, stay:() => false, step:e => doStep(e.d, e.k, e.x),
  mic:e => { listen(e.d, e.k, e.x); return false }, 'voice-no':e => { nav[e.d].voice = null; clearTimeout(hearing) },
  // The Mac writes it down: the words are there at the end, not while one speaks.
  'voice-ok':e => { nav[e.d].voice.writing = true; clearTimeout(hearing); hearing = setTimeout(() => { written(e); draw() }, 900) },
  unlock:e => go(e.d, 'home'), screen:e => { nav[e.d].screen = !!e.x },
  compose:e => compose(e.d), create:e => { const f = nav[e.d].form, s = create(f.title.trim().replace(/\s+/g, '-'), f.text.trim(), f.repo, e.x); e.x ? go(e.d, splits(e.d) ? 'home' : 'session', s.key) : go(e.d, 'stories') },
  drive:e => { hush(); car = parked(); car.screen = 'home'; go(e.d, 'drive') }, 'drive-leave':e => { hush(); car = parked(); go(e.d, 'home') },
  'car-open':carHome, 'car-home':() => { car.cont = false; carHome() }, 'car-hush':() => { hush(); if (!ended()) { car.play = true; advance() } return false }, 'car-park':() => { hush(); car = parked() },
  'car-cont':() => { if (car.cont) { car.cont = false; return carHome() } drive(); return false }, 'car-ask':() => { ask(); return false }, 'car-new':() => { carTalk('story', carStory(), NOT_MADE); return false },
  'car-group':e => { hush(); car.play = false; car.group = e.x; car.screen = 'list' }, 'car-item':e => { tapped(get(e.k)); return false },
  'car-talk':e => { ACT.reset(); jump(e.x); return false },
  'car-yes':() => { hush(); const at = car.steps.findIndex((s, i) => i > car.i && s.yes); meanwhile(at); car.i = at - 1; car.play = true; advance(); return false },
  'car-no':() => { hush(); meanwhile(); if (car.key) car.later.push(car.key); car.steps = [...car.steps.slice(0, car.i + 1), {you:'No.'}, {k0:car.no, ui:{ ...car.ui, btns:[STOP] }}]; car.play = true; advance(); return false },
  'car-later':() => { hush(); meanwhile(); if (car.key) car.later.push(car.key); car.steps = [...car.steps.slice(0, car.i + 1), {you:'Later.'}, {k0:'All right, later.', ui:{ ...car.ui, btns:[STOP] }}]; car.play = true; advance(); return false },
  'car-choices':() => { let at = car.i; while (!car.steps[at].opts) at--; hush(); car.play = false; car.q = car.steps[at]; car.picks = []; car.screen = 'choices' }, 'car-back':() => { car.screen = 'voice'; car.play = true; advance(); return false },
  'car-pick':e => { const i = +e.x; if (!car.q.many) { answerWith([i]); return false } car.picks = car.picks.includes(i) ? car.picks.filter(x => x !== i) : [...car.picks, i].sort() }, 'car-send':() => { answerWith(car.picks); return false },
  'car-else':() => { answerWith([], car.key ? (PHRASE[car.key] || 'Do it the way you think is best, and tell me why.') : 'The same as the last one.'); return false },
  'car-play':() => { if (car.play) { car.play = false; hush(); return } car.play = true; if (car.screen === 'home' && !car.cont && TALKS[car.d]) return ACT['car-talk']({x:car.d}); advance(); return false },
  'car-next':() => { hush(); car.play = false; advance(); return false }, sound:() => { sound = !sound; if (!sound && 'speechSynthesis' in window) speechSynthesis.cancel() },
}

const MOVES = ['drive', 'drive-leave', 'open', 'link', 'home', 'stories', 'new', 'pair', 'find', 'unfind', 'hit', 'untab', 'tickets', 'step', 'create', 'paired', 'answer', 'plan', 'allow', 'send']
document.addEventListener('click', ev => { const el = ev.target.closest('[data-a]'); if (!el || el.disabled) return; if (MOVES.includes(el.dataset.a)) feature = null; if (ACT[el.dataset.a]({ d:el.dataset.d, k:el.dataset.k, x:el.dataset.x }, el, ev) !== false) draw() })
// A double click on a tab: its name is changed there, and the key stays out of it.
const naming = () => $('[data-rename]')
function named(keep) {
  const box = naming(), s = box && get(box.dataset.rename); if (!nav.mac.renaming) return
  nav.mac.renaming = null
  const t = s && box.value.trim().split(/[\s-]+/).filter(Boolean).map(w => w[0].toUpperCase() + w.slice(1)).join('-')
  if (keep && t) s.title = t
  draw()
}
document.addEventListener('dblclick', ev => { const el = ev.target.closest('.mac .tab [data-a=open]'); if (!el) return; nav.mac.renaming = el.dataset.k; draw(); naming().focus(); naming().select() })
document.addEventListener('focusout', ev => { if (ev.target.dataset && ev.target.dataset.rename) setTimeout(() => named(true)) })
document.addEventListener('input', ev => {
  const f = ev.target.dataset.f; if (!f) return
  const [d, k, x] = f.split(':'), had = x === 'draft' && ready(value(d, k, x)), full = x === 'words' && answerable(get(k))
  put(d, k, x, ev.target.value)
  if (ev.target.rows === 1) grow(ev.target)
  if (k === 'find') $('[data-hits]').innerHTML = found()
  else if (k === 'files') draw()
  else if (k === 'new') document.querySelectorAll('[data-cont]').forEach(e => e.disabled = !nav[d].form.text.trim())
  else if (x === 'words' || x === 'no') { if (x === 'words' && full !== answerable(get(k))) return draw(); const p = $(`[data-wpop="${d}:${x}"]`); if (p) p.innerHTML = wordsPop(get(k), d, x) }
  else if (x === 'draft') { nav[d].menu = null; if (d !== 'mac' && had !== ready(ev.target.value)) draw(); else { const p = $(`[data-pop="${d}"]`); if (p) p.innerHTML = popup(get(k), d) } }
})
// A file dragged in, on the Mac: let go anywhere on the session, its name goes in the box.
const held = ev => { const at = ev.target.closest?.('.mac'), box = at?.querySelector('textarea[data-f$=":draft"]'); return ev.dataTransfer?.types.includes('Files') && box ? box : null }
const letGo = () => document.querySelectorAll('.held').forEach(x => x.classList.remove('held'))
document.addEventListener('dragover', ev => { const box = held(ev); letGo(); if (box) { ev.preventDefault(); box.classList.add('held') } })
document.addEventListener('dragleave', letGo)
document.addEventListener('drop', ev => {
  const box = held(ev); letGo(); if (!box) return
  ev.preventDefault()
  box.setRangeText([...ev.dataTransfer.files].map(f => `[${f.name}] `).join(''), box.selectionStart, box.selectionEnd, 'end')
  box.dispatchEvent(new Event('input', { bubbles:true })); box.focus()
})
document.addEventListener('keydown', ev => {
  if (ev.target.dataset && ev.target.dataset.rename && (ev.key === 'Enter' || ev.key === 'Escape')) return named(ev.key === 'Enter')
  const f = ev.target.dataset && ev.target.dataset.f
  if (f && ev.key === 'Enter' && (ev.metaKey || ev.ctrlKey)) { const [d, k, x] = f.split(':'); if (x === 'draft') { ACT.send({d, k}); draw() } }
  if (ev.key === 'Enter' && ev.target.matches('.lines-of [data-a],a[data-a]')) { ev.preventDefault(); ev.target.click() }
  if (ev.key === 'Escape') { for (const d in nav) nav[d].sheet = nav[d].voice = nav[d].menu = null; nav.mac.find = nav.mac.ticket = null; clearTimeout(hearing); draw() }
})
setInterval(() => document.querySelectorAll('[data-since]').forEach(e => e.textContent = clock(+e.dataset.since)), 1000)
addEventListener('resize', () => { fit(); tabs() })
const asked = location.hash.slice(1); if (VIEWS.some(v => v[0] === asked)) view = asked
draw()

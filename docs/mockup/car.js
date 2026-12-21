'use strict'
// The car. iOS draws these screens from its own templates and k0 only fills them in: a grid of round
// buttons in rows of four, a list of twelve lines, the voice screen with a title, two buttons and the
// corners above, an alert. The voice screen has to be up while k0 speaks or listens, and what is said
// is never written there.
//
// One version, pressed or spoken. Nothing is said until something is pressed. With Continuous on, k0
// goes on by itself for the whole drive: it says who is blocked, one at a time, and is quiet between.
//
// It is a conversation: whatever is not a number, a yes, a no or a stop goes to a Claude on the Mac,
// which answers in a sentence or two. The phone's and the tablet's driving mode are these same screens.

const SVG = { yes:'<path d="M5 12.5l4.5 4.5L19 7.5"/>', no:'<path d="M6 6l12 12M18 6L6 18"/>', later:'<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>', stop:'<rect x="6.5" y="6.5" width="11" height="11" rx="2"/>',
  approve:'<path d="M12 3l7.5 3v5.5c0 4.6-3.2 8-7.5 9.5-4.3-1.5-7.5-4.9-7.5-9.5V6z"/><path d="M8.7 12l2.4 2.4 4.3-4.6"/>', answer:'<path d="M4 5h16v11.5H12L7.5 20.5v-4H4z"/><path d="M10 9a2 2 0 1 1 2.6 1.9c-.4.2-.6.5-.6 1M12 14h.01"/>', finished:'<path d="M6 21V4M6 5h12l-2.5 4L18 13H6"/>' }
const ico = n => SVG[n] ? svg(SVG[n]) : icon[n]
const parked = () => ({ screen:'dash', group:null, ui:null, log:[], i:-1, d:null, key:null, steps:null, no:'', play:false, cont:false, later:[], served:0, met:false, woke:0, over:false, picks:[], form:{}, sent:'' })
let car = parked(), sound = true, tick

// ── Who is where ───────────────────────────────────────────────────────────
const GROUPS = { approve:['To approve', s => s.st === 'approve'], answer:['To answer', s => s.st === 'ask' || s.st === 'stopped'], finished:['Finished', s => s.st === 'turn' || s.st === 'off' && s.board === 'Review'] }
const mins = s => { const [n, u] = s.ago.split(' '); return u ? n * { min:1, h:60, d:1440 }[u] : 0 }
const inGroup = (g, all = S) => all.filter(GROUPS[g][1]).sort((a, b) => mins(b) - mins(a))
const blocked = () => [...inGroup('approve'), ...inGroup('answer')].sort((a, b) => mins(b) - mins(a))
const how = s => s.st === 'off' ? 'In review' : stateOf(s)
const who = s => `${spoken(s)}, in ${s.repo}`
const ORDINAL = ['One', 'Two', 'Three', 'Four', 'Five', 'Six']

// ── What is said ───────────────────────────────────────────────────────────
// A step is something k0 says, something you say, or a note on what happens meanwhile. k0's carries the
// screen; yours keeps it, listening. `opts` are the choices Show choices opens.
const LATER = ['car-later', 'Later', 'later'], STOP = ['car-home', 'Stop', 'stop'], YES_NO = [['car-yes', 'Yes', 'yes'], ['car-no', 'No', 'no']], CHOICES = ['car-choices', 'Show choices', 'list']
const on = (s, btns = [STOP]) => ({ title:`${spoken(s)} · ${s.repo}`, btns })
const SUMMARY = {
  K14:'The tab in front takes the colour of its session, the ones behind keep a dot, and Settings stays white. Two files change.',
  K2:'It wants to run the new migration on staging, not on the live site.',
  K4:'The three plans are on the page, with no prices. If you say go, it publishes the preview.',
  K19:'A file opens beside the conversation, or over the whole width.',
}
const low = t => t[0].toLowerCase() + t.slice(1)
const readOut = (q, many) => q.map((c, i) => `${ORDINAL[i]}, ${low(c.replace(' (Recommended)', ', which it recommends'))}.`).join(' ') + (many ? ' Which ones?' : ' Which one?') + ' Or tell me something else.'
const said = (l, idxs) => idxs.map(i => low(l[i].replace(' (Recommended)', ''))).join(', and ')

function about(s, o = {}) {
  const still = on(s, [STOP])
  if (s.st === 'stopped') return [{k0:`${who(s)}, stopped halfway. Shall I tell it to go on?`, ui:on(s, YES_NO)}, {you:'Yes.', yes:true, fx:() => resume(s)}, {k0:'Sent: go on. It’s picking the work up.', ui:still}]
  if (s.ask && s.ask.type === 'questions') return asks(s)
  if (s.ask && s.ask.type === 'plan') return [
    {k0:`${who(s)}, has its plan ready. ${SUMMARY[s.key] || stripped(s.ask.body.split('</p>')[0])} Shall I approve it, and let it go ahead without asking you?`, ui:on(s, YES_NO)},
    ...(o.vague ? [{you:'Mm, I suppose. What about the board?'}, {k0:'That wasn’t a yes, so nothing is approved. The board stays white too. Shall I approve the plan?', ui:on(s, YES_NO)}] : []),
    {you:'Yes.', yes:true, fx:() => s.ask && approvePlan(s, 'free')}, {k0:'Approved. It has started.', ui:still}]
  if (s.ask) return [{k0:`${who(s)}, needs a permission. ${SUMMARY[s.key] || s.ask.about + '.'} Shall I allow it, this once?`, ui:on(s, YES_NO)}, {you:'Yes.', yes:true, fx:() => s.ask && permit(s, 'once')}, {k0:'Allowed. It’s running.', ui:still}]
  if (s.st === 'turn') return [{k0:`${who(s)}, has finished. ${SUMMARY[s.key] || s.wants} What shall I tell it?`, ui:on(s, [LATER, STOP])}, {you:'Go.', fx:() => say(s, 'Go.')}, {k0:'Sent: go. It’s working on it.', ui:still}]
  if (s.st === 'off') return [{k0:`${who(s)}, is in review. ${SUMMARY[s.key] || s.tldr} Shall I close the story?`, ui:on(s, YES_NO)}, {you:'Yes.', yes:true, fx:() => shut(s)}, {k0:'Closed.', ui:{ title:'Closed', btns:[STOP] }}]
  return [{k0:`${who(s)}, is at work. There is nothing to answer.`, ui:still}]
}
const refused = s => s.st === 'stopped' ? 'All right. It stays where it stopped.' : s.st === 'off' ? 'All right. It stays in review.' : s.ask && s.ask.type === 'plan' ? 'All right. The plan stays there, and nothing has started.' : 'All right, I haven’t allowed it. It’s still waiting.'
function asks(s) {
  const qs = s.ask.qs, SAY = { K12:[['One and three.', [0, 2]], ['Under a click.', [0]]] }[s.key] || []
  return [...qs.flatMap((q, i) => {
    const l = q.choices.map(c => c[0]), [words, idxs] = SAY[i] || ['One.', [0]], last = i === qs.length - 1
    const take = (picked, text = '') => {
      if (!s.ask) return
      Object.assign(s.ask.qs[i], { picked, words:text }); car.sent = [car.sent, text ? low(text.replace(/\.$/, '')) : said(l, picked)].filter(Boolean).join('. Then, ')
      last ? answer(s) : s.ask.at = i + 1
    }
    return [{k0:(i ? 'Next question. ' : `${who(s)}, ${qs.length > 1 ? `has ${NUMBER[qs.length].toLowerCase()} questions. The first` : 'asks'}: `) + `${i ? q.q : low(q.q)} ${readOut(l, q.many)}`, ui:on(s, [CHOICES, LATER]), opts:l, many:q.many, take}, {you:words, fx:() => take(idxs)}]
  }), {k0:() => `Sent: ${car.sent}. It’s back at work.`, ui:on(s)}]
}
function carStory() {
  const ui = btns => ({ title:'New story', btns }), f = car.form = { title:'Fix-Footer-Links', text:'The links in the footer don’t work on phones.' }, types = [...K0.types]
  const pick = (what, l) => idxs => { f[what] = l[idxs[0]] }
  return [
    {k0:'What do you want done?', ui:ui([STOP])}, {you:'The links in the footer don’t work on phones. I’d like them fixed.'},
    {k0:`In which repository? ${REPOS.map((r, i) => `${ORDINAL[i]}, ${r}.`).join(' ')}`, ui:ui([CHOICES, STOP]), opts:REPOS, take:pick('repo', REPOS)}, {you:'Site.', fx:() => pick('repo', REPOS)([2])},
    {k0:'It sounds like a bug. Is that right, or is it something else?', ui:ui([CHOICES, STOP]), opts:types, take:pick('type', types)}, {you:'A bug.', fx:() => pick('type', types)([types.indexOf('Bug')])},
    {k0:() => `Fix Footer Links, a ${f.type.toLowerCase()}, in ${f.repo}: the links in the footer don’t work on phones. Shall I create it and start planning?`, ui:ui(YES_NO)},
    {you:'Yes.', yes:true, fx:() => { LABELS['K' + seq] = [f.type, '']; create(f.title, f.text, f.repo, 'Plan') }},
    {k0:'It’s on the board, and planning has started.', ui:{ title:'Fix Footer Links · Working', btns:[STOP] }} ]
}
const NOT_MADE = 'All right, I haven’t created anything.'
function blockWith(k, q, choices) { const s = get(k); if (!s || s.st !== 'work') return; clearTimeout(timers[k]); s.items.forEach(i => { i.live = false }); Object.assign(s, { st:'ask', ago:'now', wants:q, ask:{ type:'questions', at:0, qs:[{ q, many:false, picked:[], words:'', choices }] } }) }

// The conversations one can go straight to, from beside the car.
const TALKS = {
  drive:{ name:'Continuous', go:() => drive() },
  question:{ name:'Answer a question', key:'K12' }, plan:{ name:'Approve a plan', key:'K14', o:{ vague:true } }, permit:{ name:'Allow a command', key:'K2' },
  stopped:{ name:'One that stopped halfway', key:'K16', before:() => fall(get('K16')) }, go:{ name:'Say go', key:'K4' }, close:{ name:'Close a story', key:'K19' },
  ask:{ name:'Ask it something', go:() => { const s = get('K14'), l = about(s); carTalk('ask-it', [l[0], {you:'Wait, which files does it change?'}, {think:true}, {k0:'Two: the one that draws the tabs, and the one with the colours.', ui:l[0].ui}, {you:'Fine, looks good to me, go ahead with it.'}, {think:true}, {k0:'Is that a yes?', ui:l[0].ui}, ...l.slice(1)], refused(s), s.key) } },
  enough:{ name:'Say stop', go:() => { car.cont = true; const s = get('K12'); carTalk('enough', [asks(s)[0], {you:'Stop.', fx:() => { car.cont = false }}, {note:'It stops in the middle of a word. Continuous is off, and stays off until you turn it on again.', quiet:true}], '', s.key) } },
  story:{ name:'Create a story', go:() => carTalk('story', carStory(), NOT_MADE) },
}
function jump(x) { const t = TALKS[x]; if (t.before) t.before(); t.go ? t.go() : tapped(get(t.key), x, t.o) }

// ── Going on ───────────────────────────────────────────────────────────────
function carHome() { hush(); car.play = false; car.screen = 'home' }
function carTalk(id, steps, no = '', key = null) { if (!car.cont) car.log = []; Object.assign(car, { screen:'voice', i:-1, d:id, key, steps, no, sent:'', play:true }); hush(); advance() }
function tapped(s, id = 'one', o) { if (!s) return carHome(), draw(); carTalk(id, about(s, o), refused(s), s.key) }
// Talking first, without waiting to be asked.
function ask() {
  const next = car.cont && more(); if (next) return carTalk('drive', next, car.no, car.key)
  const s = get('K14'), f = inGroup('finished'), listen = you => ({you, ui:{ title:'Listening', btns:[STOP] }})
  if (s && s.st === 'approve') return carTalk('ask', [listen('What does Tab Bar Colours want?'), ...about(s)], refused(s), s.key)
  carTalk('ask', [listen('Who has finished?'), {k0:f.length ? `${NUMBER[f.length]}: ${f.map(who).join('; ')}.` : 'Nobody, for now.', ui:{ title:'Finished', btns:[STOP] }}])
}
// Continuous: who is blocked, the one that has waited longest first. Who has finished is never brought up.
function drive() {
  Object.assign(car, { cont:true, later:[], served:0, met:false, woke:0, over:false, log:[] })
  const n = blocked().length
  carTalk('drive', [{k0:`Continuous is on. ${n ? `${NUMBER[n] || n} ${n > 1 ? 'sessions are' : 'session is'} blocked. I’ll start with the one that has waited longest.` : 'Nobody is blocked.'}`, ui:{ title:'Continuous', btns:[STOP] }}])
}
function more() {
  const s = blocked().find(x => !car.later.includes(x.key))
  if (s) {
    const l = about(s); car.key = s.key; car.no = refused(s); car.sent = ''; car.over = false
    if (car.served++) l[0].k0 = 'Next. ' + l[0].k0
    if (!car.met && (get('K16') || {}).st === 'work') { car.met = true; l.splice(1, 0, {note:'Meanwhile Dictation Inside stops with a question. k0 doesn’t interrupt: you finish this one first.', fx:() => blockWith('K16', 'Should the helper be signed with the app?', [['Yes, together (Recommended)', 'One signature, one update.'], ['On its own', 'It can be updated alone.']])}) }
    return l
  }
  if (car.over) return null
  const end = [{k0:'Nobody else needs you. I’ll be quiet until somebody does.', ui:{ title:'Continuous', btns:[STOP] }}, {note:'Quiet. The microphone is off and the music is back. Everything on the screen can be pressed.', quiet:true}]
  if (!car.woke++ && (get('K6') || {}).st === 'work') return [...end, {note:'Twelve minutes later Fix Footer stops with a question, and k0 speaks by itself.', quiet:true, fx:() => blockWith('K6', 'Does the footer keep the newsletter box on a phone?', [['Keep it (Recommended)', 'Smaller, under the links.'], ['Take it away', 'The footer gets shorter.']])}]
  car.over = true; return end
}
const ended = () => !car.steps || car.i >= car.steps.length - 1
function advance() {
  clearTimeout(tick)
  if (ended()) { const l = car.cont && more(); if (!l) { carHome(); return draw() } car.steps = l; car.i = -1 }
  const s = car.steps[++car.i], text = typeof s.k0 === 'function' ? s.k0() : s.k0
  if (s.fx) s.fx()
  if (!s.think) car.log.push({ k0:text, you:s.you, note:s.note })
  if (s.think) { car.screen = 'voice'; car.ui = { ...car.ui, mode:'thinking' } }
  else if (s.quiet) car.screen = 'home'
  else if (!s.note) { car.screen = 'voice'; car.ui = { ...(s.ui || car.ui), mode:s.you ? 'listening' : 'speaking' } }
  draw(); if (car.play) wait(text, s)
}
const VOICES = ['Ava', 'Zoe', 'Allison', 'Samantha', 'Daniel']
function wait(text, s) {
  const run = car.steps, at = car.i, go = () => { if (car.play && car.steps === run && car.i === at) ended() && !car.cont ? (carHome(), draw()) : advance() }
  const len = (text || s.you || s.note || '').length, quick = 1000 + len * 46
  if (sound && text && 'speechSynthesis' in window) {                 // only a voice on this computer
    const l = speechSynthesis.getVoices().filter(v => v.localService && v.lang.startsWith('en')), v = VOICES.map(n => l.find(v => v.name.startsWith(n))).find(Boolean) || l[0]
    if (v) { const u = new SpeechSynthesisUtterance(text); u.voice = v; u.onend = () => setTimeout(go, 250); speechSynthesis.speak(u); tick = setTimeout(go, 5000 + len * 110); return }
  }
  tick = setTimeout(go, s.quiet ? quick + 1500 : quick)
}
function hush() { clearTimeout(tick); if ('speechSynthesis' in window) speechSynthesis.cancel() }
// What was going to happen before step `to`, when a button gets there first.
const meanwhile = (to = car.steps.length) => car.steps.slice(car.i + 1, to).forEach(s => { if (s.note && s.fx) { car.log.push({ note:s.note }); s.fx() } })
// A choice pressed, or other words, in the place of the answer that was going to be said.
function answerWith(idxs, words) {
  let at = car.i; while (!car.steps[at].opts) at--
  const q = car.steps[at], n = car.steps.findIndex((s, i) => i > at && s.you), next = car.steps[n]
  car.steps[n] = { ...next, you:words || idxs.map(i => ORDINAL[i]).join(' and ') + '.', fx:() => words && q.many === undefined ? next.fx() : q.take(idxs, words) }
  car.i = at; car.play = true; hush(); advance()
}

// ── The screens ────────────────────────────────────────────────────────────
// `d`: on the phone or the tablet, where there is a way out instead of the car's own strip.
function carScreen(c = car, all = S, up = awake, d = '') {
  const dock = in_ => d ? '' : `<div class="dock"><span>9:41</span><span class="app"></span><span class="app"></span>${in_ ? '<span class="k0i">k0</span>' : '<span class="app"></span>'}${b('car-park', '', {c:'hm', aria:'The car’s home screen'})}</div>`
  const pill = b('car-cont', `<span class="lamp"></span>Continuous`, {c:'cont', more:`aria-pressed="${c.cont}"`})
  const cls = `car ${d ? 'drive' : ''} ${d === 'phone' ? 'up' : ''}`, leave = d ? b('drive-leave', ico('no'), {d, c:'leave', aria:'Leave the driving mode'}) : ''
  const frame = (left, title, body, right = pill) => `<div class="${cls}">${dock(true)}<div class="cv"><div class="cnav">${left}<b>${esc(title)}</b>${right}</div>${body}</div></div>`
  const home = b('car-home', 'Home', {c:''})
  if (!up) return `<div class="${cls}">${dock(true)}<div class="calert"><div><h3>Your Mac isn’t answering</h3><p>Nothing has been sent.</p>${b('wake', 'Try again', {c:''})}${leave}</div></div></div>`
  if (c.screen === 'dash' && !d) return `<div class="car">${dock(false)}<div class="dash">${'<span class="app"></span>'.repeat(5)}${b('car-open', '<span class="k0i">k0</span>k0', {c:'open', aria:'Open k0'})}${'<span class="app"></span>'.repeat(2)}</div></div>`
  if (c.screen === 'home' || c.screen === 'dash') {
    const cell = (a, i, t, x, n) => b(a, `<span class="gi ${x ? 'g-' + x : ''}">${i}${n ? `<em>${n}</em>` : ''}</span>${t}`, {c:'cell', x})
    return frame(leave + b('car-ask', `${icon.mic} Talk`, {c:''}), c.cont ? 'Quiet until you’re needed' : 'k0', `<div class="cgrid">${cell('car-new', icon.plus, 'New story', 'new')}${Object.entries(GROUPS).map(([g, [t]]) => cell('car-group', ico(g), t, g, inGroup(g, all).length)).join('')}</div>`)
  }
  if (c.screen === 'list') {
    const rows = inGroup(c.group, all).slice(0, 12)
    return frame(home, GROUPS[c.group][0], rows.length ? `<div class="clist" data-s="car">${rows.map(s => b('car-item', `<span class="d"></span><span><b>${esc(spoken(s))}</b><small>${s.repo} · ${how(s)} · ${s.ago}</small></span><i>›</i>`, {k:s.key, c:`st-${s.st === 'off' ? 'turn' : s.st}`})).join('')}</div>` : '<div class="cvoice"><h3>Nobody, for now</h3></div>')
  }
  if (c.screen === 'choices') {
    const q = c.q, row = (a, n, t, x, on) => b(a, `<span class="num">${on ? '✓' : n}</span><span><b>${esc(t)}</b></span>`, {x, c:on ? 'on' : '', more:q.many && a === 'car-pick' ? `aria-pressed="${!!on}"` : ''})
    return frame(b('car-back', 'Back', {c:''}), q.many ? 'Choose one or more' : 'Choose one', `<div class="clist" data-s="car-choices">${q.opts.map((t, i) => row('car-pick', i + 1, t.replace(' (Recommended)', ''), i, c.picks.includes(i))).join('')}${row('car-else', icon.mic, 'Something else')}</div>`, q.many ? b('car-send', 'Send', {c:'send', off:!c.picks.length}) : pill)
  }
  return frame(home, '', `<div class="cvoice"><h3>${esc(c.ui.title)}</h3>${b('car-hush', `<div class="wave">${'<i></i>'.repeat(5)}</div>`, {c:`ring ${c.ui.mode}`, aria:{ speaking:'k0 is speaking: press to speak instead', listening:'k0 is listening', thinking:'k0 is thinking' }[c.ui.mode]})}<div class="cbtns">${c.ui.btns.map(([a, t, i]) => b(a, `<span>${ico(i)}</span>${t}`, {c:i})).join('')}</div></div>`)
}

// Every screen there is, side by side, as they are at the start.
function carGallery() {
  const all = seed(), by = k => all.find(s => s.key === k), at = (screen, o = {}) => ({ ...parked(), screen, ...o }), speak = (ui, mode = 'speaking') => at('voice', { ui:{ ...ui, mode } })
  const l = [
    ['k0 opens', 'In silence. Press one, or press Talk and say it.', at('home')],
    ['To approve', 'Plans and permissions. The longest wait is first.', at('list', { group:'approve' })],
    ['To answer', 'Questions, and sessions that stopped halfway.', at('list', { group:'answer' })],
    ['Finished', 'Your turn, or in review. Never the closed ones.', at('list', { group:'finished' })],
    ['A question', 'k0 reads the choices by number, and asks which.', speak(on(by('K12'), [CHOICES, LATER]))],
    ['k0 listens', 'The same screen, in blue. Say the number, or anything else.', speak(on(by('K12'), [CHOICES, LATER]), 'listening')],
    ['k0 thinks', 'For what is not a yes, a no or a number: about three seconds after you stop.', speak(on(by('K14'), YES_NO), 'thinking')],
    ['Show choices', 'To press them instead. k0 is silent while this is up.', at('choices', { q:{ opts:by('K12').ask.qs[0].choices.map(c => c[0]), many:true }, picks:[0, 2] })],
    ['A plan', 'k0 sums it up, then only a clear yes approves it.', speak(on(by('K14'), YES_NO))],
    ['A permission', 'The same, and only ever this once.', speak(on(by('K2'), YES_NO))],
    ['One that has finished', 'Say go, or tell it what to do.', speak(on(by('K4'), [LATER, STOP]))],
    ['A new story', 'k0 asks what you want, then where, then what kind.', speak({ title:'New story', btns:[STOP] }, 'listening')],
    ['Where the story goes', 'Said, or pressed.', at('choices', { q:{ opts:REPOS } })],
    ['Continuous, at work', 'One blocked session after the other, with nothing to press.', { ...speak(on(by('K14'), YES_NO)), cont:true }],
    ['Continuous, quiet', 'The music is back. k0 speaks when somebody stops.', at('home', { cont:true }), all.filter(s => GROUPS.finished[1](s) || s.st === 'work')],
    ['Nobody there', 'An empty group.', at('list', { group:'answer' }), []],
    ['The Mac doesn’t answer', 'Nothing is sent until it is back.', at('home'), all, false],
  ]
  return `<div class="notes"><h2>Every screen</h2><div class="shots">${l.map(([t, what, c, s = all, up = true]) => `<figure><div inert>${carScreen(c, s, up)}</div><figcaption><b>${t}</b>${what}</figcaption></figure>`).join('')}</div></div>`
}

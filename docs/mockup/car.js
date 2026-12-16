'use strict'
// The car. iOS draws these screens from its own templates and k0 only fills them in: a grid of up
// to eight buttons, a list of twelve lines, the voice screen with two buttons at most, an alert.
// The voice screen has to be up while k0 speaks or listens, and what is said is never written there.
//
// Two versions. "Voice" opens talking and keeps two big buttons. "Buttons" greets, then leaves a grid.

const parked = kind => ({ kind, screen:'dash', ui:null, log:[], i:-1, d:null, steps:null, play:false, last:'K4' })
let car = parked('voice'), sound = false, tick
const count = () => { const n = waiting().length; return n === 1 ? 'One session waits' : `${NUMBER[n] || n} sessions wait` }
const sp = (title, btns) => ({ mode:'speaking', title, btns }), li = { mode:'listening', title:'Listening' }, yn = title => ({ mode:'confirm', title })
const PICK = [['car-talk-now', 'New story', 'story'], ['car-who', 'Who waits']]
const hm = () => { const n = Math.max(1, Math.round((Date.now() - (get('K16') || {}).since) / 60000)); return n === 1 ? 'one minute' : `${n} minutes` }

const TALKS = {
  go:{ name:'Say go', key:'K4', steps:() => [
    {you:'Pricing Page.', ui:li},
    {k0:'The three plans are on the page, with no prices. If you say go, it publishes the preview.', ui:sp('Pricing Page · Your turn')},
    {you:'Go.', ui:li, fx:() => get('K4') && say(get('K4'), 'Go.')},
    {k0:'Sent: go. It’s working on it.', ui:sp('Pricing Page · Working')} ] },
  plan:{ name:'Approve a plan', key:'K14', steps:() => [
    {you:'What does Tab Bar Colours want?', ui:li},
    {k0:'Its plan is ready. The tab in front takes the colour of its session, the ones behind keep a dot, and Settings stays white. Two files change. Shall I approve it, and let it go ahead without asking you?', ui:yn('Approve the plan?')},
    {you:'Mm, I suppose. What about the board?', ui:li},
    {k0:'That wasn’t a yes, so nothing is approved. The board stays white too. Shall I approve the plan?', ui:yn('Approve the plan?')},
    {you:'Yes.', yes:true, ui:li, fx:() => { const s = get('K14'); if (s && s.ask) approvePlan(s, 'free') }},
    {k0:'Approved. It has started.', ui:sp('Tab Bar Colours · Working')} ], no:'All right. The plan stays there, and nothing has started.' },
  story:{ name:'Create a story', steps:() => [
    {k0:'What do you want done?', ui:sp('New story')},
    {you:'On the site, the links in the footer don’t work on phones. I’d like them fixed.', ui:li},
    {k0:'Fix Footer Links, in site: the links in the footer don’t work on phones. Shall I create it and start planning?', ui:yn('Create Fix Footer Links?')},
    {you:'Yes.', yes:true, ui:li, fx:() => create('Fix-Footer-Links', 'The links in the footer don’t work on phones.', 'site', 'Plan')},
    {k0:'It’s on the board, and planning has started.', ui:sp('Fix Footer Links · Working')} ], no:'All right, I haven’t created anything.' },
  question:{ name:'Answer a question', key:'K12', steps:() => [
    {you:'Native Board.', ui:li},
    {k0:'It has two questions. First: which details stay on a note when the window is small? One, state and time. Two, memory in use. Three, the arrows. You can pick more than one.', ui:sp('Native Board · 1 of 2')},
    {you:'One and three.', ui:li, fx:() => { const s = get('K12'); if (s && s.ask) { s.ask.qs[0].picked = [0, 2]; s.ask.at = 1 } }},
    {k0:'Second: where do the others go? One, under a click, which it recommends. Two, nowhere.', ui:sp('Native Board · 2 of 2')},
    {you:'Under a click.', ui:li, fx:() => { const s = get('K12'); if (s && s.ask) { s.ask.qs[1].picked = [0]; answer(s) } }},
    {k0:'Sent: state and time, and the arrows. The others under a click.', ui:sp('Native Board · Working')} ] },
  permit:{ name:'Allow a command', key:'K2', steps:() => [
    {you:'Refund Flow.', ui:li},
    {k0:'It wants to run the database migration on staging, not on the live site. Shall I allow it, this once?', ui:yn('Allow the migration on staging?')},
    {you:'Yes.', yes:true, ui:li, fx:() => { const s = get('K2'); if (s && s.ask) permit(s, 'once') }},
    {k0:'Allowed. It’s running.', ui:sp('Refund Flow · Working')} ], no:'All right, I haven’t allowed it. It’s still waiting.' },
}

// Where each version comes back to: never a screen with nothing to press.
function carHome() { hush(); car.play = false; car.ui = { mode:'home', title:'What do you want to do?' }; car.screen = car.kind === 'voice' ? 'voice' : 'grid' }
function carTalk(id, list, no) { Object.assign(car, { screen:'voice', log:[], i:-1, d:id, steps:list, no, play:true }); if ((TALKS[id] || {}).key) car.last = TALKS[id].key; hush(); advance() }
const greet = () => carTalk('hello', waiting().length
  ? [{k0:car.kind === 'voice' ? `${count()} for you. Shall we start from those, or do you want something new?` : `${count()} for you. Press what you want to do, and I’ll guide you.`, ui:sp(`${count()} for you`, car.kind === 'voice' ? PICK : null)}]
  : [{k0:'Nothing waits for you. Do you want something new?', ui:sp('Nothing waits for you', car.kind === 'voice' ? PICK : null)}])
const WANTS = { stopped:'stopped halfway', ask:'has a question', approve:'needs an approval', turn:'waits for a word from you' }
function who() {
  if (car.kind === 'buttons' || !waiting().length) { hush(); car.play = false; return void (car.screen = 'list') }
  carTalk('who', [{k0:waiting().slice(0, 4).map(s => `${spoken(s)} ${WANTS[s.st]}.`).join(' ') + ' Which one?', ui:sp('Who waits for you', [['car-list', 'Show the list'], ['car-hush', 'Stop']])}])
}
function running() { const l = live().filter(s => s.st === 'work'); carTalk('running', [{k0:l.length ? `${l.map(spoken).join(' and ')} ${l.length > 1 ? 'are' : 'is'} at work${get('K16') && get('K16').st === 'work' ? `, the longest for ${hm()}` : ''}. There is nothing to answer.` : 'Nobody is at work now.', ui:sp(l.length ? `${NUMBER[l.length]} at work` : 'Nobody at work')}]) }
function tapped(s) {
  if (!s) return greet()
  car.last = s.key
  const id = Object.keys(TALKS).find(i => TALKS[i].key === s.key)
  if (id && id !== 'go' && s.ask && s.st !== 'work' && !(id === 'question' && s.ask.qs.length < 2)) return carTalk(id, TALKS[id].steps().slice(1), TALKS[id].no)
  if (s.key === 'K4' && s.st === 'turn' && s.wants.includes('Say go')) return carTalk('go', TALKS.go.steps().slice(1))
  carTalk('other', [{k0:s.st === 'work' ? `${spoken(s)} is at work. There is nothing to answer.` : s.ask ? `${spoken(s)} asks: ${s.ask.qs ? s.ask.qs[0].q : s.wants}` : `${spoken(s)}. ${s.wants || 'It is asleep.'} What shall I tell it?`, ui:sp(`${spoken(s)} · ${stateOf(s)}`)}, {you:'Later.', ui:li}, {k0:'All right.', ui:sp(`${spoken(s)} · ${stateOf(s)}`)}])
}

function advance() {
  clearTimeout(tick)
  if (car.i >= car.steps.length - 1) return
  const s = car.steps[++car.i]
  car.log.push(s); car.ui = s.ui; car.screen = 'voice'
  if (s.fx) s.fx()
  draw(); if (car.play) wait(s)
}
const ended = () => car.i >= car.steps.length - 1
function wait(s) {
  const go = () => { if (!car.play) return; if (ended()) { carHome(); draw() } else advance() }
  if (sound && s.k0 && 'speechSynthesis' in window) {
    const v = speechSynthesis.getVoices().find(v => v.localService && v.lang.startsWith('en'))   // only a voice on this computer
    if (v) { const u = new SpeechSynthesisUtterance(s.k0); u.voice = v; u.onend = go; return speechSynthesis.speak(u) }
  }
  tick = setTimeout(go, 1100 + (s.k0 || s.you).length * 48)
}
function hush() { clearTimeout(tick); if ('speechSynthesis' in window) speechSynthesis.cancel() }

function carScreen() {
  const dock = on => `<div class="dock"><span>9:41</span><span class="app"></span><span class="app"></span>${on ? '<span class="k0i">k0</span>' : '<span class="app"></span>'}${b('car-park', '', {c:'hm', aria:'The car’s home screen'})}</div>`
  const bar = (left, title) => `<div class="cnav">${left}<b>${title}</b><span></span></div>`, again = b('car-home', `${icon.again} Start again`, {c:''})
  if (!awake) return `<div class="car">${dock(true)}<div class="calert"><div><h3>Your Mac isn’t answering</h3><div class="cbtns">${b('wake', 'Try again', {c:''})}</div></div></div></div>`
  if (car.screen === 'dash') return `<div class="car">${dock(false)}<div class="dash">${'<span class="app"></span>'.repeat(5)}${b('car-open', '<span class="k0i">k0</span>k0', {c:'open', aria:'Open k0'})}${'<span class="app"></span>'.repeat(2)}</div></div>`
  if (car.screen === 'grid') {
    const n = waiting().length, last = get(car.last)
    const cell = (a, i, t, sub, x) => b(a, `<span class="gi">${i}${sub ? `<em>${sub}</em>` : ''}</span>${t}`, {c:'cell', x})
    return `<div class="car">${dock(true)}<div class="cv">${bar('<span></span>', 'k0')}<div class="cgrid">${cell('car-talk-now', icon.plus, 'New story', '', 'story')}${cell('car-who', icon.list, 'Who waits', n || '')}${cell('car-last', icon.go, last ? `Go on with ${spoken(last)}` : 'Go on with the last one', '')}${cell('car-running', icon.run, 'Who’s at work', '')}</div></div></div>`
  }
  if (car.screen === 'list') return `<div class="car">${dock(true)}<div class="cv">${bar(again, 'Who waits')}<div class="clist" data-s="car">${waiting().slice(0, 12).map(s => b('car-item', `<span class="d"></span><span><b>${esc(spoken(s))}</b><small>${stateOf(s)} · ${s.ago}</small></span>`, {k:s.key, c:`st-${s.st}`})).join('') || '<div class="cvoice"><h3>Nothing waits for you</h3></div>'}</div></div></div>`
  const u = car.ui, home = u.mode === 'home'
  const btns = u.mode === 'confirm' ? [['car-yes', 'Yes'], ['car-no', 'No']] : home ? PICK : u.btns || [['car-hush', 'Stop']]
  const ring = home ? b('car-ask', icon.mic, {c:'ring', aria:'Talk'}) : `<div class="ring ${u.mode === 'confirm' ? 'speaking' : u.mode}"><div class="wave">${'<i></i>'.repeat(5)}</div></div>`
  return `<div class="car">${dock(true)}<div class="cv">${bar(home ? '<span></span>' : again, '')}<div class="cvoice ${home || u.btns ? 'roomy' : ''}">${ring}<h3>${esc(u.title)}</h3><div class="cbtns">${btns.map(x => b(x[0], x[1], {x:x[2], c:x[0] === 'car-yes' ? 'yes' : ''})).join('')}</div></div></div></div>`
}

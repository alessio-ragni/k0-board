'use strict'
// Phone, tablet and web: one interface. Narrow it is the phone's, wide it is the tablet's.
// The UAT is done on the Mac for now, where there is room to read it and a browser to follow.
const HERE = K0.steps.filter(x => x.name !== 'UAT')

const VERIFY = [{ number:'4', name:'Verify', about:'Checks the work against what you decided.' }, { number:'5', name:'Done', about:'Closes the story when the session has finished.' }]
const gone = d => awake ? '' : `<div class="asleep" role="status"><b>Your Mac isn’t answering</b>It may be asleep, switched off or offline. This is how things stood 12 minutes ago.<br>${b('wake', 'Try again', {d})}</div>`
const NUMBER = ['No', 'One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven', 'Eight', 'Nine']

function strip(d) {
  const n = nav[d], all = live(), room = 4, front = n.v === 'session' && get(n.k)
  let shown = all.slice(0, room)
  if (front && !shown.includes(front)) shown = [...all.slice(0, room - 1), front]
  const more = all.length - shown.length
  return `<nav class="strip" aria-label="Sessions">${b('home', 'k0', {d, c:'board ' + (front ? '' : 'front'), aria:'Who waits for you'})}${shown.map(s => b('open', `${s === front ? '' : `<span class="dot st-${onBoard(s)}"></span>`}${s.key}`, {d, k:s.key, c:`st-${onBoard(s)} ${s === front ? 'front' : ''}`, aria:`${name(s)}, ${stateOf(s)}`})).join('')}${more > 0 ? b('home', `+${more}`, {d, c:'more', aria:`${more} more sessions`}) : ''}</nav>`
}

function list(d) {
  const stories = nav[d].v === 'stories', dim = awake ? '' : 'dim', w = waiting(), rest = live().filter(s => !w.includes(s))
  const sw = `<div class="seg">${b('home', `Waiting${w.length ? ' ' + w.length : ''}`, {d, c:'', more:`aria-pressed="${!stories}"`})}${b('stories', 'Stories', {d, c:'', more:`aria-pressed="${stories}"`})}</div>`
  if (stories) return `<div class="scroll home" data-s="${d}-stories">${sw}${gone(d)}${b('new', 'New story', {d, c:'btn p full', off:!awake})}${REPOS.map(r => { const l = S.filter(s => s.repo === r).sort((x, y) => (ORDER.indexOf(x.st) + 9) % 9 - (ORDER.indexOf(y.st) + 9) % 9); return l.length ? `<div class="group">${r}</div><div class="${dim}">${l.map(s => note(s, d, {slim:true, labels:true})).join('')}</div>` : '' }).join('')}</div>`
  const head = w.length ? `${NUMBER[w.length] || w.length} ${w.length > 1 ? 'sessions wait' : 'session waits'} for you` : rest.some(s => s.st === 'work') ? 'Nothing waits for you. Claude is at work.' : 'Nothing waits for you.'
  return `<div class="scroll home" data-s="${d}-home">${sw}${gone(d)}<h2 class="count">${head}</h2><div class="${dim}">${w.map(s => note(s, d, {mic:true})).join('')}</div>${rest.length ? `<div class="group">Nothing to do here</div><div class="${dim}">${rest.map(s => note(s, d, {slim:true})).join('')}</div>` : ''}${b('pair', 'Connection to your Mac', {d, c:'linkbtn'})}</div>`
}

function sheet(d) {
  const n = nav[d]
  if (n.voice) return `<div class="veil"><div class="sheet" role="dialog" aria-label="Listening"><div class="wave" aria-hidden="true">${'<i></i>'.repeat(17)}</div><div class="heard" aria-live="polite">${n.voice.writing ? 'Your Mac is writing it down…' : 'Speak now.'}</div><div class="go even">${b('voice-no', 'Cancel', {d})}${b('voice-ok', 'Done', {d, c:'btn p', off:n.voice.writing})}</div></div></div>`
  const s = n.sheet && get(n.sheet)
  if (!s) return ''
  return `<div class="veil" data-a="close" data-d="${d}"><div class="sheet" role="dialog" aria-label="${esc(name(s))}" data-a="stay"><div class="t">${esc(name(s))}</div>${s.st === 'none' ? `<div>${esc(s.tldr)}</div><div class="quiet">${s.repo} · ${s.board}</div>` : ''}${stepList(s, d, s.st === 'none' ? HERE : [...HERE, ...VERIFY])}${b('close', 'Close', {d, c:'btn full'})}</div></div>`
}

function newStory(d) {
  const f = nav[d].form
  if (!f.title) return `<div class="scroll form" data-s="${d}-new"><h2>What do you want done?</h2><div class="center">${b('mic', icon.mic, {d, k:'new', x:'new', c:'mic xl', aria:'Say what you want'})}<span class="quiet">Tap and say it in your own words</span></div><label>Or write it<textarea rows="4" data-f="${d}:new:new">${esc(f.text)}</textarea></label>${b('compose', 'Continue', {d, c:'btn p full', off:!f.text.trim(), more:'data-cont'})}${b('stories', 'Cancel', {d, c:'btn full'})}</div>`
  return `<div class="scroll form" data-s="${d}-new2"><h2>Is this right?</h2><label>Title<input data-f="${d}:new:title" value="${esc(f.title)}"></label><label>What it is<textarea rows="4" data-f="${d}:new:new">${esc(f.text)}</textarea></label><div><b class="lab">Repository</b><div class="chips">${REPOS.map(r => b('repo', r, {d, x:r, c:'', more:`aria-pressed="${f.repo === r}"`})).join('')}</div></div>${b('create', 'Create and start planning', {d, x:'Plan', c:'btn p full'})}${b('create', 'Only create', {d, x:'', c:'btn full'})}${b('stories', 'Cancel', {d, c:'btn full'})}</div>`
}
const qr = () => { let h = '', r = 7; for (let i = 0; i < 121; i++) { r = (r * 73 + 41) % 997; const x = i % 11, y = i / 11 | 0, c = (x < 3 && y < 3) || (x > 7 && y < 3) || (x < 3 && y > 7); h += `<i class="${c || r % 2 ? 'x' : ''}"></i>` } return h }
function pairing(d) {
  if (nav[d].paired === false) return `<div class="scroll form"><h2>Connect to your Mac</h2><ol><li>On the Mac, open k0 and go to <b>Settings → k0 Mobile</b>.</li><li>${d === 'web' ? 'Turn it on, press <b>Connect a device</b>, and write here the code it shows.' : 'Turn it on, press <b>Connect a device</b>, and point this device at the square.'}</li></ol>${d === 'web' ? '<label>Code<input value="K0-7Q4-XM2" aria-label="Code"></label>' : `<div class="scan"><div class="qr">${qr()}</div></div>`}<p class="quiet">The Mac and this device have to be on the same Tailscale network. Nothing goes through k0 Cloud.</p>${b('paired', d === 'web' ? 'Connect' : 'The code was read', {d, c:'btn p full'})}</div>`
  return `<div class="scroll form"><h2>${awake ? 'Connected to your Mac' : 'Your Mac isn’t answering'}</h2><p>${awake ? 'Through Tailscale. Only devices you connected from the Mac can come in.' : 'It may be asleep, switched off or offline. k0 can’t wake it from here.'}</p><p>Before you go out, leave the Mac in <b>Away</b>, with k0 open.</p>${awake ? '' : b('wake', 'Try again', {d, c:'btn p full'})}${d === 'phone' ? `<div><b class="lab">In the car, k0 opens on</b><div class="chips">${['voice', 'buttons'].map(x => b('car-kind', x === 'voice' ? 'Voice' : 'Buttons', {x, c:'', more:`aria-pressed="${car.kind === x}"`})).join('')}</div></div>` : ''}<div><b class="lab">Keep the screen on</b><p class="quiet">${d === 'web' ? 'For as long as this page is in sight.' : 'For as long as k0 is open here. It does not ask for your face or your finger again until you leave it.'}</p><div class="chips">${[['On', 1], ['Off', '']].map(x => b('screen', x[0], {d, x:x[1], c:'', more:`aria-pressed="${!!nav[d].screen === !!x[1]}"`})).join('')}</div></div>${b('unpair', 'Disconnect this device', {d, c:'btn red full'})}${b('home', 'Close', {d, c:'btn full'})}</div>`
}

const locked = d => `<div class="locked"><b>k0</b>${b('unlock', 'Unlock', {d, c:'btn p'})}</div>`

function narrow(d) {
  const n = nav[d], s = get(n.k)
  if (n.v === 'lock') return locked(d)
  return (n.v === 'pair' ? pairing(d) : strip(d) + (n.v === 'new' ? newStory(d) : n.v === 'session' && s ? session(s, d) : list(d))) + sheet(d)
}
function wide(d) {
  const n = nav[d], s = get(n.k) || live()[0]
  if (n.v === 'lock') return locked(d)
  return `<div class="split"><div class="left">${list(d)}</div><div class="right">${n.v === 'pair' ? pairing(d) : n.v === 'new' ? newStory(d) : s ? session(s, d) : ''}</div></div>${sheet(d)}`
}
const sys = '<div class="sys"><span>9:41</span><i></i></div>'
const phone = () => `<div class="device phone">${sys}${narrow('phone')}<div class="home-bar"></div></div>`
const tablet = () => `<div class="device tablet">${sys}${wide('tablet')}</div>`
const web = () => `<div class="device web ${nav.web.wide ? '' : 'thin'}"><div class="chrome"><span class="lights"></span><span class="url">your-mac.tailnet.ts.net</span></div><div class="inside">${nav.web.wide ? wide('web') : narrow('web')}</div></div>`

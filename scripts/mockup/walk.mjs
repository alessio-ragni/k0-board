// Walks every path of the mockup, in a Chrome of its own with nobody's profile, and says what does
// not work. With a folder, it leaves the pictures there, to put beside k0's own (K0_DESK_SHOTS).
//
//   node scripts/mockup/walk.mjs [folder for the pictures]
import { spawn } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const page = pathToFileURL(path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../docs/mockup/index.html')).href, out = process.argv[2]
const chrome = [process.env.K0_CHROME, '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/Applications/Chromium.app/Contents/MacOS/Chromium', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(c => c && fs.existsSync(c))
if (!chrome) { console.error('Google Chrome or Chromium is needed (or its path in K0_CHROME).'); process.exit(2) }
if (out) fs.mkdirSync(out, { recursive:true })
const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'k0-mockup-'))
const child = spawn(chrome, ['--headless=new', '--disable-features=MacAppCodeSignClone', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', 'about:blank'], { stdio:['ignore', 'ignore', 'pipe'] })
const address = await new Promise((yes, no) => { let said = ''; child.stderr.on('data', d => { said += d; const m = said.match(/ws:\S+/); if (m) yes(m[0]) }); child.on('exit', () => no(new Error('Chrome did not start: ' + said))); setTimeout(() => no(new Error('Chrome did not answer')), 20000) })
const ws = new WebSocket(address); await new Promise(r => ws.onopen = r)
let id = 0, good = 0, bad = 0
const wait = new Map(), errors = []
ws.onmessage = m => { const d = JSON.parse(m.data); if (d.id) { const w = wait.get(d.id); wait.delete(d.id); d.error ? w[1](new Error(JSON.stringify(d.error))) : w[0](d.result) } else if (d.method === 'Runtime.exceptionThrown') errors.push(d.params.exceptionDetails.exception?.description) }
const raw = (method, params = {}, sessionId) => new Promise((a, b) => { wait.set(++id, [a, b]); ws.send(JSON.stringify({ id, method, params, sessionId })) })
const { targetId } = await raw('Target.createTarget', { url:'about:blank' }), { sessionId } = await raw('Target.attachToTarget', { targetId, flatten:true })
const c = (m, p) => raw(m, p, sessionId), sleep = ms => new Promise(r => setTimeout(r, ms))
const size = (width, height) => c('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor:1, mobile:false })
const ev = async expression => { const r = await c('Runtime.evaluate', { expression, awaitPromise:true, returnByValue:true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result.value }
const shot = async n => { if (out) fs.writeFileSync(path.join(out, n + '.png'), Buffer.from((await c('Page.captureScreenshot', { format:'png' })).data, 'base64')) }
const click = async (sel, n = 0) => { if (!await ev(`(()=>{const e=[...document.querySelectorAll(${JSON.stringify(sel)})].filter(x=>!x.disabled)[${n}];if(!e)return false;e.click();return true})()`)) throw new Error('nothing to click: ' + sel) }
const ok = (n, v, got = '') => { v ? good++ : (bad++, console.log('FAIL', n, got)) }
const type = (sel, t) => ev(`(()=>{const e=document.querySelector(${JSON.stringify(sel)});e.focus();e.value=${JSON.stringify(t)};e.dispatchEvent(new Event('input',{bubbles:true}))})()`)
const open = async h => { await c('Page.navigate', { url:page + h }); await sleep(600) }
const st = k => ev(`(get('${k}')||{}).st`), text = s => ev(`document.querySelector(${JSON.stringify(s)})?.innerText||''`)

try {
  await c('Runtime.enable'); await c('Page.enable')
  const F = x => click(`.features [data-x=${x}]`), V = x => click(`.top [data-a=view][data-x=${x}]`), val = s => ev(`document.querySelector('${s}')?.value`)
  await size(1512, 950); await open('#mac'); await click('[data-a=theme][data-x=light]'); await shot('mac')
  // ── the Mac
  ok('Next filled, first question', /Next question/.test(await text('.card .act'))); await click('[data-a=pick]', 0); await click('[data-a=pick]', 2); await click('.card .act'); await click('[data-a=pick]', 0); await type('[data-f="mac:K12:draft"]', 'Run the tests.'); await click('[data-a=send]'); ok('queued', /goes after you answer.*Run the tests/s.test(await text('.queued'))); await shot('mac-queued'); await click('.card .act'); ok('answered', await st('K12') === 'work' && /State and time, The arrows/.test(await text('.card.done')))
  await F('talk'); ok('title follows', /The conversation/.test(await text('.notes h2'))); await click('[data-a=fold].step'); ok('steps open', /all pages are true/.test(await text('.steps .all')))
  await click('[data-a=file]'); ok('file beside', /index.html/.test(await text('.viewer'))); await click('.viewer [data-x=""]')
  await click('[data-a=cmd]'); await sleep(40); ok('command in the box', await val('[data-f="mac:K4:draft"]') === '/k0-verify K4 ')
  await type('[data-f="mac:K4:draft"]', '/release '); await click('[data-a=cmd]'); await sleep(40); ok('after what is there', await val('[data-f="mac:K4:draft"]') === '/release /k0-verify K4 ', await val('[data-f="mac:K4:draft"]')); await click('[data-a=cmd]'); await sleep(40); ok('never twice', await val('[data-f="mac:K4:draft"]') === '/release /k0-verify K4 ')
  await F('question'); await type('[data-f^="mac:"][data-f$=":words"]', 'ask @'); ok('the other sessions under an @ in an answer', /K\d+-/.test(await text('.words .pop'))); await click('.words [data-a=pick-word]'); ok('its name goes in the answer', /^ask @K\d+-\S+ $/.test(await val('[data-f^="mac:"][data-f$=":words"]')))
  await F('commands'); ok('list under /, the most used first', /^\s*\/k0-done[\s\S]*k0-verify[\s\S]*autocompact/.test(await text('.pop'))); await shot('mac-slash'); await type('[data-f="mac:K4:draft"]', 'why not? /k0-w'); ok('in the middle', /k0-work/.test(await text('.pop')) && !/verify/.test(await text('.pop'))); await click('[data-a=pick-cmd]'); ok('goes where the / is', await val('[data-f="mac:K4:draft"]') === 'why not? /k0-work ')
  await type('[data-f="mac:K4:draft"]', '/effort '); ok('values, the one in use ticked', /✓\s*medium/.test(await text('.pop'))); await click('.pop [data-x="/effort high"]'); ok('applied at once', /Effort: High/.test(await text('.mac')) && await val('[data-f="mac:K4:draft"]') === '')
  await F('drop'); ok('a file by its name', await val('[data-f="mac:K4:draft"]') === '[Agenda.pdf] '); await type('[data-f="mac:K4:draft"]', '')
  await ev(`(() => { const t = new DataTransfer(); t.items.add(new File(['x'], 'Plan.pdf')); document.querySelector('.mac .bar').dispatchEvent(new DragEvent('drop', { dataTransfer:t, bubbles:true, cancelable:true })) })()`); ok('let go anywhere', await val('[data-f="mac:K4:draft"]') === '[Plan.pdf] '); await type('[data-f="mac:K4:draft"]', '')
  await F('draw'); ok('a picture drawn on', (await ev(`document.querySelectorAll('.drawing .mark').length`)) === 2 && await val('[data-f="mac:K4:draft"]') === '[Image 1] '); await click('.mark button', 0); ok('its note', /lower than this/.test(await text('.mnote'))); await shot('mac-drawing')
  await click('.sheet-of'); ok('pointed at', (await ev(`document.querySelectorAll('.drawing .mark').length`)) === 3); await click('[data-a=unmark]'); await click('[data-a=undraw]'); ok('put away', !await text('.drawing') && /✎ 2/.test(await text('.thumbs'))); await click('[data-a=redraw]'); ok('and back', /Undo/.test(await text('.drawing'))); await click('[data-a=drop-picture]'); ok('taken out', !await text('.thumbs') && await val('[data-f="mac:K4:draft"]') === '')
  await F('mates'); ok('list under @', /K4-Pricing-Page[\s\S]*Your turn/.test(await text('.pop')) && !/K19/.test(await text('.pop'))); ok('who wrote it', /From K4-Pricing-Page/.test(await text('.you.from'))); await shot('mac-at'); await type('[data-f="mac:K19:draft"]', 'Ask @prpa'); await click('[data-a=pick-cmd]'); ok('the name in the box', await val('[data-f="mac:K19:draft"]') === 'Ask @K4-Pricing-Page ')
  await F('context'); ok('panel', /96k of 1M tokens · 10%[\s\S]*62% left[\s\S]*2 of 3 done/.test(await text('.panel')), await text('.panel')); await click('[data-a=menu][data-x=compacts]'); await click('.compacts [data-x="/autocompact 300k"]'); ok('compacts', /96k of 300k tokens · 32%/.test(await text('.panel')))
  await F('story'); ok('story tab', /EPIC[\s\S]*Rust-Port[\s\S]*AFTER IT/.test(await text('.panel'))); await click('[data-a="open"][data-d="mac"][data-k="K2"]'); ok('handed over to', /HANDED OVER TO[\s\S]*K4[\s\S]*site/.test(await text('.panel'))); await click('.panel [data-k="K4"]'); ok('handed over by', /HANDED OVER BY[\s\S]*K2[\s\S]*payments/.test(await text('.panel'))); await F('files'); await type('.files-q', 'css'); ok('files search', /site.css/.test(await text('.panel')) && !/index/.test(await text('.panel'))); await click('[data-a=panel]'); ok('panel shut', !(await text('.panel'))); await click('[data-a=panel]')
  await F('uat'); ok('a uat beside', /2 of 5 · 1 for you[\s\S]*Accept the risks[\s\S]*2\. Making a PDF/.test(await text('.uat')), await text('.uat')); ok('next is the uat', /Next: UAT/.test(await text('.mac'))); await shot('mac-uat')
  await click('.uat [data-a=uyes]'); ok('risks accepted', /✓ Accepted/.test(await text('.uat'))); await click('.uat [data-a=utick][data-x="2.1"]'); ok('ticked', /3 of 5/.test(await text('.uat'))); await click('.uat [data-a=uwrong][data-x="2.3"]'); await sleep(40); ok('wrong, and quoted', /1 failed/.test(await text('.uat')) && /> 2\.3 Close the file/.test(await val('[data-f="mac:K19:draft"]'))); await type('[data-f="mac:K19:draft"]', ''); await click('.uat [data-a=ulook]'); ok('a picture, and where to look', /1\/2[\s\S]*The file, open on the right[\s\S]*1\.1[\s\S]*It works/.test(await text('.show')), await text('.show')); ok('nothing before the first', await ev(`$('.show [data-a=ulook]').disabled`)); await shot('mac-uat-pictures'); await click('.show [data-x="1"]'); ok('the next picture', /2\/2[\s\S]*Full width, pressed/.test(await text('.show')), await text('.show')); await click('.show [data-a=ulook][data-x=""]'); ok('back to the steps', !(await text('.show')) && /Pictures/.test(await text('.uat'))); await click('.uat [data-a=uat]'); ok('uat shut', !(await text('.uat')))
  await F('board'); ok('board', (await ev(`document.querySelectorAll('.columns .note').length`)) === 10); await shot('board'); await click('.btop [data-a=menu][data-x=states]'); await click('[data-a=filter][data-x=off]'); ok('the menu stays', !!(await text('.btop .pop'))); ok('filter', (await ev(`document.querySelectorAll('.columns .note').length`)) === 8); await click('[data-a=filter][data-x=off]'); await click('.btop [data-a=menu][data-x=power]'); await click('[data-a=power][data-x=Away]'); ok('a mode', await ev('nav.mac.power') === 'Away')
  const notes = () => ev(`document.querySelectorAll('.columns .note').length`)
  await F('first'); ok('the first page', /Welcome to k0[\s\S]*How to install it/.test(await text('.first'))); await shot('mac-first'); ok('the bug in the corner', await ev(`document.querySelector('.mac .strip').lastElementChild.matches('.bug')`)); for (let i = 0; i < 5; i++) await click('.first .btn'); ok('then the board', await notes() > 3 && !await text('.first'))
  await F('tickets'); ok('a ticket', /WHAT THEY WROTE[\s\S]*COMMENTS[\s\S]*HISTORY/.test(await text('.tside'))); await shot('board-tickets'); await click('.trow[data-x=T11]'); ok('another', /T11/.test(await text('.tside'))); await click('.btop [data-a=tickets]'); ok('back to the columns', await notes() > 3, await notes())
  await F('labels'); ok('modules, under their button', /All modules[\s\S]*No module[\s\S]*Pages/.test(await text('.modules .pop'))); await shot('board-labels'); await click('.modules [data-x=mPages]'); ok('a module', await notes() === 3, await notes()); await click('.btop [data-a=menu][data-x=module]'); await click('.modules .pop .line'); ok('all modules', await notes() === 10)
  await click('.btop [data-a=menu][data-x=types]'); await click('[data-a=type][data-x=Feature]'); await click('[data-a=type][data-x=""]'); ok('two types off together', await notes() === 4, await notes()); await click('[data-a=type][data-x=Feature]'); await click('[data-a=type][data-x=""]'); ok('types back', await notes() === 10)
  await F('search'); await click('[data-a=find-repo][data-x=payments]'); ok('one repository', /Refund-Flow/.test(await text('.hits')) && !/Native/.test(await text('.hits'))); await click('[data-a=find-repo][data-x=payments]'); ok('all of them again', /Native/.test(await text('.hits')))
  await type('[data-f="mac:find:q"]', 'footer'); ok('search', /Fix-Footer/.test(await text('.hits')) && !/Native/.test(await text('.hits'))); await click('[data-a=hit]'); ok('opens it', await ev('nav.mac.k') === 'K6')
  ok('+N more', /\+\d more/.test(await text('[data-more]')), await text('[data-more]')); await click('.mac .tab [data-a=open][data-k=K19]'); await sleep(50); ok('tab brought into sight', await ev(`(()=>{const f=document.querySelector('.tab.front').getBoundingClientRect(),t=document.querySelector('.tabs').getBoundingClientRect();return f.right<=t.right+2})()`))
  const shownTabs = () => ev(`[...document.querySelectorAll('.tab [data-a=open]')].map(e => e.dataset.k).join()`), tabKeys = () => ev(`[...document.querySelectorAll('.tab kbd')].map(e => e.textContent).join()`)
  await F('rename'); const twice = `document.querySelector('.mac .tab.front [data-a=open]').dispatchEvent(new MouseEvent('dblclick', { bubbles:true }))`, done = k => ev(`naming().dispatchEvent(new KeyboardEvent('keydown', { key:'${k}', bubbles:true }))`)
  const was = await text('.mac .tab.front'); await ev(twice); await shot('mac-rename'); await ev(`naming().value = 'new purpose'`); await done('Escape'); ok('a name left as it was', await text('.mac .tab.front') === was, await text('.mac .tab.front')); await ev(twice); await ev(`naming().value = 'new purpose'`); await done('Enter'); ok('a name changed, not its key', new RegExp(was.trim().match(/K\d+/)[0] + '-New-Purpose').test(await text('.mac .tab.front')), await text('.mac .tab.front'))
  ok('no star, no key', await tabKeys() === '', await tabKeys()); await F('stars'); ok('starred first, in their order', (await shownTabs()).startsWith('K4,K19,') && await tabKeys() === '⌘1,⌘2', await shownTabs()); await shot('mac-stars')
  const starsSeen = () => ev(`document.querySelectorAll('.tab [data-a=star]').length + ',' + document.querySelectorAll('.tab .starmark').length`); ok('a star to click only in front', await starsSeen() === '1,1', await starsSeen())
  await click('.tab [data-a=open][data-k=K12]'); await click('.tab [data-a=star]'); ok('after those there', (await shownTabs()).startsWith('K4,K19,K12') && await ev('nav.mac.k') === 'K12', await shownTabs()); for (const k of ['K4', 'K19', 'K12']) { await click(`.tab [data-a=open][data-k=${k}]`); await click('.tab [data-a=star]') } ok('stars taken away', await tabKeys() === '' && !(await ev(`!!document.querySelector('.starred')`)))
  await F('stopped'); ok('stopped: red, and first', await ev(`document.querySelector('.tabs .tab').classList.contains('st-stopped')`) && /Stopped/.test(await text('.mac .bar'))); await shot('mac-stopped'); await click('.mac [data-a=resume]'); await sleep(40); ok('resumed', await ev(`get('K16').st`) === 'work' && !(await ev(`!!document.querySelector('.mac [data-a=resume]')`)))
  await F('line'); ok('mac: only the marker quotes', await ev(`!document.querySelector('.mac li[data-a]') && !!document.querySelector('.mac .n[data-a=quote]')`)); await click('.mac [data-a=quote]', 3); await sleep(40); ok('mac: line quoted', (await val('[data-f="mac:K17:draft"]')).startsWith('> 4. Say whether'))
  await F('next'); await shot('mac-steps'); await type('[data-f="mac:K4:draft"]', 'Only the first page.'); await click('.mac [data-a=menu][data-x=steps]'); await click('.pop [data-x=Work]'); ok('step, with what was written', /Only the first page\.\s*\/k0-work K4/.test(await text('.talk')) && await val('[data-f="mac:K4:draft"]') === '', await text('.talk'))
  // ── phone, tablet, web
  for (const d of ['phone', 'tablet', 'web']) {
    await click('[data-a=reset]'); await V(d)
    for (const x of await ev(`[...document.querySelectorAll('.features button')].map(b=>b.dataset.x)`)) { await F(x); ok(`${d}: ${x} opens and is named`, await ev(`document.querySelector('.features [aria-pressed=true]').textContent===document.querySelector('.notes h2').textContent && document.querySelector('.features [aria-pressed=true]').dataset.x==='${x}'`)) }
    await F('write'); await click(`.${d} .foot .mic`); await sleep(2600); await click('[data-a=voice-ok]'); await sleep(1100); ok(d + ': said, not sent', /^Go\./.test(await val(`[data-f="${d}:K4:draft"]`)) && await st('K4') === 'turn'); await click('.foot [data-a=send]'); ok(d + ': sent', await st('K4') === 'work')
    await F('line'); await click('[data-a=quote]', 2); ok(d + ': line quoted', (await val(`[data-f="${d}:K17:draft"]`)).startsWith('> 3. Choose'), await val(`[data-f="${d}:K17:draft"]`))
    await F('plan'); await click('[data-a=plan][data-x=free]'); ok(d + ': plan', await st('K14') === 'work'); await F('permission'); await click('[data-a=allow][data-x=no]'); ok(d + ': permission', await st('K2') === 'work')
    await F('new'); await click('.mic.xl'); await sleep(300); await click('[data-a=voice-ok]'); await sleep(1100); ok(d + ': the repository named is picked', await ev(`nav['${d}'].form.repo`) === 'site'); await click('[data-a=create][data-x=Plan]'); ok(d + ': story', await st('K20') === 'work')
    await F('waiting'); await shot(d)
  }
  await V('phone'); ok('phone: the first tab says k0, as on the Mac', await ev(`document.querySelector('.phone .strip .board').innerHTML`) === 'k0')
  await F('next'); ok('phone: verify and done in the list', /Verify[\s\S]*Done/.test(await text('.sheet'))); await click('.sheet [data-a=close]'); await F('commands'); await shot('phone-slash')
  await V('web'); await click('[data-a=web-wide][data-x=""]'); await F('plan'); await shot('web-narrow')
  // ── asleep
  await click('[data-a=reset]'); await click('[data-a=awake][data-x=""]'); for (const d of ['phone', 'tablet', 'web']) { await V(d); await F('plan'); ok(d + ' asleep', /isn’t answering/.test(await text('.device')) && !await ev(`!!document.querySelector('.device [data-a=plan]')`)) } await V('mac'); ok('the Mac always reaches itself', !/isn’t answering/.test(await text('.mac')))
  // ── the car
  await click('[data-a=reset]'); await V('car'); await ev('sound=false'); const C = '[data-car] ', car = () => text('[data-car]'), lines = () => text('.lines'), nowUi = () => ev('({k0:car.log.at(-1)?.k0||"",you:car.log.at(-1)?.you||"",note:car.log.at(-1)?.note||"",n:document.querySelectorAll("[data-car] .cbtns button").length,ui:document.querySelector("[data-car]").innerText,all:document.querySelectorAll("[data-car] button").length,screen:car.screen})')
  const pause = () => ev('hush();car.play=false;draw()'), next = () => click('[data-a=car-next]')
  const pressable = (n, u) => { ok(n + ': always something to press, two big buttons at most', u.all > 2 && u.n <= 2 && (u.screen !== 'voice' || u.n >= 1), JSON.stringify(u)); if (u.k0.length > 40) ok(n + ': what is said is not written in the car', !u.ui.includes(u.k0)) }
  await click(C + '[data-a=car-open]'); ok('car: opens in silence', await ev('car.screen') === 'home' && await ev('car.log.length') === 0); await shot('car-home')
  ok('car: the groups, Talk and Continuous', /Talk[\s\S]*Continuous[\s\S]*New story[\s\S]*2\s*To approve[\s\S]*1\s*To answer[\s\S]*2\s*Finished/.test(await car()), await car()); ok('car: nobody at work to press', !/at work/i.test(await car()))
  await click(C + '[data-x=finished]'); ok('car: finished is your turn and in review', /Pricing Page[\s\S]*File Viewer[\s\S]*In review/.test((await car()).replace(/([\s\S]*)(File Viewer[\s\S]*?ago|File Viewer[\s\S]*?h)([\s\S]*)(Pricing Page[\s\S]*)/, '$4$2')) , await car()); await shot('car-finished')
  await click(C + '[data-a=car-home]'); await click(C + '[data-x=approve]'); await shot('car-list'); await click(C + '[data-k=K14]'); ok('car: from the list to the plan', /^k0\s+Tab Bar Colours, in k0-desk/.test(await lines()) && /Yes\s*No/.test(await car()), await lines()); await shot('car-plan')
  await click(C + '[data-a=car-no]'); ok('car: no', await st('K14') === 'approve'); await pause()
  // the choices, pressed
  await click('[data-a=car-talk][data-x=question]'); ok('car: read by number', /One, state and time[\s\S]*something else/.test(await lines())); await shot('car-question'); await click(C + '[data-a=car-choices]'); ok('car: silent while they are up', !await ev('car.play')); await click(C + '[data-a=car-pick]', 1); await click(C + '[data-a=car-pick]', 2); await shot('car-choices'); await click(C + '[data-a=car-send]'); await pause(); ok('car: two picked', await ev(`get('K12').ask.qs[0].picked.join()`) === '1,2'); await next(); await click(C + '[data-a=car-choices]'); await click(C + '[data-a=car-pick]', 1); await pause(); ok('car: answered', await st('K12') === 'work'); await next(); ok('car: repeats what it sent', /Sent: memory in use, and the arrows. Then, nowhere/.test(await lines()), await lines())
  await click('[data-a=car-talk][data-x=question]'); await click(C + '[data-a=car-choices]'); await click(C + '[data-a=car-else]'); await pause(); ok('car: other words', await ev(`get('K12').ask.qs[0].words`) === 'Keep the state and the arrows, hide the rest.')
  // each conversation, line by line
  const keys = { go:['K4', 'turn'], plan:['K14', 'approve'], question:['K12', 'ask'], permit:['K2', 'approve'], stopped:['K16', 'stopped'], close:['K19', 'off'], story:['K20', undefined] }
  for (const [t, [k, was]] of Object.entries(keys)) {
    await click(`[data-a=car-talk][data-x=${t}]`); await pause(); let here = true
    for (let i = 0; i < 16; i++) {
      const u = await nowUi(); pressable('car ' + t, u)
      if (/Shall I/.test(u.k0) || /suppose/.test(u.you)) ok(`car ${t}: nothing before a clear yes`, await st(k) === was)
      if (await ev('ended()')) break
      await next()
    }
    here = t === 'close' ? !(await ev(`!!get('K19')`)) : await st(k) === 'work'; ok(`car ${t}: done`, here); await next(); ok(`car ${t}: back to the first screen`, await ev('car.screen') === 'home')
  }
  ok('car: the kind of the story', await ev('labelsOf(get("K20")).join()') === 'Bug,')
  await click('[data-a=car-talk][data-x=story]'); await pause(); await next(); await next(); ok('car: asks where', /In which repository/.test(await lines())); await click(C + '[data-a=car-choices]'); await click(C + '[data-a=car-pick]', 1); await pause(); ok('car: the repository pressed', await ev('car.form.repo') === 'payments')
  // Continuous
  await click('[data-a=reset]'); await click(C + '[data-a=car-open]'); await click(C + '[data-a=car-cont]'); await pause(); await shot('car-continuous'); const heard = []
  for (let i = 0; i < 40 && !(await ev('car.over && ended()')); i++) { await next(); const u = await nowUi(); pressable('continuous', u); if (/, in /.test(u.k0)) heard.push(u.k0.match(/(?:Next\. )?(\w+ \w+)(?: \w+)?, in/)[1]); if (/doesn’t interrupt/.test(u.note)) { await shot('car-meanwhile'); ok('continuous: does not interrupt', /Tab Bar Colours/.test(u.ui), u.ui) } if (/^Quiet/.test(u.note)) { await shot('car-quiet'); ok('continuous: quiet, with everything to press', u.screen === 'home' && /Quiet until/.test(u.ui)) } }
  ok('continuous: the longest wait first, then who stopped meanwhile, and who has finished is never brought up', heard.join() === 'Tab Bar,Refund Flow,Native Board,Dictation Inside,Fix Footer', heard.join())
  await click(C + '[data-a=car-cont]'); ok('continuous: off', !await ev('car.cont') && await ev('car.screen') === 'home')
  await click('[data-a=reset]'); await click('[data-a=car-talk][data-x=drive]'); await pause(); await next(); await click(C + '[data-a=car-no]'); await pause(); await next(); await next(); ok('continuous: a no goes on to the next', /Refund Flow/.test(await ev('car.log.at(-1).k0')) && await st('K14') === 'approve', await ev('car.log.at(-1).k0')); await click(C + '[data-a=car-home]')
  // by itself, with nobody pressing
  await click('[data-a=reset]'); await ev('get("K4").st="off";get("K2").st="off";get("K12").st="off";get("K16").st="off";get("K6").st="off"'); await click(C + '[data-a=car-open]'); await click(C + '[data-a=car-cont]'); for (let i = 0; i < 60 && await st('K14') === 'approve'; i++) await sleep(500); ok('continuous: goes on by itself', await st('K14') === 'work')
  // a conversation, and enough
  await click('[data-a=car-talk][data-x=ask]'); await pause(); await next(); await next(); ok('car: thinks', await ev('car.ui.mode') === 'thinking' && await st('K14') === 'approve'); await next(); ok('car: answers', /Two: the one/.test(await lines())); await next(); await next(); await next(); ok('car: Claude’s word is no yes', /Is that a yes/.test(await ev('car.log.at(-1).k0')) && await st('K14') === 'approve'); await next(); ok('car: a yes is', await st('K14') === 'work')
  await click('[data-a=car-talk][data-x=plan]'); await click(C + '[data-a=car-hush]'); await pause(); ok('car: spoken over', await ev('car.ui.mode') === 'listening')
  await click('[data-a=car-talk][data-x=enough]'); await pause(); ok('car: it was going by itself', await ev('car.cont')); await next(); await next(); ok('car: a stop turns Continuous off', !await ev('car.cont') && await ev('car.screen') === 'home')
  await click('[data-a=car-talk][data-x=drive]'); await pause(); await click(C + '[data-a=car-home]'); ok('car: and so does the button', !await ev('car.cont'))
  // the driving mode, on the phone and on the tablet
  for (const d of ['phone', 'tablet']) {
    await click('[data-a=reset]'); await V(d); await F('waiting'); await click('[data-a=drive]'); ok(d + ': drives', /Talk[\s\S]*New story[\s\S]*To approve/.test(await text('.device')) && !await ev(`!!document.querySelector('.device .dock')`)); await shot(d + '-drive')
    await click('.device [data-x=approve]'); await click('.device [data-k=K14]'); await pause(); ok(d + ': the same conversation', await ev('car.screen') === 'voice'); await shot(d + '-drive-voice'); await click('.device [data-a=car-home]'); await click('.device [data-a=drive-leave]'); ok(d + ': and leaves', await ev(`nav.${d}.v`) === 'home')
  }
  await V('car'); await click('[data-a=reset]'); ok('every screen', await ev(`document.querySelectorAll('.shots .car').length`) === 17 && !/undefined|NaN/.test(await text('.shots')))
  await ev(`document.querySelector('.shots').scrollIntoView()`); await size(1512, 1500); await ev("dispatchEvent(new Event('resize'));document.querySelector('.shots').scrollIntoView()"); await sleep(80); await shot('car-every'); await click('[data-a=theme][data-x=dark]'); await ev(`document.querySelector('.shots').scrollIntoView()`); await shot('car-every-dark'); await size(1512, 950); await ev('scrollTo(0,0)')
  await click('[data-a=awake][data-x=""]'); ok('car: says the Mac is away', /isn’t answering[\s\S]*Nothing has been sent/.test(await car())); await click(C + '[data-a=wake]')
  // ── every "See it", then widths
  await click('[data-a=reset]'); await V('features'); const n = await ev(`document.querySelectorAll('[data-a=see]').length`); for (let i = 0; i < n; i++) { await V('features'); await click('[data-a=see]', i); ok('see it ' + i, await ev(`view!=='features' && !!document.querySelector('.device')`)) }
  await click('[data-a=reset]'); await V('mac'); await F('board'); await shot('board-dark'); await V('all'); await shot('all-dark')
  for (const w of [390, 820, 1280, 1512, 1920]) for (const x of ['mac', 'phone', 'tablet', 'web', 'car', 'all', 'features']) { await size(w, 950); await V(x); await ev("dispatchEvent(new Event('resize'))"); await sleep(50); const o = await ev('document.documentElement.scrollWidth-document.documentElement.clientWidth'); ok(`${w} ${x} fits`, o <= 0, o); if (w === 390 || w === 1920) await shot(`w${w}-${x}`) }
} catch (e) { bad++; console.log('FAIL', e.message) } finally {
  const gone = new Promise(r => child.once('exit', r)); raw('Browser.close').catch(() => {}); const slow = setTimeout(() => child.kill(), 10000); await gone; clearTimeout(slow); ws.close(); fs.rmSync(profile, { recursive:true, force:true, maxRetries:5 })
}
console.log(`${good} ok, ${bad} failed, page errors: ${errors.length ? errors.join('\n') : 'none'}`)
process.exit(bad || errors.length ? 1 : 0)

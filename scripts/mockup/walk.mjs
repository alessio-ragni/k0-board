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
const child = spawn(chrome, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', 'about:blank'], { stdio:['ignore', 'ignore', 'pipe'] })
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
  await F('commands'); ok('list under /', /k0-verify[\s\S]*autocompact/.test(await text('.pop'))); await shot('mac-slash'); await type('[data-f="mac:K4:draft"]', 'why not? /k0-w'); ok('in the middle', /k0-work/.test(await text('.pop')) && !/verify/.test(await text('.pop'))); await click('[data-a=pick-cmd]'); ok('goes where the / is', await val('[data-f="mac:K4:draft"]') === 'why not? /k0-work ')
  await type('[data-f="mac:K4:draft"]', '/effort '); ok('values, the one in use ticked', /✓\s*medium/.test(await text('.pop'))); await click('.pop [data-x="/effort high"]'); ok('applied at once', /Effort: High/.test(await text('.mac')) && await val('[data-f="mac:K4:draft"]') === '')
  await F('mates'); ok('list under @', /K4-Pricing-Page[\s\S]*Your turn/.test(await text('.pop')) && !/K19/.test(await text('.pop'))); ok('who wrote it', /From K4-Pricing-Page/.test(await text('.you.from'))); await shot('mac-at'); await type('[data-f="mac:K19:draft"]', 'Ask @prpa'); await click('[data-a=pick-cmd]'); ok('the name in the box', await val('[data-f="mac:K19:draft"]') === 'Ask @K4-Pricing-Page ')
  await F('context'); ok('panel', /96k of 1M tokens · 10%[\s\S]*62% left[\s\S]*2 of 3 done/.test(await text('.panel')), await text('.panel')); await click('[data-a=menu][data-x=compacts]'); await click('.compacts [data-x="/autocompact 300k"]'); ok('compacts', /96k of 300k tokens · 32%/.test(await text('.panel')))
  await F('story'); ok('story tab', /EPIC[\s\S]*Rust-Port[\s\S]*AFTER IT/.test(await text('.panel'))); await F('files'); await type('.files-q', 'css'); ok('files search', /site.css/.test(await text('.panel')) && !/index/.test(await text('.panel'))); await click('[data-a=panel]'); ok('panel shut', !(await text('.panel'))); await click('[data-a=panel]')
  await F('uat'); ok('a uat beside', /2 of 5 · 1 for you[\s\S]*Accept the risks[\s\S]*2\. Making a PDF/.test(await text('.uat')), await text('.uat')); ok('next is the uat', /Next: UAT/.test(await text('.mac'))); await shot('mac-uat')
  await click('.uat [data-a=uyes]'); ok('risks accepted', /✓ Accepted/.test(await text('.uat'))); await click('.uat [data-a=utick][data-x="2.1"]'); ok('ticked', /3 of 5/.test(await text('.uat'))); await click('.uat [data-a=uwrong][data-x="2.3"]'); await sleep(40); ok('wrong, and quoted', /1 failed/.test(await text('.uat')) && /> 2\.3 Close the file/.test(await val('[data-f="mac:K19:draft"]'))); await type('[data-f="mac:K19:draft"]', ''); await click('.uat [data-a=uat]'); ok('uat shut', !(await text('.uat')))
  await F('board'); ok('board', (await ev(`document.querySelectorAll('.columns .note').length`)) === 10); await shot('board'); await click('[data-a=filter][data-x=off]'); ok('filter', (await ev(`document.querySelectorAll('.columns .note').length`)) === 6); await click('[data-a=filter][data-x=off]')
  const notes = () => ev(`document.querySelectorAll('.columns .note').length`)
  await F('tickets'); ok('a ticket', /WHAT THEY WROTE[\s\S]*COMMENTS[\s\S]*HISTORY/.test(await text('.tside'))); await shot('board-tickets'); await click('.trow[data-x=T11]'); ok('another', /T11/.test(await text('.tside'))); await click('.btop [data-a=tickets]'); ok('back to the columns', await notes() > 3, await notes())
  await F('labels'); ok('modules, under their button', /All modules[\s\S]*No module[\s\S]*Pages/.test(await text('.modules .pop'))); await shot('board-labels'); await click('.modules [data-x=mPages]'); ok('a module', await notes() === 3, await notes()); await click('.modules .chip'); await click('.modules .pop .line'); ok('all modules', await notes() === 10)
  await click('[data-a=type][data-x=Feature]'); await click('[data-a=type][data-x=""]'); ok('two types off together', await notes() === 4, await notes()); await click('[data-a=type][data-x=Feature]'); await click('[data-a=type][data-x=""]'); ok('types back', await notes() === 10)
  await F('search'); await type('[data-f="mac:find:q"]', 'footer'); ok('search', /Fix-Footer/.test(await text('.hits')) && !/Native/.test(await text('.hits'))); await click('[data-a=hit]'); ok('opens it', await ev('nav.mac.k') === 'K6')
  ok('+N more', /\+\d more/.test(await text('[data-more]')), await text('[data-more]')); await click('.mac [data-k=K19]'); await sleep(50); ok('tab brought into sight', await ev(`(()=>{const f=document.querySelector('.tab.front').getBoundingClientRect(),t=document.querySelector('.tabs').getBoundingClientRect();return f.right<=t.right+2})()`))
  await F('stopped'); ok('stopped: red, and first', await ev(`document.querySelector('.tabs .tab').classList.contains('st-stopped')`) && /Stopped/.test(await text('.mac .bar'))); await shot('mac-stopped'); await click('.mac [data-a=resume]'); await sleep(40); ok('resumed', await ev(`get('K16').st`) === 'work' && !(await ev(`!!document.querySelector('.mac [data-a=resume]')`)))
  await F('line'); ok('mac: only the marker quotes', await ev(`!document.querySelector('.mac li[data-a]') && !!document.querySelector('.mac .n[data-a=quote]')`)); await click('.mac [data-a=quote]', 3); await sleep(40); ok('mac: line quoted', (await val('[data-f="mac:K17:draft"]')).startsWith('> 4. Say whether'))
  await F('next'); await shot('mac-steps'); await click('.pop [data-x=Work]'); ok('step', /k0-work K4/.test(await text('.talk')))
  // ── phone, tablet, web
  for (const d of ['phone', 'tablet', 'web']) {
    await click('[data-a=reset]'); await V(d)
    for (const x of await ev(`[...document.querySelectorAll('.features button')].map(b=>b.dataset.x)`)) { await F(x); ok(`${d}: ${x} opens and is named`, await ev(`document.querySelector('.features [aria-pressed=true]').textContent===document.querySelector('.notes h2').textContent && document.querySelector('.features [aria-pressed=true]').dataset.x==='${x}'`)) }
    await F('write'); await click(`.${d} .foot .mic`); await sleep(2600); await click('[data-a=voice-ok]'); ok(d + ': said, not sent', /^Go\./.test(await val(`[data-f="${d}:K4:draft"]`)) && await st('K4') === 'turn'); await click('.foot [data-a=send]'); ok(d + ': sent', await st('K4') === 'work')
    await F('line'); await click('[data-a=quote]', 2); ok(d + ': line quoted', (await val(`[data-f="${d}:K17:draft"]`)).startsWith('> 3. Choose'), await val(`[data-f="${d}:K17:draft"]`))
    await F('plan'); await click('[data-a=plan][data-x=free]'); ok(d + ': plan', await st('K14') === 'work'); await F('permission'); await click('[data-a=allow][data-x=no]'); ok(d + ': permission', await st('K2') === 'work')
    await F('new'); await click('.mic.xl'); await sleep(4200); await click('[data-a=voice-ok]'); await click('[data-a=create][data-x=Plan]'); ok(d + ': story', await st('K20') === 'work')
    await F('waiting'); await shot(d)
  }
  await V('phone'); ok('phone: the first tab says k0, as on the Mac', await ev(`document.querySelector('.phone .strip .board').innerHTML`) === 'k0')
  await F('next'); ok('phone: verify and done in the list', /Verify[\s\S]*Done/.test(await text('.sheet'))); await click('.sheet [data-a=close]'); await F('commands'); await shot('phone-slash')
  await V('web'); await click('[data-a=web-wide][data-x=""]'); await F('plan'); await shot('web-narrow')
  // ── asleep
  await click('[data-a=reset]'); await click('[data-a=awake][data-x=""]'); for (const d of ['phone', 'tablet', 'web']) { await V(d); await F('plan'); ok(d + ' asleep', /isn’t answering/.test(await text('.device')) && !await ev(`!!document.querySelector('.device [data-a=plan]')`)) } await V('mac'); ok('the Mac always reaches itself', !/isn’t answering/.test(await text('.mac')))
  // ── the car, both versions
  const keys = { go:'K4', plan:'K14', question:'K12', permit:'K2', story:'K20' }
  for (const kind of ['voice', 'buttons']) {
    await click('[data-a=reset]'); await V('car'); await click(`[data-a=car-kind][data-x=${kind}]`); await click('[data-a=car-open]'); ok(kind + ': opens talking', await ev('car.screen') === 'voice' && /wait/.test(await text('.lines'))); await shot('car-' + kind + '-open')
    await click('[data-a=car-play]'); await ev('carHome();draw()'); ok(kind + ': a way to make a story, and who waits', /New story[\s\S]*Who waits/.test(await text('.car'))); await shot('car-' + kind + '-home')
    await click('.car [data-a=car-who]'); await sleep(50); if (kind === 'voice') { ok('voice: says who', /Native Board has a question/.test(await text('.lines'))); await click('.car [data-a=car-list]') } await shot('car-' + kind + '-list'); await click('.car [data-k=K14]'); ok(kind + ': from the list to the plan', /Approve the plan/.test(await text('.car')))
    await click('.car [data-a=car-no]'); ok(kind + ': no', await st('K14') === 'approve' && /nothing has started/.test(await ev('car.no')))
    for (const t of Object.keys(keys)) {
      await click(`[data-a=car-talk][data-x=${t}]`); await click('[data-a=car-play]')
      for (let i = 0; i < 14; i++) {
        const u = await ev('({k0:car.steps[car.i].k0||"",yes:car.steps[car.i].yes,you:car.steps[car.i].you||"",n:document.querySelectorAll(".cvoice .cbtns button").length,ui:document.querySelector(".car").innerText,all:document.querySelectorAll(".car button").length})')
        ok(`${kind} ${t}: one or two buttons, always something to press`, u.n >= 1 && u.n <= 2 && u.all > 2, JSON.stringify(u)); if (u.k0.length > 40) ok('never written in the car', !u.ui.includes(u.k0))
        if (/Shall I/.test(u.k0) || /suppose/.test(u.you)) ok(`${kind} ${t}: nothing before a clear yes`, t === 'story' ? !(await st('K20')) : await st(keys[t]) === 'approve')
        if (!await ev('car.i < car.steps.length-1')) break
        await click('[data-a=car-next]')
      }
      ok(`${kind} ${t}: done`, await st(keys[t]) === 'work')
    }
    await ev('carHome();draw()'); await click('.car [data-a=' + (kind === 'voice' ? 'car-ask' : 'car-running') + ']'); await sleep(30); ok(kind + ': goes on', await ev('car.screen') === 'voice')
  }
  await click('[data-a=car-play]'); await ev('carHome();draw()'); await click('[data-a=theme][data-x=dark]'); await shot('car-dark')
  // ── every "See it", then widths
  await click('[data-a=reset]'); await V('features'); const n = await ev(`document.querySelectorAll('[data-a=see]').length`); for (let i = 0; i < n; i++) { await V('features'); await click('[data-a=see]', i); ok('see it ' + i, await ev(`view!=='features' && !!document.querySelector('.device')`)) }
  await click('[data-a=reset]'); await V('mac'); await F('board'); await shot('board-dark'); await V('all'); await shot('all-dark')
  for (const w of [390, 820, 1280, 1512, 1920]) for (const x of ['mac', 'phone', 'tablet', 'web', 'car', 'all', 'features']) { await size(w, 950); await V(x); await ev("dispatchEvent(new Event('resize'))"); await sleep(50); const o = await ev('document.documentElement.scrollWidth-document.documentElement.clientWidth'); ok(`${w} ${x} fits`, o <= 0, o); if (w === 390 || w === 1920) await shot(`w${w}-${x}`) }
} catch (e) { bad++; console.log('FAIL', e.message) } finally {
  ws.close(); child.kill(); await new Promise(r => child.once('exit', r)); fs.rmSync(profile, { recursive:true, force:true, maxRetries:5 })
}
console.log(`${good} ok, ${bad} failed, page errors: ${errors.length ? errors.join('\n') : 'none'}`)
process.exit(bad || errors.length ? 1 : 0)

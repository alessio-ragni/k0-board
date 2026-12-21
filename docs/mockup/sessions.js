'use strict'
// The sample sessions, and what a person does to them. Every device draws these same ones, so an
// answer given on one shows on the others, as it does in k0.

const REPOS = ['k0-desk', 'payments', 'site']
const EPICS = { 'k0-desk':2, payments:1, site:1 }
const MARK = { 'k0-desk':['red', '●', 'Changes'], payments:['ok', '✓', 'All saved'], site:['red', '↑', 'Commits not pushed'] }
// The modules of the project a repository is in; a repository in no project has none.
const MODULES = { 'k0-desk':['Board', 'Sessions'], payments:[], site:['Pages'] }
// A story's type and its module. One with neither shows nothing.
const LABELS = { K12:['Feature', 'Board'], K14:['Change', 'Sessions'], K2:['Feature', ''], K4:['Feature', 'Pages'], K6:['Bug', 'Pages'], K17:['Change', ''], K5:['Feature', 'Pages'], K8:['Question', ''] }
const labelsOf = s => LABELS[s.key] || ['', '']
const WEEK = { left:62, used:38, days:[['M', 17], ['T', 13], ['W', 8], ['T', null], ['F', null], ['S', null], ['S', null]], today:2, resets:'Resets Sunday 21:49' }

const seed = () => [
  { key:'K12', title:'Native-Board', repo:'k0-desk', st:'ask', ago:'4 min', mem:'860 MB', mode:'plan', effort:'high', model:'Opus 5.5', used:372, compacts:'1M',
    wants:'Asks which details stay on a note when the window is small.', tldr:'The board is drawn by the app itself, with no browser inside.',
    epic:['K3', 'Rust-Port', 1, 4], before:[['K10', 'Engine', 'Done']], after:[['K14', 'Tab-Bar-Colours', 'Working']], not:['No web view inside the app.'],
    tasks:[['done', 'Read the story'], ['now', 'Choose what stays on a note'], ['todo', 'Try it in k0 Dev']],
    files:[['kanban.rs', 'board/src', 'changed'], ['look.rs', 'board/src', 'changed'], ['NOTES.md', 'docs', 'new']],
    items:[ {you:'Make the notes readable on a small window too. Keep the colours as they are, and tell me before you take anything away from a note.'},
      {steps:[['Grep', 'COLUMN_NAME', '4 matches'], ['Read', 'board/src/look.rs', '166 lines'], ['Read', 'board/src/kanban.rs', '1185 lines']]},
      {cl:'<p>A note has seven details today. Below 900 pixels they no longer fit, so something has to go.</p>'} ],
    ask:{ type:'questions', at:0, qs:[
      { q:'Which details stay on a note when the window is small?', many:true, picked:[], words:'', choices:[
        ['State and time', 'How long it has been waiting for you.'], ['Memory in use', 'Only useful when the Mac is short of it.'], ['The arrows', 'What it waits on, and what waits on it.']] },
      { q:'Where do the others go?', many:false, picked:[], words:'', choices:[
        ['Under a click (Recommended)', 'Nothing is lost, and the note stays clean.'], ['Nowhere', 'Simpler, but you have to widen the window to see them.']] } ] } },
  { key:'K14', title:'Tab-Bar-Colours', repo:'k0-desk', st:'approve', ago:'12 min', arrow:true, mode:'plan', effort:'high', model:'Opus 5.5', used:214, compacts:'1M',
    wants:'Its plan is ready: the tab in front takes its session’s colour.', tldr:'The tabs say at a glance which session needs you.',
    epic:['K3', 'Rust-Port', 1, 4], before:[['K12', 'Native-Board', 'Working']], after:[], not:[],
    tasks:[['done', 'Read the story'], ['done', 'Ask what is missing'], ['now', 'Write the plan']], files:[],
    items:[ {you:'/k0-plan K14'}, {steps:[['Read', 'app/src/desk.rs', '1812 lines'], ['Read', 'app/src/look.rs', '166 lines']]}, {cl:'<p>The plan is ready.</p>'} ],
    ask:{ type:'plan', title:'Colour the tab in front', body:'<p>The tab in front is filled with the colour of its session. The ones behind keep only a dot.</p><ul><li>Settings and the board stay white.</li><li>The colour changes with the session, with no delay.</li><li>Two files change. The window tests run at the end.</li></ul>' } },
  { key:'K2', title:'Refund-Flow', repo:'payments', st:'approve', ago:'5 min', mode:'ask', planned:true, effort:'medium', model:'Opus 5.5', used:610, compacts:'1M',
    wants:'Wants to run the migration on staging.', tldr:'A refund can be made from the order page.',
    epic:['K1', 'Payments', 2, 5], before:[], after:[['K8', 'Split-Invoice-Lines', 'Backlog']], not:['No partial refunds for now.'],
    handedTo:[['K4', 'Pricing-Page', 'Working', 'site']],
    tasks:[['done', 'Write the migration'], ['now', 'Run it on staging'], ['todo', 'The button on the order page']],
    files:[['0042_refunds.sql', 'migrations', 'new'], ['orders.ts', 'src', 'changed']],
    items:[ {you:'Go on with the refunds.'}, {steps:[['Read', 'src/orders.ts', '240 lines'], ['Write', 'migrations/0042_refunds.sql', '18 lines']]},
      {cl:'<p>The migration is written. I need to run it on staging to check it.</p>'} ],
    ask:{ type:'permission', tool:'Bash', about:'Run the new migration on the staging database', cmd:'npm run migrate -- --env staging', words:'' } },
  { key:'K4', title:'Pricing-Page', repo:'site', branch:'pricing', copy:'site-pricing', st:'turn', ago:'20 min', mem:'310 MB', mode:'free', planned:true, effort:'medium', model:'Opus 5.5', used:96, compacts:'1M',
    wants:'The three plans are on the page. Say go and it publishes the preview.', tldr:'The site says what k0 costs.',
    epic:['K7', 'Public-Site', 3, 5], before:[], after:[['K5', 'Blog-Rss', 'Planned'], ['K9', 'Dark-Footer', 'Postponed'], ['K11', 'Popup-Banner', 'Discarded']], not:['No prices before the launch.'],
    handedBy:[['K2', 'Refund-Flow', 'Working', 'payments']],
    tasks:[['done', 'The three plans'], ['done', 'Get early access on each'], ['todo', 'Publish the preview']],
    files:[['index.html', 'site', 'changed'], ['site.css', 'site', 'changed'], ['pricing.md', 'site/features', 'new']],
    items:[ {you:'Put the three plans on the page, with no prices yet.'}, {steps:[['Read', 'site/index.html', '310 lines'], ['Edit', 'site/index.html', '+64 −2'], ['Edit', 'site/site.css', '+31'], ['Bash', 'npm run -s site:check', 'all pages are true']]},
      {cl:'<p>The three plans are on the page, each with a <b>Get early access</b> button and no price.</p><table><tr><th>Plan</th><th>For</th></tr><tr><td>Free</td><td>One computer</td></tr><tr><td>Solo</td><td>Your phone and the car too</td></tr><tr><td>Team</td><td>More than one person</td></tr></table><pre>&lt;section id="plans"&gt;\n  &lt;a class="button" href="/early-access"&gt;Get early access&lt;/a&gt;\n&lt;/section&gt;</pre><p>To see it on your computer first:</p><pre data-sh>npm run dev</pre><p>The change is in <f>site/index.html</f>, and it comes before <s>K5</s>. Say <b>go</b> and I publish the preview, or check it first with <c>/k0-verify K4</c>.</p>'} ] },
  { key:'K16', title:'Dictation-Inside', repo:'k0-desk', st:'work', ago:'9 min', mem:'1.6 GB', mode:'free', planned:true, doing:'Editing dictate.rs', since:Date.now() - 552e3, effort:'high', model:'Opus 5.5', used:842, compacts:'1M', wants:'', tldr:'Dictation ships inside the app.',
    epic:['K3', 'Rust-Port', 1, 4], before:[], after:[], not:[], tasks:[['done', 'Build the helper'], ['now', 'Put it inside the app'], ['todo', 'Sign both']], files:[['dictate.rs', 'mac/src', 'changed']],
    items:[ {you:'/k0-work K16'}, {cl:'<p>The helper builds. Now I am putting it inside the app.</p>'}, {steps:[['Bash', 'cargo build', 'Finished'], ['Read', 'mac/src/dictate.rs', '301 lines'], ['Edit', 'mac/src/dictate.rs', '']], live:true} ] },
  { key:'K6', title:'Fix-Footer', repo:'site', st:'work', ago:'3 min', mode:'plan', doing:'Reading footer.html', since:Date.now() - 171e3, effort:'low', model:'Haiku 5.5', used:31, compacts:'300k', wants:'', tldr:'The footer fits on a phone.',
    epic:['K7', 'Public-Site', 3, 5], before:[], after:[], not:[], tasks:[], files:[], items:[ {you:'/k0-plan K6'}, {steps:[['Read', 'site/footer.html', '']], live:true} ] },
  { key:'K17', title:'Menubar-Modes', repo:'k0-desk', st:'off', left:'turn', ago:'3 h', mode:'plan', planned:true, effort:'medium', model:'Opus 5.5', used:120, compacts:'1M', wants:'', tldr:'The power modes are in the menu bar.',
    epic:null, before:[], after:[], not:[], tasks:[], files:[['tray.rs', 'mac/src', 'changed']],
    items:[ {you:'Where had we got to?'}, {cl:'<h5>What I did</h5><ol><li>Put the four modes in the menu.</li><li>Wrote the test for each.</li></ol><h5>What’s left for you</h5><ol start="3"><li>Choose how big the text is in Driving.</li><li>Say whether Away also keeps the screen on.</li></ol>'} ] },
  { key:'K19', title:'File-Viewer', repo:'k0-desk', st:'off', left:'turn', board:'Review', ago:'8 h', mode:'plan', planned:true, effort:'medium', model:'Opus 5.5', used:44, compacts:'1M', wants:'', tldr:'A file opens beside the conversation.', epic:null, before:[], after:[], not:[], tasks:[], files:[],
    uat:{ title:'Files beside the conversation', risks:'It writes one PDF in Downloads. Nobody else sees anything.', ok:false, parts:[
      { title:'Opening a file', steps:[{ does:'Click a file in the panel', sees:'It opens on the right, half the width', st:'pass', by:'Claude', shot:[[8, 16, 60, 20, 'The file, open on the right']], note:'It opened beside the conversation.' }, { does:'Press Full width', sees:'The conversation makes room', st:'pass', by:'Claude', shot:[[8, 16, 84, 20, 'The file, as wide as the window'], [8, 66, 40, 20, 'Full width, pressed']] }] },
      { title:'Making a PDF', steps:[{ does:'Press Export PDF', sees:'The PDF is in Downloads', st:'todo', test:true }, { does:'Open it on your phone', sees:'The page fits the screen', st:'blocked', note:'It needs your phone.' }, { does:'Close the file', sees:'The panel is back', st:'todo' }] }] },
    items:[ {you:'Open the files beside the conversation.'}, {cl:'<p>Done. A file opens on the right, or over the whole width.</p>'},
      {from:'K4-Pricing-Page', said:'Which command opens a file from the page?'}, {cl:'<p>I told K4: a click on its name is enough, no command is needed.</p>'} ] },
  { key:'K5', title:'Blog-Rss', repo:'site', st:'none', board:'Planned', planned:true, ago:'6 h', mode:'plan', wants:'', tldr:'The blog can be followed from a feed reader.', items:[] },
  { key:'K8', title:'Split-Invoice-Lines', repo:'payments', st:'none', board:'Backlog', ago:'2 d', mode:'plan', wants:'', tldr:'An invoice shows one line for each thing bought.', items:[] },
]
let S = seed()

// What clients asked for: a ticket is not a story, it only points at the one that does the work.
const TICKETS = [
  { key:'T12', title:'The map does not open on the phone', st:'In progress', who:'Giulia', when:'11 Dec, 09:20', type:'Bug', module:'Pages', repo:'site', blocks:'Blocking, for everyone', story:'K4', links:[['Jam', 'https://jam.dev/c/abc'], ['Page', 'https://example.com/map']],
    wrote:'It stays white and then closes. I recorded it: https://jam.dev/c/abc\nThe page is https://example.com/map', files:['screen of the phone.png'], said:[['AI', '12 Dec, 10:05', 'We found it, and we are on it.'], ['Client  ·  Giulia', '12 Dec, 11:40', 'Thank you. It happens on the tablet too.']],
    past:[['New', '11 Dec, 09:20  ·  Client'], ['Accepted', '12 Dec, 10:00  ·  k0'], ['In progress', '12 Dec, 10:30  ·  k0']], times:'First reply in 24 h  ·  Taken on in 25 h' },
  { key:'T11', title:'Export the list to a spreadsheet', st:'In evaluation', who:'Marco', when:'10 Dec, 17:02', type:'Feature', module:'', repo:'payments', links:[], wrote:'With the notes too, please.', files:[], said:[], past:[['New', '10 Dec, 17:02  ·  Client  ·  Marco'], ['In evaluation', '10 Dec, 17:04  ·  AI']], times:'First reply in 2 min' },
  { key:'T10', title:'How do I change a price?', st:'Validated', who:'Giulia', when:'8 Dec, 15:31', type:'Question', module:'', repo:'payments', links:[], wrote:'How do I change a price?', files:[], said:[['AI', '8 Dec, 15:33', 'From the order, with the pencil beside it.']], past:[['New', '8 Dec, 15:31  ·  Client'], ['Answered', '8 Dec, 15:33  ·  AI'], ['Validated', '8 Dec, 16:02  ·  Client  ·  Giulia']], times:'First reply in 2 min  ·  Closed in 31 min' },
]

const COMMANDS = [
  ['/k0-verify', '[K42]', 'Checks the story against what you decided'], ['/k0-work', '[K42]', 'Does the work'], ['/k0-plan', '[K42]', 'Plans the story'], ['/k0-discuss', '[K42]', 'Talks it through first'], ['/k0-done', '[K42]', 'Closes the story'],
  ['/model', '', 'The model that answers'], ['/effort', '', 'How hard Claude thinks before it answers'], ['/autocompact', '', 'Where Claude compacts the conversation'], ['/plan', '[what to plan]', 'Goes into Plan'], ['/terminal', '', 'Moves the conversation to a terminal'],
]
// The commands most used in each repository over the last seven days, by all its sessions: a bare / opens on them.
const USUAL = { 'k0-desk':['/k0-plan', '/k0-work', '/k0-done', '/effort'], payments:['/k0-done', '/k0-verify'], site:['/k0-done', '/k0-plan', '/k0-work', '/k0-verify', '/model'] }
const usual = (s, typed) => typed === '/' ? USUAL[s.repo] || [] : []
const byUse = (s, typed, list) => { const first = usual(s, typed).map(n => list.find(c => c[0] === n)).filter(Boolean).slice(0, 5); return [...first.map((c, i) => Object.assign([...c], {edge:i === first.length - 1})), ...list.filter(c => !first.includes(c))] }
// The other sessions, under an @: found by letters in their order, scattered through the name.
const others = (s, typed) => S.filter(o => o !== s && o.items.length && [...typed.toLowerCase()].reduce((at, c) => at < 0 ? at : `${o.key}-${o.title}`.toLowerCase().indexOf(c, at) + 1 || -1, 0) >= 0)
// k0's own: commands only at the start of a message, never in an answer.
const OWN = ['/plan', '/terminal']
const VALUES = {
  '/model': [['opus', 'Opus 5.5'], ['sonnet', 'Sonnet 5.5'], ['haiku', 'Haiku 5.5']],
  '/effort': K0.efforts.map(e => [e, '']),
  '/autocompact': [['300k', ''], ['500k', ''], ['1M', '']],
}
const inUse = (s, c, v) => c === '/model' ? s.model.toLowerCase().startsWith(v) : c === '/effort' ? s.effort === v : s.compacts === v
function setValue(s, c, v) { if (c === '/model') s.model = VALUES[c].find(x => x[0] === v)[1]; else if (c === '/effort') s.effort = v; else s.compacts = v }

// ── Reading them ───────────────────────────────────────────────────────────
const ORDER = ['stopped', 'ask', 'approve', 'turn', 'work', 'off']
const get = k => S.find(s => s.key === k)
const name = s => `${s.key}-${s.title}`
const spoken = s => s.title.replace(/-/g, ' ')
const live = () => S.filter(s => s.st !== 'none').sort((a, b) => ORDER.indexOf(a.st) - ORDER.indexOf(b.st))
// A conductor and the two sessions it drives: on the page only in the scene of linked sessions, so that
// the other scenes count the sessions they always did.
const LINKED = () => [
  { key:'K30', title:'Ultrawork-Rust-Port', repo:'k0-desk', st:'turn', ago:'1 min', mode:'free', planned:true, effort:'high', model:'Opus 5.5', used:438, compacts:'1M', wants:'', tldr:'The conductor of Rust-Port: one session for each story left.',
    epic:['K3', 'Rust-Port', 1, 4], before:[], after:[['K31', 'Engine-Tests', 'Working'], ['K32', 'Sign-Helper', 'Your turn']], not:[], tasks:[], files:[], drives:['K31', 'K32'],
    items:[ {you:'/k0-ultrawork K3'}, {cl:'<p>Two sessions are open, one for each story left: <s>K31</s> and <s>K32</s>. They are in the row under this bar, not in the strip.</p>'} ] },
  { key:'K31', title:'Engine-Tests', repo:'k0-desk', st:'work', ago:'2 min', mode:'free', planned:true, doing:'Running cargo test', since:Date.now() - 128e3, effort:'high', model:'Opus 5.5', used:96, compacts:'1M', wants:'', tldr:'The engine has its own tests.',
    epic:['K3', 'Rust-Port', 1, 4], before:[], after:[], not:[], tasks:[], files:[], items:[ {you:'/k0-work K31'}, {steps:[['Bash', 'cargo test -p k0-engine', '']], live:true} ] },
  { key:'K32', title:'Sign-Helper', repo:'k0-desk', st:'turn', ago:'6 min', mode:'free', planned:true, effort:'high', model:'Opus 5.5', used:150, compacts:'1M', wants:'', tldr:'The helper is signed with the app.',
    epic:['K3', 'Rust-Port', 1, 4], before:[], after:[], not:[], tasks:[], files:[], items:[ {you:'/k0-work K32'}, {cl:'<p>The helper is signed and merged. Press Done when you have looked at it.</p>'} ] },
]
// Who sits under whom, as the board's arrows say: `drives` are the stories a session waits on (a
// conductor's, a handover's, any arrow). Only those with a session open count. One under a root has
// no tab on the Mac: it is in the row under its root's bar, and under every root it is linked to.
const under = r => (r.drives || []).map(get).filter(s => s && s.st !== 'none')
const rootsOf = s => S.filter(r => r.st !== 'none' && under(r).includes(s))
const tabbed = () => live().filter(s => !rootsOf(s).length)
const waiting = () => live().filter(s => ['stopped', 'ask', 'approve', 'turn'].includes(s.st))
// The colour of a story's note, which is its colour wherever it is named. Asleep, a session keeps
// the one it was left in.
const onBoard = s => s.st === 'none' ? 'off' : s.st === 'off' ? s.left || 'off' : s.st === 'work' && s.mode === 'plan' ? 'planning' : s.st
const stateOf = s => s.st === 'none' ? s.board : s.st === 'off' ? 'Asleep' : K0.states[onBoard(s)].name
const wantsOf = s => s.st === 'work' ? s.doing : s.st === 'off' ? 'Wakes when you write to it' : s.st === 'none' ? s.tldr : s.wants
const nextOf = s => s.uat && uatLeft(s).length ? 'UAT' : s.planned ? 'Work' : 'Plan'
// A UAT: its parts, each step with what to do, what has to be seen, and how it went.
const uatSteps = s => s.uat.parts.flatMap((p, i) => p.steps.map((x, j) => Object.assign(x, { n:`${i + 1}.${j + 1}` })))
const uatLeft = s => uatSteps(s).filter(x => x.st === 'todo' || x.st === 'doing')
// As app/src/session_view.rs `clock` says it.
const clock = t => { const n = Math.max(0, (Date.now() - t) / 1000 | 0); return n < 60 ? `${n}s` : n < 3600 ? `${n / 60 | 0}m ${String(n % 60).padStart(2, '0')}s` : `${n / 3600 | 0}h ${String((n % 3600) / 60 | 0).padStart(2, '0')}m` }

// ── What a person does to a session, wherever they do it ───────────────────
const timers = {}
function later(s, ms, then) { clearTimeout(timers[s.key]); timers[s.key] = setTimeout(() => { then(); draw() }, ms) }
function works(s, doing, ms, then) { s.st = 'work'; s.since = Date.now(); s.doing = doing; s.ago = 'now'; s.wants = ''; s.used = (s.used || 0) + 6; later(s, ms, then) }
function turn(s, html, wants) { s.st = 'turn'; s.items.push({cl:html}); s.wants = wants; s.ago = 'now' }
// Claude Code closed from outside in the middle of the work, and the way back to it.
function fall(s) { clearTimeout(timers[s.key]); s.items.forEach(i => { i.live = false }); s.items.push({bad:'Claude Code stopped. Something outside k0 closed it. Press Resume, or write, to pick the conversation up.'}); s.st = 'stopped'; s.wants = 'It was closed halfway. Say go on, and it picks the work up.'; s.ago = 'now' }
const resume = s => say(s, 'You were interrupted halfway. Check what the last step left half done, then carry on from where you were.')
function closeAsk(s, lines) { s.items.push({done:lines}); s.ask = null; if (s.queue) { s.items.push({you:s.queue}); s.queue = null } }
function shut(s) { S = S.filter(x => x !== s); for (const d in nav) if (nav[d].k === s.key) { nav[d].v = 'home'; nav[d].k = splits(d) ? (live()[0] || {}).key : null } }

function say(s, text) {
  text = text.trim()
  if (!text) return
  const [cmd, val] = text.split(/\s+/)
  if (VALUES[cmd]) { if (VALUES[cmd].some(v => v[0] === val)) setValue(s, cmd, val); return }
  if (s.ask && s.ask.type === 'plan') {            // what should change: the plan is turned down with it
    const plan = s.ask
    closeAsk(s, ['Changes asked']); s.items.push({you:text})
    return works(s, 'Writing the plan again', 4200, () => {
      s.items.push({cl:'<p>The plan has what you asked for.</p>'}); s.st = 'approve'; s.wants = 'The plan is ready again, with your changes.'
      s.ask = {...plan, body:plan.body + `<p><b>Changed:</b> ${esc(text)}</p>`}
    })
  }
  if (s.ask) { s.queue = text; return }
  s.items.push({you:text})
  const step = (text.match(/(?:^|\s)(\/k0-[a-z-]+)(?:\s+K\d+)?$/) || [])[1] || cmd   // the last thing said, after words of one's own
  if (step === '/k0-done') return works(s, 'Closing the story', 3000, () => shut(s))
  if (step === '/k0-verify') return works(s, 'Checking the decisions', 4200, () => turn(s, '<p>All the decisions are kept. You can press <b>Done</b>.</p>', 'Everything checks out. It can be closed.'))
  if (step === '/k0-plan' || step === '/k0-discuss') return works(s, 'Reading the story', 4200, () => {
    s.st = 'ask'; s.wants = 'Has one question before it writes the plan.'
    s.items.push({cl:'<p>I have read the story and the code. One thing only you can say.</p>'})
    s.ask = { type:'questions', at:0, qs:[{ q:'How far should this go?', many:false, picked:[], words:'', choices:[['Only what you described (Recommended)', 'Quicker, and the rest stays as it is.'], ['The whole area', 'Also tidies up what is around it, and takes longer.']] }] }
  })
  if (s.key === 'K4') return works(s, 'Publishing the preview', 4200, () => turn(s, '<p>The preview is up. Nothing is public yet.</p>', 'The preview is up.'))
  works(s, 'Thinking', 3600, () => turn(s, '<p>Done. Tell me how it looks to you.</p>', 'Has finished what you asked.'))
}
const plainly = c => c[0].replace(' (Recommended)', '')
const given = q => q.picked.length || q.words.trim()
const answerable = s => s.ask.qs.every(given)     // until then Answer is not there
// The next question without an answer: after this one, then from the first. -1 when no other is missing one.
const missing = a => { const n = a.qs.length; for (let i = 1; i < n; i++) if (!given(a.qs[(a.at + i) % n])) return (a.at + i) % n; return -1 }
function answer(s) {
  if (!answerable(s)) return
  closeAsk(s, s.ask.qs.map(q => [q.picked.map(i => plainly(q.choices[i])).join(', '), q.words.trim()].filter(Boolean).join(' — ')))
  works(s, 'Editing kanban.rs', 4200, () => turn(s, '<p>Done, as you answered. The tests pass.</p>', 'Has done it the way you answered.'))
}
function approvePlan(s, mode) { s.mode = mode; s.planned = true; closeAsk(s, ['Approved: ' + K0.modes[mode].name]); works(s, 'Doing step 1 of 3', 5200, () => turn(s, '<p>The plan is done and the tests pass.</p>', 'The plan is done.')) }
function permit(s, how, why) {
  closeAsk(s, [how === 'no' ? 'No' + (why ? ': ' + why : '') : how === 'always' ? 'Allowed from now on' : 'Allowed'])
  if (how === 'no') return works(s, 'Looking for another way', 3600, () => turn(s, '<p>I did not run it. I can try it on a copy of the data.</p>', 'Did not run it, and proposes another way.'))
  works(s, 'Running the migration', 4200, () => turn(s, '<p>The migration ran on staging, with no errors.</p>', 'The migration ran. It wants to know whether to go on.'))
}
function stop(s) { clearTimeout(timers[s.key]); if (s.ask) closeAsk(s, ['Stopped']); turn(s, '<p>Stopped. Tell me how to go on.</p>', 'You stopped it.') }
let seq = 20
function create(title, text, repo, step) {
  const s = { key:'K' + seq++, title, repo, st:'none', board:'Backlog', ago:'now', mode:'plan', effort:'medium', model:'Opus 5.5', used:0, compacts:'1M', wants:'', tldr:text, epic:null, before:[], after:[], not:[], tasks:[], files:[], items:[] }
  S.push(s); if (step) begin(s, step); return s
}
function begin(s, step) { Object.assign(s, { effort:s.effort || 'medium', model:s.model || 'Opus 5.5', compacts:s.compacts || '1M', tasks:s.tasks || [], files:s.files || [], before:s.before || [], after:s.after || [], not:s.not || [] }); say(s, `/k0-${step.toLowerCase()} ${s.key}`) }

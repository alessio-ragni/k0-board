import { titleCase } from '/title.js'
import { initView, refit } from '/view.js'
import { weight, gb } from '/units.js'
import { setFavicon } from '/favicon.js'
import { split } from '/recency.js'
import { closable } from '/knife.js'
import { drawList, leaveList } from '/list.js'
import { search as fuzzy } from '/fuzzy.js'
import { whileVisible } from '/awake.js'
import { rank, snippet } from '/finder.js'
import { downstream, edgesFrom, ties } from '/arrows.js'
import { clearArrows, drawArrows, initArrows, linking, repaintArrows } from '/arrowboard.js'

// ── Statuses ───────────────────────────────────────────────────────
// The order is the attention priority inside a column: first whoever is waiting for you,
// then whoever is grinding away, backlog at the bottom. Change it here and the dashboard changes.
// The codes stay the database's own: only the label you see is in English.
const ORDER = ['ASK', 'PLANNED', 'IDLE', 'WORKING', 'PLANNING', 'BACKLOG', 'COMPLETED']

const LABEL = {
  ASK: 'Needs answer',
  PLANNED: 'Needs approval',
  IDLE: 'Your turn',
  WORKING: 'Working',
  PLANNING: 'Planning',
  BACKLOG: 'Backlog',
  COMPLETED: 'Done',
}

// The statuses where something is really running. The server holds the same rule — a browser
// cannot import a module that reads the filesystem — the way `ORDER` is already written twice.
const BUSY = new Set(['WORKING', 'PLANNING'])

const $ = (s) => document.querySelector(s)
const api = async (url, opts) => {
  const r = await fetch(url, { headers: { 'content-type': 'application/json' }, ...opts })
  const body = await r.json()
  if (!r.ok) {
    // The refusal carries more than a sentence — the decisions the counter-check found broken
    // come with it — and throwing only `body.error` was how they were lost between the server
    // saying which rule was broken and the board telling the user something was.
    const err = new Error(body.error || 'Something went wrong')
    err.body = body
    throw err
  }
  return body
}

/**
 * A refusal, with the decisions it is about named in it.
 *
 * `Run 3 found a decision broken` is true and useless on its own: it tells you to put something
 * right without saying what. The labels are `K7·D3` — an epic's key in front when the rule came
 * down from the epic — and they are the same names the panel and the `.k0/` file print, so
 * one of them is enough to find it. This is the only moment k0 talks about a broken decision to
 * somebody who is not already on the page where the evidence is.
 */
function refusal(e) {
  const broken = e.body?.violations ?? []
  if (!broken.length) return e.message
  return `${e.message}\n\n${broken.map((v) => `${v.label} — ${v.text}`).join('\n')}`
}

let projects = []
let editing = null // id of the story open in the editor, null = a new one
let pendingArrow = null // the story an arrow was dragged from onto a repository: it waits on the new one
let editingStory = null // the whole story: Start needs to know whether a session exists already
let chosenProject = null
let lastSignature = ''

// The filters are the legend itself: click one to switch it off, and it stays as you left it.
const hidden = new Set(JSON.parse(localStorage.getItem('k0-hidden') || '["COMPLETED"]'))
const saveHidden = () => localStorage.setItem('k0-hidden', JSON.stringify([...hidden]))

// The repositories you have put away by hand. Unlike `held` this outlives the page: putting a
// column away is a decision, not a glance.
const folded = new Set(JSON.parse(localStorage.getItem('k0-folded') || '[]'))
const saveFolded = () => localStorage.setItem('k0-folded', JSON.stringify([...folded]))

// The columns open in this visit. Within one visit the set only ever grows: a column does not
// fold out from under you while you are working — it folds the next time the page loads. It is
// deliberately not remembered, so that reloading is what tidies the board up.
const held = new Set()

// Whether this board has a backlog behind it. The server holds the switch and says so on every
// round; with it off the board is the board it has always been, down to the buttons on a post-it.
let backlogOn = false
// The stories and the arrows of the board as it was last drawn. The marks on a note and the
// questions Close and Done ask are about more than the one story they are handed.
let drawn = []
let arrows = []

// Which shape the same stories come in: the board as it has always been, or a list. Remembered
// like the filters and the folded columns are, because it is the same kind of choice — how you
// want to look at the board, not what is on it. `kanban` is the default and the only answer the
// switch gives while the backlog is off.
//
// The key is the one the switch has always used, and only `list` is read out of it: a board that
// was left on the old `state` columns comes back as a kanban rather than as nothing, which is what
// a stored value nobody recognises would have meant.
let columnsMean = localStorage.getItem('k0-columns') === 'list' ? 'list' : 'kanban'
const byList = () => backlogOn && columnsMean === 'list'

// Which repository, for both views. Empty means all of them.
let repoFilter = localStorage.getItem('k0-repo-filter') || ''

// The epic the board is standing inside, `{ key, path }`, or null for the whole board. It
// survives a reload on purpose: going into an epic is where you decided to work, and a page that
// let go of it on every refresh would make it a place you cannot stay.
let laneEpic = readLane()

// Every epic k0 knows, kept from the last round: the editor's list is drawn from it, and so are
// the headings in the list view.
let allEpics = []

// The weight of each session: on to begin with, switched off from the gauge at the top.
let showLoad = localStorage.getItem('k0-load') !== '0'
let machine = null // how the computer is doing right now
let k0 = null // and what k0 itself is costing it
let heaviest = null // the story eating the most, so only that one gets tinted

// ── Render ─────────────────────────────────────────────────────────
/** Coarse-grained time: to the second it was only noise. */
function since(ts, now) {
  if (!ts) return ''
  const m = Math.floor((now - ts) / 60000)
  if (m < 1) return 'now'
  if (m < 60) return `${m} min`
  const h = Math.floor(m / 60)
  if (h < 24) return `${h} h`
  const d = Math.floor(h / 24)
  return d === 1 ? 'yesterday' : `${d} days`
}

/** A stable tilt: it depends on the id, so a story does not dance on every refresh. */
const tilt = (id) => (((id * 37) % 5) - 2) * 0.5

// ── What the backlog adds to a post-it ─────────────────────────────
// Four marks and one button. The marks are the name the story is called by, the epic it belongs to,
// whether it is waiting on something, and the flag; the button is the one thing to do with it next.
// Everything else about a story — its decisions, its rounds, its plan — is the panel in the list
// and not a note, and a post-it that tried to carry it would stop being a post-it. They are all
// drawn only when the server says there is a backlog: with it off the note is the note it has
// always been, down to the last element.

/** The story's name — `K42`, allocated once and never reused, never reassigned, never renamed. */
const keyMark = (story) => `<span class="key" title="${esc(story.key)}">${esc(story.key)}</span>`

/**
 * An epic's colour. Nothing stores one and nothing should: a colour somebody had to choose is one
 * more thing to choose, and it would then have to be kept in step with an epic that can be
 * renamed and moved. The key is a number that never changes, so the hue is worked out from it —
 * by the golden angle, which is what keeps K7 and K8 far apart instead of two shades of one
 * green. Two repositories both have a K7 and both get the same colour; on a board where their
 * notes stand side by side the label says which, and the colour was never the thing that did.
 */
const epicHue = (key) => Math.round((Number(String(key).replace(/\D/g, '') || 0) * 137.508) % 360)

/**
 * The epic, in its colour, and the way into it: click it and the board becomes that epic.
 *
 * Inside that epic it is not drawn at all. Every note in a lane belongs to the same one, so the
 * label would be the same pill repeated down the column saying what the strip at the top already
 * says — and it would be a way in to where you are standing. The foot is the quietest part of the
 * note and it has room for three marks, not for one of them said twice.
 */
function epicChip(story) {
  if (!story.epic_key) return ''
  if (laneEpic && laneEpic.key === story.epic_key && laneEpic.path === story.project_path) return ''
  const label = `${story.epic_key} ${story.epic_title ?? ''}`.trim()
  return `<button class="epic" style="--h:${epicHue(story.epic_key)}" title="${esc(
    `${label} — click to see only this epic`
  )}">${esc(label)}</button>`
}

/**
 * The one thing to do with this story next, and it is the server that decided it — see `nextStep`
 * in `server/backlog.js`. The note draws the answer and never has one of its own: these are the
 * same rules `/k0-next` reasons over, and a second copy of them in here would be a second answer to
 * one question from the day somebody edited one of the two.
 *
 * One suggestion per note, not a row of them. It goes first, ahead of Start and Done, because it is
 * the thing you are being told to do. It answers whether it drew anything, because that is what
 * decides how loud Start is allowed to be next to it: `null` is an answer here — a story that came
 * through its counter-check clean is waiting for a person to press Done, and filling that in with a
 * command would be inventing work.
 *
 * The one exception is `Ultracode`, drawn beside `Work` and only there. It is not a second
 * suggestion — the server suggests one thing and this is not it — but the same suggestion taken a
 * different way: the work of that story done by a manager with agents under it rather than by hand
 * in one session. That is why it is a link and not a button, and why it exists nowhere else on the
 * note: two roads out of one state are a choice, three would be a menu.
 */
function nextStepButton(story, btn) {
  const step = story.next_step
  if (!step || !(step.action || step.command)) return false
  btn(step.label, () => doNextStep(story), step.why)
  return true
}

/**
 * Doing it, wherever it was pressed — the note or a row in the list.
 *
 * The two things a suggestion can be: pick a closed conversation back up, or start a session
 * saying `/k0-plan K42`. A step that is neither is a step from a server newer than this page, and
 * doing nothing is the only honest answer left — guessing would put something on a command line.
 *
 * `/k0-work` asks the same question Quick Start asks, because it is the same act: it is the one
 * command here that goes and does the work, and doing it on a story that waits on something
 * unfinished is the moment the note you left yourself was for. The other commands only talk about
 * the story, and being asked before a discussion would be a question with nothing riding on it.
 */
async function doNextStep(story) {
  const step = story.next_step
  if (!step) return
  if (step.action === 'resume') return start(story.id, 'resume')
  if (!step.command) return
  if (step.command === 'k0-work' && !(await mayStart(story))) return
  startCommand(story, step.command)
}

/** Whether this story is at the one moment where the manager is offered: the same one `Work` is. */
const mayUltracode = (story) => story.next_step?.command === 'k0-work'

/**
 * The manager, on the story `Work` is being offered on. It asks the same question `Work` asks
 * before it starts, because it is the same act done at a larger size: a story that waits on
 * something unfinished is no better a thing to hand to five agents than to one.
 */
async function doUltracode(story) {
  if (!(await mayStart(story))) return
  startCommand(story, 'k0-ultracode')
}

/** What a story is still waiting for. Only what is not done: a dependency that closed is history. */
const waitingOn = (story) => (story.deps ?? []).filter((d) => d.state !== 'Done')

/**
 * The mark that says this one waits on something else.
 *
 * It warns and it does not stop: nothing here refuses to start a blocked story, and the button
 * that starts it asks once and then goes ahead. A backlog that will not let you work on what you
 * want is a backlog you stop using — so this is a note to yourself, drawn the size of one.
 */
function depMark(story) {
  const open = waitingOn(story)
  if (!open.length) return ''
  const list = open.map((d) => `${d.key} ${d.title} (${d.state})`).join(' · ')
  return `<span class="waits" title="${esc(`Waiting on ${list}`)}">${ICON.dep}${
    open.length > 1 ? open.length : ''
  }</span>`
}

/**
 * The note `/k0-ultracode` made for itself when it took an epic on: its window drives the others,
 * and the arrows going out of it are the stories it is driving. It looks like any other post-it
 * because it is one — it moves through the columns and closes like the rest — and this word is
 * what says it is not doing the work itself.
 */
/**
 * A session that asked for its own story to be closed — `/k0-done`, or a skill ending its round —
 * and is finishing the turn it asked in. The story closes by itself when it has; Done or Close
 * pressed here before then is the answer instead.
 */
function closingMark(story) {
  if (!story.close_asked || story.completed_at) return ''
  const by = story.close_asked_by ? ` (asked by ${esc(story.close_asked_by)})` : ''
  return `<span class="closing" title="Closes by itself when its session has finished${by}. Done or Close here withdraws it.">closes when finished</span>`
}

function conductorMark(story) {
  if (story.opened_with !== 'k0-ultracode') return ''
  return `<span class="conductor" title="Drives the sessions its arrows point to">Conductor</span>`
}

/**
 * The flag, at the bottom right, mirroring the pencil at the top.
 *
 * It is a mark and not a target: it is put on from the pencil's dialog, where the rest of the
 * decisions about a story are taken. An empty outline sitting on every note waiting to be clicked
 * was a mark that was everywhere and therefore marked nothing.
 *
 * It is the target too, and it is the only place the flag is set: a checkbox in the dialog meant
 * opening the dialog, ticking a box and saving, for a mark you put on and take off in passing. It
 * is invisible until the pointer is on the note — an outline on every note waiting to be clicked
 * is a mark that is everywhere and therefore marks nothing — and once it is on it stays on, in the
 * warn colour, with the key and the name taking that colour with it. That is the half that does
 * the work: the point of flagging something is to find it again from across the room, and a
 * fifteen-pixel glyph cannot be seen from there.
 */
const flagMark = (story) => {
  const on = !!story.starred
  const why = on
    ? 'Flagged — click to take it off'
    : 'Flag it: it stands out on the board, and comes first when k0 is asked what to do next'
  return `<button type="button" class="flag${on ? ' on' : ''}" aria-pressed="${on}"
      title="${esc(why)}" aria-label="${esc(why)}">${ICON.flag}</button>`
}

/**
 * Always active: the one note the idle sweep walks past, at the bottom right next to the flag.
 *
 * It is drawn whether or not the backlog is on, because it is about the terminal and not about
 * the story's place in a plan. Like the flag it waits for the pointer until it is set; set, the
 * note takes a dashed border, so a session left watching something is told apart from one left
 * by mistake without reading anything.
 */
const keepMark = (story) => {
  const on = !!story.keep_alive
  const why = on
    ? 'Always active — k0 will not close this terminal for sitting idle. Click to take it off'
    : 'Keep it always active: k0 will not close this terminal for sitting idle'
  return `<button type="button" class="keep${on ? ' on' : ''}${backlogOn ? '' : ' alone'}" aria-pressed="${on}"
      title="${esc(why)}" aria-label="${esc(why)}">${ICON.keep}</button>`
}

/**
 * The arrow, the third mark at the bottom right, left of the sun.
 *
 * It is the handle a new arrow is pulled out of — press, drag onto another note, let go — and the
 * only sign, on a board at rest, that a note is joined to others: the arrows themselves are drawn
 * when the pointer is on one of their notes, or when this is clicked, and not otherwise. An arrow
 * says the note it leaves waits on the note it points at, so it is the same fact as the chain in
 * the foot; the chain says "not yet", this says "to whom".
 */
const tieMark = (story) => {
  const t = ties(story.id, arrows)
  const n = t.out.length + t.in.length
  const name = (id) => {
    const s = drawn.find((x) => x.id === id)
    return s ? `${s.key ?? ''} ${s.title}`.trim() : 'a story that is not on the board'
  }
  const said = [
    t.out.length ? `Waits on ${t.out.map(name).join(', ')}` : '',
    t.in.length ? `Waited on by ${t.in.map(name).join(', ')}` : '',
  ].filter(Boolean)
  const how = 'Drag onto another note to draw an arrow: this one waits on that one'
  const why = n
    ? `${said.join(' · ')}. Click to keep the arrows showing, double-click to take them all away. ${how}`
    : how
  // Which way the little arrow points says which end of an arrow this note is: up and away when
  // arrows leave it, down and in when they only arrive, both heads when it is in the middle.
  const icon = t.in.length && t.out.length ? ICON.tieBoth : t.in.length ? ICON.tieIn : ICON.tie
  return `<button type="button" class="tie${n ? ' on' : ''}" title="${esc(why)}" aria-label="${esc(why)}">${icon}${
    n > 1 ? n : ''
  }</button>`
}

// ── The epic you are standing in ───────────────────────────────────

function readLane() {
  try {
    const v = JSON.parse(localStorage.getItem('k0-epic') || 'null')
    return v && v.key && v.path ? { key: v.key, path: v.path } : null
  } catch {
    return null // a lane that cannot be read is no lane: the whole board is the safe answer
  }
}

/** Go into an epic, or come back out of it with null. */
function setLane(lane) {
  laneEpic = lane
  if (lane) localStorage.setItem('k0-epic', JSON.stringify(lane))
  else localStorage.removeItem('k0-epic')
  lastSignature = ''
  refresh()
}

const enterEpic = (story) => setLane({ key: story.epic_key, path: story.project_path })

/**
 * The epic the board is inside, as the server describes it — the title and the progress are its
 * to say, not something worked out here from the notes that happen to be on screen.
 *
 * An epic that is not in the answer any more has been deleted, or its repository has left this
 * machine. Then the way out is taken for you: standing in a lane that no longer exists is an
 * empty board with nothing on it to explain itself.
 */
function currentEpic(data) {
  if (!backlogOn || !laneEpic) return null
  const found = (data.epics ?? []).find((e) => e.key === laneEpic.key && e.project_path === laneEpic.path)
  if (!found) {
    laneEpic = null
    localStorage.removeItem('k0-epic')
  }
  return found ?? null
}

// ── A note at rest, and a note opened ─────────────────────────────
/**
 * At rest a note is its key, its age, its title and one thin line: the most notes on one screen.
 * The rest — what it is about, its epic, the buttons — comes out when the pointer stops on it, and
 * the notes under it move down to make room.
 *
 * It stays out for as long as the pointer is in that column, even once it has moved on to the
 * note below. Closing it the moment the pointer left would pull the note below back up under the
 * pointer, open that one, and set the column bouncing; leaving the column closes them all at once.
 * The short wait is for the pointer that is only passing over, and nothing opens while an arrow is
 * being drawn — the note it is aimed at must not move away from it.
 *
 * Kept by id rather than on the element because the board is rebuilt every few seconds, and a
 * redraw must not close what the pointer opened. In driving mode only the buttons come out: the
 * description and the epic stay away, by the stylesheet.
 */
const opened = new Set()
let openTimer = 0
const OPEN_DELAY = 140

function wireOpening(el, id) {
  el.addEventListener('pointerenter', () => {
    clearTimeout(openTimer)
    if (opened.has(id) || linking()) return
    openTimer = setTimeout(() => {
      if (linking() || !el.isConnected) return
      // Only one column holds open notes: the pointer cannot be in two.
      const column = el.closest('.column')
      for (const other of $('#board').querySelectorAll('.postit.open'))
        if (other.closest('.column') !== column) closeNote(other)
      opened.add(id)
      el.classList.add('open')
      repaintArrows()
    }, OPEN_DELAY)
  })
  el.addEventListener('pointerleave', () => clearTimeout(openTimer))
}

function closeNote(el) {
  opened.delete(Number(el.dataset.id))
  el.classList.remove('open')
}

/** The pointer has left a column: every note it opened there closes. */
function closeColumn(column) {
  clearTimeout(openTimer)
  const open = column.querySelectorAll('.postit.open')
  if (!open.length) return
  for (const el of open) closeNote(el)
  repaintArrows()
}

// The pointer can leave a column for an arrow of the note it opened there — it has to, to click
// it. Closing the note then would shrink it and drag the arrow away from under the pointer.
const ON_ARROW = '#arrows path.hit, #arrow-menu'
let heldOpen = false

function releaseHeld(e) {
  if (!heldOpen || e.target.closest?.(ON_ARROW) || $('#arrow-menu')) return
  heldOpen = false
  const column = e.target.closest?.('.column')
  if (column?.querySelector('.postit.open')) return // back on the column the note is in
  const open = $('#board')?.querySelectorAll('.postit.open') ?? []
  if (!open.length) return
  for (const el of open) closeNote(el)
  repaintArrows()
}

function postit(story, now) {
  const el = document.createElement('article')
  el.className = `postit ${story.status}${backlogOn && story.starred ? ' flagged' : ''}${
    story.keep_alive ? ' keep-alive' : ''
  }`
  el.dataset.id = story.id
  el.style.transform = `rotate(${tilt(story.id)}deg)`

  const alive = story.session_id && story.session_alive && !story.completed_at
  const dead = story.session_id && !story.session_alive && !story.completed_at
  el.title = alive
    ? 'Double-click to bring its terminal up front'
    : story.completed_at
      ? ''
      : story.session_id
        ? 'Double-click to pick the conversation up where it was'
        : 'Double-click to open a session on it'

  // On a finished story there is nothing left to edit: the bin takes the pencil's place.
  const corner = story.completed_at
    ? { icon: ICON.del, label: 'Delete', cls: 'corner del', act: () => remove(story) }
    : { icon: ICON.edit, label: 'Edit', cls: 'corner', act: () => openEditor(story) }

  el.innerHTML = `
    <button class="${corner.cls}" title="${corner.label}" aria-label="${corner.label}">${corner.icon}</button>
    <div class="head">${backlogOn ? keyMark(story) : ''}${gitChip(
      story.git,
      // A session with a worktree of its own also has files of its own: that is the directory
      // to open. But only while the worktree really exists — `own` comes from the server,
      // which has just read that directory's git state.
      story.git?.own ? story.work_path : story.project_path,
      story.id
    )}${loadChip(story)}<span class="since" title="${LABEL[story.status]} for ${since(story.status_since, now)}">${since(
      story.status_since,
      now
    )}</span></div>
    <div class="title">${esc(story.title)}</div>
    <div class="detail">
      ${
        // Only the notes you wrote yourself. The prompt stays off the note: it is what goes into
        // the terminal, it ran three lines long on every story and said nothing the title did not,
        // and an open note that grows for it pushes the whole column down. The box is the only
        // part of the story allowed to shrink: whatever the text does, the title, the age and the
        // buttons stay where they are.
        story.description ? `<div class="body"><div class="desc">${esc(story.description)}</div></div>` : ''
      }
      ${backlogOn ? epicChip(story) : ''}
      <div class="actions"></div>
    </div>
    <div class="foot">
      ${
        // Whoever shut the window, said in the same breath and the same weight — this line is
        // already only an italic, and it stays one. Which of the two it is does not need its own
        // place in the redraw signature: `auto_closed` never moves without `session_alive`
        // moving with it, and that one is in there.
        dead ? `<span class="dead">${story.auto_closed ? 'closed automatically' : 'session closed'}</span>` : ''
      }${closingMark(story)}${backlogOn ? conductorMark(story) : ''}${backlogOn ? depMark(story) : ''}
    </div>
    ${backlogOn && !story.completed_at ? tieMark(story) : ''}
    ${keepMark(story)}
    ${backlogOn ? flagMark(story) : ''}`
  if (opened.has(story.id)) el.classList.add('open')
  wireOpening(el, story.id)

  // The only way to open the editor: clicking the story itself no longer does anything.
  el.querySelector('.corner').onclick = (e) => {
    e.stopPropagation()
    corner.act()
  }

  // The one mark in the foot that does something. `stopPropagation` for the same reason the corner
  // has it: the note answers a double click by bringing its terminal up, and this is not a way of
  // asking for that.
  const chip = el.querySelector('.epic')
  if (chip)
    chip.onclick = (e) => {
      e.stopPropagation()
      enterEpic(story)
    }

  const actions = el.querySelector('.actions')
  const btn = (text, fn, title, cls) => {
    const b = document.createElement('button')
    b.textContent = text
    if (title) b.title = title
    if (cls) b.className = cls
    b.onclick = (e) => {
      e.stopPropagation()
      fn()
    }
    actions.append(b)
  }

  if (story.completed_at) {
    btn('Reopen', () => setCompleted(story.id, false))
  } else if (!story.session_id) {
    // What to do next comes first, and where there is one Quick Start goes to the end of the row as
    // a link — the same place Close takes for the same reason. They are the two roads out and they
    // are not the same road: the suggestion opens a session on `/k0-discuss K42` and takes the long
    // way round, Quick Start opens an empty one and leaves the typing to you. Where there is no
    // suggestion Quick Start is the button it has always been.
    const suggested = backlogOn && nextStepButton(story, btn)
    if (!suggested) btn('Quick Start', () => startStory(story))
    // The manager, next to `Work` and only there: the same story, handed to several agents at once
    // instead of to one session. A link rather than a button because `Work` is still the ordinary
    // road, and this is the one you take on purpose.
    if (suggested && mayUltracode(story))
      btn('Ultracode', () => doUltracode(story), 'hand it to a manager with agents under it', 'link')
    // And Done beside it, once there is a backlog behind the board. A story with no session is not
    // only an idea nobody has touched: it is also the ordinary shape of one planned here and then
    // worked on in a terminal the user opened himself, or checked over by hand. `Done` is the only
    // thing in k0 that closes a story, so without this there is no way to close that one at all —
    // and the backlog's own rule is that any state may follow any other, Backlog to Done included.
    // Switched off, the post-it is exactly the post-it it has always been.
    if (backlogOn) btn('Done', () => setCompleted(story.id, true), 'close this job')
    if (suggested) btn('Quick Start', () => startStory(story), 'open a session on it and type there yourself', 'link')
  } else {
    // A session that is running needs no button at all: the terminal is where the work is, and a
    // double click on the note goes there. One that has ended is a conversation waiting to be
    // picked up, and that is the suggestion the server gives back — so with a backlog behind the
    // board Resume arrives as the suggestion, and the line under it is only for a board with the
    // backlog switched off, where nothing suggests anything.
    const suggested = backlogOn && nextStepButton(story, btn)
    if (dead && !suggested) btn('Resume', () => start(story.id, 'resume'))
    btn('Done', () => setCompleted(story.id, true), 'close this job and its terminal')
    // Close gives the memory back without declaring the work over, and it comes after Done, as a
    // link rather than a button: it is the rarer of the two and should not compete with it. Not
    // while the session is working — stopping one mid-thought is not memory saved, it is work lost.
    if (!dead && !BUSY.has(story.status))
      btn(
        'Close',
        () => closeSession(story.id),
        'stop the session and its terminal, and leave the story where it is',
        'link'
      )
  }

  // The flag: pressed here and nowhere else. `stopPropagation` for the reason the corner and the
  // epic chip have it — the note answers a click of its own, and this is not a way of asking for
  // that.
  const flag = el.querySelector('.flag')
  if (flag) {
    flag.onclick = (e) => {
      e.stopPropagation()
      setFlag(story)
    }
    flag.addEventListener('dblclick', (e) => e.stopPropagation())
  }
  const keep = el.querySelector('.keep')
  keep.onclick = (e) => {
    e.stopPropagation()
    setKeepAlive(story)
  }
  keep.addEventListener('dblclick', (e) => e.stopPropagation())
  // The arrow's handle answers the pointer, in arrowboard.js. A double click on it is not one on
  // the note: it takes every arrow of this note away.
  el.querySelector('.tie')?.addEventListener('dblclick', (e) => {
    e.stopPropagation()
    clearArrows(story.id)
  })

  // The git mark is a link: a double click on it would open two tabs and bring the terminal to
  // the front into the bargain. Double clicks do not reach it.
  el.querySelector('.git')?.addEventListener('dblclick', (e) => e.stopPropagation())

  // Double click: into the work, whatever state the note is in. Its terminal if one is running,
  // the conversation it left behind if there is one, and a fresh session if there is neither — a
  // gesture that does nothing on half the notes is a gesture nobody ends up trusting.
  el.ondblclick = (e) => {
    if (story.completed_at) return
    e.preventDefault()
    goToWork(story)
  }
  return el
}

/**
 * Into the work: the note's double click, and Terminal in the ⌘K finder. One gesture, one place —
 * the two of them must never disagree about what "take me to it" means.
 */
function goToWork(story) {
  if (story.session_id && story.session_alive) return focusTerminal(story.id)
  if (story.session_id) return start(story.id, 'resume')
  startStory(story)
}

// Few icons, all in the same stroke: the pencil opens the editor, the bin throws away, the
// "+" gives birth to a story. The same "+" as the one in the bar at the top.
const ICON = {
  edit: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>',
  del: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M8 6V4h8v2"/><path d="M19 6l-1 14H6L5 6"/></svg>',
  plus: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>',
  // Put this column away: it slides off to the right, where `Old` is.
  fold: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 6l6 6-6 6"/><path d="M19 5v14"/></svg>',
  // Close the terminals sitting still in this column: a kitchen knife lying flat, handle left. Any
  // knife drawn on a slant read as the pencil that edits a note, which is the one thing it must not.
  knife: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 6h12c-1 5.5-5.5 10-12 10z"/><path d="M10 8H4a2 2 0 0 0 0 4h6"/></svg>',
  // The dev server: a world, because what is behind it is a site. A meridian and a parallel are
  // enough to read it at twelve pixels — more lines and it goes back to being a circle.
  globe: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="M3 12h18"/><ellipse cx="12" cy="12" rx="4" ry="9"/></svg>',
  // Waiting on something else: a link of a chain, because that is what a dependency is. Broken in
  // the middle, because it is the half that has not arrived that the mark is about.
  dep: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M10 14l4-4"/><path d="M13.5 7.5l1-1a3.5 3.5 0 1 1 5 5l-1 1"/><path d="M10.5 16.5l-1 1a3.5 3.5 0 1 1-5-5l1-1"/></svg>',
  // Flagged. Filled, and drawn once — there is no empty flag, because the mark is only ever on a
  // note that has one: an outline on every other note is a mark that says nothing.
  // An arrow leaving a dot: what the handle does, drawn the size of the handle.
  tie: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="5.5" cy="18.5" r="2" fill="currentColor"/><path d="M8 16C11 13 13 11 18 6.5"/><path d="M12.5 6h6v6"/></svg>',
  // The same arrow arriving: it comes down from the top left and lands on the dot.
  tieIn: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="18.5" cy="18.5" r="2" fill="currentColor"/><path d="M5 5C9 9 11 11 15 15"/><path d="M9.5 15.5h6v-6"/></svg>',
  // And a note in the middle of a chain, which has both: one line, a head at each end.
  tieBoth: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 18L18 6"/><path d="M12 6h6v6"/><path d="M12 18H6v-6"/></svg>',
  flag: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 21V4"/><path d="M6 4.5h11.5l-2.4 3.8 2.4 3.7H6" fill="currentColor"/></svg>',
  // Always active: a sun that is lit, because the point is that this one never goes to rest. The
  // disc fills when it is set, so the mark reads as on from across the room and not only by colour.
  keep: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle class="sun" cx="12" cy="12" r="4"/><path d="M12 2.5v2.2M12 19.3v2.2M2.5 12h2.2M19.3 12h2.2M5.3 5.3l1.6 1.6M17.1 17.1l1.6 1.6M5.3 18.7l1.6-1.6M17.1 6.9l1.6-1.6"/></svg>',
}

const esc = (s) =>
  String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]))

// ── The git mark ───────────────────────────────────────────────────
// One symbol, on the story and above the column: what is needed is to see at a glance whether
// anything is still outstanding. The rest — which branch, how many files, how many commits, and
// how many of those commits belong to this session — is read by hovering over it, the way the
// time at the bottom of a story already works.
const GIT_ICON = {
  // Things that are nowhere yet: the filled dot editors use.
  dirty: '<svg viewBox="0 0 24 24" fill="currentColor"><circle cx="12" cy="12" r="5.5"/></svg>',
  // Safe locally, but not on the remote.
  push: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V6M6 12l6-6 6 6"/></svg>',
  // All saved: it is there, but it has to disappear into the background.
  ok: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12.5l5.5 5.5L20 7"/></svg>',
  // Where there is no git there is nothing to say: the lens still leads to the files.
  files: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="M20 20l-4.2-4.2"/></svg>',
}

const plural = (n, word) => `${n} ${word}${n === 1 ? '' : 's'}`

function gitDetail(g) {
  const bits = [g.where ? `worktree ${g.where}` : g.branch || 'detached HEAD']
  bits.push(g.dirty ? `${plural(g.dirty, 'file')} not committed` : 'nothing to commit')
  // With no remote configured there is no point talking about pushing: there is simply no push.
  if (!g.remote) bits.push('no remote')
  else if (g.unpushed > 0) {
    const mine = g.own ? ', all from this session' : g.mine > 0 ? `, ${g.mine} from this session` : ''
    bits.push(`${plural(g.unpushed, 'commit')} not pushed${mine}`)
  } else bits.push('everything pushed')
  return bits.join(' · ')
}

/**
 * The git mark is also the door to the files: clicking it opens the viewer in another tab, and
 * the board stays where it is. Where there is no mark — a repository without git, or git that
 * has not answered yet — a lens goes in its place, so every story and every column still leads
 * in.
 */
function gitChip(g, repo, story) {
  const to = esc(`/files.html?repo=${encodeURIComponent(repo)}${story ? `&story=${story}` : ''}`)
  const open = 'click to see the files'
  if (!g) return `<a class="git none" href="${to}" target="_blank" title="${open}">${GIT_ICON.files}</a>`
  const kind = g.dirty > 0 ? 'dirty' : g.unpushed > 0 ? 'push' : 'ok'
  const n = kind === 'dirty' ? g.dirty : kind === 'push' ? g.unpushed : ''
  return `<a class="git ${kind}" href="${to}" target="_blank" title="${esc(gitDetail(g))} · ${open}">${
    GIT_ICON[kind]
  }${n}</a>`
}

// ── The dev server ────────────────────────────────────────────────────
// The globe next to a repository's name: grey when its server is off, green when it is up,
// spinning while it is coming up, red when it tried and could not. One click switches it, two
// restart it, and when it is green the repository's name becomes the way into the site.
//
// The four states are the ones the server sends; nothing is guessed here. The only thing the
// page knows that the server does not is that a click has just happened and no answer has come
// back yet — which is what `switching` is for.
const switching = new Set()

/** Everything the globe knows, for the tooltip. Same idea as `gitDetail`: the detail is on hover. */
function serverDetail(s, state) {
  const bits = []
  if (state === 'up') bits.push(s.adopted ? `up on port ${s.port}, started outside k0` : `up on port ${s.port}`)
  else if (state === 'starting') bits.push('starting…')
  else if (state === 'failed') bits.push(s.error ? `it did not come up: ${s.error}` : 'it did not come up')
  else bits.push('the server is off')
  bits.push(s.command)
  if (state === 'up') bits.push('click to stop, double-click to restart')
  else if (state !== 'starting') bits.push('click to start')
  // Where it went wrong is worth more than any sentence about it going wrong.
  if (state === 'failed') bits.push(s.log)
  return bits.join(' · ')
}

/**
 * The globe, or nothing at all. A repository with no way to start a server does not get a
 * button that would quietly do nothing — the server sends null and this draws none.
 */
function serverChip(s, repo) {
  if (!s) return ''
  const state = switching.has(repo) ? 'starting' : s.state
  const title = serverDetail(s, state)
  const off = s.can.run ? '' : ' disabled'
  return `<button class="globe ${state}" title="${esc(title)}" aria-label="${esc(title)}"${off}>${ICON.globe}</button>`
}

/**
 * One click switches, two restart, and they are fighting over the same first click.
 *
 * What settles it without being seen: when the server is OFF there is nothing to wait for,
 * because "start" and "restart" are the same thing there, so the click goes straight through.
 * Only STOPPING waits the quarter second it takes to learn whether a second click is coming —
 * and even that is invisible, because the globe starts spinning the moment it is pressed.
 */
function wireGlobe(el, repo, s) {
  if (!s.can.run) return
  if (s.state === 'starting' || switching.has(repo)) {
    el.disabled = true
    return
  }
  if (s.state !== 'up') {
    el.onclick = () => switchServer(repo, 'start')
    return
  }
  let timer = null
  el.onclick = () => {
    if (timer) return // the second click of a double: let `ondblclick` have it
    timer = setTimeout(() => {
      timer = null
      switchServer(repo, 'stop')
    }, 250)
  }
  el.ondblclick = () => {
    clearTimeout(timer)
    timer = null
    switchServer(repo, 'restart')
  }
}

async function switchServer(repo, action) {
  switching.add(repo)
  lastSignature = '' // the globe has to start spinning now, not at the next round
  await refresh()
  try {
    const s = await api('/api/server', { method: 'POST', body: JSON.stringify({ path: repo, action }) })
    if (s.state === 'failed') toast(s.error || 'The server did not come up. Hover the globe for the log.', 8000)
  } catch (err) {
    toast(err.message)
  } finally {
    switching.delete(repo)
    lastSignature = ''
    refresh()
  }
}

/** Just enough to compare one round with the next, exactly as `gitSig` does for git. */
const serverSig = (s) => (s ? `${s.state}/${s.port ?? ''}/${s.adopted ? 1 : 0}` : '')

// ── What a session weighs ────────────────────────────────────────────
/**
 * How much this session eats, counting everything it has opened underneath itself. The detail —
 * what is doing the eating in there — is read by hovering, and it is the answer to the real
 * question: why does this terminal weigh so much.
 */
function loadChip(story) {
  if (!showLoad || !story.load) return ''
  const l = story.load
  const bits = l.top.map((t) => `${t.name} ${Math.round(t.rss / 1048576)} MB`)
  if (l.cpu !== null) bits.push(`${Math.round(l.cpu * 100)}% CPU`)
  bits.push(`${l.procs} process${l.procs === 1 ? '' : 'es'}`)
  // Red on one only, and only while the machine is struggling: if they are all red they stop
  // saying anything, and it is not true that they all need closing.
  const hot = machine?.pressure !== 'ok' && story.id === heaviest
  return `<span class="load${hot ? ' hot' : ''}" title="${esc(bits.join(' · '))}">${weight(l.rss)}</span>`
}

/** Just enough to compare one round with the next: if it changes, it redraws. */
const gitSig = (g) => (g ? `${g.dirty}/${g.unpushed}/${g.own ? 1 : 0}/${g.mine ?? ''}` : '')

/**
 * How long this story has been where it is. Until it has ever changed status there is nothing in
 * `session_event` and `status_since` is empty: then it counts from when it came into existence,
 * otherwise a story just created would end up at the bottom of its group.
 */
const freshness = (c) => c.status_since ?? c.created_at ?? 0

/**
 * The order of attention: most urgent status first, and among equal statuses whichever entered
 * it last. It holds between the stories inside a column and — applied to the leading story —
 * between the columns on the board.
 */
const byAttention = (a, b) =>
  ORDER.indexOf(a.status) - ORDER.indexOf(b.status) || freshness(b) - freshness(a)

function render(data) {
  const board = $('#board')
  drawn = data.stories ?? []
  arrows = backlogOn ? edgesFrom(drawn) : []

  // The list is a page that scrolls; the board is a surface that moves under a fixed window. The
  // class is what takes the one out of the other — see list.css — and it goes on before anything is
  // drawn, so nothing is ever measured in the wrong world.
  const asList = byList()
  // Emptying the board is how the kanban is redrawn, and in list mode it is exactly what must not
  // happen: the list keeps its two halves between redraws (see `drawList`), and an element taken
  // out of the document comes back scrolled to the top — which on a poll that runs once a second
  // is the panel losing the reader's place while they are reading it.
  if (!asList) board.textContent = ''
  board.classList.toggle('list', asList)
  $('#viewport').classList.toggle('list', asList)
  if (!asList) {
    board.classList.remove('open')
    leaveList()
  }

  // Inside an epic, the board is that epic. Everything below works on `pool` rather than on
  // `data.stories`, so the epic is a lens over the same board and not a second one: the filters
  // still filter, the columns still fold, the notes are the same notes.
  const inEpic = currentEpic(data)
  drawLane(inEpic)
  renderRepoFilter(data, inEpic)
  // The three things that decide what is in scope, applied once and before the fork: the epic lane,
  // the repository, and the status pills. Both views work on what comes out, which is what makes
  // switching between them a change of shape and never a change of what you are looking at.
  const only = inEpic ? '' : repoFilter
  const pool = data.stories.filter(
    (c) =>
      (!inEpic || (c.epic_key === inEpic.key && c.project_path === inEpic.project_path)) &&
      (!only || c.project_path === only)
  )
  const visible = pool.filter((c) => !hidden.has(c.status))

  if (asList) {
    // The epics go through the same two narrowings the stories did. They are not filtered by status
    // — an epic has none — but one belonging to a repository you have filtered away has no business
    // heading a group of nothing.
    const epics = (data.epics ?? []).filter(
      (e) =>
        (!inEpic || (e.key === inEpic.key && e.project_path === inEpic.project_path)) &&
        (!only || e.project_path === only)
    )
    drawList(board, { stories: visible, all: data.stories, epics }, LIST)
    // No message in the middle here: the list says for itself when there is nothing in it, and it
    // says it where the rows would have been rather than across the whole window.
    showEmpty(false, inEpic)
    return
  }

  const columns = (inEpic ? data.columns.filter((c) => c.path === inEpic.project_path) : data.columns)
    .map((col) => ({
      col,
      stories: visible.filter((c) => c.project_path === col.path).sort(byAttention),
    }))
    .filter(({ stories }) => stories.length)

  // In driving mode the columns queue up by attention too: a column is worth as much as its
  // leading story, and since the stories are sorted already, that first one is necessarily the most
  // urgent it has. One red is enough to bring it left; when that red moves into working, the
  // column slides right by itself. On a tie the alphabetical order from the server stands,
  // because `sort` is stable.
  //
  // But ONLY there. In driving mode you see two or three columns at a time, and bringing the most
  // urgent one to the left is the only way to see it without going to look for it. Full screen
  // they are all in front of you already: there is nothing to bring to anybody, and a board that
  // reshuffles itself while you work only loses your place. With the switch off the columns stand
  // still in alphabetical order — the server's, which is not touched here.
  if (data.mode === 'driving') columns.sort((a, b) => byAttention(a.stories[0], b.stories[0]))

  // Which of them are still warm. Everything else folds away into `Old` — see recency.js for the
  // four rules and for why the day is counted back from your last piece of work rather than from
  // the clock.
  //
  // Inside an epic none of that applies: you went in to look at one thing, and a lane that put
  // half of itself away would be answering a question you did not ask. Nothing is folded, and
  // nothing is remembered either — what you do in a lane must not decide what the board looks
  // like when you come back out of it.
  //
  // The repository filter is the same answer twice over. You asked for one repository; folding it
  // away for having been quiet would leave a board with nothing on it and the reason hidden inside
  // a dropdown, and the way back would be through the `Old` column that is not drawn either.
  const { open, alive } = inEpic || only
    ? { open: columns.map(({ col }) => col.path), alive: new Set() }
    : split({
        paths: columns.map((c) => c.col.path),
        stories: pool,
        folded,
        held,
      })
  // A column open now is open for the rest of the visit, and a column that is open is not one
  // you have put away: a session woke up in there, or you went and fetched it back yourself.
  let forget = false
  if (!inEpic && !only)
    for (const p of open) {
      held.add(p)
      if (folded.delete(p)) forget = true
    }
  if (forget) saveFolded()

  const openSet = new Set(open)
  for (const { col, stories } of columns.filter(({ col }) => openSet.has(col.path))) {
    const wrap = document.createElement('section')
    wrap.className = 'column'
    // The "+" next to the name: a new story on THIS repository, without picking it.
    const add = `New story in ${esc(col.name)}`
    // And next to it, the one that puts the column away without waiting for it to go quiet on
    // its own. It sits there in plain sight next to the `+`, because a button you have to go
    // hunting for with the pointer is a button nobody knows exists.
    //
    // It always answers, whatever is going on in the column. A column with a session running in it
    // used to refuse, and that left you stuck looking at a repository you were done with because one
    // terminal in it was asking something. Put away, it waits in `Old` drawn in red — see
    // `oldColumn` — so the session is out of the way without being forgotten. The title says so.
    //
    // In a lane there is no fold at all. There is one column and it is the epic: putting it away
    // would leave an empty board with a strip at the top saying which epic it is empty of.
    const live = alive.has(col.path)
    const away = live
      ? `Put ${col.name} away — a session is running in it: it waits in Old, in red`
      : `Put ${col.name} away`
    const fold = inEpic
      ? ''
      : `<button class="fold" title="${esc(away)}" aria-label="${esc(away)}">${ICON.fold}</button>`
    // Two groups and a name between them: what you press on the left, what tells you how things
    // stand on the right. The count of post-its that used to sit after the name is gone — it
    // took up the room the name now uses, and it never answered a question anybody had.
    //
    // With the server up, the name is the door to it. It is the right thing to click for the
    // same reason the git mark is the right thing to click to reach the files: the obvious
    // gesture on the obvious word, leaving the globe free to mean only on and off.
    const url = col.server?.state === 'up' ? col.server.url : null
    const name = url
      ? `<a class="name" href="${esc(url)}" target="_blank" title="${esc(url)}">${esc(col.name)}</a>`
      : `<span class="name">${esc(col.name)}</span>`
    // Between them, the knife: the terminals of this repository sitting still, closed in one go.
    // Not in a lane, for the same reason as the fold. Its number and title are written by
    // `paintKnives`, which runs again on its own whenever ⌘ goes down or up.
    const knife = inEpic ? '' : `<button class="knife" data-p="${esc(col.path)}">${ICON.knife}<b></b></button>`
    wrap.innerHTML = `<h2><button class="add" title="${add}" aria-label="${add}">${
      ICON.plus
    }</button>${knife}${fold}${name}${gitChip(col.git, col.path)}${serverChip(col.server, col.path)}</h2>`
    // The path on the header is for an arrow let go over the `+` or the name: arrowboard.js reads
    // it to know which repository the new story it asks for goes into.
    wrap.querySelector('h2').dataset.p = col.path
    wrap.querySelector('.add').onclick = () => openEditor(null, col.path)
    const folder = wrap.querySelector('.fold')
    if (folder) folder.onclick = () => putAway(col.path)
    const cut = wrap.querySelector('.knife')
    if (cut) cut.onclick = (e) => closeColumnTerminals(col, e.metaKey)
    const globe = wrap.querySelector('.globe')
    if (globe) wireGlobe(globe, col.path, col.server)
    for (const c of stories) wrap.append(postit(c, data.now))
    wrap.addEventListener('pointerleave', (e) => {
      // Out onto one of the arrows, or the two words on one: the note stays open, so the arrow
      // stays where the pointer is going. It closes once the pointer goes anywhere else.
      if (e.relatedTarget?.closest?.(ON_ARROW)) heldOpen = true
      else closeColumn(wrap)
    })
    board.append(wrap)
  }
  paintKnives()

  // The two columns on the right are about the repositories that are NOT in front of you, which is
  // a question a lane has already answered — there is one repository in here, and it is this one —
  // and which the repository filter answers the same way.
  if (!inEpic && !only) {
    board.append(oldColumn(columns.filter(({ col }) => !openSet.has(col.path)), alive))
    board.append(repoColumn(data.projects ?? [], new Set(columns.map((c) => c.col.path))))
  }
  showEmpty(columns.length === 0, inEpic, only)
  refit() // the board changed size: the view comes back inside its limits
  // Last, because an arrow is drawn between where two notes ended up.
  if (!asList) drawArrows(backlogOn ? drawn : [])
}

/**
 * The line in the middle of an empty board, and what it should say.
 *
 * "Add your first story" is right on a board with nothing on it and wrong everywhere else: inside
 * an epic it is not the dashboard that is empty, and behind a repository filter it is not the
 * dashboard that is being looked at. A message that answers the wrong question sends you looking
 * for a fault that is not there.
 */
function showEmpty(empty, inEpic, only = '') {
  const el = $('#empty')
  el.style.display = empty ? 'grid' : 'none'
  if (!empty) return
  if (inEpic) el.textContent = `Nothing in ${inEpic.key} yet — or the filters have put it all away.`
  else if (only) el.textContent = `Nothing in ${nameOf(only)} — or the filters have put it all away.`
  else el.textContent = 'The dashboard is empty. Add your first story.'
}

// ── The epic you are standing in ───────────────────────────────────

/**
 * The strip under the top bar: which epic, how far it has got, and the way out.
 *
 * The progress is the server's arithmetic and not this page's — done over total, no weighting,
 * counted over the stories of the epic and not over the notes that happen to be on screen. Half
 * of them can be hidden by a filter; that does not make the epic half finished.
 */
function drawLane(epic) {
  const bar = $('#epic-lane')
  bar.hidden = !epic
  if (!epic) return
  const { done, total } = epic.progress
  bar.style.setProperty('--h', epicHue(epic.key))
  $('#epic-key').textContent = epic.key
  $('#epic-name').textContent = epic.title
  $('#epic-repo').textContent = epic.project_name
  $('#epic-fill').style.width = `${total ? Math.round((done / total) * 100) : 0}%`
  $('#epic-count').textContent = `${done} of ${total} done`
}

/** Everything the repository menu can offer, newest board first. `''` is all of them. */
let repoOptions = [['', 'All repositories']]

/**
 * Which repository both views are showing, when they are showing one.
 *
 * Only the list is kept here; drawing it is `paintRepoList`, which happens when the menu is opened
 * and not on every redraw of the board. The board is asked for once a second, and rebuilding rows
 * under an open menu is how a menu closes itself out from under the pointer.
 */
function renderRepoFilter(data, inEpic) {
  // Whether it is on the bar at all belongs to `renderColumnsSwitch`, which is the only place that
  // knows all the answers. Here there is only what is in it.
  if (inEpic) return
  // A repository that has no stories left has no column and cannot be filtered to: keeping it
  // would leave the board empty with the reason hidden inside a menu nobody has opened.
  if (repoFilter && !data.columns.some((c) => c.path === repoFilter)) chooseRepo('')
  repoOptions = [['', 'All repositories'], ...data.columns.map((c) => [c.path, c.name])]
  $('#repo-filter-btn').textContent = repoOptions.find(([v]) => v === repoFilter)?.[1] ?? 'All repositories'
}

/** The rows of the repository menu, narrowed by what has been typed into it. */
function paintRepoList(query = '') {
  const rows = fuzzy(repoOptions, query, ([, label]) => label)
  $('#repo-filter-rows').innerHTML = rows.length
    ? rows
        .map(([v, label]) => `<div role="option" data-repo="${esc(v)}" class="${v === repoFilter ? 'on' : ''}"
             aria-selected="${v === repoFilter}">${esc(label)}</div>`)
        .join('')
    : '<div style="color:var(--muted)">no repository with that name</div>'
}

/** Open or shut, in one place: the arrow on the button and the list itself always agree. */
function showRepoList(open) {
  $('#repo-filter-list').hidden = !open
  $('#repo-filter-btn').setAttribute('aria-expanded', String(open))
  if (!open) return
  $('#repo-filter-q').value = ''
  paintRepoList('')
  $('#repo-filter-q').focus()
}

function chooseRepo(path) {
  repoFilter = path
  if (path) localStorage.setItem('k0-repo-filter', path)
  else localStorage.removeItem('k0-repo-filter')
}

/**
 * The switch itself: which of the two is lit, and whether it is on the bar at all — and with it the
 * repository filter, which is on the bar exactly when the switch is.
 *
 * Both are hidden from here and not from the redraw because the redraw does not always happen:
 * switching the backlog off changes nothing the board compares, so the dropdown would have stayed
 * on the bar, still filtering, over a board that has no filter left to apply. Inside a lane there
 * is one repository and it was settled by going in, so there is nothing to choose there either.
 */
function renderColumnsSwitch() {
  $('#columns').hidden = !backlogOn
  const hide = !backlogOn || !!laneEpic
  // Shut before it goes: a menu left open under a hidden element comes back open the next time
  // the element does, over a board nobody asked it to cover.
  if (hide && !$('#repo-filter-list').hidden) showRepoList(false)
  $('#repo-filter').hidden = hide
  // And what the `+` promises. With a backlog behind the board it opens a menu with two things on
  // it, and a button whose label says one of them is a button that lied about the other.
  const plus = backlogOn ? 'New story or epic' : 'New story'
  $('#new-story').title = plus
  $('#new-story').setAttribute('aria-label', plus)
  for (const b of document.querySelectorAll('#columns button')) {
    b.setAttribute('aria-checked', b.dataset.columns === columnsMean ? 'true' : 'false')
  }
}

/** Put a column away by hand, and let go of the place it was holding for this visit. */
function putAway(path) {
  folded.add(path)
  held.delete(path)
  saveFolded()
  lastSignature = ''
  refresh()
}

// ── The knife ───────────────────────────────────────────────────────────────
// A plain click closes the yellow terminals of a column, ⌘-click every one that is not working.
// Holding ⌘ is enough for every knife on the board to show the second number, so you can see what
// the bigger click would take before you make it. Tracked here and not read off the click, because
// the number has to change while the key is down and nothing has been pressed yet.
let metaHeld = false
function setMeta(on) {
  if (on === metaHeld) return
  metaHeld = on
  paintKnives()
}
addEventListener('keydown', (e) => setMeta(e.metaKey))
addEventListener('keyup', (e) => setMeta(e.metaKey))
// ⌘-Tab away from the page sends the keydown here and the keyup to somebody else.
addEventListener('blur', () => setMeta(false))
// A pointer that moves carries the truth about ⌘ too, which repairs anything the two above missed.
addEventListener('pointermove', (e) => setMeta(e.metaKey), { passive: true })

/** Writes the number on every knife, and the sentence that says what a click would do. */
function paintKnives() {
  for (const b of document.querySelectorAll('.column > h2 .knife')) {
    const name = b.closest('.column')?.querySelector('.name')?.textContent ?? 'this repository'
    const n = closable(drawn, b.dataset.p, { all: metaHeld }).length
    b.querySelector('b').textContent = n ? String(n) : ''
    b.disabled = !n
    b.classList.toggle('all', metaHeld)
    const what = metaHeld ? 'every terminal not working' : 'the terminals at your turn'
    const title = n
      ? `Close ${what} in ${name}: ${n}` + (metaHeld ? '' : ' — hold ⌘ to include questions and plans waiting')
      : `Nothing to close in ${name}` + (metaHeld ? '' : ' at your turn — hold ⌘ to count the rest')
    b.title = title
    b.setAttribute('aria-label', title)
  }
}

/** The click: asks with the number and the stories, then closes them and says how it went. */
async function closeColumnTerminals(col, all) {
  const list = closable(drawn, col.path, { all })
  if (!list.length) return
  const n = list.length
  const terminals = `${n} terminal${n === 1 ? '' : 's'}`
  const ok = await ask(`Close ${terminals} in ${col.name}?`, {
    yes: `Close ${n}`,
    detail: all
      ? 'Everything that is not working, questions and plans waiting included. The stories stay where they are and Resume picks each one up.'
      : 'The ones at your turn. The stories stay where they are and Resume picks each one up.',
    items: list,
  })
  if (!ok) return
  try {
    const r = await api('/api/projects/close-terminals', {
      method: 'POST',
      body: JSON.stringify({ project_path: col.path, all }),
    })
    const done = r.closed?.length ?? 0
    const left = (r.skipped ?? []).map((s) => `${s.key} (${s.why})`).join(', ')
    toast(`${done} terminal${done === 1 ? '' : 's'} closed in ${col.name}` + (left ? ` — left open: ${left}` : ''), left ? 8000 : 4000)
  } catch (e) {
    toast(`Couldn't do it: ${e.message}`, 8000)
  }
  lastSignature = ''
  refresh()
}

/** Fetch one back: it stays for the rest of the visit, and folds again on the next load. */
function bringBack(path) {
  held.add(path)
  folded.delete(path)
  saveFolded()
  lastSignature = ''
  refresh()
}

/**
 * The second-to-last column: the repositories that DO have work on the board, just not lately —
 * nothing touched in the day before your most recent piece of work — and the ones you put away by
 * hand, which may have a session still running: those are drawn in red.
 * They are the reason the board was three screens wide: a dozen of them, standing at full width
 * between the three you are actually on.
 *
 * They are folded, not thrown away. Click the row and the column comes back at full width for the
 * rest of the visit.
 *
 * It sits next to `Others` and is built the same way, down to the row: a `+`, a name, a git mark
 * and nothing else. How many stories are parked in there and how long it has been quiet were both
 * in here once, and both had to go — three numbers on a row you are meant to read at a glance is
 * two too many, and the answer to either is one click away in the column itself.
 */
function oldColumn(columns, alive = new Set()) {
  if (!columns.length) return document.createDocumentFragment()

  const wrap = document.createElement('section')
  wrap.className = 'column repos old'
  // Alphabetical, for the same reason `Others` is: these are rows you scan with your eye looking
  // for a name. In driving mode the columns above have queued up by urgency, and letting that
  // order through to here would be a list that reshuffles itself with nothing urgent in it.
  wrap.innerHTML =
    '<h2>Old<small>' +
    columns.length +
    '</small></h2>' +
    [...columns]
      .sort((a, b) => a.col.name.localeCompare(b.col.name, undefined, { sensitivity: 'base' }))
      .map(({ col }) => {
        const add = `New story in ${esc(col.name)}`
        // A column put away by hand with a session still going on in it: red, so it is out of the
        // way but not out of mind, and the title says why.
        const live = alive.has(col.path)
        const back = live
          ? `A session is running in ${col.name} — bring it back onto the board`
          : `Bring ${col.name} back onto the board`
        return `<div class="repo${live ? ' alive' : ''}" data-p="${esc(col.path)}">
          <button class="add" title="${add}" aria-label="${add}">${ICON.plus}</button>
          <button class="name" title="${esc(back)}">${esc(col.name)}</button>${gitChip(col.git, col.path)}
        </div>`
      })
      .join('')
  // The whole row brings the column back, not only the name: at this size, asking for the four
  // words exactly is asking for a second click. The `+` and the git lens are the two things in
  // there that mean something else, and they keep meaning it.
  wrap.onclick = (e) => {
    const path = e.target.closest('.repo')?.dataset.p
    if (!path || e.target.closest('.git')) return
    if (e.target.closest('.add')) openEditor(null, path)
    else bringBack(path)
  }
  return wrap
}

/**
 * The last column: the OTHER repositories, the ones with no column because they have not one
 * story between them. Repeating the ones already on the left would be saying the same thing
 * twice. Headings only, in the order you last used them. It is there for two things: getting
 * into the files of a directory you are not working on, and giving birth to the first story
 * there without having to find it in a list.
 */
function repoColumn(projects, shown) {
  // In alphabetical order, not by recency: these are thirty rows you scan with your eye looking
  // for a name, and in a list that reorders itself you find nothing. Recency belongs in the
  // repository picker, where you type; not here.
  const others = projects
    .filter((p) => !shown.has(p.path))
    .sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }))
  if (!others.length) return document.createDocumentFragment()

  const wrap = document.createElement('section')
  wrap.className = 'column repos'
  wrap.innerHTML =
    '<h2>Others<small>' +
    others.length +
    '</small></h2>' +
    others
      .map((p) => {
        const add = `New story in ${esc(p.name)}`
        return `<div class="repo" data-p="${esc(p.path)}">
          <button class="add" title="${add}" aria-label="${add}">${ICON.plus}</button>
          <span class="name">${esc(p.name)}</span>${gitChip(p.git, p.path)}
        </div>`
      })
      .join('')
  wrap.onclick = (e) => {
    const b = e.target.closest('.add')
    if (b) openEditor(null, b.closest('.repo').dataset.p)
  }
  return wrap
}

// ── The load gauge ─────────────────────────────────────────────────
/**
 * It lives outside `render`: it updates every round even when the board does not change, which
 * is nearly always. The colour is the kernel's judgement, not a threshold invented here: green
 * while it says all is well, amber at the first warning, red when it is critical.
 */
function renderMachine(m, stories, idleHours = 0) {
  const el = $('#gauge')
  if (!m?.mem) return el.setAttribute('hidden', '') // the first sample is not in yet
  el.removeAttribute('hidden')
  el.className = `gauge ${m.pressure}`

  const ram = Math.round((m.mem.used / m.mem.total) * 100)
  const cpu = m.cpu === null ? '—' : `${Math.round(m.cpu * 100)}%`
  // Whether anybody is looking after the memory for you, and after how long. It belongs on this
  // chip and nowhere else: this is where the memory is already being talked about, and a thing
  // that quietly closes your windows should not be something you have to know about beforehand.
  // Its presence is the whole message — switched off, there is nothing here rather than a nought.
  const closes = idleHours > 0 ? `<span class="idle">closes at ${idleHours}h</span>` : ''
  // RAM over CPU rather than side by side, and the closing time under them rather than beside them.
  // The four mode buttons went two by two to get the bar back onto one row, and this is the other
  // half of the same move: the chip gives back the width it was taking by going up instead of
  // along, and "· closes at 12h" written across was a hundred pixels of it on its own. The dot
  // stays beside the stack, centred on it.
  el.innerHTML = `<i></i><span class="nums"><span>RAM ${ram}%</span><span>CPU ${cpu}</span>${closes}</span>`

  const top = stories.find((c) => c.id === heaviest)
  const lines = [
    `${gb(m.mem.used)} of ${gb(m.mem.total)} in use · ${gb(m.swap.used)} on swap`,
    `${m.alive} session${m.alive === 1 ? '' : 's'} running${m.outside ? `, ${m.outside} not on the dashboard` : ''}`,
  ]
  if (top?.load) lines.push(`heaviest: ${top.title} — ${weight(top.load.rss)}`)
  // What is heavy and is not k0: without it, the board would take blame that belongs to Chrome.
  if (m.others?.length) lines.push(`outside k0: ${m.others.map((o) => `${o.name} ${gb(o.rss)}`).join(' · ')}`)
  // And k0 itself, which this chip measured everybody but. The three numbers after the weight are
  // the ones that were wrong for a long time without anybody being able to see them.
  if (k0?.rss) {
    const cpu = k0.cpu === null || k0.cpu === undefined ? '—' : `${Math.round(k0.cpu * 100)}%`
    lines.push(
      `k0 itself: ${weight(k0.rss)} · CPU ${cpu} · git ${k0.git}/min · ` +
        `${k0.sql.kept} queries kept · looking every ${Math.round(k0.pace / 1000)}s`
    )
  }
  // The chip has room for three words; the sentence that explains them goes here, and it is also
  // the only place that can say the closing is switched off — the chip says that by staying quiet.
  lines.push(
    idleHours > 0
      ? `a terminal nobody touches for ${idleHours}h is closed and its memory given back — the story stays, Resume picks it up`
      : 'closing forgotten terminals is switched off'
  )
  lines.push(showLoad ? 'click to hide the weight on each story' : 'click to show the weight on each story')
  el.title = lines.join('\n')
}

function renderFilters() {
  $('#filters').innerHTML = ORDER.map(
    (s) =>
      `<button data-s="${s}" aria-pressed="${!hidden.has(s)}"><i style="background:var(--${s})"></i>${LABEL[s]}</button>`
  ).join('')
}

// ── Actions ───────────────────────────────────────────────────────
function toast(msg, ms = 4000) {
  const t = $('#toast')
  t.textContent = msg
  t.classList.add('show')
  clearTimeout(toast.timer)
  toast.timer = setTimeout(() => t.classList.remove('show'), ms)
}

/**
 * What a launched terminal is told to say, whichever door it came through. There are three of them
 * now — the story's own prompt, a command the interface suggested, and an epic that has no story to
 * belong to — and one sentence about how it went, so they cannot report the same thing three ways.
 */
function launched(r) {
  // Switched off, every door into the backlog answers with the same sentence and an HTTP 200 — a
  // skill has to be able to tell "there is nothing here" from "you turned this off", and neither
  // of those is an error. `api()` only throws on an error status, so a refusal arrives here looking
  // like a launch with no window in it, and without this the user would be told the opposite of
  // what happened about a session that was never opened.
  if (r.enabled === false) return toast(r.why || 'The k0 backlog is switched off.', 8000)
  // Resumed from Done with its terminal still open: nothing was launched, the story came back and
  // the window it had was brought up front — or could not be, which is worth a sentence.
  if (r.reopened && 'focused' in r) {
    if (r.focused) return toast(`${r.name} was still open: it is back on the board`)
    const why = 'its window could not be brought up front'
    return toast(`${r.name} is back on the board and still running, but ${why}`, 8000)
  }
  if (!r.up) return toast(`${r.name} was launched, but I didn't see it come up within 30s`)
  // Resume found nothing to resume — the last session never sent a word, so Claude Code never saved
  // it — and a new one was opened instead. Said first, because the line below would read as if the
  // old conversation had come back.
  if (r.restarted) {
    const how = r.autoSent ? 'the prompt has gone in' : r.pasted ? 'the prompt is waiting: hit enter' : 'type your prompt'
    return toast(`${r.name}: the last session was never saved, so a new one is open — ${how}`, 8000)
  }
  // `autoSent` before `pasted`, and they are not exclusive: a prompt sent with the session goes on
  // the command line, which counts as pasted too. Asking somebody to hit enter on a session that
  // is already answering is telling them the opposite of what happened.
  if (r.autoSent && r.pasted) return toast(`${r.name} is running and the prompt has gone in`)
  if (r.autoSent) {
    const why = `without the Accessibility permission I can't leave the prompt waiting`
    return toast(`${r.name} started on its own (${why})`, 8000)
  }
  if (r.pasted) return toast(`${r.name} is ready, the prompt is in the terminal: hit enter`)
  toast(`${r.name} is running, but I couldn't write the prompt`, 8000)
}

async function start(id, mode) {
  toast(mode === 'resume' ? 'Resuming the session…' : 'Opening the terminal…', 30000)
  try {
    launched(await api(`/api/story/${id}/${mode}`, { method: 'POST' }))
  } catch (e) {
    toast(`Couldn't do it: ${e.message}`, 8000)
  }
  refresh()
}

/**
 * The suggestion, pressed: a session that opens saying `/k0-plan K42` instead of what the note
 * says. The command is the server's own word — it came down on the story and goes back up
 * unchanged — and the server holds it against a closed list before it goes anywhere near a command
 * line, so a refusal here is a sentence and not a silence.
 */
async function startCommand(story, command) {
  toast(`Opening the terminal on /${command} ${story.key ?? ''}`.trim() + '…', 30000)
  try {
    launched(await api(`/api/backlog/story/${story.id}/start`, {
      method: 'POST',
      body: JSON.stringify({ command }),
    }))
  } catch (e) {
    toast(`Couldn't do it: ${e.message}`, 8000)
  }
  lastSignature = ''
  refresh()
}

/**
 * An epic, which is not a row anywhere yet and is not meant to be: a session in that repository
 * running `/k0-epic`, and the discussion writes the epic down itself once it knows what it is.
 * That is why this takes a repository and nothing else — there is nothing to type in.
 */
async function startEpic(path) {
  toast('Opening the terminal…', 30000)
  try {
    launched(await api('/api/backlog/epic/start', { method: 'POST', body: JSON.stringify({ project_path: path }) }))
  } catch (e) {
    toast(`Couldn't do it: ${e.message}`, 8000)
  }
  lastSignature = ''
  refresh()
}

/**
 * The other way an epic can open a terminal: one that exists, and a command told to run on the
 * whole of it — `/k0-ultracode K7`. It is `startCommand` for something that is not a story, which
 * is why it cannot be that function: the address is the epic's, and there is no session row at the
 * end of it to come back with.
 */
async function startEpicCommand(epic, command) {
  toast(`Opening the terminal on /${command} ${epic.key ?? ''}`.trim() + '…', 30000)
  try {
    launched(await api(`/api/backlog/epic/${epic.id}/start`, { method: 'POST', body: JSON.stringify({ command }) }))
  } catch (e) {
    toast(`Couldn't do it: ${e.message}`, 8000)
  }
  lastSignature = ''
  refresh()
}

async function focusTerminal(id) {
  // The answer says `ok: false` when the window could not be brought up, and the request itself
  // can fail — a story deleted in another tab, the server restarting. Both are the same news to
  // whoever double-clicked, and neither may be a double click that did nothing.
  //
  // `resumable` is the difference between news and a dead end: the window is gone but there is a
  // conversation behind it, and the one thing worth doing about that is offered rather than
  // described. Answered with a question and not by resuming on its own — a double click asked for
  // the window that was there, not for a new one.
  try {
    const r = await api(`/api/story/${id}/focus`, { method: 'POST' })
    if (r.ok) return
    const said = r.error || 'That terminal could not be brought up front'
    if (!r.resumable) return toast(said)
    if (await ask(`${said} Open it again?`, { yes: 'Resume', destructive: false })) start(id, 'resume')
  } catch (e) {
    toast(`Couldn't do it: ${e.message}`)
  }
}

/**
 * Starting a story, with the one thing the backlog has to say about it: this waits on something
 * that is not finished.
 *
 * It asks and then it goes ahead — it never refuses. A dependency is a note you left yourself, not
 * a lock, and a backlog that will not let you work on what you want is a backlog you stop using.
 * Asked once, per click: there is nothing remembered here, because the answer belongs to this
 * moment and the dependency may well be closed by the next one.
 */
async function mayStart(story) {
  const open = waitingOn(story)
  if (!open.length) return true
  const list = open.map((d) => `${d.key} ${d.title}`).join(', ')
  return await ask(`“${story.title}” waits on ${list}, which ${open.length === 1 ? 'is' : 'are'} not done.`, {
    yes: 'Start anyway',
    destructive: false,
  })
}

async function startStory(story) {
  if (!(await mayStart(story))) return
  start(story.id, 'start')
}

/**
 * Writes the question into the house dialog: the line in bold, the sentence under it, and the
 * stories it is about as `{ key, title }`. What a question leaves out is hidden, so the one before
 * cannot leave its list behind in this one.
 */
function fillQuestion(text, { detail = '', items = [] } = {}) {
  $('#confirm-text').textContent = text
  const d = $('#confirm-detail')
  d.textContent = detail
  d.hidden = !detail
  const list = $('#confirm-list')
  list.innerHTML = items.map((s) => `<li><b>${esc(s.key ?? '')}</b><span>${esc(s.title ?? '')}</span></li>`).join('')
  list.hidden = !items.length
}

/**
 * The house confirmation, not the browser's. It is asked before throwing a story away — the one
 * thing there is no coming back from — and before starting work that waits on something else.
 * "Done" is not asked about: that one is undone with Reopen.
 *
 * The two are not the same question and they must not look the same. Throwing away is red and
 * says `Delete`; going ahead anyway is the ordinary dark button, because it is the answer you are
 * expected to give.
 */
function ask(text, { yes = 'Delete', destructive = true, detail = '', items = [] } = {}) {
  const dlg = $('#confirm')
  return new Promise((resolve) => {
    fillQuestion(text, { detail, items })
    const go = $('#confirm-yes')
    go.textContent = yes
    go.className = destructive ? 'destructive' : 'primary'
    const close = (answer) => {
      dlg.close()
      resolve(answer)
    }
    $('#confirm-yes').onclick = () => close(true)
    $('#confirm-no').onclick = () => close(false)
    dlg.onclose = () => resolve(false) // Esc is a no too; the first answer is the one that counts
    dlg.showModal()
    dlg.focus() // see the dialog in index.html: nothing inside opens wearing a focus ring
  })
}

/**
 * The same dialog with a third way out, for the one question that has three answers: this story
 * alone, or the ones it waits on as well, or nothing after all. It answers `'one'`, `'all'` or null.
 */
function choose(text, { one, all }) {
  const dlg = $('#confirm')
  const alt = $('#confirm-alt')
  return new Promise((resolve) => {
    fillQuestion(text)
    const go = $('#confirm-yes')
    go.textContent = all
    go.className = 'primary'
    alt.textContent = one
    alt.hidden = false
    const close = (answer) => {
      alt.hidden = true
      dlg.close()
      resolve(answer)
    }
    go.onclick = () => close('all')
    alt.onclick = () => close('one')
    $('#confirm-no').onclick = () => close(null)
    dlg.onclose = () => {
      alt.hidden = true
      resolve(null)
    }
    dlg.showModal()
    dlg.focus() // see the dialog in index.html: nothing inside opens wearing a focus ring
  })
}

/** The stories a story waits on, all the way down, that `keep` says there is something to do to. */
function waitedFor(id, keep) {
  const ids = new Set(downstream(id, arrows))
  return drawn.filter((s) => ids.has(s.id) && keep(s))
}

const named = (stories) => stories.map((s) => `${s.key ?? ''} ${s.title}`.trim()).join(', ')

/** What became of the others, in the words of the toast: how many, and which were walked past. */
function groupSaid(verb, answer) {
  const done = answer.done?.length ?? 0
  const skipped = (answer.skipped ?? []).map((s) => `${s.key} (${s.why})`).join(', ')
  return `${verb} this one and ${done} more.${skipped ? ` Left alone: ${skipped}.` : ''}`
}

async function remove(story) {
  if (!(await ask(`Delete “${story.title}”?`))) return
  // A delete that cannot go through must say so. Without this the confirmation closed, the note
  // stayed exactly where it was, and nothing on the screen had anything to say about it.
  try {
    await api(`/api/story/${story.id}`, { method: 'DELETE' })
  } catch (e) {
    toast(`Couldn't delete it: ${e.message}`, 8000)
  }
  refresh()
}

/**
 * The terminal goes, the story stays. Stopping the session takes a couple of seconds — it is asked
 * to leave and given the time to — so it says what it is doing while it waits.
 */
async function closeSession(id) {
  // Asked only where arrows leave: the story that waits is the one that knows what it waits on.
  const open = waitedFor(id, (s) => s.session_id && s.session_alive && !s.completed_at)
  let all = false
  if (open.length) {
    const answer = await choose(`This one waits on ${named(open)}, still open. Close ${open.length === 1 ? 'it' : 'them'} too?`, {
      one: 'Only this one',
      all: `Close all ${open.length + 1}`,
    })
    if (!answer) return
    all = answer === 'all'
  }
  toast('Closing the terminal…', 10000)
  try {
    const answer = await api(`/api/story/${id}/close`, { method: 'POST', body: JSON.stringify({ downstream: all }) })
    toast(all ? groupSaid('Closed', answer) : 'Closed. Resume picks the conversation up where it was', all ? 8000 : 4000)
  } catch (e) {
    toast(`Couldn't do it: ${e.message}`, 8000)
  }
  refresh()
}

/**
 * Done, and the one answer it can get that is not yes.
 *
 * The server refuses a story whose last counter-check found a decision broken, and it refuses it
 * with the reason written out. Without the catch that refusal was thrown into nothing: no toast,
 * no redraw, a post-it that sat exactly as it was — the most used button in k0 doing nothing at
 * all, on the one no the whole feature exists to say. It is shown for longer than the others
 * because it is a paragraph and not an acknowledgement.
 */
async function setCompleted(id, completed) {
  let all = false
  if (completed) {
    const open = waitedFor(id, (s) => !s.completed_at)
    if (open.length) {
      const answer = await choose(`This one waits on ${named(open)}, not done yet. Mark ${open.length === 1 ? 'it' : 'them'} Done too?`, {
        one: 'Only this one',
        all: `Done, all ${open.length + 1}`,
      })
      if (!answer) return
      all = answer === 'all'
    }
  }
  try {
    const answer = await api(`/api/story/${id}`, { method: 'PATCH', body: JSON.stringify({ completed, downstream: all }) })
    if (all) toast(groupSaid('Done:', answer), 8000)
  } catch (e) {
    toast(refusal(e), 12000)
  }
  refresh()
}

// ── Making something ───────────────────────────────────────────────
/**
 * The little menu under the `+`.
 *
 * It is a menu and not a second dialog because the choice is one word long — and because the two
 * words are the whole difference between them: a story is typed here, an epic is told. It only
 * exists where there is a backlog; without one the `+` goes straight to the story dialog it always
 * went to.
 */
function toggleNewMenu(open = null) {
  const menu = $('#new-menu')
  const show = open === null ? menu.hidden : open
  menu.hidden = !show
  $('#new-story').setAttribute('aria-expanded', show ? 'true' : 'false')
}

/**
 * The epic dialog, which asks for a repository and nothing else.
 *
 * There is no title field and there is not going to be one. An epic is what is left when a
 * discussion has finished arguing about what the work is; typing a name for it first is naming
 * something nobody has decided the shape of yet, and that name is then what every story under it
 * inherits. So this opens a terminal and `/k0-epic` does the asking.
 */
function openEpicDialog() {
  const sel = $('#e-project')
  // In the order they were last used, which for this one dialog is the right order: you are about
  // to spend an hour talking about a repository, and it is almost always the one you were just in.
  sel.innerHTML = projects
    .map((p) => `<option value="${esc(p.path)}">${esc(p.name)}</option>`)
    .join('')
  const here = laneEpic?.path || repoFilter || projects[0]?.path
  if (here) sel.value = here
  $('#epic-new').showModal()
}

/**
 * `presetPath` is the repository of the column you pressed "+" on: it arrives already chosen and
 * the cursor jumps straight to the title, which is the only thing missing.
 */
function openEditor(story, presetPath = null, arrowFrom = null) {
  editing = story?.id ?? null
  editingStory = story ?? null
  pendingArrow = story ? null : arrowFrom
  // A repository typed by hand does not count: only a real path counts, taken from the list or
  // handed over by the column.
  chosenProject = story?.project_path ?? presetPath ?? null
  // The only sign that an arrow is waiting for this story: without it, the dialog would look exactly
  // like the `+` and the arrow would appear afterwards out of nowhere.
  const waiter = pendingArrow == null ? null : drawn.find((s) => s.id === pendingArrow)
  $('#editor-title').textContent = story
    ? 'Story'
    : pendingArrow == null
      ? 'New story'
      : `New story — ${waiter?.key ?? 'the note'} will wait on it`
  $('#f-project').value = chosenProject ? nameOf(chosenProject) : ''
  // Session already started: the repository cannot be moved out from under Claude's feet.
  $('#f-project').disabled = !!story?.session_id
  $('#f-project').classList.remove('bad')
  $('#f-title').value = story?.title ?? ''
  // Notes and the flag are things you have an opinion about once the story exists and you have
  // been back to it. Asked at the moment of writing it down they are two fields between you and
  // the only two things there are to do with a new story.
  $('#f-notes-row').hidden = !story
  $('#f-notes').value = story?.description ?? ''
  // The one the backlog adds. It is not on the dialog at all with the feature off: an empty field
  // for something that does not exist is a question nobody can answer. The flag is not here at
  // all — it is put on and taken off from the note, which is where you are when you decide.
  $('#f-epic-row').hidden = !backlogOn
  $('#f-epic').value = story?.epic_title ?? ''
  fillEpics()
  $('#f-delete').style.display = story ? '' : 'none'
  // Saving without starting anything is what editing a story is for. A NEW story on a board with
  // a backlog does not have it: there are two roads out of this dialog and both of them open a
  // terminal — the long way round through a discussion, or straight in. A board with the backlog
  // switched off keeps it, because that board is the board it always was.
  $('#f-save').style.display = story || !backlogOn ? '' : 'none'
  // The long way in, and only where there is a backlog to discuss anything into.
  $('#f-discuss').style.display = !story && backlogOn ? '' : 'none'
  // A live session is not restarted: there is only saving to do there.
  $('#f-start').style.display = story?.session_alive ? 'none' : ''
  $('#f-start').textContent = story?.session_id ? 'Resume' : 'Quick Start'
  $('#f-project-list').hidden = true
  $('#editor').showModal()
  ;(chosenProject ? $('#f-title') : $('#f-project')).focus()
  loadProjects() // the repository order changes constantly: re-read on every opening
}

const nameOf = (p) => projects.find((x) => x.path === p)?.name ?? p

/** The epics of the repository the dialog is on. An epic belongs to one repository and only one. */
const epicsHere = () => allEpics.filter((e) => e.project_path === chosenProject)

/**
 * The names the epic field offers. A datalist and not a `<select>`, because the field has to do two
 * things at once: pick one of the epics this repository already has, or name one that does not
 * exist yet — and a dropdown cannot be typed into.
 *
 * The key is the option's label rather than its value: what you leave in the field is a name, so
 * that a name typed from scratch and a name picked from the list are the same thing to `save`.
 */
function fillEpics() {
  $('#f-epics').innerHTML = epicsHere()
    .map((e) => `<option value="${esc(e.title)}">${esc(e.key)}</option>`)
    .join('')
}

/**
 * Which epic the dialog is asking for, as a key: one that already exists, one made on the spot, or
 * `null` for none.
 *
 * Made on the spot is the whole point of the field. An epic wanted while writing a story is an epic
 * wanted now, and sending somebody to another screen to make one first is how a story ends up
 * outside the epic it belongs to for ever.
 */
async function chosenEpic() {
  const name = $('#f-epic').value.trim()
  if (!name) return null
  const q = name.toLowerCase()
  const found = epicsHere().find((e) => e.title.toLowerCase() === q || e.key.toLowerCase() === q)
  if (found) return found.key
  const made = await api('/api/backlog/epic', {
    method: 'POST',
    body: JSON.stringify({ project_path: chosenProject, title: name }),
  })
  return made.key
}

/**
 * The two fields that are the backlog's and not the board's, written after the story itself.
 *
 * They go through `/api/backlog/story/:id`, which is the door that resolves an epic's key and
 * writes the `.k0/` file; the board's own door knows about neither. It is a second request and it
 * is worth it: it means the story is saved whatever happens here, and if the epic cannot be made —
 * a repository gone read-only, a name that collides — what is said is that the epic did not happen,
 * not that the story did not.
 */
async function stampBacklog(id, story) {
  if (!backlogOn) return
  const before = story?.epic_title ?? ''
  const typed = $('#f-epic').value.trim()
  if (typed === before) return
  try {
    const change = { epic_key: await chosenEpic() }
    await api(`/api/backlog/story/${id}`, { method: 'PATCH', body: JSON.stringify(change) })
  } catch (e) {
    toast(`The story is saved, but: ${e.message}`, 8000)
  }
}

/**
 * On and off, from the note itself.
 *
 * Through the backlog's own door and not the board's: it is the one that writes the `.k0/` file,
 * so a flag put on here is on the disk copy too and survives a lost database like everything else
 * about the story.
 */
async function setFlag(story) {
  try {
    await api(`/api/backlog/story/${story.id}`, {
      method: 'PATCH',
      body: JSON.stringify({ starred: !story.starred }),
    })
  } catch (e) {
    toast(`Couldn't do it: ${e.message}`, 8000)
  }
  lastSignature = ''
  refresh()
}

/** The same gesture for always active, through the board's door: it is there with the backlog off. */
async function setKeepAlive(story) {
  try {
    await api(`/api/story/${story.id}`, {
      method: 'PATCH',
      body: JSON.stringify({ keep_alive: !story.keep_alive }),
    })
  } catch (e) {
    toast(`Couldn't do it: ${e.message}`, 8000)
  }
  lastSignature = ''
  refresh()
}

let hits = [] // the repositories shown in the list right now
let active = 0 // where you are with the arrows: the row Enter picks

function chooseProject(path) {
  chosenProject = path
  $('#f-project').value = nameOf(path)
  $('#f-project').classList.remove('bad')
  $('#f-project-list').hidden = true
  // An epic belongs to one repository: changing the repository changes which ones are on offer.
  fillEpics()
}

/** With a repository already chosen the whole list is shown: that is where you change it. */
const listQuery = () => (chosenProject ? '' : $('#f-project').value)

const matching = (query) => {
  const q = query.trim().toLowerCase()
  return projects.filter((p) => p.name.toLowerCase().includes(q)).slice(0, 40)
}

function renderProjectList(query = '') {
  hits = matching(query)
  // Redrawing must not lose the highlight: it only moves if it has fallen outside.
  active = Math.max(0, Math.min(active, hits.length - 1))
  const list = $('#f-project-list')
  list.innerHTML = hits.length
    ? hits
        .map(
          (p, i) =>
            `<div data-p="${esc(p.path)}" class="${p.path === chosenProject ? 'on' : ''}${
              i === active ? ' active' : ''
            }">${esc(p.name)}${p.last_used ? `<em>${since(p.last_used, Date.now())}</em>` : ''}</div>`
        )
        .join('')
    : '<div style="color:var(--muted)">no repository with that name</div>'
  list.hidden = false
}

/** On opening, the arrows start from the repository already chosen, not from the top. */
function openProjectList() {
  const found = matching(listQuery()).findIndex((p) => p.path === chosenProject)
  active = Math.max(0, found)
  renderProjectList(listQuery())
  $('#f-project-list').children[active]?.scrollIntoView({ block: 'nearest' })
}

/**
 * On leaving the field: either there is a real repository, or there is nothing. If what you
 * typed identifies exactly one, it takes it; otherwise the field empties, instead of sitting
 * there with a name that does not exist.
 */
function resolveProject() {
  const el = $('#f-project')
  if (chosenProject) {
    el.value = nameOf(chosenProject)
    return
  }
  const q = el.value.trim().toLowerCase()
  const exact = q && projects.find((p) => p.name.toLowerCase() === q)
  const found = q ? projects.filter((p) => p.name.toLowerCase().includes(q)) : []
  if (exact) return chooseProject(exact.path)
  if (found.length === 1) return chooseProject(found[0].path)
  el.value = ''
  el.classList.remove('bad')
}

/**
 * The notes, as a list.
 *
 * A dash is put in front of every line that has not got one, on the way to being saved rather than
 * as you type: a box that rewrites the line under the cursor is a box that fights you in the middle
 * of a word. Blank lines go, because a bullet with nothing after it is not a note.
 *
 * It is what makes the box a list and not a paragraph — which is the whole difference between
 * somewhere to jot three things down and somewhere to write an essay nobody will read again.
 */
const bulleted = (text) =>
  String(text ?? '')
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => (/^[-*•]\s*/.test(line) ? line.replace(/^[-*•]\s*/, '- ') : `- ${line}`))
    .join('\n')

/** Returns the saved story, or null if it could not be saved. */
async function save() {
  if (!$('#editor-form').reportValidity()) return null
  const title = titleCase($('#f-title').value).replace(/-+$/, '')
  // The repository only counts if picked from the list: typed by hand it does not exist.
  if (!chosenProject) {
    $('#f-project').classList.add('bad')
    $('#f-project').focus()
    toast('Pick a repository from the list')
    return null
  }
  if (!title) {
    $('#f-title').focus()
    toast('A title is required')
    return null
  }
  // The notes go in only when the dialog was showing them, which is to say only when a story was
  // being edited. Leaving the key out of the payload is what keeps what is already there:
  // `patchStory` writes only the keys it is given, so a new story is written without touching a
  // description an import may later put on it.
  const payload = { title, project_path: chosenProject }
  if (!$('#f-notes-row').hidden) payload.description = bulleted($('#f-notes').value)
  try {
    const saved = editing
      ? await api(`/api/story/${editing}`, { method: 'PATCH', body: JSON.stringify(payload) })
      : await api('/api/story', { method: 'POST', body: JSON.stringify(payload) })
    await stampBacklog(saved.id, editingStory)
    // The arrow that was let go over the repository, drawn now that its end exists. It goes before
    // Quick Start or Discuss open anything, since both wait on this. If it fails the story stays:
    // it was asked for, and an arrow can be drawn by hand afterwards.
    if (!editing && pendingArrow != null) {
      const from = pendingArrow
      pendingArrow = null
      try {
        await api('/api/backlog/dependency', {
          method: 'POST',
          body: JSON.stringify({ story_id: from, depends_on: saved.id }),
        })
      } catch (e) {
        toast(`Couldn't draw the arrow: ${e.message}`, 8000)
      }
    }
    $('#editor').close()
    lastSignature = ''
    refresh()
    return saved
  } catch (e) {
    toast(e.message)
    return null
  }
}

/**
 * What the four buttons say when you hover over them. The name of the mode on its own would
 * not be enough: the part that really matters — the machine stays awake with the lid closed —
 * is exactly the part that can be missing, and a control that promises something it does not
 * do is worse than one that is switched off. The keys are the `reason` the server sends.
 */
const MODE_STATE = {
  sleep: 'Sleep — the machine may fall asleep and stop what it is doing',
  full: 'Holds even with the lid closed',
  battery: 'On, but sleeping is allowed again: the battery is nearly flat',
  'no-permission': 'On, but only with the lid open. Run `k0-board install` to cover the lid too',
  unsupported: 'On, but this system does not let k0 control what the lid does',
}

/** What each one does: the title of the three buttons that are not the lit one. */
const MODE_WHAT = {
  sleep: 'Sleep — let the machine fall asleep as it normally would',
  away: 'Away — you are not here, but the machine keeps working. The screen may sleep',
  nerd: 'Nerd — the machine and the screen both stay on',
  driving: 'Driving — screen always on, and everything in large type',
}

/**
 * The four modes, put on the page. Two separate things: which button is lit — that is what
 * you asked for — and `data-partial`, which is how well it is managing.
 *
 * The large type stays hung on `data-driving` on the `<html>` element, which is where the
 * stylesheet already looks for it: no measurement is touched here, so there are never two
 * versions of one.
 */
function setMode(mode, reason) {
  const html = document.documentElement
  const large = mode === 'driving'
  // Only when it really changes: rewriting it every round would wake the layout for nothing.
  if (large !== (html.dataset.driving === '')) {
    if (large) html.dataset.driving = ''
    else delete html.dataset.driving
  }
  for (const b of document.querySelectorAll('#modes button')) {
    const its = b.dataset.mode === mode
    b.setAttribute('aria-checked', its ? 'true' : 'false')
    if (its && reason && reason !== 'full' && reason !== 'sleep') b.dataset.partial = ''
    else delete b.dataset.partial
    b.title = its ? (MODE_STATE[reason] ?? MODE_WHAT[mode]) : MODE_WHAT[b.dataset.mode]
  }
}

/**
 * The dot beside the name, and the sentence it carries.
 *
 * Two different pieces of news share one mark: k0 moved on under you while you were not looking,
 * and npm has something newer than what is installed here. They are not the same thing and the
 * title says which, because a mark that could mean either is a mark you learn to ignore.
 *
 * It is a link and nothing else. Nothing here opens the page, and there is no number on the dot:
 * there is nothing to count, and a badge would make an upgrade feel like an unread inbox.
 */
function setWhatsNew(u) {
  const mark = $('#whatsnew')
  if (!mark) return
  const jumped = u?.jump ? `k0 went from ${u.jump.from} to ${u.jump.to} — see what changed` : null
  const newer = u?.latest?.newer ? `npm has k0 ${u.latest.version}; this one is ${u.version}` : null
  const why = jumped || newer
  mark.hidden = !why
  if (why) {
    mark.title = why
    mark.setAttribute('aria-label', why)
  }
}

/**
 * What the list view is lent, and the whole of what it is lent.
 *
 * It is handed over rather than imported from the other side, so the list has no way to reach back
 * into the board: everything it can do to a story is on this object, and the day one of these
 * changes there is one place that says so. `redraw` is the pair of lines every write in here ends
 * with — forget what is on screen, and ask again.
 */
const LIST = {
  api,
  toast,
  hue: epicHue,
  flag: ICON.flag,
  next: doNextStep,
  // The one thing the panel can start that a note cannot: a command told to run on a whole epic.
  epicCommand: startEpicCommand,
  redraw: () => {
    lastSignature = ''
    refresh()
  },
}

// ── ⌘K: finding a story ────────────────────────────────────────────
// One box over the board: a number with or without its K, a word of a title or of the notes, or
// the name of a repository. What it searches is the last answer the board had — see finder.js for
// how it ranks — so nothing is asked of the server while you type.
//
// Enter goes to the terminal, because the question you open it with is nearly always "what is that
// one doing". ⌘Enter opens the story to edit it. A finished story is not where you meant to go
// most of the time, so there Enter and the double click open it instead; its button says Resume,
// and pressing it reopens the story — the server does that — and puts it back on the board with
// its terminal. It used to be greyed out, telling you to reopen it from its note: with Done hidden
// there is no note.

let finderRows = []
let finderAt = 0

function openFinder() {
  if (!lastBoard) return
  const d = $('#finder')
  $('#finder-q').value = ''
  paintFinder()
  if (!d.open) d.showModal()
  $('#finder-q').focus()
}

/** Repositories are offered only where choosing one can do something: the repository filter. */
const finderRepos = () => (backlogOn && !laneEpic ? (lastBoard?.columns ?? []) : [])

function marked(text, at) {
  const set = new Set(at)
  let out = ''
  let open = false
  for (let i = 0; i < text.length; i++) {
    const on = set.has(i)
    if (on && !open) out += '<mark>'
    if (!on && open) out += '</mark>'
    open = on
    out += esc(text[i])
  }
  return open ? `${out}</mark>` : out
}

function paintFinder() {
  const q = $('#finder-q').value
  finderRows = rank({ stories: lastBoard?.stories ?? [], columns: finderRepos() }, q)
  finderAt = 0
  const list = $('#finder-rows')
  if (!finderRows.length) {
    list.innerHTML = `<p class="none">${q.trim() ? 'Nothing matches that.' : 'No open stories.'}</p>`
    return
  }
  list.innerHTML = finderRows
    .map((r, i) => {
      if (r.kind === 'repo') {
        return `<div class="row repo" data-i="${i}" role="option">
          <span class="what">repo</span>
          <span class="body"><span class="title">${marked(r.item.name ?? '', r.at)}</span></span>
          <span class="acts"><button type="button" data-act="repo">Filter the board</button></span>
        </div>`
      }
      const s = r.item
      const done = !!s.completed_at
      const note = r.notes ? snippet(s.description, q) : ''
      return `<div class="row${done ? ' done' : ''}" data-i="${i}" role="option">
        <span class="what s-${esc(s.status)}">${esc(s.key ?? '')}</span>
        <span class="body">
          <span class="title">${marked(s.title ?? '', r.at)}</span>
          <span class="meta">${esc(s.project_name ?? '')} · ${esc(LABEL[s.status] ?? s.status)}${
            s.session_alive && !done ? ' · terminal open' : ''
          }</span>
          ${note ? `<span class="note">${esc(note)}</span>` : ''}
        </span>
        <span class="acts">
          <button type="button" data-act="open">Open</button>
          ${
            done
              ? `<button type="button" data-act="reopen" title="Reopens the story and its terminal">${
                  s.session_id ? 'Resume' : 'Start'
                }</button>`
              : '<button type="button" data-act="terminal">Terminal</button>'
          }
        </span>
      </div>`
    })
    .join('')
  markFinder()
}

function markFinder() {
  const rows = $('#finder-rows').querySelectorAll('.row')
  rows.forEach((el, i) => el.classList.toggle('on', i === finderAt))
  rows[finderAt]?.scrollIntoView({ block: 'nearest' })
}

/**
 * What a row does. `act` is `terminal`, `open`, `reopen` or `repo`; Enter passes the row's default.
 * `reopen` is only ever the button on a finished story: Enter and the double click there open it.
 */
function actFinder(i, act) {
  const r = finderRows[i]
  if (!r) return
  $('#finder').close()
  if (r.kind === 'repo') {
    chooseRepo(r.item.path)
    lastSignature = ''
    refresh()
    return
  }
  const story = r.item
  if (act === 'reopen') return start(story.id, story.session_id ? 'resume' : 'start')
  if (act === 'open' || story.completed_at) return openEditor(story)
  goToWork(story)
}

function wireFinder() {
  document.addEventListener('keydown', (e) => {
    if (!(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey || e.key.toLowerCase() !== 'k') return
    e.preventDefault()
    const d = $('#finder')
    if (d.open) return d.close()
    // Not over another dialog: the editor half-filled is somebody's work, and a box on top of it
    // would be one dialog too many to find the way back from.
    if (document.querySelector('dialog[open]')) return
    openFinder()
  })
  $('#finder-q').oninput = paintFinder
  $('#finder-q').onkeydown = (e) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      if (!finderRows.length) return
      finderAt = (finderAt + (e.key === 'ArrowDown' ? 1 : finderRows.length - 1)) % finderRows.length
      markFinder()
      return
    }
    if (e.key !== 'Enter') return
    e.preventDefault()
    actFinder(finderAt, e.metaKey || e.ctrlKey ? 'open' : 'terminal')
  }
  const rows = $('#finder-rows')
  rows.onclick = (e) => {
    const b = e.target.closest('button[data-act]')
    const row = e.target.closest('.row')
    if (!row) return
    if (b) return actFinder(Number(row.dataset.i), b.dataset.act)
    finderAt = Number(row.dataset.i)
    markFinder()
    $('#finder-q').focus()
  }
  rows.ondblclick = (e) => {
    const row = e.target.closest('.row')
    if (!row || e.target.closest('button')) return
    actFinder(Number(row.dataset.i), 'terminal')
  }
  // A click on the backdrop is a click outside the box: it shuts, the way a menu does.
  $('#finder').onclick = (e) => {
    if (e.target === $('#finder')) $('#finder').close()
  }
}

// ── The loop ──────────────────────────────────────────────────────
/**
 * The last answer that had a board in it, and the stamp that came with it.
 *
 * The stamp goes back to the server on the next round, and if the board would be the same answer
 * twice the server says so in a couple of hundred bytes instead of sending two thirds of a
 * megabyte again. On a board nobody is touching that is every round of every second of every day:
 * it came to fifty-six gigabytes through the browser in twenty-four hours, to draw post-its that
 * had not moved.
 */
let lastBoard = null
let stamp = ''

async function refresh() {
  try {
    const answer = await api(`/api/board${stamp ? `?since=${encodeURIComponent(stamp)}` : ''}`)
    stamp = answer.stamp ?? ''
    // The first answer is always a whole one — the stamp starts empty — so `held` cannot be null
    // here unless the server is older than this page, and then it simply never says `same`.
    const settled = answer.same ? lastBoard : (lastBoard = answer)
    // A server older than this page: it never says `same`, so this cannot happen twice.
    if (!settled) return true

    // The weights travel apart from the stories, because they are the one thing on a post-it that
    // changes every second, and put back on here so everything below reads a story the way it
    // always has. Only a live session has one.
    const loads = answer.loads ?? {}
    const data = {
      ...settled,
      ...answer,
      stories: settled.stories.map((s) => (loads[s.id] ? { ...s, load: loads[s.id] } : s)),
    }

    // The icon in the tab is tinted like the one in the menu bar: red if a session is waiting
    // for you, blue if they are grinding away, outline if everything is still.
    setFavicon(data.urgent)
    // The mode is the server's to hold, because it shares it with the menu bar icon: here we
    // simply obey, even when it was changed over there. The `reason` comes with it: if the lid
    // is not covered, the lit button has to say so instead of pretending otherwise.

    setMode(data.mode, data.reason)
    setWhatsNew(data.update)
    const wasOn = backlogOn
    backlogOn = !!data.backlog
    // Every epic k0 knows, kept for the editor's list: the dialog is opened between rounds and has
    // to be able to offer them without a request of its own.
    allEpics = data.epics ?? []
    // The switch belongs to the bar and not to the board: it has to appear the moment the server
    // says there is a backlog. Only then, though — it used to be rewritten every second to say
    // the same thing.
    if (wasOn !== backlogOn) renderColumnsSwitch()
    machine = data.machine ?? null
    k0 = data.k0 ?? null
    // What is eating most right now: it is what tints that one red and nobody else. Read off the
    // weights rather than by sorting every story on the board, since only a handful have one.
    heaviest = Number(Object.entries(loads).sort((a, b) => b[1].rss - a[1].rss)[0]?.[0]) || null
    renderMachine(machine, data.stories, data.closeIdleAfterHours)

    // Redraw only if something really changed, so the editor and the focus stay where they are.
    // The git state is inside the signature: without it, the mark would stay the one from the
    // first round. The weight goes in already rounded — see `weight` — otherwise the board
    // would redraw on every sample of the load.
    // Nothing the server sent can have moved: it hashed exactly what it would have sent, and the
    // hash matched. What is left in the signature below is this page's own state — the filters,
    // the lane, which way the columns are read — and every one of those clears `lastSignature`
    // itself the moment you change it. The only other one is the heaviest story, and that
    // counts only while the machine is under pressure. So there is nothing to compare: no second
    // pass over six hundred stories, and no string a hundred kilobytes long built to prove that
    // nothing happened.
    if (answer.same && lastSignature && machine?.pressure === 'ok') return false

    const sig = JSON.stringify([
      showLoad,
      // The column order depends on it: changing mode means the board has to be rebuilt.
      data.mode,
      // Switching the backlog off takes a button off every post-it that has never been started,
      // and a change nothing in here noticed would only show up the next time anything else did.
      backlogOn,
      // What a column means, which repository the state columns are showing, and which epic the
      // board is standing inside: three choices that rebuild the whole board and none of which
      // the server knows anything about.
      columnsMean,
      repoFilter,
      laneEpic && `${laneEpic.path}:${laneEpic.key}`,
      // The epics, for the progress on the strip at the top and for the labels on the notes. Only
      // with the backlog on: off, there are none, and a null here is one fewer thing to compare.
      backlogOn
        ? (data.epics ?? []).map((e) => [
            e.key,
            e.project_path,
            e.title,
            e.progress.done,
            e.progress.total,
            // Which round the discussion is on. The list draws it, and it is the only thing moving
            // on an epic that has not turned into stories yet — which is most of an epic's life.
            e.round?.n ?? '',
          ])
        : null,
      // Not `heaviest` as it is: on a calm machine the heaviest changes constantly without
      // anything changing on screen, and it would redraw for nothing.
      machine?.pressure !== 'ok' ? heaviest : null,
      data.stories.map((c) => [
        c.id,
        c.status,
        c.session_alive,
        c.title,
        c.description,
        c.project_path,
        // What folds a column away and what brings it back: the day is measured from the
        // freshest of these, so when none of them moves nothing can fold, and the board is
        // spared a redraw on a timer.
        c.updated_at,
        c.keep_alive,
        gitSig(c.git),
        c.load ? weight(c.load.rss) : '',
        // What the backlog draws on the note and on a row in the list. They are all `undefined`
        // with the feature off, which compares as well as anything else.
        c.state,
        c.starred,
        c.epic_key,
        c.epic_title,
        c.blocked,
        // Which stories, and not only whether: an arrow turned round or moved to another note
        // leaves `blocked` exactly as it was and the board would go on drawing the old one.
        (c.deps ?? []).map((d) => `${d.id}:${d.state}`).join(),
        // The label on the one button that says what to do next. It can change without anything
        // else on the row changing, and a suggestion nothing noticed would stay wrong until
        // something else moved. The command as well as the label, because `Ultracode` appears and
        // disappears with the command behind it and not with the words on the button.
        c.next_step?.label ?? '',
        c.next_step?.command ?? '',
      ]),
      // The server state belongs in here for the same reason the git state does: without it the
      // globe would keep the colour it had on the first round for the rest of the visit.
      data.columns.map((col) => [col.path, gitSig(col.git), serverSig(col.server)]),
      (data.projects ?? []).map((p) => [p.path, gitSig(p.git)]),
    ])
    // An arrow in the air is held by a note, and a redraw would take that note out from under
    // it. The signature is left alone too, so the change is drawn the moment the arrow lands.
    if (sig !== lastSignature && !linking()) {
      lastSignature = sig
      render(data)
    }
    // Whether this round was worth making, which is what decides the pace of the next one.
    return !answer.same
  } catch {
    /* server down: we try again next round, and at the working pace — this is not a quiet board */
    return true
  }
}

/** The repository list, re-read every time the editor opens: the order goes stale fast. */
async function loadProjects() {
  try {
    projects = await api('/api/projects')
    if (!$('#f-project-list').hidden) renderProjectList(listQuery())
  } catch {
    /* an old list: better than no list */
  }
}

async function boot() {
  initView() // before anything else: render() assumes the view is already there
  document.addEventListener('pointerover', releaseHeld)
  initArrows({
    api,
    toast,
    newFrom: (from, path) => openEditor(null, path, from),
    redraw: () => {
      lastSignature = ''
      refresh()
    },
  })
  renderFilters()
  renderColumnsSwitch() // hidden until the first answer says there is a backlog
  wireFinder()
  await loadProjects()

  $('#filters').onclick = (e) => {
    const b = e.target.closest('button')
    if (!b) return
    const s = b.dataset.s
    hidden.has(s) ? hidden.delete(s) : hidden.add(s)
    saveHidden()
    renderFilters()
    lastSignature = ''
    refresh()
  }

  // The gauge is always there; clicking it switches the weights on the stories off and on again,
  // and the choice stays as you left it.
  $('#gauge').onclick = () => {
    showLoad = !showLoad
    localStorage.setItem('k0-load', showLoad ? '1' : '0')
    lastSignature = ''
    refresh()
  }

  // The four buttons are one control: the click is caught on the container, so there are not
  // four handlers saying the same thing. It answers straight away without waiting — a click
  // has to answer — but the last word belongs to the server, which by then has talked to the
  // operating system and is the only one who knows whether the lid is really covered.
  $('#modes').onclick = async (e) => {
    const b = e.target.closest('button[data-mode]')
    if (!b) return
    const mode = b.dataset.mode
    // Clicking the lit one again does nothing, and that is the point: you leave a mode, you do
    // not switch it off. Without this, every re-click would be a round trip for nothing.
    if (b.getAttribute('aria-checked') === 'true') return
    const before = $('#modes button[aria-checked="true"]')?.dataset.mode
    setMode(mode, mode === 'sleep' ? 'sleep' : 'full')
    try {
      const res = await api('/api/mode', { method: 'POST', body: JSON.stringify({ mode }) })
      setMode(res.mode, res.reason)
      if (res.reason === 'no-permission') toast(MODE_STATE['no-permission'])
      if (res.reason === 'unsupported') toast(MODE_STATE.unsupported)
    } catch (err) {
      setMode(before, null) // it did not go through: go back instead of lying
      toast(err.message)
    }
  }

  // Kanban or List. It is a radiogroup like the modes are, and it behaves like one: clicking the
  // lit half does nothing, because you leave a view by going to the other one.
  $('#columns').onclick = (e) => {
    const b = e.target.closest('button[data-columns]')
    if (!b || b.dataset.columns === columnsMean) return
    columnsMean = b.dataset.columns
    localStorage.setItem('k0-columns', columnsMean)
    renderColumnsSwitch()
    lastSignature = ''
    refresh()
  }

  // The repository menu: a button that opens a list with a search in it. Everything that closes
  // it goes through `showRepoList`, so there is no way to leave the arrow saying one thing and the
  // list doing another.
  $('#repo-filter-btn').onclick = (e) => {
    e.stopPropagation()
    showRepoList($('#repo-filter-list').hidden)
  }
  $('#repo-filter-q').oninput = (e) => paintRepoList(e.target.value)
  $('#repo-filter-q').onkeydown = (e) => {
    if (e.key === 'Escape') {
      e.stopPropagation()
      showRepoList(false)
      $('#repo-filter-btn').focus()
      return
    }
    // Enter takes the first row that is left, which is the one the search put at the top: typing
    // three letters and pressing Enter is the whole gesture, without reaching for the pointer.
    if (e.key !== 'Enter') return
    e.preventDefault()
    $('#repo-filter-rows').querySelector('[data-repo]')?.click()
  }
  $('#repo-filter-rows').onclick = (e) => {
    const row = e.target.closest('[data-repo]')
    if (!row) return
    chooseRepo(row.dataset.repo)
    showRepoList(false)
    lastSignature = ''
    refresh()
  }
  // Anywhere else on the page shuts it. A menu you have to press the button again to be rid of is
  // a menu that stays open over the board.
  document.addEventListener('click', (e) => {
    if (!$('#repo-filter-list').hidden && !e.target.closest('#repo-filter')) showRepoList(false)
  })

  // The way out of an epic. It is a button with words on it and not an ✕: going back to the whole
  // board is not closing something, and there is nothing here to close.
  $('#epic-out').onclick = () => setLane(null)

  // The `+` has two things to make now, and they are made in two different ways: a story is typed
  // here, an epic is told to Claude in a terminal. With the backlog off there is only one of them
  // and the menu never opens — the plus is the plus it has always been.
  $('#new-story').onclick = () => (backlogOn ? toggleNewMenu() : openEditor(null))
  $('#new-menu').onclick = (e) => {
    const b = e.target.closest('button[data-new]')
    if (!b) return
    toggleNewMenu(false)
    if (b.dataset.new === 'story') openEditor(null)
    else openEpicDialog()
  }
  // Anywhere else shuts it, which is what a menu does. It is caught on the way down so a click on
  // something else still does that something else.
  document.addEventListener('pointerdown', (e) => {
    if (!e.target.closest('.new-wrap')) toggleNewMenu(false)
  })
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') toggleNewMenu(false)
  })

  $('#e-close').onclick = () => $('#epic-new').close()
  $('#e-cancel').onclick = () => $('#epic-new').close()
  $('#epic-form').onsubmit = (e) => {
    e.preventDefault()
    const path = $('#e-project').value
    if (!path) return
    $('#epic-new').close()
    startEpic(path)
  }
  $('#f-close').onclick = () => $('#editor').close()
  $('#editor-form').onsubmit = (e) => {
    e.preventDefault()
    save()
  }
  // Save and go: the same thing the button on the story does, without going through it. Nothing
  // is sent with it — the terminal opens empty and you type there, which is the whole of what
  // makes this the quick way in.
  $('#f-start').onclick = async () => {
    const saved = await save()
    if (!saved) return
    start(saved.id, editingStory?.session_id ? 'resume' : 'start')
  }
  // And the long way round: the story is written down and the discussion starts on it at once,
  // which is the same `/k0-discuss K42` the post-it's own button would have opened later.
  $('#f-discuss').onclick = async () => {
    const saved = await save()
    if (saved) startCommand(saved, 'k0-discuss')
  }
  // Esc with the list open closes only the list: the dialog leaves on the second Esc.
  $('#editor').oncancel = (e) => {
    if ($('#f-project-list').hidden) return
    e.preventDefault()
    $('#f-project-list').hidden = true
  }
  // However the dialog goes away without the story being saved, the arrow waiting for it goes too.
  $('#editor').onclose = () => {
    pendingArrow = null
  }

  // The title is normalised as you type. The cursor is put back by normalising the part before
  // it as well: that way you can correct in the middle of a word without being thrown to the
  // end of the field.
  $('#f-title').oninput = (e) => {
    const el = e.target
    const caret = titleCase(el.value.slice(0, el.selectionStart)).length
    el.value = titleCase(el.value)
    el.setSelectionRange(caret, caret)
  }

  // It opens when you click or type in it, not as soon as the field takes focus: otherwise it
  // would cover the rest of the form every time you open the editor.
  $('#f-project').onclick = () => openProjectList()
  $('#f-project').oninput = (e) => {
    // Typing undoes the choice: only a repository picked from the list counts.
    chosenProject = null
    active = 0
    e.target.classList.remove('bad')
    renderProjectList(e.target.value)
  }
  $('#f-project').onkeydown = (e) => {
    const list = $('#f-project-list')
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      if (list.hidden) return openProjectList() // the first arrow only opens it
      if (!hits.length) return
      active = (active + (e.key === 'ArrowDown' ? 1 : hits.length - 1)) % hits.length
      renderProjectList(listQuery())
      list.children[active]?.scrollIntoView({ block: 'nearest' })
      return
    }
    if (e.key !== 'Enter') return
    e.preventDefault() // no form submit: here Enter takes the highlighted row
    if (hits[active]) {
      chooseProject(hits[active].path)
      $('#f-title').focus()
    }
  }
  // The delay lets the list's mousedown win, which is what picks a row.
  $('#f-project').onblur = () =>
    setTimeout(() => {
      $('#f-project-list').hidden = true
      resolveProject()
    }, 150)
  $('#f-project-list').onmousedown = (e) => {
    const row = e.target.closest('[data-p]')
    if (!row) return
    chooseProject(row.dataset.p)
    $('#f-title').focus()
  }

  $('#f-delete').onclick = async () => {
    if (!editing || !(await ask(`Delete “${$('#f-title').value}”?`))) return
    // The editor stays open when the delete does not go through: closing it would leave the story
    // on the board with nothing said about why it is still there.
    try {
      await api(`/api/story/${editing}`, { method: 'DELETE' })
    } catch (e) {
      toast(`Couldn't delete it: ${e.message}`, 8000)
      return
    }
    $('#editor').close()
    refresh()
  }

  refresh()
  // Only while the tab is in front of you, and only as often as it is worth: see `whileVisible`.
  // A still board drops to one round every four seconds, and the first thing that moves — or your
  // coming back to the tab — puts it straight back to one.
  whileVisible(refresh, 1000, 4000)

  // A direct link: k0 opened with the new story already in front of you.
  if (location.hash === '#new') openEditor(null)
  // And the other direct link, the one the Usage page makes: a session's story, already open.
  const wanted = /^#story-(\d+)$/.exec(location.hash)
  if (wanted) {
    api('/api/board')
      .then((d) => {
        const story = d.stories.find((s) => s.id === Number(wanted[1]))
        if (story) openEditor(story)
      })
      .catch(() => {})
  }
}

boot()

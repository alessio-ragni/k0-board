'use strict'
// What the mockup and k0 have to agree on, word for word and colour for colour.
// scripts/mockup-check.mjs reads this file and k0's own source, and fails when they part ways.

const K0 = {
  // board/src/look.rs `status_colour`, app/src/look.rs `status`, board/src/logic.rs `label`
  states: {
    stopped:  { name:'Stopped',        colour:'#f47c7c' },
    ask:      { name:'Needs answer',   colour:'#fbb4b4' },
    approve:  { name:'Needs approval', colour:'#fdd0a2' },
    turn:     { name:'Your turn',      colour:'#fde68a' },
    work:     { name:'Working',        colour:'#a9c9f5' },
    planning: { name:'Planning',       colour:'#c9dbfb' },
    off:      { name:'Backlog',        colour:'#e2dfd6' },
  },
  // The colours of the notes nobody works on any more, from the same table.
  notes: { done:'#b7e8c4', postponed:'#c4a7f0', discarded:'#1c1c1c' },
  // app/src/look.rs `paint`
  paper: {
    light: { background:'#fffdf7', foreground:'#2b2b2b', muted:'#f3f1ea', muted_foreground:'#7d7869', border:'#ddd8cb', accent:'#efece2', title_bar:'#f1eee5', note:'#fdf0b4', note_edge:'#e0b300' },
    dark:  { background:'#161b26', foreground:'#d6dbe5', muted:'#1f2533', muted_foreground:'#8c96aa', border:'#2c3445', accent:'#262e3e', title_bar:'#11151e', note:'#4a4220', note_edge:'#e8c547' },
  },
  // app/src/look.rs `near`, `over`, `under`: a day of the week
  days: { near:'#f2c230', over:'#c93a32', under:'#2b8a57' },
  // engine/src/wire.rs `Mode`, app/src/look.rs `mode`
  modes: {
    plan:  { flag:'plan',              name:'Plan',          colour:'#2a9d8f' },
    ask:   { flag:'default',           name:'Ask me',        colour:null },
    edits: { flag:'acceptEdits',       name:'Edits allowed', colour:'#8b5cf6' },
    free:  { flag:'bypassPermissions', name:"Don't ask",     colour:'#dc2626' },
  },
  // app/src/session_view.rs `STEPS`
  steps: [
    { number:'1', name:'Discuss',   key:'shift-s', optional:true,  about:'Talk it through first, when the idea is still vague.' },
    { number:'2', name:'Plan',      key:'shift-p', optional:false, about:'Asks you what it needs to know, then writes the plan. It can go straight on to the work.' },
    { number:'3', name:'Work',      key:'shift-w', optional:false, about:'Does what the plan says, in this session.' },
    { number:'3', name:'Ultrawork', key:'shift-u', optional:true,  about:'The same for something complex: this session leads, agents do the work. Writes the plan if there is none.' },
    { number:'4', name:'UAT',       key:'shift-t', optional:true,  about:'Tries the product for real, step by step. You are asked only for what Claude cannot do.' },
  ],
  // app/src/desk.rs `SHORTCUTS`: the key, and the word the mockup knows it by
  shortcuts: {
    0:'board', 1:'session', 'alt-left':'back', 'alt-right':'forward', k:'search', ',':'settings', f:'panel', enter:'send',
    m:'mode', 'shift-m':'every mode', 'shift-s':'Discuss', 'shift-p':'Plan', 'shift-w':'Work', 'shift-u':'Ultrawork', 'shift-t':'UAT',
    'shift-v':'Verify', 'shift-d':'Done', '=':'bigger', '-':'smaller', v:'paste', c:'copy', z:'undo',
  },
  types: ['Bug', 'Feature', 'Change', 'Question', 'Chore'],   // core/src/db.rs `STORY_TYPES`
  // board/src/tickets.rs `pill`: the states of a ticket, and the board's colour each takes
  tickets: { 'New':'turn', 'Needs info':'ask', 'In evaluation':'planning', 'Accepted':'planning', 'Blocked':'ask', 'In progress':'work', 'In release':'work', 'Online':'done', 'Answered':'done', 'Validated':'done', 'Closed':'out' },
  efforts: ['low', 'medium', 'high', 'xhigh', 'max'],   // engine/src/wire.rs `EFFORTS`
  // Words a person reads in both. Each has to be somewhere in k0's source.
  words: ['Write to Claude', 'Resume', 'Or answer in your own words', 'pick one', 'pick as many as you like', 'Next question', 'Claude wants to use', 'Allow', 'Allow from now on',
    "Go, don't ask", 'Go, edits allowed', 'Go, ask me each time', 'or write below what should change', 'Queued — goes after you answer', 'Then Verify and Done, at the top right.',
    'Search files', 'Only modified', 'Only documents', 'Open a folder…', 'All repositories', 'All modules', 'No module', 'Open roadmap', 'Compacts at', 'HANDED OVER BY', 'HANDED OVER TO', 'BEFORE IT', 'AFTER IT', 'NOT DOING', 'WHAT THEY WROTE', 'COMMENTS', 'HISTORY', 'THIS WEEK', 'TASKS',
    'with the weekend', 'without it', 'All the steps', 'Accept the risks', 'Claude does it', "Doesn't work", 'writes on test data', 'For you'],
  // Where the mockup is ahead of k0 on purpose: decided, drawn here, still to be done there. The
  // check lets these through, and fails once k0 has caught up, so that the line is taken away.
  ahead: [
  ],
}
const keyOf = k => '⌘' + k.replace('shift-', '⇧').replace('alt-', '⌥').replace('enter', '↵').toUpperCase()

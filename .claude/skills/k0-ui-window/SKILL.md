---
name: k0-ui-window
description: The rules of k0's one window — the title bar that is the tab strip, the kinds of tab (the board, pages, sessions), what sits on the right, the k0 menu, a session's bar and its composer, links and commands, and the keys. Read it BEFORE changing anything a person sees in the window (app/src/desk.rs, app/src/session_view.rs, app/src/pages.rs, app/src/look.rs, app/src/main.rs), adding a page, a tab, a button, a menu item or a shortcut. Triggers — "tab", "header", "title bar", "Settings", "menu", "Update button", "composer", "k0 action", "shortcut", "link style", "new page", "coerenza dell'interfaccia", "testata", "scheda".
---

# k0's window

One window. Everything is a tab in it; nothing opens on top of it. These rules are what keep it
one thing: break one and the window starts to feel like several apps glued together.

## The skeleton

```
┌──────────────────────────────────────────────────────────────────────────────────────┐
│ ● ● ●  [k0 ⌘0] [★● K42-Name ⌘1] [Settings ×] [What's New ×] [● K7-Other] +3 more   [Update k0 (1.2.3)] [bug] │  ← title bar = tab strip
├──────────────────────────────────────────────────────────────────────────────────────┤
│ Your turn · repo/branch                                               [Verify ⌘⇧V] [Done ⌘⇧D] [▮] │  ← a session's bar (sessions only)
│                                                                                      │
│  the conversation / the board / the page                                             │
│                                                                                      │
│ [ box you write in ]                                                                 │
│ [Send ⌘↵] [Mode: Plan ⌘M] [Next: Plan ⌘⇧P][▾]                    Effort · Model      │  ← composer
└──────────────────────────────────────────────────────────────────────────────────────┘
k0 menu: About k0 · Check for Updates… / Restart to Update · Settings… · Board · Search · Changelog · Usage · Report a Problem… · Quit
```

k0 Dev adds one yellow line above it all, clear of the window's three buttons, saying it is the
development version.

## The tab strip

- **It is the title bar.** One bar: no second row of tabs under it. (The row of linked sessions
  under a session's bar is not tabs: see *Linked sessions*.)
- **The board** is always first, never closes, ⌘0. Its tab is **always filled**, in front or not, in the
  colour of the Update button: dark on light paper, light on dark. With it in front a line of that
  colour, 3 px, runs under the tabs the whole width: what a session's bar is to its tab.
- **The tabs with a star** come next, in the order they were given it, and no colour moves them. **Only the
  tab in front has a star to click**, on the left: an outline, full and dark under the pointer and once
  given. Behind, a tab with a star shows it before its dot, as a mark and not a button (a click goes to
  the tab); one without shows nothing, so that the names have the room. Only these have ⌘1…⌘9. They stay
  in sight while the others scroll, take at most 60% of the bar and then scroll among themselves. The
  star lasts until the tab is closed: when k0 is opened again those tabs come back by themselves, asleep
  and in their places, and the others do not. Tabs are never dragged.
- **A double click on a session's tab** changes its name in the tab itself: the key stays outside the box. Enter or a
  click elsewhere keeps it, Esc does not; what k0 refuses stays there with why.
- **Pages** come after them: Settings, then the page open (What's New, Changelog, Usage, Report a Problem, Files). A page
  is a **white tab with ×**. It stays open while other tabs are in front, until its × is pressed;
  closing it brings back the tab that was in front before.
- **The other sessions** follow, in the order of their colour (a strong red, *Stopped*, for one whose
  Claude went away halfway, red a question, orange a plan or a permission, yellow, blue, white; one asleep has its note's) and of opening
  within one; each tab carries its state's dot and its whole name, and no number.
- **Every tab is as wide as its name**, which is cut only when it is wider than the whole strip.
- **Every tab has the same shape**: rounded on top, the same height. The one in front is
  filled (with its session's state colour, or white for the pages) and has no dot, since
  it is all that colour; one behind shows its dot, and its outline only under the pointer — never
  the fill of a button.
- **The tabs scroll sideways** when they do not all fit: the mouse wheel over them, or a swipe.
  The board's tab and those with a star stay still on the left, **+N more** and the update on the right. Going to a tab
  brings it into sight; after that it can be scrolled away, and no redraw brings it back.
- **+N more** counts the sessions' tabs not wholly in sight and the live sessions that have no tab
  here, and opens the search.
- **On Windows the empty part of the bar moves the window, and only that.** Windows keeps for itself a click on
  the title bar: whatever is pressed there goes through `pressed()` (`app/src/desk.rs`), or it is never clicked.
- **On the right, the bug and the update**: the bug is always there, the last thing in the corner, and opens
  Report a Problem; at its left the Update button when one is downloaded, or what it is doing. Neither
  gets pushed out. Settings is not there: it is a page.

## Linked sessions

- **A session that waits on others is their root**: a conductor of `/k0-ultrawork` and the stories it
  drives, a session and the story it handed over (`k0-handover`), any story and those its arrows
  point to. Only sessions open in the window count (`app/src/linked.rs`).
- **Only the root has a tab.** A linked session has none, even with a star; it gets its tab back once
  no root of it is open. The root's tab, behind, has the colour of the most pressing of its family;
  in front, the colour of the bar under it.
- **Under the root's bar, a row**: the root first, in bold, then every linked session in one flat row,
  each with its state's dot, the one in front filled with its colour. A click brings one in front in
  the same tab; ✓ on a linked one is its Done, exactly as its own button. One under two roots is in
  both rows, and its tab is the root it was gone to from.
- Found in the search, from a link or a notification, a linked session opens in its root's tab.
  Nothing is remembered for it: after a restart the arrows put everything back.

## The search

⌘K. Under the box, a button for each repository with sessions open — a tab, even asleep, or a Claude
running elsewhere — with their number, `k0 (14)`, the most first, on more lines when they do not fit. One is picked at
a time, filled dark; pressed again it lets go. It narrows every kind of line, together with the
words written, and the cursor stays in the box. The numbers never follow what is written.

## One colour for a story

A story has **the colour of its note on the board, wherever it is named**: its tab and its bar, the dot
in a message, in Story, in ⌘K and under an `@`, the pill in List, in Roadmap and in its panel.

| Colour | Says |
|---|---|
| strong red | its session stopped halfway |
| red | it asks something |
| orange | it waits for a yes: a plan or a permission |
| yellow | your turn |
| blue, light blue | at work, planning |
| grey | nobody has begun it |
| green | done |
| violet | postponed |
| black | not to be done; on dark paper, with a light edge |

- The colours are in one table, `status_colour` in `board/src/look.rs`; what a story shows is
  `Story::shown`. Nothing else chooses a colour for a story.
- **Where there is a dot the state is not written too**, not even under the pointer, which shows the
  whole name. In Story the dot comes first and the name is a link as in a message, wavy line and all,
  never a button with a fill. **An epic is named the same way**, there, in a message and in ⌘K, its dot in
  the colour it has on the board (`look::epic`), which says which one it is and not how it stands; a click
  opens its panel. Postponed and
  discarded are never written beside their colour.
- **Asleep, a session keeps the colour of its note**, and its bar says *Asleep*. White is only for a
  session on no story.

## The board

- **The bar is one thin row**, its buttons 28 px tall: **+**, the four views (**Board**, List, Roadmap,
  Tickets, always all in sight), **States ▾** with the dots of those on show, **Types ▾** (*Types · 4 of
  6* when some are off), the module's menu when there are modules; at the right, the line about the server, the dot of
  what is new, RAM and CPU, and **the power mode in use**, which opens the other three. Nothing else goes there:
  what is looked at now and then (Changelog, Usage) is in the k0 menu.
- **A menu of the bar** opens under its own button, one at a time, and goes with Esc or a click elsewhere.
  States and Types stay open while one switches as many as one likes.
- **The repository is picked in the title of Roadmap and of Tickets**, and nowhere else. Board and List
  always have every repository.
- **The app's face everywhere**, at the app's size: repository names, note titles, List,
  Roadmap and Tickets. Monospace is only for keys (`K42`) and figures.
- **Over a column**: the actions, the repository's **whole name** (a second line rather than `…`),
  the **number of its open epics** in a pill (nothing when there are none), **one mark without a
  number** — a dot for changes, an arrow up for commits not pushed, a tick when all is saved — that
  opens every file of the repository, and the globe.
- **Tickets**, the last of the four switches, is only to read: no button there changes a ticket. Links
  are a column of their own. What a client wrote is plain text, never markdown, and only `http(s)`
  addresses are opened. The panel's history names who did what. The panel beside takes the links' and the story's columns in a small window.
- **A new story's title**: ⌘↵ in it is Quick Start, and the button says the key; Enter alone saves. Missing, it is asked
  for under its own box, in red, until it is written: what a field lacks is said at the field, never in passing.
- **A note has no git mark.** Old and Others, at the right, keep the mark with its number.
- **A note's type and module** are at its foot: the type is its icon alone, its word under the pointer
  (`Glyph::of_type`, the only table; a project's own type has the tag), the module a small filled label, faint when its project no longer lists it. An empty one draws nothing. The bar filters by
  them: a menu of the types (a project's own after the five; the editor offers those of the story's repository only) and *None*, and one for the module, there
  only when some repository has modules.

## The first page

A k0 nobody has used shows it **in the board's place**, under the board's own tab: no page of its own, no ×, no
way round it. A line for each thing k0 needs (`app/src/setup.rs`), looked at by itself; green when it is there, and a
button only on the first one left. It says what to do in a sentence, never in steps. It goes for good once every
line is green, and comes back only if k0 cannot work: no Claude Code, the folder of the projects gone, or no k0
account that is open. For the account only a certain answer counts: with no network nobody is stopped.

## The k0 menu

About k0 (opens What's New, which carries the version), the update item — **Check for Updates…**
while nothing is waiting, **Restart to Update** once something is (k0 only; k0 Dev is updated by
hand) — Settings… (⌘,), Board, Search, Changelog, Usage, **Report a Problem…**, **Quit** (just Quit, never "Quit k0"). The menu is rebuilt
whenever the update changes, so it always says what is waiting.

## Pages

A page opens as a white tab with × and has no button of its own to leave it. What's New shows the
latest version first, as plain readable text (never the raw `**` marks of the changelog), the
earlier ones behind a button; Claude's write-up starts only from **Explain the differences**.
A block of code carries the **copy icon** alone, outlined, its name only under the pointer, and a tick for a
moment once clicked; a block of commands for the terminal has **Run** beside it (`app/src/session_view.rs`,
`with_code_actions`).

## Settings

A page like the others (white tab, ×), opened by ⌘, or the menu. Its first section is the update,
as Cursor has it: the version in use and one button — Check for Updates, or Restart to Update. Under it, the
folder of the projects and the button that changes it.
There is no Done button anywhere: a page closes with its ×.

## A session

- **The bar**: its state (coloured), the repository and the branch Claude is writing on — `k0/main`, with a red *worktree* label when that is a copy — in the fixed-width
  face, the branch followed as it changes; on a story, the k0
  actions that are always there — **Verify ⌘⇧V** and **Done ⌘⇧D** — and the side panel's icon.
- **The composer**, left to right: **Send ⌘↵**, **Resume** (only on one that stopped halfway, which stays red
  until it is pressed or something is sent), **Mode ⌘M** (Plan ⇄ Don't ask; ⌘⇧M goes through all
  four), on a story its **next step**, grey: *Next: Plan* until it has a plan, *Next: Work* after, *Next: UAT* while a UAT is ready to be done,
  and, in the same button past a line, a ▾ that lists every step in order (Discuss ⌘⇧S, Plan ⌘⇧P, Work ⌘⇧W, Ultrawork ⌘⇧U, UAT ⌘⇧T) and a
  line on each. It stays whatever the story's state, until it is closed or put aside. No buttons
  for skills. **A button that sends** (Next, its list, Verify, Done, and their keys) sends what the box says with its
  command at the end, as one message, and empties the box: nothing goes unseen, nothing is left behind. Folded,
  a message of yours always shows the k0 action it ends with. Effort and Model on the right, filled in
  from the first frame. They are the session's own: a pick stays with it across restarts and is
  never shown on, or given to, another session.

- **There is one box to write to Claude in** (`WritingBox`, `app/src/writing.rs`): the message box, one's own words on
  a question, the reason for a No. What is added to it is in all of them. What sets one apart is said in `Kind`, or does
  not exist: in an answer no command of k0's and no setting, nothing goes by being picked, and the arrows in an empty box
  are for the choices.
- **A file** dropped anywhere on the session, or pasted, goes in the box at the cursor as a mark with its name, a
  long one cut in the middle; what Claude gets is where it is, never a copy. A picture goes as a picture. While one is
  held over the session, the box's edge turns the colour of the text. A question's own words take what is dropped on
  them. Shown in the conversation it is its name, a link.

- **A picture in the box** is small over it, with its number, its × and how many marks it has. A double click gives it the
  conversation's place (`app/src/drawing.rs`): the box it is in stays under it with the keyboard, an answer's too, so that what is dictated goes there. The pens, Undo and
  Close are on top. A mark has its number at once and its note beside it, except while somebody dictates: then the
  number goes among the words. The numbers go on across the pictures of a message and are never given twice. What is on the
  screen and what Claude gets are painted by the same code.

- **The list under `/`** opens wherever in the message a `/` begins a word, and stands on that `/`,
  above its line. What is picked goes there and nothing else in the box moves; it is sent at once
  only when it is the whole message. What k0 does itself (`/login`, `/exit`) and `/model` are
  offered only at the start. It opens for what is being typed, never for a command the cursor
  goes by. **A bare `/` opens on the five commands most used in this repository** in the last seven
  days, by any of its sessions, over a thin line; from the first letter on, the list is by name. It never
  changes order while it is open. After `/model `, `/effort ` and `/autocompact ` the same list holds **their values**, the
  one in use ticked and picked first, so that Enter alone changes nothing; a value picked is applied
  at once. Any other command that takes something shows what, in a line over the box, until
  something is written.

- **The list under `@`** is the same list with the other sessions in it: the dot of its state, the
  whole name, the repository. Those with a tab first, then those on a story, then the rest; never a
  story not started, done or put aside, never itself. Found by scattered letters. A pick writes the
  name and never sends. A name that could be two sessions, or the number of a story nobody is on, is said
  and not sent.
- **What another session writes** stands on the left in an outline, *From K42-Name*, folded to a
  line like yours. It never answers a card: it waits among the queued ones. A session woken
  by another opens its tab behind, and the one in front stays.

- **The side panel**: Context, Story (on a story), Files, in that order, always opening on Context,
  except for a session gone to from another's Story, which opens on Story: the way back is one click.
  Context holds every figure about the session — the tokens, the week day by day — and Claude's
  task list; none of them is repeated in the bar or by the box. It says things in as few words as they
  take, above all when there is nothing to say, and never a size that is a guess. The bar is
  measured on where Claude compacts, and the line under it changes that. A day of the week is measured on its
  share: what was left that morning over the days from then to the reset. Green below 70% of it, yellow from there,
  red past it; a day to come has its share in grey. Under *Resets*, two lines to count with the weekend or
  without, the one in force in bold and nothing round it; without, a weekend nobody worked in is grey. It has to read well at its
  narrowest, 230 px.
- **Story says a handover first**, on both stories: *HANDED OVER BY*, *HANDED OVER TO*, the open ones
  first, with the repository and nothing else. What is there is not
  said again under *BEFORE IT* and *AFTER IT*, where a story of another repository carries its name too.
- **Beside the conversation** there is one thing at a time, half the width or the whole, with its name, *Full width* and
  *Close* on top: a file, or the story's **UAT**. A file opened over the UAT gives it back when closed. The UAT opens at
  the first step left and then where it was; what Claude writes in it never moves what is being read, a part that is over
  closes, a picture is small under its step, **Pictures** shows them whole in the same place, turned by hand and by nothing else (`< 1/12 >`, ← →, Esc), with a red
  number and a thin line on what to look at, three at most, and its words below, and the number of a step quotes it in the box as the number of a line does. It is the story's: it has a row in
  **Story**, and no tab of its own.
- **Going to a session** — its tab, ⌘1…⌘9 for one with a star, ⌘⌥← ⌘⌥→ — puts the cursor in its box.

## Links and commands in the text

Every link has the colour of the text and a faint line under it, and takes its colour only under
the pointer. A story is one link — its whole name and the dot of its state — with a **wavy** line;
everything else has a straight one. The dot has the colour of the story's note, and
follows it in the messages already on screen (one with something selected waits for the selection to
go). The name written again right after the key (`K42 · Fix-It`, `K42 «Fix it»`) is shown once, only
when it is the same name. A web address is a link wherever it is written, in code too and
without its `https://` (`localhost:8084/admin`, `k0-board.com`); only a block of code is left alone.
A file named in code is a link when it exists, **by its name alone too**: looked for in the session's folder and the
folders the message names, then among what Claude wrote here and the repository's files. **Two that fit are no link**: a
click never opens the wrong file. It opens **beside the conversation**, half the width, as from Files, and so does a text
or a picture outside the repository; a PDF, an Office document, or a web page outside it goes to its own app, a folder to the Finder.
A block of code has the copy icon in its corner, and a block of commands (`bash`, `sh`, `zsh`, `shell`,
`console`) **Run** too: Terminal, in the session's folder, the commands run at once.
A `/command` the session knows is a link: a click puts it in
the box after what is there, never in its place and never twice, with a space after it; ⌘-click sends it alone. `/` alone, or a path that names nothing, is never a link.

**A line of a list** in Claude's answers is something to answer. At rest it looks like any list;
with the pointer on the line, its number takes a button's grey fill (a bullet becomes ↩), darker on
the number itself, and nothing moves. Only a click on that marker (or on the box to tick, where there
is one) quotes the line in the box (`> 5. …`), under what is there, cursor two lines below; it never
sends. The hand is on the marker alone: the text of the line is text, to be clicked, double-clicked
and dragged over to select it. This goes for every list, not only the closing summary.

**What is copied keeps its formatting**: a selection goes to the clipboard as HTML and as plain text
with WhatsApp's marks (`app/src/copying.rs`); one within a single style — a word, a command, a piece
of a block of code — goes as it is.

## Keys

⌘ + a letter is an action of the window (⌘F, ⌘K, ⌘M, ⌘,); ⌘⇧ + a letter is a k0 action on the
story in front, by its first letter; ⌘ + a number is a place; ⌘⌥ + an arrow goes back to
where one was, and forward again (⌘⇧ + an arrow is the box's own: it selects). Every key is listed in Settings → Shortcuts and in `docs/shortcuts.md`, from the same
table (`SHORTCUTS` in `app/src/desk.rs`).

## Golden rules

1. Nothing opens on top of the window: a new screen is a page, with a tab and a ×.
2. No Done, Close or Back buttons inside pages: the tab's × is the one way out.
3. Nothing pushes the bug or the update off the title bar; tabs give way first.
4. A button is always filled, never white with an outline: that is for what is picked or written in. Filled for what acts on the session (Send, Mode, Verify,
   Done), grey for the next step.
5. A new key follows the scheme above and goes into `SHORTCUTS`; a new menu item goes into
   `set_menus`.

## Checklist before a change to the window

- [ ] Which part of the skeleton does it touch, and does it keep the order above?
- [ ] If it is a new screen: is it a page with a white tab and ×, opened from the menu or a key?
- [ ] Does the title bar still fit at a narrow width, the update still in sight?
- [ ] Is its key in the scheme, in `SHORTCUTS`, and in `docs/shortcuts.md`?
- [ ] Is it in the README's description of the window?
- [ ] Is it in the mockup (`docs/mockup`), on every device or with the reason why not? Does
      `node scripts/mockup/check.mjs` pass?
- [ ] Was it tried, with a picture of each point (`app/examples/trial.rs`, and k0 Dev for what needs the real window)?

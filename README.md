# k0

k0 in one window: the board of stories, the Claude Code sessions working on them, the search,
the settings and k0's other pages — with k0's server inside the app. A prototype: private,
and on its way to replacing the old k0 (Node server, web board, two Swift apps).

It is a native program, written in Rust and drawn by [GPUI](https://github.com/zed-industries/gpui),
the engine of the Zed editor. There is no browser inside. It starts the `claude` already installed
on the computer, signed in as whoever is using it, and never sees an account or a password.

## The window

One window, which can go full screen. Nothing opens a second one: board, sessions, files, pages
and settings are all tabs or panels inside it.

- **⌘0 is always the board.** Columns per repository, with the number of its open epics beside the name, post-its in their status colour, epics,
  arrows between stories (drawn, flipped, removed), zoom and pan (pinch or the buttons in the
  corner), Board or List, a menu of the states to show. Its tab is always filled, dark or light by the theme. A double click on a post-it opens its session; a
  note's next-step button (Discuss, Plan, Work, Ultrawork) opens a session that sends
  `/k0-plan K42` at once and ties it to the story.
- **Type and module.** With the backlog on, a post-it wears its type (Bug, Feature, Change,
  Question, Chore) and its module, the area of the application it is about, taken from the
  modules of the project its repository is in on k0 Cloud; a repository in no project has no
  modules, and a project can add types of its own. The story's editor picks them, the List shows them beside the
  state, and the bar filters by them: a menu of the types (and *None*), each with its icon, switched off together like the states, and
  a menu of modules. A module the project has since dropped stays on the story, faded.
- **Roadmap**, the third switch beside Board and List, is one repository's road: its open epics
  in their order as a strip of stages, each as long as its stories and filling as they close;
  then a band per epic with its stories as bricks in the colour of their state, ordered so that
  what is waited on comes first, its *Not doing* decisions and the three themes every epic is
  asked about (costs, alarms and monitoring, privacy and personal data — marked when never gone
  through). Pointing at a brick lights the arrows to what it waits on and what waits on it; a
  click opens the story beside, and its session from there. At the bottom, **Out**: what was
  postponed or discarded, with its reason. Nothing is edited there, and nothing is estimated. An
  epic's panel has a **Roadmap** button too.
- **Tickets**, the fourth switch, is what clients asked for: a row for each request with its number,
  when and who, whether it blocks them, its links, its state and the story that does the work. A
  click opens everything on it: what they wrote, links, files, comments, history, and how long the
  first reply, the start and the end took. It is only to read. The types, the module and the
  repository, picked in its title, filter it like the stories, and a story's panel lists its tickets. See *Tickets* below.
- Stories and epics can be **Postponed** or **Discarded**, always with a reason. They leave the
  way of the work — *next*, Ultrawork and the epic's progress skip them — and sit under the
  **Out** filter, off until it is switched on.
- **Linked sessions sit under their root.** A session that waits on others, by an arrow of the board,
  is their root: a conductor of `/k0-ultrawork` and the sessions it drives, a session and the story it
  handed over to another repository, any story and those it waits on. Only the root has a tab; under
  its bar a row shows the root and every session linked to it, each with its state's dot. A click
  brings one in front in the same tab, the root brings you back, and ✓ is a linked session's Done.
  One linked to two roots is in both rows; one whose root is closed has its tab again; found in the
  search it opens in its root's tab. The root's tab, behind, has the colour of the one in its family
  that needs you most. After a restart the arrows put it all back.
- **A tab with a star stays next to k0.** The session in front has a star on the left of its tab: a click puts the
  tab right after the board's, behind those that have one already, and there it stays whatever its
  colour becomes and however the others scroll. **⌘1…⌘9 are these tabs**, and only these. Seen from
  another tab, only those with a star show one; to take it away, go to the tab and click it again. Closed and opened again, k0
  brings them back, asleep and in their places; the others stay closed. A star lasts while the session sleeps, until its tab
  is closed. Together they take at most 60% of the bar, then scroll among themselves.
- **The other sessions' tabs** go by colour: a strong red first (*Stopped*: its Claude
  went away halfway), then red (a question for you),
  then orange (a plan or a permission to approve) — in the order they stopped or started waiting —, then yellow (your turn),
  then blue (Claude at work), then white (a session on no story, asleep); one asleep on a story keeps the colour of its note, after those
  awake of the same colour; within a colour, the order their tabs were
  opened. A tab moves only when its colour changes, never when you go from one to another. **A double click
  on a session's tab changes its name**, in the tab itself: the key (`K1724-`) stays, Enter or a click elsewhere keeps the
  new name, Esc does not. It is the story's title, so it changes on the board and wherever it is named; Claude at work is not interrupted. Every session has a tab, as wide as its
  name; when they do not all fit, the mouse wheel over them scrolls them sideways, and going to one
  brings it into sight. The board's tab on the left and the update on the right stay where they are. Settings is a page like the others — a white tab with its ×, after the board's and those with a star — opened
  with ⌘, or **k0 → Settings…**; its first section is the version and **Check for Updates** (or
  **Restart to Update**). The window's rules are in `.claude/skills/k0-ui-window/SKILL.md`. At the end, *+N more* counts the tabs out of sight and the live
  sessions with no tab here (in a terminal, say), and opens the search, where they all are. ⌘⌥←
  goes back to where you were before — a session, the board, a page — and ⌘⌥→ forward again, as in a browser.
- **A story has one session, and so one tab.** When another session takes a story — opened on it in
  another folder, or started again from the board — the tab of the session that had it closes by
  itself, and the story stays with the new one. If the new session works in another repository, the
  story moves there with the same key (K1841 stays K1841), and leaves the other board. A session that
  only ran `/clear` in the same tab is the same terminal, and nothing is closed.
- **A session that stopped halfway is red until you go back to it.** When its Claude Code is closed
  from outside or crashes in the middle of something — at work, with a question open, or with a command, an
  agent or a timer still out — its tab says *Stopped*, goes before all the others, and the Mac sends a
  notification, one however many stop together. **Resume**, by the box, has Claude check what was left
  half done and carry on; writing anything does as well. k0 never starts it again by itself, and a
  restart of k0 for an update leaves it red. One killed while it had nothing to do only sleeps, like one k0 puts to sleep.
- **⌘K is the one search**, from anywhere, the board included. It lists the sessions open in a
  tab, then what the board's finder finds (a story by `K42`, by a word of its title or its notes;
  an epic; a repository), ranked the way the board ranks them, then the conversations opened here
  before. Under the box are the repositories with sessions open, and how many each — `k0 (14)`: a
  click keeps only that one's lines, another click brings back all of them. ↵ goes to the story's
  session, ⌘↵ shows it on the board, ↑↓ move, Esc closes.
- **⌘, is the settings**: light, dark or as the Mac is; the font; its size; notifications on or off; the closing summary on or off. **⌘+ and ⌘−** change
  the size of the text everywhere (the board's zoom stays on pinch and its buttons). Claude can
  change them too: ask it for "a dark theme" or "a bigger font" (the `k0-settings` skill).
- **Changelog, Usage and What's New**, from the k0 menu (What's New also from the dot in the board's bar), open as a tab of their own: what
  you have been doing, what your sessions consumed, what changed in k0. Usage also says what k0
  itself adds to that, day by day, beside the 1% it wants to stay under (`docs/weight.md`). The mark beside a
  repository's name — a dot for changes, an arrow for commits not pushed, a tick — opens all its
  files, the changed ones first, with a search and *Only modified*; a file opens beside the list.
- **A file** opens inside the window, half the width beside the conversation or the whole of it.
  **Export PDF** lays a document out on A4 (margins, page numbers, code in a fixed-width face),
  saves it in Downloads and offers *Show in Finder* or *Open*; it needs Google Chrome or Chromium,
  which prints it headless.

### A session

- The bar at the top takes the colour of the session's state, and so does the tab in front, which
  joins it, with no line between them; the board's tab is neutral. It says the repository and the branch the
  session works on, `k0/main`, and follows the branch when it changes. The branch is the one Claude is really writing
  on: when it works in a copy of the repository (a git worktree), made by k0 or by hand and wherever it is, the bar has
  that copy's branch and a red label with its folder. How full the conversation is and how the
  week is going are in the side panel, under **Context**. On a story, the bar's right
  has two buttons: **Verify** (⌘⇧V) and **Done** (⌘⇧D). They go at once, and so do the next step and its list: what
  the box says goes with them, in one message that ends with the command, and the box is left empty.
  Folded, your message always shows the command it ends with.
- A `/` opens the list of commands and skills wherever in the message it is written, right where the
  `/` is. It opens on the five you used most in that repository in the last seven days, in any of its
  sessions, over a thin line: `/` and Enter does the first, the arrows reach the others, and from the first
  letter on the list is by name. The count is read from Claude Code's own transcripts, so nothing has to be
  set and what was done in a terminal counts too. The one picked goes there and the rest of the message stays as it was. The same list opens in your
  own words on a question or a permission of Claude's, with only what Claude reads in an answer: no setting and nothing
  k0 does by itself, and nothing goes until you answer.
- **An answer is written in the same box as a message**: `/`, `@`, pictures with their thumbnail and what is drawn on
  them, files, lists. In the code it is one component, `app/src/writing.rs`, and what sets an answer apart is said there, in
  `Kind`. An answer can only be words, so a picture in it is kept as a file in k0's folder and Claude is told where.
- **A file dragged from the Finder** can be let go anywhere on the session, whose box lights up meanwhile: its name
  goes in the box as a mark, where the cursor is, and the writing goes on after it. Claude gets where the
  file is, not a copy: moved before Claude reads it, it is not found. Several at once, a folder, and a file copied and
  pasted with ⌘V do the same; a PNG, JPEG, GIF or WebP goes as a picture. In the message sent, the name opens the file.
- **A picture in the box can be drawn on**: a double click opens it in the conversation's place, the box still under it.
  Draw with the pen, in five colours, or click on a thing to point at it. Each mark gets its number by itself, strokes
  that follow each other closely are one mark, and a note opens beside it: write it or dictate it, Enter, and on to the
  next. **Or speak and point**: with k0 Dictate listening (Mac), no note opens, and what you say lands in the box with the numbers
  where you clicked — *this header (1) lower, and here (2) only the icon*. A screenshot pasted meanwhile
  comes in front, a click on a small picture goes to it, and the numbers go on from one to the next. ⌘Z takes back the last thing drawn, a
  click on a number opens its note, Esc puts the picture away with everything on it. Claude gets the pictures as you
  drew on them, and under your words a line for each number: which picture, where, and its note. The × on a small picture takes it out.
- At the bottom left, **Send** (⌘↵), then the **Mode** (a click, or ⌘M, goes between Plan and Don't ask, the two in use; ⌘⇧M goes
  through all four, coloured as Claude Code colours them), then, on a story, its **next step**: *Next: Plan* until it
  has a plan, *Next: Work* after, *Next: UAT* once a UAT is ready to be done. A click does it; the ▾ beside it lists every step in order with a
  line on each — **Discuss** (⌘⇧S, optional), **Plan** (⌘⇧P, which discusses the story too when
  nobody has), **Work** (⌘⇧W) **Ultrawork** (⌘⇧U, for something complex) and **UAT** (⌘⇧T, optional) — and any of them can
  be picked at any time. It stays there while the story is worked on, and goes only when the story
  is closed or put aside. Mode, the next step, Verify and Done are filled buttons, always in
  their colour (Verify and Done a shade darker than the bar);
  at the bottom right *Effort: Medium* and *Model: Opus 5.5*, which belong to the session: picked
  once, they are still there when it is opened again, after a restart or an update of k0 too, and no
  other session changes. A new session starts on Claude Code's own defaults. The three
  buttons on the left are the same height. In Plan and in Don't ask no permission is asked, not even
  for the files Claude Code protects in every mode; only a question, a plan, or a command that would
  delete the home folder or the disk waits for you. The box you write in wears the state's colour too. A mode picked
  while the session sleeps is the one it wakes in.
- **A story's UAT is a list to tick, not a file.** For big work `/k0-uat` writes it under the story: what to do,
  step by step (1.1, 1.2…), what has to be seen, who does it, and the risks. It opens beside the conversation, half
  the width, at the first step left, from **Next**, or from **Story** in the side panel. **Claude does it**: it opens
  a browser you can follow, stops for you to sign in, plays two people at once when it takes two, and writes after
  each step what it saw, with a picture cut round what the step is about. **Pictures** shows them one at a
  time, `< 1/12 >`: they change only when you turn them (the two arrows, or ← → on the keyboard; Esc goes back). What to
  look at has a red number on it, three at most, and its words below, with the step and how it went. They are in
  `~/.k0/cache/uat/<story>`, never in the repository, and go 30 days after the story is closed. After work that
  changes something you can see Claude offers the UAT, and never starts it. What it cannot do is marked *For you*. Until you press **Accept the risks**
  (or say yes) k0 refuses to let it do a step that writes. You can tick steps yourself; **Doesn't work** marks one
  and quotes it in the box, as a click on its number does. A part that is over closes; what Claude changes shows up
  within two seconds, without moving what you are reading. Nobody starts it but you, small stories do without, and
  a step that failed does not stop a story from being closed. `/k0-uat docs/uat/shop.md` brings an old file under the
  story. It stays on this computer (the pictures in `~/.k0/cache/uat/`), with a copy in words in the story's `.k0/`
  file; not on the phone, nor through k0 Cloud, yet. `/k0-verify` is another thing: the check against the decisions.
- Files and web addresses in an answer can be clicked, in code or not, and an address without its
  `https://` too (`localhost:8084/admin`, `k0-board.com`). So can a story, in Claude's answers and in your
  messages: written as its key (`K1700`) or as its whole name, it is one link, shown by its whole
  name and a dot in the colour of its note on the board (*K1700-Terminal-UI ●*); it opens that story's tab, or
  starts a session on it. The dot and the name are always the ones the board has now, in the messages
  written days ago too, and a name written again right after the key is shown once. A key inside another story's name is part of that name. A command Claude
  writes (`/k0-verify K1702`, `/branch-commit-push`) is a link too, when the session knows it: a
  click puts it in the box after what is already there, with a space after it, ready for more words or for
  another command; ⌘-click sends it alone, at once. A click on
  a session's tab puts the cursor in its box.
- **When a piece of work ends, Claude says so in the same way every time**: *What I did* and
  *What's left for you* (*Cosa ho fatto* and *Cosa resta a te*, in the language you write in), as
  numbered lines whose numbers run on from the first list to the second, so "1, 2 and 4" means
  one thing only. It comes when something was changed or after a long investigation, not after a
  plain question. k0 hands Claude Code this rule when it starts it (`--append-system-prompt`,
  the text is `engine/src/closing.rs`), so it needs nothing in your own `~/.claude`.
  **Settings → Closing summary** switches it off. Claude Code keeps the instructions a
  conversation started with until it is compacted, so the rule and the switch count from the next
  new conversation.
- **Every line of every list Claude writes can be answered**: with the pointer on the line its
  number lights up as a button (a bullet becomes ↩), and a click on it quotes the line in
  the box (`> 5. …`) under what is already there, with the cursor two lines below for your comment.
  Click another for the next one; nothing is sent until you send it. The text of the line is only
  text: a double click selects a word, and a link in it opens. Your own message, folded, is shown by your first words
  and not by the line it quotes.
- A story's title is a few words with capitals, joined by dashes (*Fix-The-Login*), six words at
  most — wherever it is written, and whoever writes it. In the title box a space becomes a dash as
  you type; the word you are typing is always finished, and only a seventh one does not start. Older
  titles were put in this form once, keeping their words (a copy of the board was left beside it,
  `k0.db.before-dash-titles`).
- In the title of a new story **⌘↵ is Quick Start** (Ctrl+Enter on Windows), written on the button too; Enter
  alone saves the story and starts nothing. Without a title nothing starts: the box turns red and says so
  under it until one is written.
- Of Claude's steps (*✓ Bash …*) only the last line stays in the conversation; a run of several
  opens into its steps, a step alone opens into what it gave back. Questions, plans and permissions are cards with
  buttons, edged in the colour of what they ask: red for a question, orange for a plan or a permission; answering one moves on to the next by itself,
  and words of your own typed beside a choice go along with it. Enter goes on to the
  next question without an answer, and **Answer** is there only once every question has one: a choice, your
  own words, or both. Once answered, a card of questions
  keeps only its answers, one per line. Long questions wrap. Pictures can be pasted. A long
  answer stays in sight while you write it, and folds to one line.
- Lists write themselves in every box: "- " becomes a bullet, "1. " starts a numbered list,
  Enter — or Shift-Enter — goes on with the list and ends it on an empty line, Tab and Shift-Tab
  move a line in and out by four spaces (a numbered line moved in starts again at 1). A new line is scrolled
  into sight at once.
- A message written while a question or a plan waits is held, in sight, with *Cancel*, and goes
  once the card has its answer; the card stays in sight over the box. Your messages sit on the
  right, Claude's on the left, folded to one line in the same letters as the rest; the 💬 at their
  end opens and folds them. Pictures and files can be pasted in a question's own-words box, or dropped on it, too.
- The **side panel** on the right opens and closes with the panel icon at the end of the coloured
  bar, or ⌘F; it starts closed and stays as you leave it, as wide as you drag its edge. It always
  opens on **Context**, which says three things. How full the conversation is, in tokens, red from
  80%: of the size at which Claude compacts it, which k0 asks Claude Code as soon as it starts
  (until it answers, the tokens alone); *Compacts at 1M*, under it, changes that. How the week's
  allowance is going: what is left, a square for each of its seven days — green for one that took
  less than 70% of its share, yellow up to it, red past it — how much of today's share is gone
  (*Today 0 of 13%*), and the moment it starts again. A day's share is what was left that morning
  over the days from then to the reset; under *Resets* two lines count it **with the weekend** or
  **without it**, and a click picks one for every session. Without it Saturday and Sunday are grey
  until somebody works in them. And Claude's own list of what it is doing, ticked off as it goes. The
  week is cut at midnight; when it begins in the evening, that evening counts with the day after.
  k0 writes down each reading Claude Code gives (`~/.k0/usage/limits.jsonl`, which feeds the Usage
  page too); days with none are estimated from what Claude did in them, and drawn paler. On a story
  the next tab is **Story**: the story from its road — who handed it over and what it handed over
  (below), its epic and how far that has come, the
  stories before and after it, what the epic decided not to do, each a click away — and **Open
  roadmap**. Then **Files**: what Claude changed here, with a search (fuzzy, as in the old k0) and
  two switches, *Only modified* (on at first; off, the list and the search cover the whole
  repository) and *Only documents* (pdf, html, md, txt and the like). A file opens beside the
  conversation, or full width.
- While Claude works, a moving signal beside Send says for how long and what it is doing, from
  the moment the message goes.
- `/terminal` moves the conversation to a terminal, and **Bring here** brings it back.
- `/plan` goes into Plan; `/plan what to plan` goes into Plan and says it. Written while a plan
  waits for its answer, a message is what should change: the plan is turned down with it and
  Claude writes it again. While a question waits, a message waits too, in sight.
- A session left alone for five minutes gives its memory back and wakes when you write in it.
- Typing `/` lists the commands, with what each one does; after `/model `, `/effort `
  and `/autocompact `, what each can be set to, the one in use ticked: a pick is applied at once.
- **Typing `@` lists the other sessions**, open or asleep, found by a few letters of their name or by
  their story's number. Name one in a message (*ask @K42-Fix-Login which port it uses*) and Claude
  writes to it and gets its answer by itself: k0 wakes the other one if it sleeps, in a tab behind
  yours, and passes the messages on even while it works; one with a question or a plan waiting for
  you hears them after your answer. The other session only answers, unless your own words ask
  it for work. After ten messages in all they stop and come back to you; your next `@` starts again.
  It works in an answer to a question too; a name that could be two sessions is said, and the question stays open.
  Ask to close the other one and it checks its story against your decisions and closes, as with Done.
- `/login` signs in again, and the sessions follow.
- **Settings → Shortcuts** lists every key of the window: ⌘ on a Mac, Ctrl on Windows. They
  cannot be changed yet; the scheme they follow is in `docs/shortcuts.md`.
- **What you copy keeps its formatting.** Bold, lists, links and the space between paragraphs go
  with a selection: as formatted text to what takes it (Word, Pages, a mail), and with WhatsApp's own
  marks (`*bold*`, `- line`) to what takes plain text only. A word, a command or a piece of one block
  of code is copied as it is. The formatted text is the Mac's only; Windows gets the marks.
- Every block of code in an answer, in a plan or in your messages has the **copy icon** in its corner;
  once clicked it is a tick for a moment. A block of commands (`bash`, `sh`, `zsh`, `shell`,
  `console`) has **Run** beside it too: it opens Terminal in the session's folder and runs them there,
  without asking (a console's `$ ` is taken off).
- **A file Claude names in `code` is a link when it exists**, by its name alone too: k0 looks in the
  session's folder and in the folders the same message names, then among the files Claude wrote in the
  conversation and those of the repository. When two files fit, the name stays text: a click never opens
  the wrong one.
- **A file clicked in a conversation** opens beside it, half the width, as one opened from Files,
  outside the repository too when it is a text or a picture. A PDF, an Office document, or a web page
  outside the repository opens in its own app; a folder is shown in the Finder.
- In **Plan** nothing asks for permission: the tools Claude uses go ahead as in *don't ask*; only
  its questions and its plan are cards.
- On a question, ↑ ↓ and Enter work as soon as the tab is in front, even when the box does not
  have the cursor.

## Handover between repositories

When a session finds work that belongs to another repository, it does not write a file for it:
`/k0-handover` creates a story on that repository's board with everything the other side needs
(who sends it and why, what is needed, what is already done and decided, how to verify it, what
must not be touched), and draws an arrow from the sender's story to it — the sender waits on it.
The answer is the story itself. You start it from the board, in Plan; **Settings → Handovers**
lets handover stories start their own session as soon as they are created. The session there asks
its questions about the context to the sender's session while that is open, and brings you only
the choices that are yours; at the end it tells the sender what it did. They talk through the
Logs of the two stories, each session watching its own, so what was said stays on the board. The
sender listens for two hours at a time; later than that, or with the sender closed, the questions
come to you.

Both stories show the handover, first thing under **Story** in the side panel: **HANDED OVER BY** on
the one that got the work, **HANDED OVER TO** on the one that sent it, the open ones first, each with
the colour of its note and its repository. A click goes to the other session, with Story in
front there too, so a click comes back; a story that is done opens on the board.

k0 has to be running: without it nothing is handed over.

## Versions and updates

The version is in the workspace's `Cargo.toml` and is shown in the settings; `CHANGELOG.md` says
what each one changed. k0 looks for the latest release in the public repository of the downloads
(`K0_UPDATE_REPO`, by default `alessio-ragni/k0-releases`, which has no code: this one is private) when it starts and every hour, downloads a
newer one (`k0-X.Y.Z-macos.zip`) into `~/.k0-desk/updates/`, checks its signature — on Windows it is the
installer, `k0-X.Y.Z-windows-setup.exe`, into `%LOCALAPPDATA%\k0-desk\updates\`, checked against the SHA-256 GitHub
gives — and says
**Update k0 (X.Y.Z)** in the tab bar, with the version it installs, or **Restart to Update** in the k0 menu, which says **Check for Updates…** (and looks at once) while nothing is waiting; **About k0** opens What's New, with the version in use: with no session at work it updates at once; with some, it asks —
*Wait* (until they finish) or *Update now*. Either way the running app is kept in `~/.k0-desk/updates/previous/`,
the new one takes its place — `~/Applications/k0.app` once installed — starts, and reopens every
tab on its conversation. A tag `vX.Y.Z`
makes `.github/workflows/release.yml` build the Mac's zip and the Windows installer, try them, and publish the
release when it has both: a version comes out for the two together, or not at all. The Mac's is signed with a
Developer ID certificate, after Apple has checked the app, so macOS opens it without a warning
([docs/mac.md](docs/mac.md) says what that takes). The release is made in `k0-releases` and in this repository,
where k0 up to 1.4.0 looks.

k0 is closed: [LICENSE](LICENSE). The app carries the names and licences of what it is made with in
`THIRD-PARTY-LICENSES.txt`, written by `scripts/licenses.mjs`, which stops a build that has a part whose licence
does not allow a closed app.

On Windows the installer puts the new one in place, with nothing to see: it waits for k0 to be gone, and
starts it again. When it cannot, the k0 of before opens again and says so; `updates\install.log` says why.

Two commands of this repository do all of it. **`/release-dev`** prepares the next version on this
Mac alone: changelog, number, the site's pages, every check, the push of the `release-candidate/…`
branch, the build behind *Update k0*, the site on localhost. **`/release-public`** sends it to
everybody, after one yes: `main`, the tag, k0-board.com. `main` is what is out; work lands on the
candidate. Before a push, `scripts/private-check.sh` looks for keys, home folders, addresses and the
names listed in `~/.k0/private-words`, which stays out of the repository.

A build of your own goes the same way: `scripts/mac-app.sh --install` with k0 running does not
touch the app in use, it leaves the build in `~/.k0-desk/updates/local/`, and within ten seconds
k0 offers it as **Update k0**, which reopens every tab. `--now` installs over the running app anyway.

**k0 Dev** is for trying a build before k0 gets it. A yellow bar across its top says so, so it is
never taken for k0. `scripts/mac-app.sh --dev` builds the same
program as *k0 Dev* (`~/Applications/k0 Dev.app`, a *DEV* mark by its ⌘0 tab), closes the one
open and starts it again, minimized: a click on its icon brings it up (`--front` opens it in front). It shows k0's board — the same server, database and stories — and never
runs a server of its own; it keeps its own tabs (`~/.k0-desk-dev`), has no Dictate, no updates,
no menu bar and no notifications, and takes no orders for the stories' sessions. **It never starts
a Claude of its own**: every Claude process has its own copy of the conversation, so a second one on
the same session would go its own way (tried: two processes resumed together see nothing of each
other, and the transcript forks). Every session it opens is *connected* to k0's instead: it shows
the conversation as k0 has it, live, line by line, and whatever is done in it — a message, an
answer to a question, a permission or a plan, Stop, the mode, the model, the effort — is sent to
k0, which does it on the session's tab as if it had been done there, opening and waking that tab
first when it has none. With k0 not open, the session is read only and says so, and connects
again by itself when k0 comes back.

**Trying k0 without a window.** `cargo run --release -p k0-desk --example trial -- steps.json` draws
k0 Dev's window in memory over the k0 in use, does every step in the file, checks what has to be seen
and takes a picture of each; with a story's number it writes them on its UAT. Nothing comes up on the
screen and nothing is changed (`K0_ONLY_LOOKS`). The top of `app/examples/trial.rs` has the file's form.

**One Claude per session, every other app connected to k0.** The session runs in one place: k0,
on the Mac. Any other app — k0 Dev today, a phone or another computer one day — listens to
`GET /api/session/:id/stream` and sends through `POST /api/session/:id/send` (see
`docs/contract.md` §4.6). It is a thin relay: k0 passes on what Claude prints and what is done to
the session, and keeps nothing. With no app connected each line costs k0 one look at a number;
on connecting, an app reads the conversation from disk, is told the cards still waiting and
where Claude stands, and from then on hears everything live. It answers only on this Mac for now:
opening it to other devices is for the mobile app. Its icon is the same key
as k0's in sky blue; `scripts/icons.sh` makes both icons from `assets/icon.svg` and
`assets/icon-dev.svg`. Work goes on from k0's sessions as always; when the build in
k0 Dev is right, `scripts/mac-app.sh --promote` makes it into k0 and stages it for **Update k0**.

## The first time

A k0 nobody has used opens on a page with five lines, in the board's place: Claude Code, the sign-in to it, the k0
account, git, and the folder the projects are in. k0 looks at each by itself every two seconds and the line turns green; only the
first one left has a button.

- **Without Claude Code it stops there** and says so. k0 works through it and does not install it.
- **The sign-in** opens `claude auth login` in a terminal, and from it the browser.
- **The k0 account** is k0 Cloud's, with GitHub or Google, in the browser. k0 is not used without one: until
  it is open the page is in the sessions' place too, and waits, and goes on by itself. Somebody who used k0 before signing in is stopped here once, and
  the stories made until then go up with the account's numbers, with a copy of the board kept in `~/.k0/backups`.
  With no network whoever is in already goes on working.
- **Git** can be done without on a Mac. On Windows it cannot: k0's commands are written for Bash, which Claude
  Code finds in Git for Windows.
- **The folder** is the only thing k0 reads: every folder directly inside it is a project on the board, git or
  not. It is `projectsRoot` in `~/.k0/config.json` and is changed in **Settings → Projects**. A Mac that had k0
  before this was asked goes on as it was, reading the home folder, until one is chosen there.

k0 carries its own `k0-*` commands and puts them in `~/.claude/skills`, where Claude Code reads them; a new
version brings them up to date. One that was there already, or that you changed, is never touched.

## When something is wrong

The bug in the top corner, always there (also in the k0 menu and in Settings), opens **Report a Problem**: a note if
you like, a line on what goes with it, the exact text for whoever wants to read it, and **Send**. Nothing leaves
before. You get a number, T12, and follow it on the page of your requests; with no network k0 keeps the
report and sends it by itself. What goes is technical — versions, how k0 stands with k0 Cloud, what went wrong in
the last 24 hours — and never a conversation, code, a title, a folder or a key:
[docs/problem-reports.md](docs/problem-reports.md).

## On Windows

`scripts/windows/k0.iss` makes the installer with Inno Setup, for the person alone and with no administrator:
`.github/workflows/build.yml`, started by hand, tries it on Windows — installed, opened, updated by itself from a
release made up there, uninstalled — and leaves it among its files; a release carries it. It
is not signed, so Windows can warn before opening it. It is installed by hand once: from then on k0 updates
itself, as on the Mac. k0 1.4.0 could not yet, and needs the next installer by hand.

GitHub's machines have everything on them already, so what is missing on a new computer is not seen there, and
nobody clicks. That is tried on a new Windows 11 in a virtual machine on the Mac, with real clicks and keys and
real Claude sessions: `scripts/windows/vm/vm.sh` drives it, and [docs/windows-trial.md](docs/windows-trial.md) says
how the machine is made and what is tried before every release.

Before it is published
Microsoft Defender looks at it, and one it takes for a threat does not go out. That says nothing certain about the
Defender of somebody's computer, which also asks Microsoft online: when one takes k0 for a virus, the file is
reported to Microsoft as a mistake ([docs/windows-false-alarm.md](docs/windows-false-alarm.md)).

## k0's server, one at a time

k0 carries its HTTP API (`127.0.0.1:4319`, or `K0_PORT`) — the one the skills, the board
and the Dictate helper talk to — on the same database as the old k0 (`~/.k0/k0.db`).

- At launch it looks at the port. **Nobody there**: it starts its own server inside itself.
- **The old k0 there**: it starts nothing and reads the board from the old k0. The board's top
  bar says *Running on the old k0* with a **Switch** beside it. Nothing happens until you press it
  and confirm inside the window; then this k0 stops the old k0's launch agents
  (`com.k0.server`, `com.k0.menubar`), waits for the port to be free, and starts its own. The old
  k0 is not uninstalled.
- **Another k0 app or `k0-server` there**: it is that one's client.
- The settings say which of these is the case. Quitting k0 stops its server.

`cargo run -p k0-server` runs the server alone, without the window.

## Projects, on k0 Cloud

A project is one client: the repositories its requests can land in, and the areas of the
application — the modules — it talks about. A repository belongs to one project only.

Projects are made and changed on the web, at **k0-board.com/app/projects.html**, signed in with the
same account as k0: **New project**, a name, the repositories ticked from the list, the modules
(a name and, if you like, a line on what that area covers), **Save**. Two more settings are there when
you want them: **Extra types**, added to everybody's five for the stories and tickets of that project
only, and the **days** a request waits for the client before it is validated by itself (seven, if you
say nothing). A repository another project
already has is greyed out with that project's name beside it. Nothing about projects is edited in
the app.

The list of repositories comes from your computer: while k0 is signed in to k0 Cloud it sends up
the name and git address of every git repository it lists — never a path, never a file — and
again whenever that list changes. The projects come back down the same way the board's rows do,
within a few seconds, and `GET /api/spaces` lists them with each repository's folder on this
computer. Their modules are what a story's module
is picked from.

In the code a project is a *space*, because *project* already means one repository.

### Its people

**People**, in the same page, is who a client's project lets in. **New invite link** makes a link to
send: it lasts 30 days, lets in whoever has it, as many as they are, and **Turn off** stops it
before. Whoever opens it, signs in with Google and clicks *Join the project* is in at once, with nobody
to approve them, and you get an email saying who joined what. Before making the link you choose what they will see,
*Everything* in the project or *Only their own* requests, and for each person you change it whenever
you like. **Remove** shuts that account out until **Let back in**. A link that is still on would let
the same person in with another account, so Remove asks whether to turn it off too.

They are people of that project, not users of k0: they have no board, and never see a story, a plan,
a repository or somebody else's email. Nothing they wrote is deleted by removing them or by deleting
the project; when one asks for it, [docs/client-data.md](docs/client-data.md) says how.

### The page of their requests

**k0-board.com/app/requests.html** is where they land, and the only page they have. *New request* takes
text, images and PDFs pasted, dropped or picked, the links in the text, a module if they know it, and two
questions: *is it blocking?*, *for everyone or only for you?* If a file does not arrive, the request is in
all the same and only that file is sent again.

The list has three tabs: **Open**, with what waits for their answer on top; **To validate**, what is Online
or Answered; **Done**. A dot marks a request that changed since that person last opened it: its status, title,
type, module, whether it blocks, links, comments or files. What they change themselves does not mark it
for them. On top are the median times of the last 90 days — first reply, taken on, closed — with a
dash where there is nothing to measure. On a request they comment, add files, correct its type and
module, and, whoever they are among those who see it, say *It works* or reopen it saying why. They can
close it until the work starts. Every request has an address of its own.

**Requests** in the menu is the same page for you: every project, every request. You can open one for
somebody else, one of the project's people or just a name, and its history says that you did. Comments
are the one thing you do not write there: they come from k0. Nobody is sent an email about a request.

## Tickets

A ticket is a client's request, and it is not a story: it has a number of its own (**T12**, counted
across the whole account), its own states, and it points at a story only when there is work to do.
Several tickets can wait for one story.

The states are the ones a client reads: *New, Needs info, In evaluation, Accepted, Blocked, In
progress, In release, Online, Answered, Validated, Closed*. With a story behind it a ticket moves by
itself, and never back:

| The story is | The ticket becomes |
|---|---|
| Discussed, Planned | Accepted |
| Working, Review | In progress |
| Done | Online |
| Postponed | Blocked (until the story is taken up again, then at least where it was) |
| Discarded | Closed, unless the work was already online |
| Backlog | nothing changes |

Seven days Online or Answered without a word from the client, or the days its project says, and it is
Validated. A client who reopens one makes it New again, and can close one nobody is working on yet; if the
work has started in the meantime nothing moves, and the history says they asked.

There is nothing to press: for now Claude answers tickets and moves them, through k0's API
(`docs/contract.md` §4.7). The web addresses in what a client writes become the ticket's links by
themselves; the text itself is never rewritten. Names, words and comments stay in k0's database and
in k0 Cloud: a story's file in `.k0/` says only `tickets: [T12 Online]`.

What a client does on their page reaches this computer by itself. It calls k0 Cloud
([docs/client-api.md](docs/client-api.md)), which only ever adds: the rows come down, the rules are
applied here, and the files are kept in `~/.k0/cache/attachments/`. With the computer off the page goes on
working, and shows at once what people did there; only what you and Claude do waits. A k0 Cloud that does
not know tickets yet is no trouble: they stay on this computer, numbered `T~1` until the cloud gives
them their number, and the board syncs as always.

### Tickets and your own programs

k0 sends no email and talks to no chat: a program of yours does, with a key. In *API & webhooks* of a
project, at **k0-board.com/app/projects.html**, **New key** makes one for that project, shown once. With it a
program opens a request, reads it, comments, attaches files, corrects its title, type, module, links and
whether it blocks, and says that it is validated or closed. It cannot choose a status, reopen or delete.

**New webhook** gives an address that is told, signed, when something happens to a request; **Send test**
tries it, and the line under it says how the last one went. One that does not answer is tried again
for a day and then let go, and only that page says so. A program that nobody can reach from outside
reads the same events as a stream. Every call, with a program to start from:
[docs/tickets-api.md](docs/tickets-api.md).

What a program asks for is written on the board by k0, so update k0 on every computer that has the
board before giving a key out: one from before this would read a correction and pass over it.

## Stories from outside, through k0 Cloud

A program of yours can leave a story on the board even while your computer is off. It sends the
story to k0 Cloud with a key, is told its K number at once, and k0 writes the story in **Backlog**
in the right repository as soon as it runs. Nothing starts it. A story sent without a title gets one
from its first words, and its Log says which key left it.

Keys are made and revoked at **k0-board.com/app/keys.html**. How to call it, with an example:
[docs/cloud-api.md](docs/cloud-api.md).

## The menu bar, notifications, Dictate (Mac)

- An icon in the menu bar, filled with the colour of the most urgent session, with the number of
  stories waiting for you. Its menu lists them (a click opens the story's tab), opens k0,
  switches the notifications, sets the power mode (Sleep, Away, Nerd, Driving) and quits.
- A notification when a story moves into Needs answer or Needs approval, unless its tab is the
  one in front. A click opens that story. macOS delivers them only to the installed app.
- **k0 Dictate** — the global dictation key that types into any application — ships inside
  `k0.app` and replaces the old k0's. It is registered only by the installed app, only when it
  serves the board itself, and only with `"dictation": true` in `~/.k0/config.json`.

See [docs/mac.md](docs/mac.md).

## Running it

```sh
scripts/mac-app.sh --install     # ~/Applications/k0.app (an old ~/Applications/K0 Desk.app goes)
cargo run -- <folder>            # straight into a folder (debug, no notifications, no Dictate)
```

Building and testing leave tens of gigabytes behind. `scripts/clean.sh` takes them away and keeps the builds
(`--dry` only says what would go); the next build is made from nothing, and takes longer. Both release commands
end with it.

The app was called K0 Desk before 1.0.0. Its bundle identifier, `com.k0-board.desk`, did not change,
so the permissions and notifications macOS gave it carry over; its program, its folder
(`~/.k0-desk`) and its `K0_DESK_*` variables kept the old name too.

To remove it: delete the app and `~/.k0-desk` (`%LOCALAPPDATA%\k0-desk` on Windows).

## How it is put together

```
engine/   Claude Code without a screen: the messages, the process, the conversation, the history
core/     k0's rules in Rust: stories, epics, decisions, arrows, settings, the .k0/ copy
          (a decision is a rule, out or theme; Postponed and Discarded need a reason; the roadmap
          of a repository and where a story sits are read here; tickets.rs has every rule of a
          client's ticket; journal.rs keeps what went wrong in the last day)
server/   k0's HTTP API on the loopback address, over core (docs/contract.md)
          (services/logbook.rs writes the Log of a story with the smallest model when a step is over;
          services/weight.rs keeps what k0 itself uses, day by day; services/report.rs sends a problem)
board/    the board, drawn natively (Board, List, Roadmap, Tickets); it tells the window what was asked
          through BoardEvent
mac/      the menu bar, notifications, Terminal helpers and k0 Dictate (docs/mac.md)
app/      the window
  desk          the one window: tabs, ⌘ keys, the board's events, the switch
  places        the files of each repository by name, for the links of those named alone
  linked        which sessions sit under which, from the board's arrows: only roots have a tab
  launcher      the one search (⌘K)
  session_view  one conversation     asks      the cards Claude waits on
  pages         Changelog, Usage, What's New, a repository's files
  report        Report a Problem           account   signing in to k0 Cloud
  serving       which k0 serves the port, our server inside the app, the switch as data
  menubar       the icon, its menu and the notifications, wired (macOS)
  settings      theme, font, size     viewer    a file inside the window
  lists         lists that write themselves         update    finding, fetching, installing a release
  context_panel the side panel's Context           week      the week's allowance, day by day
  whereabouts   the side panel's Story
  link          the old k0's orders
probe/    the scripts the first measurements were made with
mobile/       k0 on a phone, a tablet and in a browser, not announced yet: the core they share with the
              window (Rust) and the app (Flutter); docs/mobile/README.md
docs/mockup/  k0 drawn on every device, kept as k0 is: `cargo test` fails when the two part ways
downloads/    the page of github.com/alessio-ragni/k0-releases; the release workflow puts it there with the manuals
site/     k0-board.com: the feature pages, and app/ — k0 Cloud on the web (board, Projects, Requests, Keys, admin, join)
supabase/ k0 Cloud's database: one `records` table of documents, written by the computers and,
          for projects (`space` rows), by the web page; the sync (server/src/services/sync.rs)
          moves rows both ways, and projects only ever come down. Stories left from outside wait
          in `story_deposits` until server/src/services/deposits.rs writes them on the board.
          Tickets are `records` too: a client only adds rows, through the `k0_client_*` functions
          (docs/client-api.md) or, for a program, `k0_ticket_*` (docs/tickets-api.md), and
          server/src/services/tickets.rs applies the rules to them when they come down.
          `k0_ticket_now` says what a ticket is until then. Webhooks leave from here
          (`pg_cron`, functions/webhook), never from a computer. `space_members` and `space_invites` say who a project
          lets in, `client_seen` what each of them has opened. rollback/ has, for the last migrations,
          the script that takes one back: the newest comes off first (the reports of problems, the page of
          the requests, then the API), and tests/rollback.sh tries them in that order
```

Two rules hold it together. **One conversation is never open in two places**: before resuming, it
looks for another process that has it, and a handover waits for the old one to be gone. **The
window never waits**: reading, writing, starting and stopping happen elsewhere.

The owner's decisions behind all this, in Italian: [docs/rust-port.md](docs/rust-port.md).

## Testing

```sh
cargo build -p k0-engine --bin fake-claude
cargo test --workspace -- --include-ignored
node scripts/contract/diff.mjs        # old k0 and the Rust server, call for call (docs/contract.md §10)
```

Nothing above needs Claude, a real k0 or the network. `app/tests/window.rs` drives the real window
with clicks and keys, headless, against a stand-in Claude and a stand-in k0 on a random port; the
embedded server is started on a scratch port and a scratch `K0_HOME`. `K0_DESK_SHOTS=<folder>`
keeps a picture of every step, light and dark; `K0_DESK_ONLY=<words>` runs only the tests whose
name holds them. The top of that file says how to take the same tour with the real Claude Code.

`K0_DESK_LIVE=<port>` tours the window against a live `k0-server` you started yourself on scratch
paths, with every effect kept inside:

```sh
HOME=/tmp/k0s/home K0_HOME=/tmp/k0s/k0 K0_CONFIG=/tmp/k0s/k0/config.json \
  K0_RUNNER=sandbox K0_CLOUD=off K0_PORT=47123 cargo run -p k0-server
K0_DESK_LIVE=47123 K0_DESK_LIVE_NOTE=<id of a note with arrows> \
  K0_DESK_LIVE_FILE=<a .md under a repository> K0_DESK_LIVE_START=<story id>:<its folder> \
  cargo test -p k0-desk --test window
```

## What it cannot do yet

- The server inside answers every route of old k0's API; what it does differently on purpose, and
  what is not ported (Linux, the web board), is in
  `docs/contract.md` §10–12.
- Mods do not draw here, `k0-links` and the status line included. `!` to run a shell command is
  not there.
- How permissions and questions are asked is not documented by Anthropic and can change with any
  update of Claude Code.
- Before this goes to anybody else, ask Anthropic whether a window like this one may use a person's
  own Claude plan.

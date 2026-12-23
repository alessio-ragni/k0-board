# Changelog

What is different for somebody using k0, version by version. This k0 starts at 1.0.0, after the
old k0's last version (0.14.0), so the two can take turns on the same board without going
backwards.

## [Unreleased]

### Changed

- **The files Claude names are links, even without their folder.** `notes.md` alone is enough: k0 finds it in a
  folder named in the same message, among the files Claude wrote in the conversation, or in the repository. If two
  files have that name it stays text, so a click never opens the wrong one.
- **A text or a picture outside the repository opens beside the conversation**, like the others. PDFs, Office
  documents and web pages out there still open in their own app.

### Changed

- **You answer a question in the same box you write a message in.** `@` lists the other sessions there too, and Claude
  really writes to the one you name. A picture has its thumbnail, its × and, with a double click, the pen. A file held
  over the box lights it up. The same on the reason for a No to a permission. On the phone, the tablet and the web the
  lists under `/` and `@` open in your answers as well.

### Fixed

- **A `/` in the reason for a No to a permission** opened a list nobody could see, which took Enter and the arrows.
- **A picture that cannot be kept for Claude is said**, and the answer waits. Before, it was left out in silence.

## [1.5.0] — 2026-12-23

When something in k0 goes wrong, one click tells us, with the technical details added for you and shown before they
leave. k0 now asks for your account the first time and is not used without one. The Mac opens k0 without
objecting, and k0 on Windows updates itself.

### Added

- **On Windows k0 updates itself, as on the Mac.** It looks for a new version when it starts and every hour,
  downloads it, checks that it is the very file that was published, and shows **Update k0**. Press it: k0 closes
  and opens again by itself, with every tab as it was. If the new version cannot be put in place, the one you had
  opens again and says so. k0 1.4.0 does not know how to do this yet, so on Windows the next version is
  installed by hand one last time.
- **Report a problem in one click.** A small bug is always in the top corner of the window, and in the k0 menu and
  Settings too. Write a note if you like and press Send: k0 adds the technical details by itself. You can read
  exactly what goes before it does, and nothing goes unless you press. No conversations, no code, no titles, no
  folders. You get a number and follow it on the page of your requests. With no network, k0 keeps it and
  sends it later.
- **⌘↵ in the title of a new story is Quick Start** (Ctrl+Enter on Windows), so a story starts without reaching for
  the mouse, and even when a floating window of another app sits on the button. Enter alone still only saves it.

### Changed

- **k0's downloads have a page of their own**, github.com/alessio-ragni/k0-releases, and from this version k0 looks for
  its updates there. k0's code is no longer public. What k0 is made with, and under which licences, is in a file inside
  the app.
- **A new version comes out for the Mac and Windows together**, or it does not come out. Until now the Mac's could
  be there with nothing for Windows.
- **On a Mac, k0 opens without macOS standing in the way.** It is signed by its developer, Alessio Ragni, and
  checked by Apple before it comes out; until now macOS refused it at first and you had to insist. The first
  update to a signed version makes macOS ask once more for the Microphone and Accessibility, if you dictate; the
  ones after it do not.
- **k0 for Windows is looked at by Microsoft Defender before it comes out**, and a version it takes for a threat is
  not published. It is still not signed, so Windows can warn before opening it, and the antivirus of a computer can
  still be wrong about it: tell us, and we report the mistake to Microsoft.
- **k0 is used with a k0 account, and asks for it the first time.** Until now it could be used without one. You
  sign in with GitHub or Google, in the browser, and k0 goes on by itself once the account is open. Who used k0
  without one is asked once: the stories already there go up, may get new K numbers, and a copy of the board is
  kept first. If you are signed in already nothing changes, with no network either.

### Fixed

- **On Windows k0 opens on every computer.** On one where no other program had put Microsoft's C library, it
  stopped before its window with “VCRUNTIME140.dll was not found”. k0 now has it inside.
- **On Windows the tabs can be clicked.** With a tab open, a click on another did nothing, and neither did its ×,
  its star, **+N more** or the update button: Windows took it for somebody moving the window. The window is still
  moved by the empty part of the bar.
- **Effort and Model stay in their place with the side panel open.** In a narrow window they ended up over the panel.
- **On Windows k0 says Ctrl, and Windows**, where the search and the Settings still said ⌘ and “the Mac”.
- **On Windows a session starts when Claude Code was installed with npm.** It stopped at once with “batch file
  arguments are invalid”. The summaries and the log k0 asks Claude for did not come either, for the same reason.
- **On Windows the bar says the branch of the folder Claude goes to**, when Claude writes that folder the way Git
  for Windows does (`/c/work/shop`).
- **On Windows closing a session leaves nothing of it running**, when Claude does not go by itself within six seconds.
- **A story without a title says so where the title goes.** The box turns red, with the reason under it, until
  you write one. Until now a line at the bottom of the board said it for four seconds and was easily missed.
- **The bar says the branch Claude is really working on.** When a session worked on another branch, in a copy of
  the repository made by hand, its bar still said `main`. Now it has the branch of the folder Claude writes in, with
  the red *worktree* label beside it, and the phone, the tablet and the web have the same branch. Going into a plain
  subfolder no longer brings that label up.
- **Signing in ends on a page that says so.** The browser used to stop at “Not found”, although it had worked.
- **The Usage page puts a price on the newest models.** Opus and Sonnet 5.6, Opus, Sonnet and Haiku 5.5, and
  Fable 5.2 had none, so what they would have cost at API prices was left out. Now they are counted at the prices
  Anthropic published on 23 December 2026, and Haiku 5.5 costs five times as much for a message over 100,000
  tokens, as it does on the bill. A model k0 does not know yet still has no price, never a price of zero. Checked
  by the tests, not yet on the page itself.

## [1.4.0] — 2026-12-21

k0 can be started from nothing: it says what is missing, asks where your projects are, and has an installer for
Windows. A screenshot no longer needs words to say where to look: you draw on it, or point at things while you
speak. A session is renamed from its own tab, the sessions a conductor drives sit in a row under it, and the bar
over the board is one thin row. In the car, you talk with k0. The number 1.3.0 was only tried and never came
out: what it had is here.

### Added

- **The first time, k0 says what is missing.** A new k0 opens on a short list: Claude Code, your account, git,
  the folder with your projects. It checks each by itself and goes on when it is there; only the first one left
  has a button. Without Claude Code it stops and says so, since k0 works through it. Who already uses k0 on a
  Mac does not see it.
- **You choose the folder your projects are in**, and k0 reads only that one: every folder inside is a project on
  the board, with git or without. Until now it went through your whole home folder. It is changed in Settings,
  under Projects; on a Mac that already had k0, everything stays as it was until you choose one there.
- **k0 brings its own commands.** Plan, Work, Done and the others send Claude Code commands that a new computer
  did not have, and nothing happened. Now k0 puts them there and keeps them up to date. One that you already
  had, or changed, is left alone.
- **An installer for Windows**, with no administrator needed. It is not signed yet, so Windows warns before
  opening it, and a new version is installed by hand.
- **Linked sessions sit under their root, with one tab.** A conductor of Ultrawork, a session that handed
  work over, or any story that waits on others keeps its tab; the sessions it waits on leave the strip and
  show in a row under its bar, each with its state. A click brings one in front in the same tab, ✓ closes
  its story as its own Done does, and the conductor's tab takes the colour of whichever of them needs you
  most. Found in the search, one opens in its conductor's tab, and after a restart everything is back where
  it was.
- **What you say on the phone is never lost.** It is kept on the phone first and goes to the Mac while you
  speak. If the Mac does not answer, the recording stays on the phone, even with the app closed, and is sent
  by itself when the Mac is back; its words land in the box you said them for. What you write in a box also
  stays on the phone until it is sent.
- **The repository of a new story is one line on the phone**, already on the one you named while speaking,
  and changed with a tap.
- **k0 Mobile is updated with k0.** Preparing a new version also puts the app on every iPhone and Android
  device the Mac reaches, by cable or on the same Wi-Fi, and says which ones got it.
- **An icon for each type of story**: Bug, Feature, Change, Question, Chore. A note shows the icon alone, and
  its word when you stop the pointer on it.
- **What k0 itself adds to your use of Claude, day by day.** Usage had one figure for the week; now there is a
  bar for each of the last fourteen days, a line at the 1% k0 wants to stay under, and what weighs most first. It says
  which figures are what Claude Code wrote down and which are worked out from the length of a text. The
  days stay even when the old conversations are gone.
- **The Log of a story writes itself.** When Claude finishes a step of its list, k0 has the smallest model write
  two or three lines: what is done and what is left. It happens outside your conversation, at a
  small part of what it cost before, and what it uses is counted in the figure above.
- **Change a session's name from its tab**: double-click it, write, Enter. The number stays, and the new name
  is on the board and wherever the story is named. Esc leaves it as it was. Nothing has to be closed, and
  Claude goes on working.
- **The pictures of a UAT say where to look.** A red number on each thing that matters, three at most, with a
  thin line round it, and below the picture what each number is. They are cut closer too.
- **A block of commands can be run from where it is written.** Beside the copy icon, a block of terminal
  commands in a conversation has Run: it opens Terminal in the session's folder and runs them there at once,
  without copying and pasting.
- **Draw on a picture before you send it.** Double-click a screenshot in the box and it opens large: draw with
  the pen, in five colours, or click on a thing to point at it. Every mark gets a number by itself and a note of
  its own, written or dictated. Claude gets the picture with the marks on it, and what you said of each.
- **Speak and point.** With k0 Dictate listening, click on the picture while you talk: the words land in the box
  with the numbers where you clicked, *this header (1) lower, and here (2) only the icon*. It goes on across several
  screenshots, in one breath. On the Mac only: on Windows there are the pen and the written notes.
- **A `/` opens on the commands you use most.** The five you gave most often in that repository in the last
  seven days come first, over a thin line, so `/` and Enter does the one you always do, and the arrows reach
  the others. Each repository has its own five, the same in all its sessions, and what you did before this
  version counts too. From the first letter you type, the list is the one you know. On the phone as well.
- **You talk with k0 in the car.** It no longer only reads lists out: you say what you want in your own words, in
  Italian or English, and it answers, opens a session, passes on what you said or makes a story. Whatever changes
  something still waits for a clear yes, and *stop* silences it at once. Tried with spoken phrases over a noise,
  and not yet on the road.
- **The same in the app, under Drive**, on an iPhone, an Android phone or a tablet: the car's screens, large, for a
  car without CarPlay. The screen stays on until you leave it.

### Changed

- **Opening a story costs Claude less.** Planning, working, checking and closing already know the story
  as they start, instead of stopping to ask for it. What you see does not change. It takes effect in
  conversations started after the update.
- **The k0 tab is always filled**: dark on the light theme, light on the dark one, like the Update button. On
  the board a thin line of the same colour runs under the tabs.
- **The bar of the board takes half the room.** The states are in one menu and the types in another, which stay
  open while you switch as many as you like. Of the four power modes you see the one in use, and change it
  from there. RAM and CPU are on one line; after how long a forgotten terminal is closed is under the pointer.
- **Kanban is called Board.**
- **Changelog and Usage are in the k0 menu**, at the top of the screen, and no longer in the bar.
- **The repository is picked in the title of Roadmap and Tickets**, the two views that need one. Board and List
  always show them all.
- **The pictures are turned by hand**, with two buttons and nothing else: **< 1/12 >**. Nothing moves by
  itself any more; ← and → on the keyboard do the same.
- **A file of the session's repository opens beside the conversation.** Clicked in a message, a plan or a
  UAT, it is shown at half the width as one opened from Files, instead of in another app. A file outside the
  repository, a PDF or an Office document still opens in its own app, and a folder in the Finder.
- **The copy button of a block of code is its icon alone**, its name under the pointer; once clicked it turns
  into a tick for a moment, so you know it copied.
- **A click on a small picture over the box no longer takes it out**: the × in its corner does.

### Fixed

- **Answer is there only when every question has its answer** — a choice, your own words, or both. Until now
  it lit up at the first one, and the questions you had not reached went to Claude as *not answered*. Enter,
  or a click on a choice, takes you to the next question still without an answer, even one you had skipped;
  with none left, Enter sends. The same on the phone, the tablet and the web.
- **A `/` in your own words on a question opens the list of skills and commands**, as it does in the box under
  the conversation: the arrows move in it, Tab or Enter put the one picked in your answer, Esc puts it away.
  It offers only what Claude reads in an answer, not the settings, and picking one sends nothing. Until now
  nothing opened there, and a skill's name had to be typed whole.
- **The tabs with a star come back when k0 is opened again**, in their places and with their ⌘1, ⌘2, ⌘3,
  asleep until you write in them. Until now the star was kept, but the tab came back only after an update.
- **The star is only on the tab in front.** In 1.2.0 every tab showed an empty one, and fewer names fitted
  in the bar. Now you go to a tab to give it a star, or to take it away. A tab that has one still shows it
  when you are elsewhere, and a click there only opens the tab.
- **With the weekend or without it: the one in use is in bold**, with no grey box round it. The other is
  underlined under the pointer.
- **A story no longer shows up in two tabs.** When a second session took a story — say the first was
  opened in the wrong repository and you started again in the right one — the first tab stayed open with
  the same key, its Claude still running. Now the old tab closes by itself, the story stays with the new
  session, and if that session works in another repository the story moves there with the same key and
  leaves the other board. A tab that only ran `/clear` is left alone. Tried in a
  k0 of its own, with a stand-in for Claude: taken from another repository, and started again.
- **k0 for Windows can be built again, and works with Windows' own paths.** Parts of k0 written for the
  Mac alone — local midnight, private files, ending a process, Dictate — stopped the trial copy for Windows
  from being made; on Windows they now do the same with what Windows has, and Dictate stays off there. A
  repository on a drive such as `C:` could not have stories, its files could not be opened or printed to
  PDF, and it was named by its whole path; all of that works now. k0 Mobile does not reach a Windows
  computer yet. On the Mac, a repository reached by another spelling of the same folder is recognised.
  Checked by building it and by the window's tests run on Windows, not yet tried on a Windows screen.
- **On Windows, no more black windows that open and vanish.** They were the small programs k0 runs in the
  background every few seconds. The times on the board are those of the computer's clock, too. Checked with
  k0's tests on Windows, not yet by somebody in front of a screen.
- **A long answer in your own words stays in sight while you write it.** Before, the box grew under the edge and had to be
  scrolled by hand. Folded, it is one line inside the card, and no longer runs off its side.

## [1.2.0] — 2026-12-17

A story has one colour wherever you see it, so a glance says where you are needed. What a session is
costing you is beside the work: how full the conversation is, how much of the week is for today, what
Claude is doing. Sessions talk to each other, hand work over between repositories, and one
that stops halfway says so. What your clients ask for has a place of its own, beside the stories.
What Claude writes can be answered line by line, and copied out with its formatting.

### Added

- **Give a star to the tabs that matter today.** Every session's tab has a star on its left: click it and
  the tab goes next to k0, after the ones already starred, and stays there. It no longer moves when its
  colour changes or when you scroll the others. Click again and it goes back among them. Stars are still
  there after a restart.
- **How much of the week is for today.** Context says it under the squares — *Today 0 of 13%* — and
  works it out again every morning from what is left: after a heavy day the share of the next ones is
  smaller. Days to come show the share they will have. Below *Resets* there are two ways to count,
  **with the weekend** and **without it**: a click picks one, in every session, and the colours follow
  it. Without it Saturday and Sunday are grey, until you work in them.
- **A UAT leaves pictures.** Every step Claude tries has one, cut round what it is about, small under the
  step. **▶ Play** shows them one after the other, each with what was done, what had to be seen and how it
  went; space stops, ← and → turn the page. They are on this computer only and go 30 days after the
  story is closed. After work that changes something you can see, Claude offers the UAT; it never
  starts by itself.
- **What k0 itself uses**, on the Usage page: the share of what Claude used in the last seven days that
  would not be there with Claude Code alone, and what it is made of.
- **Drag a file into a session.** Let it go anywhere on the conversation: its name goes in the box, and you
  carry on writing. Claude gets where the file is and opens it by itself. Several files together and folders work too, and
  so does a file copied in the Finder and pasted with ⌘V. A picture goes in as a picture, as when you paste it. Dropped on
  the words of your own on a question, it goes there. The file is not copied: leave it where it is until Claude has read it.
- **A UAT that Claude does, under the story.** For big work, Claude writes what to try, step by step, and
  then tries it: it opens the browser, waits for you to sign in, plays two people when it takes two, and
  writes what it saw. It used to be a file you scrolled and went through by hand. Now it opens beside the
  conversation as a list to tick, at the first step left; a part that is over closes, what Claude does
  shows up by itself without moving what you are reading, and a click on a step's number quotes it in
  the box. You are asked only for what it cannot do, and nothing is written before you accept the risks.
  **UAT** is in the list beside Next, ⌘⇧T; it never starts by itself. On the Mac only, for now.
- **Sessions talk to each other.** Type `@` and pick another session from the list, by a few letters of
  its name or its story's number: *ask @K42-Fix-Login which port it uses*. Claude asks it, the other
  one answers, and they go on until they are done, without you carrying messages. A session that sleeps is
  woken, in a tab behind yours. The other one only answers, unless you wrote that it should do the
  work. After ten messages they stop and come back to you. You can also ask to close the other session:
  it checks its story against what you decided, then closes it. On the phone the name has to
  be written whole: the list is not there yet.
- **Tickets: what clients asked for, beside the stories.** A ticket is the request as the client sees
  it, with a number of its own (T12), its own states and its links, comments and files. It points at
  the story that does the work and moves with it, never back: planned, it is Accepted; being worked
  on, In progress; done, Online. After seven days without a word from the client, or the days you choose
  for the project, it is Validated. Its history says who did what, by name.
  **Tickets**, the fourth switch on the board, lists them, and a story's panel shows its own. They are
  only to read: Claude opens, answers and moves them.
- **A page where your clients send requests and follow them.** On k0-board.com, whoever you invited
  presses *New request*, writes, pastes a screenshot or drops a file, and says whether it is blocking.
  The list has three tabs, *Open*, *To validate* and *Done*, with filters, a dot on what changed since
  they last looked and, on top, how long things usually take. On each request they answer, say *It works*
  or why it does not, and close what they no longer need until the work starts. You have the same page,
  under **Requests**, and can open one for somebody who told you by phone. In English only for now, and
  nobody is sent an email about it.
- **A project's own types, and its own days.** In Projects you can add types to Bug, Feature, Change,
  Question and Chore, for that client's stories and tickets only, and choose how many days a request
  waits before it counts as validated.
- **Invite your clients to their project.** On k0-board.com, Projects now has its *People*: make a link,
  send it, and whoever opens it, signs in with Google and clicks *Join* is in, without you approving anybody. It
  lasts 30 days and you can turn it off before. You choose whether they see everything in the project
  or only their own requests, change it for one person at a time, and remove somebody: if a link is
  still on, you are asked whether to turn it off too, since with another account it would let them back
  in. An email tells you who joined. They have no board and never see your stories.
- **Your programs can work on your clients' requests.** On k0-board.com, each project now has *API & webhooks*.
  Make a key, and a program of yours opens a request, reads it, comments, attaches files, corrects it,
  and says that it is validated or closed. Add a webhook, and an address of yours is told when a request
  arrives, moves or gets a comment, with a signature to check and a button to send a test. If the address
  does not answer, k0 Cloud tries again for a day, then lets that message go; the page says how the last
  one went. Emails and chat messages are still yours to write: this is what you build them on. Update k0
  on all your computers first: an older one would miss what your programs change.
- **A session that stops halfway turns red.** When something closed its Claude in the middle of the
  work, the tab went white, like one asleep, and you had to find it yourself. Now it says
  *Stopped*, in a red stronger than a question's, goes before every other tab, and the Mac tells
  you, once even when many stop together. It stays red until you go back to it, after an update of
  k0 too. One that was waiting for a command or an agent in the background counts as well: it used
  to end without a word.
- **Resume**, by the box of a session that stopped: Claude checks what was left half done and
  carries on from there. Nothing starts again by itself.
- **Who handed the work over, and to whom, beside the conversation.** When a session hands work to
  another repository, both stories now say so, first thing under **Story** in the side panel: the
  other story, in the colour of its note, and its repository. A click takes you to its session and a
  click brings you back. The handovers you already have show up too.
- **One repository at a time in the search.** ⌘K now shows, under the box, the repositories with
  sessions open and how many each has: *k0 (14)*. Click one and the list keeps only what is its own,
  also while you type; click it again for everything.
- **A type and a module on every story.** The type says what kind of work it is — Bug, Feature,
  Change, Question or Chore — and the module which area of the application it is about, taken
  from the list of the project its repository is in (a repository in no project has types but no
  modules). Both show at the foot of the post-it and in the List, are picked in the story's
  editor, and filter the board: a pill per type, which can be switched off together like the
  status pills, and a menu of modules, both remembered. The skills that make stories choose them
  by themselves; you correct them on the post-it.
- **What you copy keeps its formatting.** Select part of a conversation, ⌘C, and the bold, the lists
  and the space between paragraphs are still there in Word, Pages or a mail, and in WhatsApp, which
  gets its own marks. A word or a command is copied as it is. On Windows, the marks only.
- **Answer a line of a list by its number.** With the pointer on a line Claude wrote, its number
  lights up as a button (a bullet becomes ↩): a click quotes the line in the box, ready for your
  comment, and nothing is sent until you send it. The text of the line is only text: a click or a
  double click on it selects.
- **A piece of work ends with what was done and what is left for you**, as one numbered list, so a
  session you come back to hours later is read in a moment. It counts from a new conversation;
  **Settings → Closing summary** switches it off.
- **Stories from outside.** A program of yours can leave a story on the board with a key, even
  while your computer is off: it gets its K number at once, waits in k0 Cloud, and lands in Backlog
  in the right repository when k0 runs. Keys are made and revoked on k0-board.com/app/keys.html;
  docs/cloud-api.md says how to send one.
- **Context, the first tab of the side panel**: how full the conversation is, in tokens, measured on
  the size at which Claude summarises it; what is left of the week, with a square for each of its
  seven days, green for a day well within its share, yellow for one close to it, red for one past
  it; and Claude's own task list, ticked off as it goes. The panel always opens on it. **Info** is
  now called **Story**.
- **One button for a story's next step**, beside Mode: *Next: Plan* until there is a plan, *Next:
  Work* after. Its ▾ lists Discuss, Plan, Work, Ultrawork and UAT in order, with a line on each. It no
  longer disappears as soon as the session starts.
- **Handover between repositories, as stories.** A session that finds work belonging to another
  repository hands it over with `/k0-handover`: a story on that repository's board with all the
  context, an arrow from the sender's story to it, and the story as the answer. The session that
  works it asks the sender's session first and tells it what it did at the end. The two
  talk through the Logs of their stories, each session watching its own. **Settings →
  Handovers** lets those stories start their own session, in Plan; off by default.
- **`/effort` and `/autocompact` show what they can be set to**, as `/model` did, with the one in
  use ticked; a pick is applied at once. Any other command that takes something says what while you
  write it.
- **Where Claude compacts**, under the tokens in Context: *Compacts at 1M*. Click it to change it.

### Changed

- **Verify, Done and Next take along what you were writing.** They still go at once, but the words in
  the box go with them, in one message that ends with the command; before, the command left alone and your
  words stayed behind. Verify and Done also say which story they are for. The same holds for the
  steps in the list, for their keys, and on the phone, the tablet and the web.
- **The *Update k0* button says the version it brings**: *Update k0 (1.2.3)*, so you know what you are
  about to install without stopping on it, also when you built it on your own Mac. You see it from the first update after this version.
- **The command is always in sight in your message.** A message of yours is folded to a line; when it
  ends with a command such as `/k0-verify K42`, the line now shows it whole, however long the words before it.
- **A title can have six words**, where it had four: a story's, an epic's, and the one k0 makes by
  itself. A seventh is refused, never cut. Names longer than 60 characters are no longer cut in the middle
  of a word.
- **An epic is named like a story**: a dot in the colour it has on the board, its whole name, and a click
  that opens it. In the Story column, in a message — where it was a number that led nowhere — and in ⌘K.
  What was left for later is a click away too.
- **⌘1 to ⌘9 are the starred tabs, and only those.** They used to follow the order of the tabs, so the same
  number kept opening a different session. The other tabs have no number any more.
- **k0 takes less of your week.** The descriptions of its skills, read with every answer, are a third of
  what they were; a skill reads its story in one call instead of two or three; what it writes on the
  board goes along with the work.
- **A story has one colour, everywhere.** The colour of its note on the board is now the colour of its
  tab, of the dot beside its name in a message, in **Story**, in ⌘K, under an `@`, in List and in
  Roadmap, on the phone too. Before, the same story could be yellow on the board, blue in a message and
  white in its tab. Red asks you something, orange waits for a yes, yellow is your turn, blue is at
  work, grey is not begun, green is done. A postponed story is violet and one not to be done is black,
  with no word beside them.
- **A session asleep keeps its story's colour** instead of turning white: you still see that it is your
  turn. Its bar says *Asleep*.
- **The Story column says where a story stands with its colour**, first thing, not with a word under the
  name. The name is a link as in the messages, and under the pointer it is there whole.
- **⌘⌥← takes you back to where you were, ⌘⌥→ forward again**, as in a browser: a session, the board,
  Settings or another page. They used to go round the tabs in the order they were opened, which is not
  the order you see. They were ⌘⇧← and ⌘⇧→, which select to the start and end of the line again, as in
  any Mac app; on Windows, Ctrl+Alt and the arrow.
- **A plan or a permission is orange, a question is red**, in the tab, the bar and the box of a
  session too, as on the board. The tabs put the red ones first, then the orange ones.
- **A button looks like a button.** *Next question* was white with an outline, like the choices above
  it: now it is black, and every other button that was white is grey. White with an outline is only
  for what you pick or write in.
- **The dark board is navy**, like the sessions; it was brown.
- **A session that asks you something says *Needs answer***, the word the board uses.
- **k0 is drawn on every device in one place**, for whoever works on k0: the Mac, the phone, the
  tablet, the web and the car, kept the same by the tests. Nothing to see in the app yet: the phone
  app will be built from it.
- **A story named in a conversation shows how it stands now.** Its dot changes colour, and its name
  changes, as the story does on the board, in the messages already written too.
- **A story's name is no longer said twice.** When Claude writes the key and then the name
  (*K42 · Fix-It*), only the link with the whole name is left. A different name stays.
- **The board is written in the app's own font**, smaller, and a repository's name is never cut.
  Over a column there is the number of its open epics and one mark without a number: a dot for
  changes, an arrow for commits not pushed, a tick. Notes no longer carry it.
- **The mark opens every file of the repository**, the changed ones first, with a search and *Only
  modified*.
- **Settings is a tab**, white and with its ×, opened with ⌘, or from the k0 menu; it is no longer
  a button on the right. Its first line is the version, with **Check for Updates**.
- **The k0 menu says where the update stands**: *Check for Updates…*, then *Restart to Update* once
  one is downloaded. *About k0* opens What's New, and the last item is just *Quit*.
- **Every tab shows its whole name**, and is as wide as it needs. When they do not all fit, the
  mouse wheel over them scrolls them, and going to one brings it into sight; *+N more* counts those
  out of sight. Update is never pushed off the window any more.
- **What's New shows the latest version**, the earlier ones behind a button, and Claude tells you
  what is different for you only when you press *Explain the differences*.
- **Copy, on a block of code, looks like a button**, with its icon.
- **A click on a session's tab puts the cursor in its box**, and so do ⌘1…⌘9 and ⌘⌥← ⌘⌥→.
- **The bar of a session says the branch too**: `k0/main`, the repository and the branch it works
  on, read again as it changes.
- **A command clicked in a conversation goes into the box with a space after it**, so the list of
  commands does not open over it.
- **`/k0-plan` discusses a story nobody has discussed**, instead of sending you to `/k0-discuss`.
- **k0 writes down how the week is going by itself**: the Usage page's weekly line had stopped
  for those who work in k0's window.

### Removed

- **Bring everything here**, the button in the search that moved every session from the terminals
  into k0 at once. Opening a story that runs in a terminal still brings that one here.
- **The buttons of the skills used recently**, at the bottom of a session, and the percentages of
  the context and of the week outside the side panel.

### Fixed

- **Clicking a command no longer wipes what you had written.** It goes in the box after what is there, and
  so does the next one you click: two or three commands can go in one message. Clicked twice, a command is
  written once.
- **The Changelog page says when each commit was made.** It said *1 Jan 01:00* for all of them.
- **A permission to give is orange on the board too**, as in its tab, and no longer red like a question.
  A session that stopped halfway is strong red on its note as well.
- **A finished story opens when you click its name** in a conversation or in the side panel. It did
  open, but on the board behind, so nothing seemed to happen.
- **A session remembers its effort and its model**: they went back to the defaults each time k0
  restarted or the tab was opened again. They are kept for each session, and one session's pick is no
  longer shown on another in the same folder.
- **The size of the conversation is the real one from the start**: it said *of 200k* until a turn
  ended, then jumped to 1M.
- **The files of a repository were missing from its page**: only changed documents and settings were
  listed, so a repository with changes could say *Nothing changed*.
- **A message k0 refuses goes back to the box** in k0 Dev, instead of being lost: it happened when
  one was sent in the seconds k0 takes to restart.
- **Importing old sessions keeps to the rule of titles**: one of more than six words is skipped
  and the reason given, where it used to be cut in the middle of a word.
- **Every web address can be clicked**, also when Claude writes it in code, and without its
  `https://`: `localhost:8084/admin`, `k0-board.com`.
- **The list of commands opens wherever a `/` is written**, not only at the start of the message: it
  stands on the `/`, and the skill picked goes there, with the rest of the message left as it was.
- **Don't ask no longer asks.** Claude Code still wanted a yes for some files it protects (those
  under `.claude`, say): k0 gives it, as it already did in Plan. Questions and plans still come to
  you, and so does a command that would delete the home folder or the disk.

## [1.1.0] — 2026-12-14

One Claude per session, and the session window reworked around the way it is used. A session's
Claude now runs only in k0: other apps connect to it instead of starting their own. The window
shows k0's own actions where they apply, and keeps everything else out of the way.

### Added

- **One Claude per session, every other app connected to k0.** k0 Dev no longer starts a Claude of
  its own: it shows the conversation as k0 has it, live, and whatever is done in it — a message,
  an answer, a permission, a plan, Stop, the mode, the model, the effort — is done by k0 on the
  session's tab, opened and woken first when it has none. With k0 closed, k0 Dev is read only and
  says so. With nothing connected, k0 does no extra work. Tried on this Mac: a message sent from
  outside, a tab reopened by it, a question answered from outside, one Claude throughout.
- **k0 actions beside Send**, only when they apply: **Discuss** (⌘⇧S) before anything is decided,
  **Plan** (⌘⇧P) once something is, **Work** (⌘⇧W) and **Ultrawork** (⌘⇧U) once it is planned.
- **Commands in a conversation can be clicked**: `/k0-verify K42` goes into the box with a click,
  and is sent with ⌘-click.
- **A yellow bar across the top of k0 Dev**, so it is never taken for k0.

- **Roadmap**, beside Kanban and List: one repository's road, drawn from the board itself and
  always up to date. Its open epics in order as stages, their stories as bricks in the colour of
  their state, what each epic decided not to do, and whether costs, alarms and privacy were
  gone through. Point at a brick to see what it waits on and what waits on it; click it to open
  the story, and its session from there. No estimates: the length of a stage is its stories.
- **Postponed and Discarded**, for stories and epics, each with its reason. They are kept out of
  the way of the work and gathered at the bottom of the roadmap under **Out**, and behind a new
  **Out** filter on the board.
- **Where it sits**, a second tab in a session's side panel, now the context panel: the story's
  epic, the stories before and after it, what is not being done, and **Open roadmap**.
- **Projects**, on k0 Cloud: on k0-board.com/app/projects.html you make a project for a client —
  its name, the repositories its requests can land in (each repository in one project only) and
  its modules, the areas of the application it talks about. k0 on your computer sends up the
  names of its git repositories so the page can offer them, and brings the projects down within a
  few seconds. Nothing changes on the board yet: they are the ground the client requests are
  built on.
- Discussing an epic now ends by going through costs, alarms and monitoring, and privacy and
  personal data, one at a time; and what is decided not to be done is written down as such, not
  left in the chat.

### Changed

- **Verify is ⌘⇧V and Done is ⌘⇧D** (they were ⌘⇧D and ⌘D). Neither appears any more among the
  skill buttons at the bottom; the skills there are a lighter grey.
- **Ultracode is called Ultrawork**, everywhere: its button, its command (`/k0-ultrawork`) and the
  site. Stories started under the old name go on working.
- **Mode, with a click or ⌘M, goes between Plan and Don't ask**, the two in use; ⌘⇧M still goes
  through all four.
- **A story's title is a few words joined by dashes, four at most** (`Fix-The-Login`), whoever
  writes it. A space becomes a dash as you type; the word being typed is never cut, a fifth one
  does not start. Older titles were put in this form once, keeping every word, with a copy of the
  board left beside it.
- **A story named in a conversation is one link**, its whole name with a dot in the colour of its
  state, and a wavy line under it. Every link now has the colour of the text, with a faint line
  under it, and takes its colour only under the pointer.
- **Effort and Model are shown as soon as a session opens**: the ones last used in that folder.
- **The session window, round by round**: tabs ordered by colour — red, yellow, blue, white — and
  by opening within one, ⌘1…⌘9 and ⌘⇧←/→ between them, *+N more* for live sessions without a tab;
  how full the conversation is in the bar, red from 80%, and the week's share by the model; a side
  panel on ⌘F with Info and Files; Settings listing every key; Copy on every block of code; only
  the last line of Claude's steps; an answered card keeps only its answers; **Answer** sends as
  soon as one question has one.

### Removed

- **Typing `@` no longer opens a list of files.**

### Fixed

- **Closing a session from the board closes its tab** even when the tab was reopened from k0 Dev.
- **A `/` on its own is no longer a link** (it opened the whole disk).

## [1.0.0] — 2026-12-12

The first k0 in one window: a native Mac program instead of a Node server, a web page and two
small apps. The board, the Claude Code sessions working on its stories, the search, the settings
and k0's other pages are tabs of one window, and k0's server runs inside it. From this version on,
k0 finds its own updates and installs them when you say so.

### Added

- **The app is called k0**, and nothing else: in the menu bar, the Dock, the window, its menus and
  its notices. It installs as `k0.app` in Applications and removes a copy left there under its
  working name, K0 Desk; the permissions and notifications macOS gave that one carry over.
- **One window for all of k0.** ⌘0 is always the board; ⌘1…⌘5 are the sessions, the ones that
  need you first; ⌘K searches stories, epics, repositories and past conversations from anywhere;
  ⌘, is the settings. Changelog, Usage and What's New open as tabs of their own.
- **The board, drawn natively**: a column per repository, post-its in their status colour, epics,
  arrows between stories, zoom and pan, Kanban or List, and Old and Others for the repositories
  that are quiet or have no stories.
- **Claude Code sessions in tabs.** Questions, plans and permissions are cards with buttons;
  files and links in an answer can be clicked; what Claude wrote is listed beside the
  conversation and opens there; a picture can be pasted; a session left alone for five minutes
  gives its memory back and wakes when you write in it. *Open in a terminal* and *Bring here*
  move a conversation between the window and a terminal.
- **k0's server inside the app**, on the same port and the same database as the old k0, which it
  can take over when you press *Switch*. It answers every route the old one did.
- **The menu bar, notifications and k0 Dictate** come with the app.
- **The version is shown, and updates arrive by themselves.** k0 looks for a newer release
  when it starts and every hour after, downloads it, checks it, and says *Update ready* in the
  bar with **Restart** and **Force restart**. Restart waits until no session is working (it says
  how many it is waiting for); Force restart does not wait. Either way the app comes back with
  every tab that was open, each conversation picked up where it was. The version before is kept
  aside, in case.
- **The message box, rearranged.** Send is at the bottom left, and beside it the mode, coloured
  as Claude Code colours it (plan teal, edits allowed purple, don't ask red); the effort and the
  model are at the bottom right. The box itself takes the colour of the session's state, the same
  as the bar on top, and the line saying what Claude is doing and for how long sits next to Send.
  Verify and Done moved to the bar on top, on the right.
- **Lists write themselves** in every box: "- " at the start of a line becomes a bullet, Enter
  after a numbered or bulleted line starts the next one, Enter on an empty one ends the list, and
  Tab and Shift-Tab move a line in and out.
- **A message written while a question or a plan is open waits for it**, in sight under the
  card, with *Cancel*, and goes once the card has its answer. The card stays in sight over the
  box meanwhile.
- **Pictures can be pasted in the words of your own on a question.** They are kept as a file and
  the answer tells Claude where it is.
- **Your messages are on the right**, as in a chat, as wide as they need; Claude's answers stay
  on the left.
- **The files panel is as wide as you drag it**, and stays that way.
- **The tab in front looks like a tab**: joined to the bar under it and filled with that
  session's state colour; the board's tab is neutral.

### Fixed

- **A mode picked while a session sleeps is the one it wakes in.** It used to come back in the
  mode the conversation was last left in.
- **The clock and "Thinking" show from the moment a message is sent**, also in a session just
  reopened or brought from a terminal while Claude is at work, before Claude has said anything.
- **The board's column names and its Old and Others lists are written smaller**, closer to the
  web board, and the board follows the text size chosen with ⌘+ and ⌘−.
- **What you type is in the same face and size as the conversation**, as the settings say.

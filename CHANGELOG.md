# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the version numbers follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **A page on the site about how a story lives**, from the discussion to Done.
- **Double-click a note's arrow mark to take all its arrows away**, the ones leaving it and the ones
  arriving, in one go. A line at the bottom says how many went.

### Changed

- **A plan opens with a TLDR, a goal and the questions.** Every question asked while planning, yours
  and Claude's, is in the plan with its answer, above the constraints, and is saved on the story as
  it is asked.
- **`/k0-done` checks again when the last counter-check is out of date.** A decision, a commit or an
  uncommitted file changed since runs `/k0-verify` first; a fresh one closes at once. One command
  now checks and closes.
- **An open post-it no longer shows the story's prompt.** Only the notes you wrote on it come out,
  with the epic and the buttons, so a note no longer grows three lines for text that is meant for
  the terminal. The prompt is still there and still goes into the session when it starts.

### Fixed

- **Resume no longer opens a terminal that dies with "No conversation found".** When the last session
  on a story never sent a word, Claude Code never saved it; Resume now opens a new session on the
  story, with its prompt, and tells you so.
- **An arrow can be reached again.** Leaving an open note for one of its arrows no longer closes the
  note, so the arrow stays where you were reaching for it and Flip and Remove come up; the space
  just around an arrow counts as on it.
- **Starting a session no longer takes over your clipboard.** A story with no prompt pastes nothing
  at all, and when there is a prompt to paste, what you had copied is back a moment later.

## [0.14.0]

A story can now be closed from its own session, with `/k0-done` or a line at the end of your own
skills, and it waits for the session to finish before it goes. Every column has a knife that closes
its idle terminals in one go, any column can be put away even with a session running, and dictation
no longer pastes a sentence Whisper repeated.

### Added

- **A knife on every column closes that repository's idle terminals in one go.** It sits between
  the `+` and the button that puts the column away, with the number it would close beside it. A
  click closes the ones at your turn; ⌘-click closes everything that is not working, questions and
  plans waiting included, and holding ⌘ shows that number before you click. It is `Close` on each
  post-it — the stories stay put and `Resume` picks them up — and it asks first, listing them.
- **A story can be closed from its own session: `/k0-done`, or a line at the end of your own
  skills.** Asked from inside the session, the story does not close on the spot — that would shut
  the window halfway through its last answer. Its post-it says *closes when finished*, and the story
  goes to Done, window and all, as soon as the session has finished. A decision the counter-check
  found broken still stops it: the story comes back to you in Review with the reason in its Log.
  `/k0-done` runs the counter-check first when a story has never had one (`/k0-done now` skips it).
  Your own skills — a `branch-commit-push-close`, say — can end with the same close in one line;
  the README has it. There is also `k0-board done [K42]` for the terminal. Done and Close on the
  post-it still work as before, and pressing either withdraws a close that is waiting.

### Changed

- **Any column can be put away now, even with a session running in it.** It goes to `Old` with its
  name in red, so the session is out of the way but not forgotten, and stays there until you click
  it back. A red story whose terminal was closed days ago no longer holds its column either.
- **The confirmation dialog looks better:** the question in bold, a line saying what it means, the
  stories it is about when there are several, and no focus ring round Cancel when it opens.

### Fixed

- **Dictation no longer pastes a sentence Whisper got stuck on.** On a long phrase Whisper could
  repeat the same sentence dozens of times; three or more copies in a row are now pasted as one, on
  the trial page too. A sentence said twice is left alone.

## [0.13.0]

Ultracode can now run a whole epic as a conductor: one session opens a real Claude Code window for
every story and drives each from its plan to merged, tested work, telling you which window needs
you. Dictation's menu works again — a click on a phrase pastes it — and always ticks the microphone
that will record; and Done can be clicked on a note full of text.

### Changed

- **Ultracode on an epic is now a conductor with a window per story.** The session you start it in
  no longer works the stories itself with agents nobody could see: it opens an ordinary Claude Code
  session for each story — a real terminal you can type into, its note going live on the board —
  and drives each one from its plan to finished work in the order the arrows allow. It puts a note
  of its own in the epic, marked *Conductor*, with an arrow to every story it drives. It merges the
  stories one at a time, runs the tests on your branch, has each change read by an agent that wrote
  none of it, sends repairs back to the session that knows the code, and checks every story against
  its decisions before moving it to Review. When a window needs you it tells you which one by name;
  ask it where things stand and it answers with a line per story. Besides how much rope and how
  hard, it now asks whether the plans are made as the stories become ready or all at the start. In
  *autonomous* the sessions start with every permission skipped. `/k0-plan` and `/k0-work` know
  when they are being driven: the first does not ask whether to start building, the second leaves
  the merge to the conductor. On a single story Ultracode still works with agents, as before.
  Written and covered by tests for the parts that can be; not yet run end to end on a real epic.
- The site has a page for the conductor, and the page about worktrees points to it.

### Fixed

- **Clicking a phrase in the dictation pill's menu pastes it again.** Since the menu became k0's
  own, a click on a phrase in the history, on *Paste last transcript*, on a microphone or on *Reset
  dictation* did nothing at all; each of them now does what it says, and the phrase lands where you
  were typing.
- **The pill's menu always ticks the microphone that will record.** With the chosen microphone not
  connected — AirPods in their case — nothing was ticked; now *System default* is, with the name of
  the microphone that stands for it, and the chosen one gets its tick back the moment it returns.
- **Done can be clicked on a note full of text.** On an open note that had reached its full size,
  the buttons slid under the bottom line and took no clicks; now the text is what gets shorter.

## [0.12.0]

The notes on the board are much smaller: key, age, the whole title and one thin line, with the
rest coming out when the pointer stops on one. A Done refused by the counter-check now says that it
is the counter-check and not an arrow, and a finished story can be resumed again.

### Changed

- **Smaller notes, so a column holds many more.** At rest a note is its key and its age on the top
  line, the title, and one thin line with *session closed*, the waiting mark and the arrow, sun
  and flag. The repository's name is gone from the note — it is already at the top of the column —
  and so is the blank band the hidden buttons used to keep. Stop the pointer on a note and its
  description, epic and buttons come out while the notes below move down; it stays open while the
  pointer is in that column, and they all close when it leaves. In Driving the notes stay small
  and an opened one shows only its buttons.
- **A note's title is always shown whole**, on as many lines as it needs, instead of stopping at
  two with an ellipsis.
- The views page of the site is rebuilt from its new text. Nothing you will notice on the board.
- **Done refused over a broken decision says so, and says what changed since.** The sentence now
  opens by saying it is the counter-check in the way, not an arrow. And when a story this one waits
  on has been finished after the run that found the decision broken, it names that story and tells
  you to run the counter-check again — the refusal itself stands until a run finds the decision
  kept.
- The test for that refusal compares the story it names by value. Nothing you will notice.

### Fixed

- **Resume on a finished story brings it back.** Resuming a story that was Done, from its card,
  opened its terminal and left the story Done: with Done hidden there was no note to show it on,
  and the board took the session for dead while it went on working. Resume now reopens the story,
  so the note and its arrows are back on the board with the terminal. If that terminal is still
  open from an earlier try, it is brought up front instead of opening a second one.
- **⌘K has a Resume button on finished stories.** It used to be a greyed-out Terminal telling you
  to reopen the story from its note — a note you could not see. Enter and the double click still
  open the story.

## [0.11.0]

An arrow can now point at a story that is not written yet: let it go over a repository's `+` or
name and the new story is written there with the arrow already drawn. A session still running a
command in the background stays blue instead of asking for you, and a copied image pastes into
every session, not only the first.

### Added

- **An arrow let go over a repository writes the story it points at.** Drag a note's arrow onto
  the `+` at the head of a column, or onto the repository's name — in `Old` and `Others` too —
  and the new-story dialog opens on that repository, saying which note will wait on it. Start the
  story and the arrow is already drawn; close the dialog and nothing is left behind. For the
  moment finishing one story shows it waits on work in another repository that is not on the
  board yet.

### Fixed

- **A session with a command still running in the background reads as Working, not as Your
  turn.** When a turn ended while a command it had started was still going — Claude Code's
  *1 shell still running* — the note turned yellow, as if it were your move, when the session was
  going to carry on by itself. It now stays blue until the command is over, is not counted among
  the notes waiting for you in the menu bar or the tray, and sends no notification. A turn that
  ends waiting on a background agent or a scheduled wake-up, with no command running, may still
  read as yellow: k0 shows what Claude Code reports.
- **An image copied once pastes into every session.** With a screenshot on the clipboard, Cmd+V
  attached it in the first terminal you went into and did nothing in the next one if you had
  passed through the board, or any other application, on the way. It now works each time Terminal
  comes to the front, and every session is handed the same file. On macOS the menu bar app is
  rebuilt for this, so macOS may ask for its permissions again.
- k0 no longer rewrites the clipboard three times a second while an image is on it and Terminal
  is not in front.

## [0.10.0]

Arrows between notes: drag from one story to another, in the same repository or a different one,
to say that the first waits on the second — then close or finish a whole chain at once, and ask
Claude what a story is joined to with `/k0-arrows`. Stories made by the commands get a short title
and a one-sentence summary, and `k0-board skills` brings the commands themselves up to date.

### Added

- **Arrows.** Every note has a third mark at the bottom right, left of the sun. Press it and drag
  onto another note — the board slides when you near an edge — and an arrow is drawn from the note
  that waits to the note it waits on, across repositories if need be. The board at rest stays
  clean: a note with arrows keeps the mark lit, and the whole chain is drawn when the pointer is
  on one of its notes, or stays up when you click the mark. The mark itself points up and away
  on a note arrows leave, down and in on one they only arrive at, and both ways in between. Click
  an arrow for **Flip** and **Remove**. Arrows into finished stories are faded, and gone when
  `Done` is hidden.
- **Close and Done can take the linked stories with them.** On a note that arrows leave, Close
  offers to close the sessions of the stories it waits on as well, and Done offers to mark them
  `Done` too. A story that is working, or one whose counter-check found a decision broken, is left
  alone and named.
- **`k0-board skills`** copies the `/k0-*` commands for Claude Code, or brings the ones you
  already have up to date, without reinstalling anything.
- **`/k0-arrows`**, a new command: what the story of this session is joined to, in any
  repository, where each of those stands and what its Log last said — and drawing, removing or
  turning an arrow round by saying so.

### Changed

- An arrow is the *waits on* k0 already had, so the chain mark and the question before starting a
  blocked story now follow what you draw. Two stories can no longer be made to wait on each other:
  the arrow that would close the ring is refused, with a sentence naming the stories.
- `/k0-order` takes a dependency on a story in another repository: a key now names one story on
  the whole board.
- A board rebuilt from the readable copy each repository keeps of its stories still has the arrows
  that point into another repository.
- Stories made by `/k0-story`, `/k0-epic` and `/k0-split` get a short title in the board's own
  shape — two to four words joined by dashes, never a sentence cut off on the note — and open
  with a one-sentence TLDR. That sentence is what the note shows; the rest sits under it and
  reaches the session when you press Plan or Quick Start. `/k0-discuss` keeps the TLDR first.

## [0.9.1]

A story stays with its terminal through `/clear` and `/resume`, instead of being taken for dead
and opening a second window on the conversation you had just cleared away.

### Fixed

- `/clear` in a story's terminal no longer cuts the note off from it. The note used to stop
  breathing as if the terminal had closed, and Resume opened a second window on the conversation
  you had just cleared away. Now it follows its terminal onto the new conversation, goes on showing
  what it is doing, and Resume picks up the one you are in. The same goes for `/resume` onto
  another conversation inside that terminal, unless that conversation already belongs to another
  story. `/compact` never had the problem. What the session spent before the clear still counts
  for the story on the Usage page.

## [0.9.0]

⌘K finds any story on the board by its number, a word of its title or of its notes, and takes you
straight to its terminal. A story's session now carries its key in its name, everywhere it shows
up. And k0-board.com has a short page for every feature, going online with this release.

### Added

- **⌘K finds any story from anywhere on the board** (Ctrl+K on Windows and Linux). Type its
  number with or without the K, a word of its title or of its notes — half a word or scattered
  letters are enough — and pick it: Enter takes you to its terminal, exactly like a double click
  on the note, and ⌘Enter opens it to edit. Finished stories come up too, after the open ones and
  in grey; with the backlog on, so do repositories, and choosing one filters the board. Stories in
  a folded column or behind a filter are found all the same. It has its own page on k0-board.com.

### Fixed

- `/k0-work` opens its worktree even when the repository has uncommitted changes. It used to
  refuse over any of them — including the `.k0/` files the board itself had rewritten a moment
  before — and the session ended up working in your repository instead. Now k0's own files are
  never counted, another session's pending files are named and left alone, and the merge at the
  end stops only if the story changed one of those same files. When a worktree really cannot be
  opened, the session stops and says why; it no longer offers to work without one.
- `/k0-plan` ends with one last question: carry the plan out now, or just keep the plan? "Carry it
  out" is the suggested answer, and with it the same session stores the plan and goes straight on
  into `/k0-work`, without planning anything twice.
- Updating k0 no longer makes you grant dictation the Microphone and Accessibility again. The app
  used to get a new signature with every build, and macOS took it for a new app; it is now signed
  with a certificate k0 makes for your Mac once, without asking for a password. The first build
  after this update asks one last time.
- Dictation no longer goes silent when the chosen microphone does. AirPods whose microphone gets
  stuck send nothing but zeros, and every phrase was thrown away as silence without a word; now k0
  Dictate notices within a second, opens the microphone again and, if it is still deaf, records
  that phrase from the Mac's own microphone. The log says when it did.

### Changed

- **A session carries its story's key.** A story's session is now called `K1136-Fix-API` instead
  of `Fix-API`: in the terminal's title bar, in the session itself and in `claude --resume`. It
  follows a title you change and a key that changes, and the older sessions of a story are renamed
  too. The sessions you already had are renamed the first time k0 starts after this update; the
  ones still running take the new name the first time you look at them. A story made offline gets
  its key in the name once the cloud gives it a real number. A double click on a note whose window
  id has gone stale still finds its terminal, now that the window is called by key and title.
- **The always-active mark is a sun.** The loop at the bottom right of every note, next to the
  flag, is now a sun, and its disc fills in once the note is always active: a session that never
  goes to rest. What it does has not changed.
- k0's own column on the board has a globe: one click shows k0-board.com on `localhost:8080`,
  with the feature pages rebuilt first. On the site, the home page explains the three steps before
  the features and shows only eight of them, with a button to see all, and the table of statuses
  shows each colour on its own colour.
- k0-board.com has a short page for every feature of k0, at `k0-board.com/features/`, with the
  cards on the home page leading to them and a new icon in the browser tab. They are made from one
  file per feature and go online with each release; nothing changes in k0 itself.
- The check that k0-board.com's pages were rebuilt no longer fails on Windows over line endings
  alone, so the tests pass there again. Nothing changes in k0 itself.
- The command that ships k0, for whoever works on it, is now called `/release`; it used to be
  `/commit-push-deploy`. The two commands k0 installs that mention it say so. Nothing changes for
  anybody using k0.

## [0.8.0]

k0 learns to take dictation on a Mac, offline, in place of Wispr Flow: a trial page to compare the
engines first, then a pill at the bottom of the screen that pastes what you say where you were
typing. And a note can now be marked always active, so a session left watching something is never
closed for sitting idle.

### Added

- **A note you mark always active is never closed for sitting idle.** Next to the flag, at the
  bottom right of every note, there is now a loop: click it and k0 stops closing that terminal by
  itself, however long it waits — for a session left watching a deploy or a mailbox, which wakes
  every couple of hours and looks forgotten in between. The note takes a dashed blue border, or a
  dashed one in the flag's colour when it is flagged too. It stays on through Resume, and your own
  Close and Done work as before. Tried on a Mac.
- **A dictation trial, before k0 gets a dictation of its own.** On a Mac with macOS 26, open
  `k0.localhost:4319/dictate.html` and dictate with Wispr Flow as usual, holding Control: k0 Dictate, a
  small app of k0's own, listens to the same microphone at the same moment and hands the phrase to
  two engines that run on the Mac, Apple's and Whisper. Each phrase shows the three texts side by
  side with how long each took, and the recording to play back. Holding Control while pressing any
  other key throws the recording away, so Control+C in a terminal is left alone. Elsewhere the page
  says it needs macOS 26 and stays off.

- **Dictation, offline, in place of Wispr Flow.** On the dictation page, keep the engine the trial
  convinced you of — Apple's or Whisper — and switch dictation on: k0 Dictate starts now and at
  every login. Hold Control on its own for a quick phrase, or press Control+Space or tap Control
  twice for hands-free and Control again to finish; a pill at the bottom of the screen shows it is
  listening, and the text is pasted where the cursor is, with your clipboard put back afterwards.
  Right-click the pill to choose the microphone, see the last ten phrases, or paste the last one
  again. Nothing you say leaves the Mac, and dictation stays off until you switch it on. While it is
  on, the trial pauses, so k0 and Wispr do not both paste.

### Changed

- **k0 can reach a third place, and only when you ask.** The Whisper model the trial needs is
  downloaded once, about 1.6 GB, when you press the button that shows where it comes from — and not
  at all if a copy is already on the Mac. Only the model comes in: what you dictate and its
  recordings stay on the Mac, outside the board's database, and one button throws them away.
- The dictation tests never start Whisper, even on a Mac where Homebrew installed it, and on Windows
  they keep to a home folder of their own instead of looking in the real one. Nothing changes for
  anybody using k0.
- The dictation pill is a soft light blue while it waits and while it listens, orange while it works
  out the words, and red for a second only when something went wrong. It is a little bigger at rest,
  so it is easy to tell from Wispr Flow's and to right-click.
- Right-clicking the pill opens a menu of k0's own instead of the system's: dark and rounded like the
  pill, with the first two lines of each recent phrase and when you said it. A click pastes the phrase
  where you were typing.
- Each phrase leaves a line in `~/.k0/logs/dictate.log`, on the Mac only, saying where it was pasted.

### Fixed

- The manual sends you to the dictation page at the address that answers, with the port in it:
  `k0.localhost:4319/dictate.html`. Without it the browser said the site could not be reached.
- Dictation pastes every time: Chrome and the Terminal sometimes let the paste go by, and the
  clipboard came back before they had read it. Paste last transcript, in the pill's menu, works for
  the same reason.
- Whisper's text arrives as one phrase. It used to carry a line break wherever Whisper cut its
  segments, sometimes in the middle of a word.
- Switching dictation off stops k0 Dictate even when the trial page opened it, and switching it on
  after an update starts the new version instead of leaving the old one running.
- Control starts dictation again after k0 Dictate is rebuilt. The rebuilt app was refused
  Accessibility while System Settings still showed its switch on, for the copy before, so it never
  heard the key; now the old approvals are cleared and macOS asks again, once.
- After a rebuild macOS asks for the microphone first and Accessibility after, one window at a time.
  Both used to open together, and answering one closed the other.
- The wave in the pill follows your voice. It used to lie nearly flat whatever you said.
- A dictated phrase lands where you were typing even when the focus had moved to k0 Dictate itself,
  as it did after opening the pill's menu: the app you were in gets the focus back first. Until now
  those phrases reached the history and were never pasted.
- Silence is no longer pasted as words. A phrase in which nobody spoke is thrown away, and Whisper's
  usual inventions — "Thank you.", a lone full stop, subtitle credits — are dropped; a short Italian
  phrase is no longer heard as Spanish.
- Dictation no longer gets stuck with the pill up and Control dead until it is switched off and on.
  Opening a microphone can take seconds — an iPhone's took four and a half — and k0 Dictate waited
  for it where it reads the keyboard, so macOS stopped passing it keys and the release of Control
  was lost; a monitor plugged or unplugged left it on a microphone that was no longer there. Now the
  microphone opens on the side, a new one is used as soon as one comes or goes, and whatever gets
  stuck all the same is put back at rest within a second and written in the log. Escape drops a
  phrase, and *Reset dictation* in the pill's menu does what switching off and on used to.
- A Whisper that cannot be started — removed after k0 found it, or no longer a program — is a phrase
  with an error on the trial page and a red pill, instead of stopping k0 altogether. Found by the
  tests on Windows; not seen on a real Mac.


## [0.7.0]

k0 gets a public home at k0-board.com, where you can read what it does and ask for an early-access
account, and asking now sends you an email that says you are on the list. On your own machine, the
terminals k0 opens keep a margin at the edge of the screen in every mode again, Driving included.

### Added

- **k0-board.com has a home page.** What k0 does, how to start, the plans it is heading for —
  nothing is charged during early access — and a form to ask for an account, which says you are on
  the list the moment you send it. Privacy and terms pages say plainly what is stored and where. It
  follows the light or dark setting of your system, and reads on a phone.
- **Asking for early access sends an email.** The person who asked gets a line saying they are on the
  list, and whoever runs k0 is told — about that, and about anybody who signs in and is waiting to be
  let in. Mail to the address on the site reaches a person. Tried for real: the notice and a
  forwarded message both arrived.

### Changed

- **Terminals keep a margin in every mode, Driving included.** A terminal k0 opens or rearranges
  takes 90% of the free screen, centred, so there is always a strip at the edge to click on. Driving
  still makes the text large, but no longer stretches the window across the whole screen.
- **The last Italian leftovers are gone.** The board no longer answers to `#nuovo` (`#new` still
  opens a new story), and a document's title is read from `title` or `name` only, no longer from
  `titolo` or `nome`.


## [0.6.0]

k0 gets an account and a cloud. The board still runs on your machine and keeps working with no
network, but it now keeps a copy of itself in k0 Cloud, signs in with GitHub or Google, and numbers
every story once for your whole account instead of once per repository; a board that existed before
moves over once, after you have seen every old number beside its new one. k0 is in early access,
and from this version on it is source-available under the Sustainable Use License rather than MIT.

### Added

- **k0 Cloud: your board keeps a copy of itself, and you sign in with GitHub or Google.** The board
  still lives on your machine and works with no network at all; every few seconds it sends what
  changed and fetches what your other machines changed, so it survives a lost laptop and reaches a
  second one. Which terminal a session is in, the folder it works in and the commit it started at
  never leave the machine, and nothing from your repositories goes up — not files, not commits.
  k0 is in early access: once you are signed in the board says *You are on the list* and sends
  nothing until your account has been approved, and it notices the approval by itself. The
  sign-in screen only stands in front of the board when there is a way past it. A read-only board
  on the web, and the page where accounts are approved, are coming with the site.
- **A key is one number for your whole account.** `K150` is the same story in every repository and
  on every machine, and the number comes from the cloud the moment the story is made. Without a
  connection the story is made anyway with a provisional key, `K~3`, which becomes a real one —
  file in `.k0/` renamed with it — as soon as the cloud answers again. Without an account the same
  single counter is kept on your machine.
- **Moving a board you already had to the account, once, when you say so.** The first time you
  sign in on a machine whose board has stories, nothing is sent until the board has been moved:
  the board shows every old key beside its new one, repository by repository, and how many plans,
  prompts and decisions mention a key. On yes it keeps a copy of the whole board first, renumbers
  everything in the order it was made, updates the keys written inside the text, renames the
  files in `.k0/`, and leaves a list of every old key and its new one beside the copy. *Not now*
  leaves the board exactly as it was.
- **Who is signed in, and whether the cloud has everything, at the end of the top bar.** Your
  picture and a dot: green when everything is in the cloud, amber while changes are waiting, grey
  when the cloud cannot be reached and the board is carrying on by itself. Its menu has *Sync now*
  and *Sign out*.
- **`k0-board login` and `k0-board logout`**, and a *k0 Cloud* section in `k0-board doctor` saying
  who is signed in, whether they have been let in, whether the board still has to be moved, and
  how many changes are waiting.

How far this has been tried: the whole road was run against the real cloud with a throwaway
account — signing in, waiting to be let in, the move, a new story numbered by the cloud, and its
rows arriving there — and the move was rehearsed on a copy of a real board of 938 stories across
25 repositories. Signing in with GitHub or Google for real has not been tried yet, because neither
is switched on in the cloud.

### Changed

- **A story moved to another repository keeps its key.** It used to be given a new one from the
  repository it moved to; now that a key is one number for the whole account, there is nothing
  there for it to collide with.

- **k0 is now under the Sustainable Use License instead of MIT.** The code stays public, all of it,
  and you can still use it, change it, and run it for yourself or inside your company; what the
  license no longer allows is taking k0 and selling it to other people as a hosted service. It is
  source-available, not open source, and k0 no longer calls itself that. Versions up to and
  including 0.5.0 were released under MIT and remain under it. The manual and the security notes
  also stop saying that k0 makes a single network request: it now has an account and a cloud of
  its own, and they say so — two places, the cloud and the daily version check, and still nothing
  else.

### Fixed

- **The new tests pass on Windows too.** Nothing about k0 itself changed.

## [0.5.0]

**The board tells you what to do next, and starts it.** Every story carries one button saying the
one thing to do with it — *Discuss*, *Plan*, *Work*, or *Resume* on a terminal that was closed —
and pressing it opens a terminal with the command already sent. Beside it, **Quick Start** opens an
empty one and leaves the typing to you: the long way round and the short way in, and nothing else.
You work there and come back when it is done. That is the whole shape of it: the board is the menu,
the commands are the engine, and you no longer have to know ten commands by heart to find the way
in.

Underneath that, the board learns what the work is *about*. A post-it is now a **story** with a
stable key of its own — `K42`, and it keeps it for life — and stories can sit under an **epic**, be
split into tasks, wait on each other, and carry the **decisions** that were taken while they were
discussed. A `.k0/` folder in each repository keeps a readable copy that survives a lost database,
and a **counter-check** holds the finished work up against every decision, one by one, before
anybody presses Done. None of it changes the board you already know: switch the backlog off and it
is exactly the board it was.

### Added

- **What Claude points at in a session is one click away, while k0 is running.** Everything the
  last reply named — an address, a folder, a document, an artifact the session published — sits in
  a row just above the prompt, and one click opens it: the browser, Finder, the file viewer, or the
  artifact's claude.ai page. Claude's reply itself is left exactly as it was drawn. It is a Claude
  Code mod the installer offers together with the commands, so it works in every session on the
  machine, and it does nothing at all while k0 is off.
- **A button on every story saying what to do with it next, which opens the terminal on it.**
  *Discuss* on something nothing has been decided about, *Plan* once it has been discussed, *Work*
  once there is a plan, and *Resume* on a story whose terminal was closed — three words in the
  order the work goes in, and a fourth that is not a command at all. Hover it and it says why this
  and not something else. Pressing it opens a terminal with `/k0-plan K42` already in it and
  already sent, rather than left sitting under the cursor. A story with a session running carries
  no button, because the terminal is where the work is and a double click on the note goes there;
  so does one waiting to be looked over, and one that is done. k0 works out which, and it is the
  same reasoning `/k0-next` does — so the note, the row in the list and the command can never give
  you three different answers. Only `/k0-work` counts as the work having begun: pressing *Discuss*
  leaves the story where it was until the discussion moves it.
- **Quick Start, the short way in.** It opens a terminal on the story with nothing in it and lets
  you type there. It is the plain button on a story with no suggestion and a quiet link beside the
  suggestion on one that has, and it is what the `+` offers next to *Discuss* when you write a new
  story down.
- **Notes on a story, which are yours and go nowhere.** Editing a story gives you a list to jot
  things into; they sit on the post-it where you can read them and are never sent to Claude Code.
  A story being written for the first time is not asked for them: at that moment there is nothing
  to note down yet.
- **The flag is put on from the note, in passing.** It was a checkbox in the pencil dialog, which
  meant opening the dialog, ticking a box and saving for a mark you change your mind about twice a
  day. It is now the glyph at the bottom corner of the post-it: invisible until the pointer is on
  the note, one click on, one click off. A flagged note keeps it lit, takes its border, and its key
  and title take the same colour — so you can tell a flagged one from across the room and not only
  by a hairline.
- **The repository menu is k0's own, with a search in it.** It was the system's dropdown, which on
  macOS opens a panel from another application in the middle of a board made of paper and cannot
  hold a search at all. It is now the same picker the new-story dialog has: type three letters,
  press Enter.
- **Epics, stories and tasks.** One post-it is one story. A story can belong to an epic, and a
  story that turned out too big to close is split into tasks that inherit its context. Every one
  of them gets a key — `K42` — that is never reused and never reassigned. That key is the only
  name a story has: where it sits is the tree itself, which can be read.
- **Decisions you can hold work against.** What was settled while a story was discussed is
  written down one sentence at a time, numbered, and never rewritten — a decision that changes is
  *superseded* by the one that replaced it, and both stay. An epic's decisions are inherited by
  every story under it rather than copied into them, so reversing one reverses it everywhere at
  once.
- **The counter-check.** `/k0-verify` walks the finished work against every decision the story is
  held to and records a verdict for each, with the evidence. It answers all of them or the run
  does not count, and it never writes over the run before it. A story cannot be marked Done while
  a decision the counter-check found broken has not been answered since — k0 names it, says which
  run found it and what to do about it, instead of quietly letting it through.
- **Nine commands you type.** `/k0-epic`, `/k0-story`, `/k0-discuss`, `/k0-split`, `/k0-plan`,
  `/k0-work`, `/k0-verify`, `/k0-next`, `/k0-order`. **The installer offers to copy them into your
  own `~/.claude/skills/` in one question**, together with `/k0-import` — and that question is the
  whole setup, because Claude Code looks for a command in the repository you have open and in your
  own skills folder and nowhere else. A command that was never copied out is a command that does
  not exist, and the buttons on the board that offer to run one lead nowhere. If you are not sure
  you said yes, run `npx k0-board@latest` again: it asks only about the ones that are missing.
  They ask their questions in rounds, say how many rounds are left, stop when nothing more would
  change the work, and write every round down before asking the next one — so a terminal that dies
  at round three does not take the first three with it. Everything you say is stored in the
  language you said it in.
- **A flag, and what waits on what.** A story can be flagged — from the pencil, with the rest of
  what you decide about a story — and it is drawn in the corner of the note with a border round
  the note in the same colour, so a flagged story can be picked out from across the room. A story
  can also be told to wait on another one. Waiting is a note and not a lock: nothing refuses to
  start a story that is waiting, the note is simply marked and it sinks down the running order.
  Opened in the list, a story says both directions: what it is waiting for, and what is waiting for
  it — which is usually the real reason to finish one thing before another.
- **Something that says what to pick up next.** `/k0-next` answers in one sentence, and the
  answer is k0's rather than the model's — a live session first, then whatever has been sitting
  in Review longest, then what is not waiting on unfinished work, then the flag. Ask twice and
  you get the same answer.
- **Two views of the same stories: Kanban and List.** The switch is in among the filters, because
  it is the same kind of question — the state pills, the repository and the epic apply to both, so
  changing shape never changes what is in scope. **Kanban** is the board you know, for working: one
  column per repository, and a note now carrying its key, its epic as a coloured label, its flag
  and what it waits on. **List** is for planning: the same stories as rows, three levels deep and
  every repository at once, with a thin heading per repository and epics that open and close with
  their progress bar and, while a discussion is running, which round it is on. Drag a row to
  reorder it, or onto another epic to move it there — those are the two things the interface could
  never do. Dragging never changes state.
- **The whole of a story, beside the row rather than under it.** Click a row and it opens to the
  side: the counter-check first, then why it exists, the rounds with their questions and answers,
  the decisions with the verdict each one got, the plan, the checklist and the log, and a line
  saying both what it waits for and what is waiting for it. Beside, so the rows you were comparing
  it against do not scroll away. Click an epic and the epic opens the same way — the rounds it was
  argued out in and the decisions every story under it is held to, which is the only place that
  conversation can be watched, because it happens before a single story exists. It follows a
  discussion while the discussion is happening, an epic's as well as a story's.
- **The `+` makes an epic as well as a story.** It is a small menu now: **Story** is the dialog you
  know, with one field added for the epic it belongs to — pick one this repository already has, or
  type a name and it is made on the spot. **Epic** asks which repository and then opens a terminal
  running `/k0-epic`, because an epic is what a discussion leaves behind and naming one before that
  discussion has happened names something nobody has decided the shape of yet.
- **A `.k0/` folder in each repository.** One file per epic and one per story, rewritten whenever
  the story changes: the whole backlog in Markdown, readable in a diff and committable. A story's
  file carries the decisions it inherited from its epic as well as its own, under the names the
  counter-check uses — so a file that says `K7·D3` was broken also says, further up, what `K7·D3`
  was. It is also the way back — k0 can rebuild a lost database from those files. Nothing of the
  backlog is written anywhere else in your repository, and never in your `.gitignore`; the one
  other thing that writes into a repository at all is the worktree below, and you have to ask
  for it.
- **Worktrees, from the board.** `/k0-work` opens a worktree for a session from the branch you
  are standing on, works there, and brings its branch back as a single merge commit before
  removing it. Never a push, never a pull request, and never a conflict resolved on your behalf.
  It also never runs your tests in there, and says why.
- **A What's New page.** After an update, a discreet dot appears next to `k0` in the top bar and
  leads to a page that says what changed between the version you had and the one running now —
  written by your own Claude, in your language, at the level of detail you ask for. It never
  opens by itself, and the dot goes out when you have read it.
- **k0 now makes one network request.** Once a day it asks the public npm registry whether there
  is a newer `k0-board`, so the board can mention it. The package name is in the address and
  nothing else: nothing about you, your repositories or your commits leaves the machine, nothing
  is downloaded, and `"updateCheck": false` stops it opening a socket at all.
- **All of it can be switched off**, from `~/.k0/config.json` — the file the idle timeout already
  lives in, not the database, because a switch you would need `sqlite3` to reach is not a switch.
  `"backlog": false` and the board is the board it always was: nothing extra on a note, no
  next-step button, no Kanban/List switch in the bar, a `+` with no menu behind it, no `.k0/`
  folder created anywhere, and every command says the backlog is turned off rather than reporting
  an empty one — "there is nothing here" and "you turned this off" read the same, and only one of
  them is worth acting on.
  k0 re-reads the file when it changes, so nothing has to be restarted.
- **`/k0-ultracode`: a story, or a whole epic, run by a manager with agents under it.** It cuts the
  plan into assignments, gives each one to an agent working in a copy of the repository of its own,
  brings the work back one piece at a time, and then — on your branch, never inside a worktree —
  runs the tests, has the result read by an agent that wrote none of it, and walks the story past
  every decision before starting the next one. It asks two questions at the start and never asks
  again: how much rope (*interactive*, *checkpoint* or *autonomous*) and how hard (two, three or
  five agents at a time, one repair attempt or two). Both answers go into the Log, so a terminal
  closed halfway through is picked up on the same terms. It never pushes, never presses **Done** —
  the stories come back in `Review`, counter-checked — and it stops rather than grinding on: the
  repair attempts are spent, what is still broken is said out loud, and everything that works is
  already merged. On the board it sits beside *Work* as a second, quieter word, and on an epic it
  is in the epic's own panel.
- **A Usage page: what your sessions consumed, a week at a time.** The icon with three bars in the
  top bar opens it. It shows what each day would have cost at the API price list, stacked by model
  (with a subscription you do not pay this, and the page says so), and splits the week by model and
  effort, fast mode included; by the conversation, its subagents and workflow agents; by
  repository; and by account. Every session is listed, the most expensive first, with its model
  and effort, how long Claude actually worked on your turns, its tokens, its cost and how many times
  a limit stopped it. A session that belongs to a story links to it, and the story opens on the
  board. It costs no tokens and opens no connection: everything is read from the transcripts
  Claude Code already keeps on your disk, the history a few megabytes at a time so the board never
  stalls. Two things Claude Code does not keep are handled openly. Which account a reply came from
  is only known from the moment k0 is running, so anything older says *Unknown account* rather than
  being guessed. How full the five-hour and weekly limits are is only handed to the statusline, so
  the manual has a few lines to add to yours; with them, the page draws each account's week and
  estimates, marked `≈`, how much of it each session used. Tried on a copy of a real board with
  four gigabytes of transcripts: the whole history was read in under half a minute without ever
  holding the board up for more than a tenth of a second, and one session counted by hand matched
  it reply for reply.

### Changed

- **The documents in `out/` are in the file viewer.** A folder of documents keeps what it makes in
  `out/`, and k0 skipped that directory whole because in a code repository it is generated — so a
  folder with twenty-one PDFs and a quiz page in it showed none of them, in the listing, in the
  search by name, or in the files a pasted chat names. `out/`, `dist/` and `build/` are now walked
  into like anywhere else, and the documents in them are listed like any others: the PDFs, the Word
  files, and the pages you open with a double click. Only what a build leaves lying about stays
  out. Where git is in charge git still decides — a directory your `.gitignore` names gives up its
  finished documents and not its pages, because one real site's ignored `dist/` is four thousand
  pages and none of them is the file you went looking for.

- **A pasted chat finds a file it names even when the listing has not got it.** Writing
  `out/report.html` in full used to come to nothing at all — not found, not counted, not even
  reported as missing, because no file of that kind was in the listing to compare it with. Now the
  names written out in full that the listing cannot place are checked against the disk, in one
  question, and the ones that are really there come out in the results like any other file, in the
  order the text names them.

- **The machine chip says what k0 itself costs.** It measured the sessions and it measured Chrome,
  and never the thing doing the measuring — which for a server that runs under launchd for weeks is
  the one thing it should be least able to hide. Hovering it now also gives k0's own weight and CPU,
  how many times a minute it asks git anything, how many queries it is holding, and how hard the
  watching loop is currently running.

- **A card is now a story, everywhere.** The word changed on the board, in the commands k0 ships
  and in what k0 stores. Your board comes back exactly as you left it — same post-its, same
  colours, same ages, same order — but what a post-it stands for now has room for what the work
  is about.
- **A story's state and its session's status are two different things.** Backlog · Discussed ·
  Planned · Working · Review · Done is where the *work* is; Working · Planning · Planned · Ask ·
  Idle is what the *session* is doing this second. They used to be one column fighting itself,
  which is why ticking something off used to lose what the terminal was in the middle of.
- **A story keeps every session it has had**, rather than only the last one. Starting a new
  conversation on old work no longer throws away the record of what was tried before.
- The ChangeLog page and its writer say *story* where they said *card*.
- **The top bar is one row again.** Two views, a repository filter and seven state pills had pushed
  it onto a second line: the four mode buttons at the end now stand two by two, and the memory chip
  puts RAM, CPU and the closing time one under the other instead of writing them across.
- **Driving mode resizes the terminals, not just their text.** A terminal you glance at from across
  the room now takes the whole free screen while Driving is lit, and goes back to its usual size and
  its usual text the moment you leave it — one gesture instead of large text left sitting in a small
  window. The price, which used to be the other way round: a window you had dragged onto a second
  screen comes back to the middle of the main one.

- **The age at the bottom of a post-it stopped lying.** Starting a session used to leave the line
  blank and the tooltip reading "Your turn for "; a story that had been started before inherited
  the previous session's age and claimed five days the moment you pressed Start; a job you
  reopened said "4 days" instead of "now"; and a backlog post-it jumped to "now" when something
  moved it between two states that look identical on the board. All four were one line reading
  the wrong entry in the story's history.
- **A board that lost power while it was being brought forward opens again.** The first time this
  version runs, it moves your board to the shape described above. That used to be one long step
  with a single test in front of it: a machine that went down in the middle left a board that
  would never open again, and a second attempt would have given every story a duplicate of every
  session it had lived through. The move is now done in pieces that each stand on their own, and
  k0 writes down that it has been done, so it cannot happen twice.
- **A story moved to another repository is given a key from that repository**, instead of
  carrying its old number into a repository that already has one.
- **A story that had somehow been made its own parent can be thrown away again.** The board will
  not make that shape now, and a board that already had one no longer refuses to delete it.
- **Notes written under the title of a `.k0/` file stay there.** The folder's own README promises
  that whatever you add above the first heading is left alone, and it was not: every rewrite ate
  one more paragraph of it, and the rewrite after that ate the next, until there was nothing left
  and nothing anywhere saying there ever had been. An epic lost them fastest, because an epic has
  no post-it line of its own for k0 to have been aiming at.

### Fixed

- **The tests pass on Windows and Linux again**, where three of them depended on line endings, on
  how Windows spells its temporary folder, and on two settings changes landing in different
  milliseconds. Nothing about k0 itself changed.
- **An open board no longer downloads fifty-six gigabytes a day.** It asked the server for
  everything k0 knows once a second and got all of it — two thirds of a megabyte, six hundred
  stories carrying their whole "Why" and their whole plan, most of them finished weeks ago and
  hidden from view, none of which a post-it draws. The board now sends back a stamp of the answer
  it is holding, and when the answer would be identical the server says so in a couple of hundred
  bytes and sends nothing else; when something really changed, what goes out is only what the
  board draws, compressed. The long texts arrive with the story's own panel, which is where they
  were always read. A board on which nothing is happening also stops asking so often, dropping to
  one round every four seconds until something moves or you come back to the tab.
- **Building that answer stopped costing a disk scan and a query per story.** Every request listed
  your home directory and asked the disk about each entry in it, for a list of repositories that
  changes about once a week; that reading is now kept for half a minute. And the dependencies were
  one statement per story per request — six hundred a second with a tab open — which is now one
  statement for the whole board.
- **The file viewer asks git every ten seconds instead of every three.** Each round runs two git
  processes against the repository you are reading, and you are reading it, not watching it.

- **k0 stops costing anything on a machine nobody is using.** The watching loop went round once a
  second for ever — awake or asleep, looked at or not — and every round asked the database about
  every story twice over and every repository on the board about its git state. On a real board
  that was a couple of dozen git processes every five seconds, dead ones piling up faster than they
  could be buried, and about five per cent of a processor core burnt around the clock, a third of
  it inside SQLite's parser compiling the same queries again. Now the loop goes round every two
  seconds while a session is running or you are in front of the board, and once a minute when there
  is neither, waking at once on anything you press; the queries are compiled once and kept; git is
  asked at most every half minute, and away from the board only about the repositories a session is
  actually working in. Nothing you can see on the board changed.
- **A board left open in a background tab stops asking.** Every tab polled the server once a second
  whether or not anybody could see it, and because asking is how the server learns somebody is
  watching, a single forgotten tab kept it walking the whole process table and questioning git
  indefinitely. Both the board and the file viewer now pause while their tab is hidden, and take a
  fresh reading the moment you come back — so the first look is never stale. The file viewer's git
  polling stops with it.
- **The breath on a working post-it no longer costs a repaint.** The faint pulse was an animated
  blurred shadow, which a browser cannot compose and has to redraw sixty times a second, for every
  working post-it, in every open tab. It is now drawn on a layer of its own with only its opacity
  moving. It looks the same, except that the ring sits just inside the post-it's edge rather than
  just outside it.
- **Sessions that end are forgotten.** k0 kept a note of every session it had ever watched, holding
  the tail of its transcript, and only ever let go of one when a story was deleted or a terminal
  closed by hand — which is not how most sessions end. On a board that had seen a few hundred, that
  was most of what the server was holding at rest.
- **Clipboard images are swept while k0 is running, not only when it starts.** The sweep was called
  once, at launch, on an app that starts at login and stays up for weeks, so it only ever tidied
  away the session before. A folder of pasted screenshots had grown to 907 MB. It now runs every ten
  minutes, and there is a ceiling on the whole folder as well as on the age of what is in it: one
  screenshot off a large display is ten megabytes, so age alone was never a bound.
- **A dev server k0 lost track of is not remembered as running.** Rows pointing at processes that
  died while k0 was not running are cleared on the way up. A pid is a number the operating system
  hands out again, and a stale row is one that eventually names somebody else's process.

- **Sessions opened by k0 have Claude Code's task list again.** On a newer model such as Opus 5,
  Claude Code starts without its task tools unless it is told otherwise, so a session asked to keep
  a task per step was refused every time it tried. Every session k0 starts, new or resumed, now has
  them, and `/k0-plan`, `/k0-work` and `/k0-verify` keep one task per phase, per step and per
  decision. A session that was already open gets them by being resumed.
- **Installing again brings your copies of the commands up to date.** They were copied into
  `~/.claude/skills/` once and never again, so a command fixed in a later version kept running its
  old text. Copies that differ from the ones in the package are now replaced, and the installer
  names them.
- **Double-clicking a post-it does something on every note, not on half of them.** It brought the
  terminal to the front on a story that had one running and did nothing at all on any other, so it
  was a gesture you could not rely on. It now goes where the work is: the terminal if one is
  running, the conversation the closed terminal left behind, and a fresh session on a story that
  never had one.
- **"That window is gone" stopped being said about a session that is still running.** Closing a
  Terminal window by hand leaves `claude` thinking inside it, and k0 went on holding a window id
  that no longer answered — so a double click reported the session lost while it was working. k0
  now looks the window up by the name it put on it, brings that one up and writes the id down; when
  there is really nothing left to find, it says the window was closed and the session is still
  running, and offers to open it again.
- **The buttons on a post-it no longer break a word over two lines.** A label that did not fit the
  268 pixels of a note was wrapped mid-phrase, which read as two buttons and made that note stand a
  row taller than the ones beside it.
- **A note written under a story's title is no longer eaten.** The `.k0/` copy dropped the first
  paragraph above the first heading every time it rewrote a file, taking it for the standfirst k0
  prints itself. An epic prints no standfirst, and neither does a story with an empty description
  — so for those, what was quietly deleted was something a person had written. One paragraph per
  rewrite, in the folder whose own README promises that what you add under the title is left alone.
- **A `.k0/` folder no longer appears in a repository that has no backlog.** The sweep wrote the
  README explaining the folder before asking whether there was anything to put in it, which on a
  machine with eighteen checkouts meant eighteen folders nobody had asked for. It appears with the
  first story now, and not before.
- **git taking too long says so.** A command that ran out of time came back carrying git's own
  command line instead of a sentence, because the timeout was recognised by a code that only the
  synchronous calls set. It is the slowest and most confusing failure there is — a commit hook can
  run for fifteen minutes — and it had the least readable answer.
- **A story moved to another repository is numbered from one, not from three.** It was given its
  key in its new home after it had already arrived there, so it counted itself.
- **Changing mode no longer gives up halfway through, in silence.** k0 asked Terminal after every
  window id it had ever recorded, one at a time; on a board of two hundred stories nearly all of
  them named a window closed weeks ago, and the wait for those answers pushed the whole thing past
  its own time limit. It was cut off mid-way: some terminals changed, the rest kept the size they
  had, and the failure was read as "Terminal is not running" and never mentioned. k0 now asks once
  for the windows that are open, which takes about a second whatever the board has been through —
  and a pass that does fail says so in the log.
- **Changing a story's title really does rename its session, running or not.** The field says the
  title is also the session's name, and only the window's title bar kept the promise: a session
  that was still running kept its old name inside Claude Code, and a session that had worked in a
  worktree kept it for good, because the new name was written into a transcript that was not
  there. Now a running session takes the new name the first time you look at it — with its window
  in front of you and Claude Code sitting idle with nothing under the cursor, k0 types `/rename`
  into it and presses Enter, and you see the command go by. It never brings the window up to do
  that, because the keyboard is yours: a terminal jumping up while you type somewhere else took
  your words with it, which is how the first version of this behaved on the author's Mac and why
  it does not any more. What lands in the box is read back before Enter, and anything other than
  the command is deleted rather than sent. A session that has ended gets the name wherever its
  transcript is, worktree or not. On Linux and Windows the running session still waits for its
  end, and `k0-board doctor` says so. Also fixed when the title is changed by a skill rather than
  from the board, which used to rename nothing at all. Checked by hand on macOS on a session in a
  Terminal window; the rest is covered by tests.
- **Notes on a post-it keep their lines.** They are written one per line, and the post-it ran them
  together — `- OMI - Locato` for two notes — so a list did not read like one. Each note now sits
  on its own line, and the post-it shows three of them before trimming, the same as the prompt.

## [0.4.0]

The file viewer stops being read-only, and stops being just a pile of documents. It now shows the
folders a repository is built from, and behind a switch it shows the configuration too — an
`.env`, a `package.json`, a workflow's YAML — laid out as the kind of thing each one is, and
editable in place with a Save button. The name search, meanwhile, turns out to have been quietly
wrong the whole time: it matched letters scattered across a whole path rather than the file you
meant, and it now looks only at the name and shows you why a row is there at all.

### Added

- **Folders, at last.** The file viewer's listing starts with the folders, and clicking one takes
  you inside it: the folders it holds first, then its files. The path is written across the top
  one piece at a time and **every piece is a way back up** — from `docs/backlog/handover` you
  reach `docs` in one click, and the whole repository by clicking its name. The path above an open
  document does the same, so from a file you can step out into the folder it lives in. Arrow keys
  walk folders, Enter goes in, Esc comes out, ⌘-click opens one in another tab, and the address
  follows you so a reload puts you back where you were.
- **Open in Finder.** A button on a folder opens that folder in your file manager, and the same
  button in the row above a file points the file out inside its own folder. It works on macOS,
  Windows and Linux; where a system gives k0 no way to do it, the button stays where it is, greyed
  out, with the reason in its tooltip rather than quietly doing nothing.
- **The `config` button beside the search shows the configuration.** The viewer lists
  documents, which is right until the day you want to check a key in an `.env`. Switch it on and
  `.env` (and `.env.local`, and the rest), `.json`, `.yml`, `.yaml`, `.toml` and `.ini` join the
  listing, the name search and the search inside the text — **including the ones git is told to
  ignore**, because an `.env` is ignored by definition and it is the file you came for. Code stays
  out either way. The switch is remembered, per browser.
- **Configuration opens as the kind of thing it is.** A **JSON** file becomes a tree that folds,
  coloured by type, with the first two levels open — and with **its own search box**, because the
  browser's find does not look inside a closed branch: on a folded tree ⌘F says "not found" for
  something three lines away. This one counts what it found and opens the branches holding it. An
  **.env** becomes a table of names and values, comments kept. **YAML, TOML and INI** keep their
  shape, with keys, values and comments told apart by colour.
- **Configuration and notes can be edited here, with a Save button.** The pencil in the row above
  a document turns it into a text box as tall as the pane — not a small window over it, because a
  README does not fit in one. ⌘S saves, Cancel goes back to what is on disk. Only `.env` and the
  other configuration, `.md` and `.txt`: no code, no PDFs, no images, and no creating or deleting
  files. If the file **changed on disk while you were editing it** — a session wrote it, or you
  did, in another window — the save stops and says so, and what you typed stays exactly where it
  is. k0 will not write over somebody else's work without telling you.
- **A search whose best answer is switched off says so.** Looking for `.env` with the switch off
  used to give eighty files that merely contain those four letters somewhere in their path, and no
  hint that the one you wanted was a click away. Now a line appears above the results — *3
  configuration files also match — show them* — and it is the button: clicking it turns the switch
  on. It appears only when a hidden file would have come **above** everything on screen, so it is
  not there on the searches where it would only be noise.
- **The name search looks only inside the file's own name, and underlines what it found.** The
  directory used to be searched too, scattered letters and all, which is how `.env` once turned up
  `v1.0-ROADMAP.md` — three of its four letters came from `.planning/milestones/`, a folder nobody
  was reading, with no way to see that from the row. Now the directory is never searched, and the
  letters that matched are underlined right in the name: `aud`it-`rep`ort reads as the two words
  you meant. Neighbouring letters are underlined as one stretch, not one by one. The mark is a
  line and not the yellow used for the text search, so the two answers stay apart: yellow means
  the word is inside the file, a line means it is in the name.

### Changed

- **On a card, the git mark sits against the right edge** instead of hanging off the end of the
  repository's name, where it landed in a different place on every note. It is now the same shape
  as the heading of a column, so a row of cards has a line you can read down. A long repository
  name is cut with an ellipsis rather than pushing the mark about.
- Nothing a user can see: the coverage floor moves up to 87% of lines and 85% of branches, which
  is where the two new modules leave it.

## [0.3.0]

k0 could already tell you what each session was costing you in memory, and `Close` on a card was
already how you gave it back. This version is k0 remembering to do that for you: a terminal left
untouched all day is shut by itself, and the card it belongs to stays exactly where it was, ready
to be picked up again. It is careful about which ones — never one that is working, never one with
a question on screen — and it is the first thing in k0 you can change without changing k0, in a
settings file that writes itself.

### Added

- **The terminals you have stopped using close themselves, and the work stays.** A session left
  open goes on costing memory whether or not anybody is looking at it — the `claude` process, the
  MCP servers it started, the browsers those opened — and `Close` on a card has always been the
  cure. Now k0 remembers to do it for you: **after twelve hours with nothing happening, a yellow
  card's terminal is shut and its memory given back**. Nothing is lost. The card stays exactly
  where it is with the status it had, and **Resume** picks the conversation up where it was, the
  same as it always did. Only yellow — *Your turn* — is ever touched: a card that is **working**
  is somebody mid-thought, and a card with a **question or a plan on screen** would lose the very
  thing it was showing you, because a dialog that is open has not been written to the transcript
  yet. A session sitting in a **shell** is left alone too — there may be a command of yours
  running in it, and k0 cannot see what. A window you were using an hour ago is never closed,
  whatever the card's history says: every clock k0 has for that session is consulted and the
  newest one wins.
- **A card says who closed it, and the top bar says the closing is on.** Where a card used to read
  *session closed* it now reads *closed automatically* if it was k0 that tidied it away — same
  italic, same place, one word different. And the memory chip at the end of the top bar carries the
  hours in lighter type: **RAM 79% · CPU 19% · closes at 8h**, with the whole sentence on hover.
  That is where it belongs, because that is where the memory is already being talked about, and
  something that closes your windows for you should never be a surprise. Switched off, the chip
  says nothing rather than *0h* — which would read as "closes immediately" — and the hover says so
  instead.
- **Settings, in a file that is the list of them.** `~/.k0/config.json` — on Windows
  `%LOCALAPPDATA%\k0\config.json` — written out on the first run with every setting already in it
  at its default, so opening it is how you find out what there is to change. It sits beside the
  board rather than inside the app, so an update cannot throw it away, and k0 picks up a change by
  itself without anything being restarted. `closeIdleTerminalsAfterHours` is the first entry:
  **set it to `0` and the closing above never happens**. There is no settings page on the board and
  there is not going to be one — the board is for what changes during a working day —
  so `k0-board doctor` prints the whole list too, with what is in force and where the file is.

### Fixed

- **Resuming a session no longer types the old prompt back in.** A card's prompt belongs to the
  moment the session starts; on **Resume** the conversation had already answered it hours ago, and
  putting it back under the cursor was at best something stale in the way — at worst it was sent,
  because where pasting is not available k0 types it instead. Start is unchanged.

## [0.2.0]

k0 could always tell you how the work stood. This version lets it tell you whether the work is
*running*: a globe in each column heading says whether that repository's site is up, and switches
it on or off from the board. The server it starts belongs to nobody and outlives everything —
the session that asked for it, the other sessions, and k0 itself — which is the one thing a dev
server started inside a session could never do.

### Added

- **A globe next to every repository: is the site up, and one click to change it.** Last on a
  column's heading, after the git mark. Grey is off, green is up, it breathes while it is coming
  up, and red means it was started and did not come up — with the reason and the log a hover
  away. **One click switches it, two restart it**, and while it is green the repository's **name
  is underlined with a green dashed line** and becomes a link that opens the site in another tab,
  on the port it is really listening on. The line is the same green as the globe and stays for as
  long as the server does, so a repository that is up can be told apart from across the board
  without going near it. A
  repository gets one when its `package.json` has a `dev` script, or failing that a `serve` one:
  nothing to configure, nothing to fill in. The point of it is where the server lives: k0 starts
  it **detached and owned by nobody**, so it survives the session that asked for it, every other
  session, and k0 restarting under it. A dev server started inside a session belongs to that
  session and dies with it, which is what made "is the site up" a question nobody could answer
  from the board. k0 also **never asks the server whether it is up** — it makes no network
  requests, here as everywhere else — so "up" means the process is alive and the system says it
  is holding a TCP port open, which is both stronger evidence and where the real port in the
  tooltip comes from. And a server **you** started by hand in a terminal turns the globe green on
  its own within a few seconds, and switches off from the board like any other: a globe that only
  knew about its own servers would sit grey next to a site that is plainly running. On Windows
  that last part is missing, because nothing there can read another process's working directory,
  and k0 says so instead of drawing those servers as off. Tried on a real board, against a
  repository that had a `server-restart` skill to compare with: the globe went green on port
  4321 — read off the running process, not off the port written in the skill — the name opened
  the site, a double click brought it back on a new process with nothing orphaned behind it, and
  a server started by hand in a terminal was picked up and then switched off from the board. And
  the one that matters: after `k0-board restart` the globe was still green and the site still
  answering on the same process.

### Changed

- **A column's heading is two groups now, and the count of post-its is gone.** What you press is
  on the left — the `+` and the fold — and what tells you how things stand is on the right: the
  git mark, and the globe after it. The number that used to follow the repository name has been
  taken out. It sat in the middle of the row taking up the room the name now uses, and it was
  never the answer to a question anybody had: the post-its are right there to be counted, and
  the number moved every time a filter did. Long repository names now give up characters to an
  ellipsis instead of pushing the marks off the end of the row.

### Fixed

- **A tab left open no longer shows you the old interface.** k0 sent its own pages and stylesheets
  with no instruction about keeping them, so the browser decided for itself — and a board left
  open all day went on using the stylesheet it loaded that morning. It showed up the first time
  the globe arrived: the servers switched on and off correctly and the board redrew every second,
  but the heading kept the shape it had before, because the page redraws itself and the stylesheet
  does not. After an update it is worse than confusing: the new k0 on disk, the old one on screen.
  They are a few kilobytes over a connection to your own machine, so nothing is kept now.

- **`Close` gives the memory back without closing the work.** A link at the end of a card's row,
  after `Done` and quieter than it: it stops the session and shuts its terminal — which is where
  the memory was going — and leaves the card exactly where it is, with the colour it had. The one
  asking you something stays red, the one holding a plan up stays amber, the one at your turn
  stays yellow, and `Resume` picks the conversation up where it left off. Until now the only way
  to give a machine its memory back was `Done`, which also declares the work finished, so a dozen
  windows open meant choosing between a struggling computer and a board that lies. It is not there
  while a session is working: stopping one mid-thought is not memory saved, it is work lost. Tried
  on a real board, on a session weighing 380 MB: the window and the process were gone in a second
  and a bit, the card stayed where it was, and `Resume` came back to the same conversation.
- **A ChangeLog page that tells you what you have been doing.** The list-shaped button next to
  the `+` opens a page of its own that reads like a release note: an opening paragraph on how the
  day went, then one block per repository saying what is different now — and, underneath it, what
  is **done but not out yet**. A commit still sitting on your machine, changelog lines written
  but never closed into a version, files never committed. Four windows across the top — Today,
  Yesterday, Week, Month — and it opens on none of them: it opens on the last day you actually
  worked, so on a Monday you get Friday instead of an empty page. Only repositories you touched
  in that window appear, so the one that has been dirty since March stops turning up every
  morning as if it were news, and only your own commits are counted, so a repository shared with
  other people still tells you about your day. The facts sit folded under each block, one line to
  open them, with every commit marked green if it is online and amber if it is still only here.
  The words are written by the Claude Code already on your machine — no key to paste, no account
  to configure, nothing leaving the machine — and they come out in the language you commit in,
  because they are written out of your own commit messages. Nothing is stored: the page is
  written again every time you open it. Without Claude Code it still opens, with the facts and a
  line saying why the rest is missing.
- **The board keeps itself down to what you are working on.** A repository you have not touched
  since the day before your last piece of work folds away by itself: its column leaves the board
  and its name appears in `Old`, the new column next to `Others` and built exactly like it — a
  `+`, a name and the git mark. Click that row and the column comes back at full width for the
  rest of the visit, with everything that was in it. There is nothing to switch on — with a dozen
  repositories open, you arrive in the morning and the three or four you are actually on are the
  ones standing there, side by side. The day is counted back from your last piece of work rather
  than from the clock, so on Monday you find Friday's work instead of an empty board. A column
  with something going on in it — working, planning, asking you something, holding a plan up for
  approval — never folds, whatever its age; a terminal simply left open at *Your turn* folds like
  anything else, and folding closes nothing. And nothing folds while you are looking at it: the
  board tidies itself on the next reload, never out from under your hands.
- **A column can be put away now.** Next to a column's `+`, a button that folds it immediately
  instead of waiting for it to go quiet — for a repository you are finished with for the day. It
  goes faint and refuses on a column with something going on in it, and says why if you hover it.
  It is remembered across reloads, until you fetch the column back or something in it wakes up.
  It closes nothing: no session is stopped and no terminal is shut. What closes a session is
  `Close` or `Done` on a card.
- **The installation ends on the board.** `npx k0-board` now opens it in your browser once
  everything is in place, after the cards have been imported, so the first thing you see is your
  own work and there is no address to copy out of the terminal. `--no-open` finishes without it,
  for installing over SSH. Where the name `k0.localhost` does not resolve, k0 falls back to
  `127.0.0.1` rather than leaving you on a blank page.

### Changed

- **The zoom goes ten per cent at a time.** `+` and `−` used to jump from 100% straight to 80%,
  or up to 125%: the steps in between simply did not exist, and the only way to a size like 90%
  was a pinch on the trackpad — if you knew to try it. Now every click is ten points — 90%, 80%,
  70% and so on, still stopping at 30% and 200% — so where the next one lands is something you
  can guess before you press it. The pinch still gets you to anything in between, and from there
  the next click picks the nearest step.
- **Nothing here changes what you see using k0.** The work went underneath, and it was worth doing
  for two reasons. The tests now run on the machinery Node already ships with rather than on a loop
  written by hand, which turns seven pass-or-fail files into five hundred and twenty-one named
  checks — still a quarter of a second, still nothing to install, but a failure now names the one
  thing that broke instead of the file it was in. And two parts that had never been tested at all
  are: the one that decides whether a request reaching k0 may be answered, which is what stands
  between a web page you happen to have open and a program that opens terminals on your machine,
  and the one that keeps your cards, which is where a mistake loses work you cannot get back.
  Every build from now on refuses to go backwards on how much of k0 is covered.
- **The reasoning behind k0 is now written down where it can be found.** Two documents for whoever
  works on it: the shape of what k0 remembers, and how its tests are put together and what they
  deliberately leave alone. Neither is shipped with the package.
- **Nothing changes for you here either.** Putting out a new version of k0 — the documents brought
  up to date, the tests run, and the version that reaches the registry — is now one road written
  down rather than a sequence somebody has to remember, with a single stop to ask before the step
  that cannot be undone. Like the two documents above, it is for whoever works on k0 and is not in
  the package.

## [0.1.2]

Two things that were in the way every day: a field nobody needed, and a notification that opened
the wrong application.

### Fixed

- **Clicking a notification opens that session's terminal**, on all three platforms. On macOS it
  used to open **Script Editor** with a file dialog: when the Mac would not deliver k0's own
  notifications, k0 fell back to posting one through `osascript`, and a banner posted that way
  belongs to Script Editor rather than to k0 — no card, no click, wrong application. The fallback
  is gone. When macOS refuses the permission, k0 now says so in the menu bar and takes you to the
  Notifications pane — and switch it on there and the menu says so on the next pass, a couple of
  seconds later, instead of leaving you looking at a message that reads as stuck. It writes what
  the answer was in its log, and asks again rather than giving up on the first refusal. On Linux
  the notification carries an action, on Windows the balloon finally has a click.

### Changed

- **A new card asks for three things**: the repository, a title, and what Claude should do when it
  starts — which can be left empty and typed straight into Claude Code. The *Description* field is
  gone: it never went anywhere except onto the note. Imported sessions keep theirs, which is the
  one place it says something, and `/k0-import` still writes it.
- **A note is never taller than it is wide.** Long text used to push a card down the column until
  it stopped looking like a note. The repository, the title, the age and the buttons always show;
  the text in the middle is what gets clipped.

## [0.1.1]

Documentation, and how a release is made. Nothing about k0 itself changed.

### Changed

- The README says what the npm package is, how to keep it up to date, and what each command
  does.
- Releases are published by GitHub Actions through npm's **trusted publishing**, with a signed
  provenance statement and no publishing token kept anywhere — not in the repository secrets,
  not on a laptop. A token that can publish is a token that can be stolen.

## [0.1.0]

The first public release. k0 existed for a while as one person's tool before this; what changed
here is everything that had to change for it to be somebody else's tool as well.

### Added

- **Linux and Windows.** Everything that talks to the operating system now sits behind one small
  contract (`platform/contract.js`), with an adapter per platform. Linux drives terminals through
  tmux; Windows through PowerShell and Windows Terminal. Both are written but **untested by the
  author**, who has neither machine — see the README.
- **`k0-board`, one command to install.** It replaces a 400-line shell script, runs on all three
  platforms, and says everything it is about to change before it changes any of it.
- **`k0-board doctor`**, which prints what your machine can and cannot do, and why.
- **A capability report on the board.** Where a platform cannot do something — control the lid,
  resize a terminal's font, read what is on its screen — k0 says so instead of offering a button
  that quietly does nothing.
- **The first-run invitation to import.** The installer offers to fill the board from the Claude
  Code sessions already on the machine, so it does not open empty.
- MIT licence, contributing guide, code of conduct, security policy, issue templates and
  continuous integration on macOS, Linux and Windows.
- `CLAUDE.md`, the house rules: English everywhere, no dependencies, and what has to be written
  down before a piece of work counts as finished.

### Changed

- **Everything readable is in English**: the interface, the documentation, the messages, and the
  comments in the code.
- **The database moved out of the project directory** into `~/.k0/` (`%LOCALAPPDATA%\k0` on
  Windows), along with the logs and the cache. An existing database is moved there automatically
  the first time the new version starts.
- The mode is called `mode` rather than `modo` throughout — the endpoint, the JSON, the
  preference. An existing preference is migrated, so an upgraded k0 does not forget where it was.
- The handwriting font is bundled instead of being fetched from a font service on every load. k0
  now makes no network requests at all.

### Fixed

- **The API no longer answers web pages.** It used to send a wildcard CORS header on a route that
  serves files from your repositories, which let any site on the internet read them. The header is
  gone, and requests are now checked against the `Host` and `Origin` they arrive with.

### Removed

- The personal fixtures k0 grew up on. `test/clean.test.mjs` now fails the build if any of them
  come back.

[Unreleased]: https://github.com/alessio-ragni/k0-board/compare/v0.14.0...HEAD
[0.14.0]: https://github.com/alessio-ragni/k0-board/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/alessio-ragni/k0-board/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/alessio-ragni/k0-board/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/alessio-ragni/k0-board/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/alessio-ragni/k0-board/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/alessio-ragni/k0-board/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/alessio-ragni/k0-board/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/alessio-ragni/k0-board/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/alessio-ragni/k0-board/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/alessio-ragni/k0-board/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/alessio-ragni/k0-board/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/alessio-ragni/k0-board/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/alessio-ragni/k0-board/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/alessio-ragni/k0-board/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/alessio-ragni/k0-board/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/alessio-ragni/k0-board/releases/tag/v0.1.0

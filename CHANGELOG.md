# Changelog

What is different for somebody using k0, version by version. This k0 starts at 1.0.0, after the
old k0's last version (0.14.0), so the two can take turns on the same board without going
backwards.

## [Unreleased]

### Added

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
- **A type and a module on every story.** The type says what kind of work it is — Bug, Feature,
  Change, Question or Chore — and the module which area of the application it is about, taken
  from the list of the project its repository is in (a repository in no project has types but no
  modules). Both show at the foot of the post-it and in the List, are picked in the story's
  editor, and filter the board: a pill per type, which can be switched off together like the
  status pills, and a menu of modules, both remembered. `/k0-story`, `/k0-epic` and `/k0-split`
  choose them by themselves when they make a story; you correct them on the post-it.
- Discussing an epic now ends by going through costs, alarms and monitoring, and privacy and
  personal data, one at a time; and what is decided not to be done is written down as such, not
  left in the chat.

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

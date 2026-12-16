---
title: Find any story or epic with ⌘K
card: Press ⌘K, type a number, a word of the title or of the notes, and go straight to that session.
summary: Press ⌘K anywhere in k0 to find any Claude Code session or epic by its number, its name or a word of its notes — then jump to its tab or show it on the board.
kicker: type, enter, there
home: yes
order: 65
since: 0.9.0
updated: 2026-12-16
related: terminal, views, ultrawork
---

## One box over the whole board

With a dozen repositories open the board is wider than the screen, some columns have folded away
for being quiet, and a filter may be hiding half of it. Somewhere in there is the story you want to
check on. **⌘K** opens a box over whatever you are looking at, the board or a session, and finds it
for you.

Type its number, `42` or `K42`, with or without the K. Or a word of its title, or a word you
remember from its notes. Half a word is enough, and so are scattered letters: `expo` finds
*Export*, `qfind` finds *Quick find*. Several words narrow it down, because every one of them has
to be there.

The word you typed comes before anything that only looks like it: first the stories with the whole
word in the title, then a piece of one, then the notes, then the scattered letters. Inside each, the
one you touched last is first.

## Why it matters

The question you ask most with many sessions running is *what is that one doing?* Hunting for its
note across three screens of columns is the slow way to answer it. The box goes straight to the
answer: Enter takes you to that session's tab, the same as a
[double click on its note](/features/terminal/).

## How to use it

- **⌘K** opens it, Esc shuts it, the arrows move through the results.
- **Enter**, or a double click on a row, goes to work on it: the session's tab if it is open, the
  conversation it left behind if it was closed, a new session if there was never one. The button on
  the row says which: **Show**, **Resume** or **Start**.
- **⌘Enter** is **On the board**: the story itself, to edit its title or its notes. It is a button on
  the row too.
- **An epic** is found the same way, by number or by name, even when all of its stories are in a
  backlog you have hidden. Enter opens it beside the board: why it exists, its decisions, its stories,
  and the button that hands it all to [a conductor](/features/ultrawork/).
- **One repository at a time**: under the box are the repositories with sessions open, and how many
  each has. Click one and only what belongs to it stays in the list; click it again for all of them.
- With nothing typed, it lists the sessions open in a tab, then the open stories you touched last,
  then the conversations you opened here before. **Open a folder…** starts a session in any folder.

## Small print

- Finished stories are found too, in grey, in the same order as the rest. There Enter shows the
  story, and the button reopens it with its session.
- Epics and repositories come up when the [backlog](/features/backlog/) is on. Choosing a repository
  filters the board on it.
- It searches what the board already has in hand, so typing asks nothing of anyone — and a story
  in a folded column or behind a filter is found all the same.

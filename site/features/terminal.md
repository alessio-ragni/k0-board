---
title: The session, one tab away
card: Every note is a real Claude Code session in a tab of the same window. Double-click the note and you are in it.
summary: k0 runs each Claude Code session in a tab beside the board: double-click its note to go to it, answer its questions with a click, paste pictures, or take it to a terminal.
kicker: double-click, you're there
home: yes
order: 60
since: 0.1.0
updated: 2026-12-21
related: statuses, files, dictation
---

## Claude Code itself, beside the board

k0 does not replace Claude Code. It starts the `claude` already installed on your computer, signed
in as you are, in the right repository and under the story's name, and shows the conversation in a
tab next to the board. There is one window: ⌘0 is the board. Click the star on the
tab in front and it stays next to the board, on ⌘1 to ⌘9, while the others move as their state
changes. To let it go, go back to that tab and click the star again.

A new session is born in **Plan**. **Mode**, beside the box, goes between Plan and Don't ask with a
click or ⌘M; ⌘⇧M goes through all four. The effort and the model are on the right, and **each session
keeps its own**: close k0, update it, open the tab again, and it is still on the ones you gave it.

## Commands that tell you what they take

Type `/` anywhere in a message and the commands are listed, each with a line on what it does. Three of
them are settings, and after their name come the values, the one in use ticked: `/model`, `/effort`,
and `/autocompact`, the size at which Claude summarises the conversation to make room. Pick one and it
is applied at once. Any other command that takes something says what, until you start writing it.

## Why one click matters

With ten sessions open the hard part is not the work, it is *which one is which*. The note tells
you which one needs you; a double click on it brings that tab to the front. The tabs tell you the
same thing: red for a question first, then orange for a plan or a permission, then yellow, then blue.
One asleep keeps the colour it had, after those awake. Before them all, in a stronger red, goes one that says **Stopped**: its
Claude was closed halfway through the work. **Resume**, by the box, has Claude check what was left
half done and carry on.

**⌘⌥←** goes back to where you were — another session, the board, a page — and **⌘⌥→** forward
again, as in a browser.

## How to use it

- Press **+** next to a repository, give it a title, **Quick Start** (⌘↵ from
  the title does the same).
- **Double-click** a note to go to its session, or to pick the conversation up where it was.
- **Double-click the name on a tab** to change it: write, Enter. The number stays, the board follows, and
  Claude goes on working. Esc leaves it as it was.
- **Enter** sends, and so does ⌘↵. **Shift+Enter** starts a new line.
- **⌘V** pastes text, pictures and files copied in the Finder.
- **Drag a file** anywhere on the conversation: its name goes in the box, you go on writing, and Claude
  opens it by itself. It is not copied, so leave it where it is until Claude has read it.
- **Close** stops the session and gives the memory back while the story stays; **Resume** reopens
  the same conversation; **Done** closes the work and its session.

## Questions, plans and permissions

They are cards with buttons, edged in red for a question and in orange for a plan or a permission, and they stay in sight over the box until you answer. On
a question ↑ ↓ and Enter are enough, and there is always room for words of your own. With more than one
question, each answer takes you to the next one still without, even one you had skipped, and **Answer** is
there only when every one has its own: none goes to Claude unanswered by mistake. A message you
write meanwhile waits, in sight, and goes once the card has its answer.

What Claude wrote can be clicked too: a file, a story, a command such as `/k0-verify K42`, and the
number or the bullet of every line of every list, which puts that line in the box, quoted, ready for
your comment. The text of the line is only text: double-click a word and it is selected.

A command you click goes in the box after what you had already written, and a second one joins it. The
**Verify**, **Done** and **Next** buttons go at once, and take your words along in the same message.

## One story, one tab

Started a story in the wrong repository? Open it again in the right one: the new session takes it, the
tab of the old one closes by itself, and the story moves to the board of the repository you are now in,
with the number it had. The same number is never in two tabs.

## Show it, instead of describing it

Double-click a screenshot in the box and it opens large. Draw on it in five colours, or click on a thing to
point at it: each mark gets a number and a note of its own, and Claude gets the picture with the marks and your
words. On a Mac, with dictation on, click while you speak, and each number lands in the sentence where you
said it.

## The commands you use most

Type `/` and the five you gave most often in that repository in the last week come first, so `/` and Enter does
the one you always do. From the first letter on, the list is the whole one.

## Ask another session

Type `@` and pick another session from the list: *ask @K42-Fix-Login which port it uses*. Claude asks
it, the other one answers, and they go on until they are done, without you carrying messages. One that
sleeps is woken in a tab behind yours. The other one only answers, unless you wrote that it should do
the work, and after ten messages they stop and come back to you.

## Copied with its formatting

Select a piece of the conversation and press ⌘C. In Word, Pages or a mail the bold, the lists, the
links and the space between paragraphs are still there. WhatsApp gets its own marks, `*bold*` and
`- line`, and shows them as formatting. Where only plain text goes you see those marks as they are. A
word, a command or a piece of one block of code is copied with none. On Windows there are only the
marks, for now.

## A block of commands, run where it is written

A block of terminal commands in a conversation has two icons at its corner: copy, which turns into a
tick for a moment once it copied, and **Run**, which opens Terminal in the session's folder and runs
them there at once, without copying and pasting.

## Out to a terminal, and back

Type `/terminal` and the conversation moves to a Terminal window, with everything Claude Code does
there. Double-click its note and it comes back to a tab, as soon as Claude is not working. One
conversation is never open in two places.

## Small print

- A tab left alone for five minutes gives its memory back; the conversation stays on screen, and
  writing in it wakes it.
- Claude Code's mods do not draw here, the status line included, and `!` to run a shell command is
  not there. For those, `/terminal`.

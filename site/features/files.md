---
title: Every file a session touched
card: Open what a session changed beside the conversation — a search that finds the rest of the repository, and a clean PDF.
summary: The files of each Claude Code session, beside the conversation — what it changed, a search by name over the whole repository, and a clean PDF on A4.
kicker: what did it touch
order: 110
since: 0.1.0
updated: 2026-12-15
related: git-and-globe, terminal, changelog
---

## Beside the conversation

Press **⌘F** in a session, or the panel icon at the end of its coloured bar, and choose **Files**:
everything Claude changed in this conversation, the latest first, a file it created marked *new*.
Click one and it opens **beside the conversation**, half the width or the whole of it. The panel is
as wide as you drag it.

## Finding the one you meant

The search takes a piece of a file's name, or of its path: `audit` finds `docs/audit-report.md`. Two
switches say where it looks:

- **Only modified** is on at first. Off, the list and the search cover the whole repository, and
  what Claude touched is marked *changed*.
- **Only documents** leaves what you read and print: Markdown, HTML, text, PDF and the like. In a
  real repository code is 95% of the files, and among two thousand `.tsx` files the document you
  were after cannot be found.

## The git mark is also a door

Click the git mark on a column or a story and the changed files open **in a tab of their own**, with
the board left where it is: documents and settings files, the list on the left, the file beside it.
From a story it is what that session touched, in the working tree or in commits made since it
started.

## How a file reads

Markdown is laid out, code is coloured, a picture is a picture. It is for reading: nothing is edited
there. **Open**, at the top of a file beside a conversation, hands it to the program your computer
uses for it.

File names in Claude's answers can be clicked as well: a document opens in its own program, a folder
is shown in the Finder. So is a file that is not plainly a document, since a click never starts a
program.

## On paper

**Export PDF** lays the document out on A4 — margins, page numbers, code in a fixed-width face —
saves it in Downloads and offers **Show in Finder** or **Open**. It needs Google Chrome or Chromium
on the computer, which prints it without opening a window.

# Shortcuts

Every key of the k0 window, and the scheme they follow. Settings → Shortcuts shows the same list,
read from the same table (`SHORTCUTS` in `app/src/desk.rs`); this file says why each key is where
it is. They cannot be changed yet.

## The scheme

- **⌘ + a letter is an action of the window**: the first letter of what it does when it is free
  (⌘F Files, ⌘M Mode, ⌘K search as in most apps).
- **⌘⇧ + a letter is a k0 action** on the story of the session in front, by its first letter:
  ⌘⇧S Discuss, ⌘⇧P Plan, ⌘⇧W Work, ⌘⇧U Ultrawork, ⌘⇧V Verify, ⌘⇧D Done; the UAT is ⌘⇧T, for *try*, since U is taken. They work on any story that is not closed or put
  aside, whatever its next step. They send what the box says too, in one message that ends with the command.
- **⌘⌥ + an arrow moves you**: ⌘⌥← goes back to what was in front before — a session, the
  board, Settings or another page — and ⌘⌥→ forward again, as in a browser. A tab that was closed is skipped.
- **⌘ + a number goes to a place**: ⌘0 the board, ⌘1 … ⌘9 the tabs with a star, in the order
  they were given it. The others have no number: they move as their colour changes, and so would it. Going to a session, by
  key or by a click on its tab, puts the cursor in its box.
- **The keys every Mac app has stay what they are**: ⌘C, ⌘V (pictures and files too), ⌘X, ⌘Z, ⌘A, ⌘, for
  Settings, ⌘+ and ⌘− for the size of the text.
- **Windows is the same with Ctrl instead of ⌘**: Ctrl+F, Ctrl+Shift+D, Ctrl+Alt+←, Ctrl+1 …

## All of them

| Mac | Windows | What it does |
|---|---|---|
| ⌘0 | Ctrl+0 | The board |
| ⌘1 … ⌘9 | Ctrl+1 … Ctrl+9 | The tab with a star in that place; with no star there, nothing |
| ⌘⌥← | Ctrl+Alt+← | Back, to where you were |
| ⌘⌥→ | Ctrl+Alt+→ | Forward again |
| ⌘K | Ctrl+K | Search |
| ⌘, | Ctrl+, | Settings |
| ⌘F | Ctrl+F | Show or hide the side panel (Context, Story, Files) |
| ⌘↵ | Ctrl+Enter | Send. In the title of a story on the board, Quick Start (or Resume); Enter alone only saves it |
| ⌘M | Ctrl+M | Mode: Plan and Don't ask, back and forth (from Ask or Edits, Plan) — a click on Mode does the same |
| ⌘⇧M | Ctrl+Shift+M | Mode: every one in turn, Ask and Edits allowed included |
| ⌘⇧S | Ctrl+Shift+S | Discuss the story first, when it is still vague (k0 action) |
| ⌘⇧P | Ctrl+Shift+P | Plan the story, asking what is missing (k0 action) |
| ⌘⇧W | Ctrl+Shift+W | Work: do what the plan says (k0 action) |
| ⌘⇧U | Ctrl+Shift+U | Ultrawork: the work led by this session and done by agents (k0 action) |
| ⌘⇧T | Ctrl+Shift+T | UAT: try the product for real, step by step (k0 action) |
| ⌘⇧V | Ctrl+Shift+V | Verify the story against its decisions (k0 action) |
| ⌘⇧D | Ctrl+Shift+D | Done: close the story (k0 action) |
| ⌘+ / ⌘− | Ctrl++ / Ctrl+− | Bigger or smaller text |
| ⌘V | Ctrl+V | Paste — pictures and files too, in the box and in a question's own words |

With the mouse: a double click on the tab of a session changes its name (Enter keeps it, Esc does not); a double click on a picture in the box opens it to be drawn on, where ⌘Z takes back the last thing drawn and Esc puts it away; a click on the star of the tab in front keeps the tab next to k0, and another lets it go; a click on a story named in the conversation opens it; a click on a command
(`/k0-verify K42`) puts it in the box after what is there, with a space after it, and ⌘-click (Ctrl-click on Windows) sends it at once. A
click on the number or the bullet of a line Claude wrote quotes the line in the box, ready for your
comment; on its text, a click only selects.

A file dragged from the Finder and let go anywhere on a session goes in its box by its name, and Claude
reads where it is; a picture goes as a picture. On a question's own words, it goes there.

What you select and copy (⌘C) keeps its bold, its lists and its links: formatted in Word, Pages or a
mail, with WhatsApp's own marks (`*bold*`, `- line`) where only plain text goes. A word, a command or
a piece of one block of code is copied as it is. On Windows only the marks, for now.

A `/` opens the list of commands and skills wherever in the message it is written: ↑ ↓ move in it,
Enter or Tab puts the one picked there, Esc puts the list away. Enter sends the command at once only
when it is the whole message.

In the box you write in, Enter sends; on a line of a list Enter and Shift+Enter both go on with
the list, and Tab / Shift+Tab move the line in and out. On a question, ↑ ↓ move between the
choices and Enter picks one, even when the box does not have the cursor.

## What these keys take away

⌘⇧← and ⌘⇧→ are not taken: in the box they select to the start or end of the line, as in any Mac app.

- **⌘F** finds text in a text box elsewhere; k0 has no find in its box, so ⌘F is the side panel.
- **⌘M** minimizes the window in most Mac apps; in k0 it is the mode.
- **⌘V** stays Paste; Verify is ⌘⇧V, which in some apps pastes without the formatting — k0's box
  has no formatting to drop.
- **⌘⇧W** closes a window in some apps; k0 has one window, and ⌘⇧W is Work.

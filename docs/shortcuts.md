# Shortcuts

Every key of the k0 window, and the scheme they follow. Settings → Shortcuts shows the same list,
read from the same table (`SHORTCUTS` in `app/src/desk.rs`); this file says why each key is where
it is. They cannot be changed yet.

## The scheme

- **⌘ + a letter is an action**: the first letter of what it does when it is free (⌘F Files,
  ⌘D Done, ⌘M Mode, ⌘K search as in most apps).
- **⌘⇧ + the same key is its variant**: ⌘⇧D is Verify, the step before Done.
- **⌘⇧ + an arrow moves you**: ⌘⇧← and ⌘⇧→ go to the session before and after.
- **⌘ + a number goes to a place**: ⌘0 the board, ⌘1 … ⌘9 the session tabs as they are shown —
  the ones waiting for you first, then the others in the order they were opened.
- **The keys every Mac app has stay what they are**: ⌘C, ⌘V (pictures too), ⌘X, ⌘Z, ⌘A, ⌘, for
  Settings, ⌘+ and ⌘− for the size of the text.
- **Windows is the same with Ctrl instead of ⌘**: Ctrl+F, Ctrl+Shift+D, Ctrl+Shift+←, Ctrl+1 …

## All of them

| Mac | Windows | What it does |
|---|---|---|
| ⌘0 | Ctrl+0 | The board |
| ⌘1 … ⌘9 | Ctrl+1 … Ctrl+9 | The session tab in that place, as shown: the ones waiting for you first |
| ⌘⇧← | Ctrl+Shift+← | The session before (from the last, round to the first) |
| ⌘⇧→ | Ctrl+Shift+→ | The session after |
| ⌘K | Ctrl+K | Search |
| ⌘, | Ctrl+, | Settings |
| ⌘F | Ctrl+F | Show or hide the side panel (Info, Files) |
| ⌘↵ | Ctrl+Enter | Send |
| ⌘M | Ctrl+M | The next mode |
| ⌘⇧D | Ctrl+Shift+D | Verify the story |
| ⌘D | Ctrl+D | Done: close the story |
| ⌘+ / ⌘− | Ctrl++ / Ctrl+− | Bigger or smaller text |
| ⌘V | Ctrl+V | Paste — pictures too, in the box and in a question's own words |

In the box you write in, Enter sends; on a line of a list Enter and Shift+Enter both go on with
the list, and Tab / Shift+Tab move the line in and out. On a question, ↑ ↓ move between the
choices and Enter picks one, even when the box does not have the cursor.

## What these keys take away

- **⌘⇧← / ⌘⇧→** select to the start or end of the line in any text box on a Mac. In k0 they move
  between sessions everywhere, the box included: chosen on purpose, so the arrows mean one thing.
- **⌘F** finds text in a text box elsewhere; k0 has no find in its box, so ⌘F is the side panel.
- **⌘M** minimizes the window in most Mac apps; in k0 it is the mode.
- **⌘V** stays Paste, which is why Verify is ⌘⇧D and not ⌘V.

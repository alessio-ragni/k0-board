---
name: k0-settings
description: Changes the settings of the k0 window — theme, font, text size, notifications, closing summary, handovers that start alone, weekends in the weekly share. Use for "dark theme", "bigger font", "tema scuro", "testo più grande", "spegni le notifiche", "togli il riepilogo finale". Not for Claude Code's own (model, effort).
---

# k0-settings

k0 keeps its looks in one JSON file and watches it: whatever is written there shows in
the window within half a second, with no restart and nothing else to do.

## The file

`~/.k0-desk/settings.json` — or, when the environment variable `K0_DESK_HOME` is set,
`$K0_DESK_HOME/settings.json`. If it does not exist yet, create it.

```json
{
  "theme": "dark",
  "font_family": "System",
  "font_size": 16,
  "notifications": true,
  "handover_autostart": false,
  "closing_summary": true,
  "weekends": true
}
```

| Key | Allowed values | Meaning |
|---|---|---|
| `theme` | `"light"`, `"dark"`, `"system"` | Light, the calm dark one, or whatever the Mac is set to |
| `font_family` | `"System"` or the name of a font installed on the Mac (`"Helvetica Neue"`, `"Avenir Next"`, `"Menlo"`, `"Georgia"`…) | The letters of everything in the window |
| `font_size` | a number from `10` to `28` (default `16`) | The size of ordinary text; everything else follows it |
| `notifications` | `true` or `false` (default `true`) | A Mac notification when a story needs an answer or an approval — the same switch as the menu bar's |
| `handover_autostart` | `true` or `false` (default `false`) | A handover story (`/k0-handover`) starts its own session in Plan as soon as it is created, instead of waiting for a click on the board |
| `closing_summary` | `true` or `false` (default `true`) | Claude ends a piece of work with *What I did* and *What's left for you*, in numbered lines. Counts from the next new conversation: say so when you change it |
| `weekends` | `true` or `false` (default `true`) | Saturday and Sunday count among the days the week's allowance is shared over, in the side panel's Context |

A key left out keeps its default. A value that makes no sense is ignored, not an error, with two
leniencies: `theme` is read without regard to case and also takes `"auto"` or `"mac"` for
`"system"`; a `font_size` outside 10–28 is brought to the nearest end (40 reads as 28). Whenever
the window itself writes the file (the settings page, ⌘+ and ⌘−, the menu bar's switch) it writes
all six keys.

## How to do it

1. Read the file if it is there, so the keys you are not changing stay as they are.
2. Change only what was asked: "bigger font" is `font_size` + 2 (no more than 28), "smaller"
   is − 2 (no less than 10); "dark theme" is `"theme": "dark"`; "come il Mac" is `"system"`;
   "turn notifications off" is `"notifications": false`.
3. Write the whole file back as valid JSON.
4. Say in one line what changed. Do not ask to restart anything: the window has already
   changed.

The person can do the same in the window: ⌘, opens the settings page, ⌘+ and ⌘− change the
size by one point from anywhere, and the notifications switch is on the settings page and in the
menu bar. Those write this same file.

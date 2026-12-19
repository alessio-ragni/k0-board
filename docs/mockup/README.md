# The mockup of k0

k0 as it looks and behaves on every device: the Mac, the phone, the tablet, a browser and the car.
Open `index.html` with a double click; there is nothing to build and it needs no network. The
devices share the same sample sessions, so an answer given on one shows on the others. `#phone`,
`#tablet`, `#web`, `#car`, `#all` and `#features` open it there.

It is not a drawing of something to come, kept until the thing is made. It is the model of k0 that
stays: every feature of a session, the board and the search is in it, and changes with k0. Settings,
Usage, Changelog, What's New and the roadmap are left out on purpose. So are the pages of k0 Cloud
(Projects and its people, Requests, Keys, the one to join a project): they are used in a browser, not in k0.

## The rule

**Whoever changes what a person sees in k0 changes the mockup in the same story, on every device**,
or writes why it is not there. A correction asked for on one device holds for all of them.

1. Draw the change, on each device it belongs to.
2. Say it in `features.js`: what becomes of it on the Mac, the phone, the tablet, the web and the car.
3. `node scripts/mockup/check.mjs`, then `node scripts/mockup/walk.mjs`.

## How it is kept

- **`scripts/mockup/check.mjs`** compares the mockup with k0's source: the names and colours of the
  states, the modes, the paper, the keys, the steps of a story, the words on the buttons, and every
  screen k0's tests photograph. `cargo test` runs it, so k0 cannot drift away from it in silence.
- **`scripts/mockup/walk.mjs`** goes down every path of it in a Chrome of its own, on every device.
- **Whether it looks like k0** no script can say. `K0_DESK_SHOTS=<folder>` keeps k0's own pictures
  (the README of the repository says how), `walk.mjs <folder>` the mockup's: put them side by side
  before a release.

When the mockup is ahead of k0, because something was decided here and is still to be done there, it
is written in `K0.ahead` (`k0.js`) and shown under *Features*. The check fails once k0 has caught
up, so that the line is taken away.

## What is where

| | |
|---|---|
| `k0.js` | what has to be the same in k0: names, colours, keys, steps, words |
| `features.js` | every feature, on every device, and the photographs that show it |
| `sessions.js` | the sample sessions, and what a person does to them |
| `parts.js` | what every device draws: the conversation, the cards, the box |
| `mobile.js` | phone, tablet and web: one interface, narrow or wide |
| `mac.js` | the Mac's tabs, side panel, board and search |
| `car.js` | the car, pressed or spoken, and every screen of it side by side |
| `page.js`, `style.css` | the page around them |

## Not drawn, and why

- **A story has one tab** (K1842): when another session takes a story, the old session's tab closes
  and the story moves to the new session's repository with its key. Nothing new is drawn — there is
  simply one tab fewer — so the mockup, which never shows two tabs for one story, already holds it.

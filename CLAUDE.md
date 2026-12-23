# k0

Before changing anything a person sees in k0's window — the tab strip, pages, the menu, a
session's bar or composer, links, keys — read `.claude/skills/k0-ui-window/SKILL.md` and keep to
it. The repository is written in English.

The mockup in `docs/mockup` is k0 on every device, and stays alive: whoever changes what a person
sees in a session, the board or the search changes the mockup in the same story, on the Mac, the
phone, the tablet, the web and the car, or writes there why it is not on one of them
(`docs/mockup/README.md`). `cargo test` fails when the two part ways.

k0 is one program for the Mac and for Windows: whatever is built is built for both in the same story,
and tried on both, or the story says why it is not on one of them. There is no Windows here: it is
tried on GitHub's, with `.github/workflows/build.yml` on the candidate's branch, pushed when
the user says so. A green run there is not a trial: GitHub's machine has everything on it and nobody
clicks. What changes on Windows is tried on the virtual machine too (`docs/windows-trial.md`), and no
version is published before that whole list is done on its installer. `/release-dev` prepares the version for the computer it runs on; `/release-public`
always publishes the Mac and Windows together, or nothing.

Every story of k0 is tried before it is called finished, and its plan says so: once the tests pass,
each thing that was asked for is done in k0 Dev's own window, drawn off the screen, with a picture
of each on the story's UAT — `cargo run --release -p k0-desk --example trial -- <steps.json>`, whose
first lines say how. It takes no screen and no keyboard, and changes nothing in the k0 in use. What
needs the real window (the Dock, the menu, notifications) is tried with `scripts/mac-app.sh --dev`,
which opens minimized: never bring it in front of somebody who is working. What neither can show is
named, with the test that covers it. Sessions, windows and stories opened for the trial are closed
and deleted at the end.

## Chrome — always closed clean

On a Mac every start of the installed Chrome makes a copy of itself (about 2 GB), and the copy stays on disk when
Chrome is killed, even by a plain `kill`. So, in code, scripts and sessions:

- To print, photograph or test a page, prefer Playwright's Chromium or `chrome-headless-shell`: they make no copy.
- Whoever starts the installed Google Chrome always passes `--disable-features=MacAppCodeSignClone`.
- `close()` always in a `finally`, on errors, timeouts, SIGINT and SIGTERM too; never `process.exit()` before it.
- Never `pkill`, `killall` or `kill -9` as the way to close Chrome: use `Browser.close`.
- A Chrome opened in a session is closed before the session ends. Never delete anything in `/private/var/folders`.

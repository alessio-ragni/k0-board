# k0

Before changing anything a person sees in k0's window — the tab strip, pages, the menu, a
session's bar or composer, links, keys — read `.claude/skills/k0-ui-window/SKILL.md` and keep to
it. The repository is written in English.

The mockup in `docs/mockup` is k0 on every device, and stays alive: whoever changes what a person
sees in a session, the board or the search changes the mockup in the same story, on the Mac, the
phone, the tablet, the web and the car, or writes there why it is not on one of them
(`docs/mockup/README.md`). `cargo test` fails when the two part ways.

Every story of k0 is tried before it is called finished, and its plan says so: once the tests pass,
each thing that was asked for is done in k0 Dev's own window, drawn off the screen, with a picture
of each on the story's UAT — `cargo run --release -p k0-desk --example trial -- <steps.json>`, whose
first lines say how. It takes no screen and no keyboard, and changes nothing in the k0 in use. What
needs the real window (the Dock, the menu, notifications) is tried with `scripts/mac-app.sh --dev`,
which opens minimized: never bring it in front of somebody who is working. What neither can show is
named, with the test that covers it. Sessions, windows and stories opened for the trial are closed
and deleted at the end.

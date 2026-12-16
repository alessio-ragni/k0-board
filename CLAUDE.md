# k0

Before changing anything a person sees in k0's window — the tab strip, pages, the menu, a
session's bar or composer, links, keys — read `.claude/skills/k0-ui-window/SKILL.md` and keep to
it. The repository is written in English.

The mockup in `docs/mockup` is k0 on every device, and stays alive: whoever changes what a person
sees in a session, the board or the search changes the mockup in the same story, on the Mac, the
phone, the tablet, the web and the car, or writes there why it is not on one of them
(`docs/mockup/README.md`). `cargo test` fails when the two part ways.

Every story of k0 is tried in **k0 Dev** before it is called finished, and its plan says so: once
the tests pass, `scripts/mac-app.sh --dev`, then each thing that was asked for is done by hand
there, and what was seen is reported. What k0 Dev cannot show (it runs no server and no Claude of
its own) is named, with the test that covers it. Sessions, windows and stories opened for the
trial are closed and deleted at the end.

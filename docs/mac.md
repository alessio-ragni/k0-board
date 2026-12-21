# The Mac side of k0

What used to be two separate apps in the old k0 — the menu-bar icon (`menubar/K0MenuBar.swift`) and
k0 Dictate (`dictate/K0Dictate.swift`) — is now part of the k0 app. The crate `mac/` (`k0-mac`) holds
it; the app calls it.

Every decision is plain Rust and unit-tested (`cargo test -p k0-mac`). Only the drawing and the
system calls live behind `cfg(target_os = "macos")`, run on the main thread, and are never run by
the tests.

## The pieces

| Piece | Pure part (tested) | macOS part |
|---|---|---|
| Menu-bar item | `board` (snapshot from `/api/board` or `/api/status`, the attention rule), `tray` (icon, count, tooltip, menu) | `status_item::StatusItem` |
| Notifications | `notify::Rules` (when to notify), `notify::story_of` (click → story) | `notifications::Notifications` |
| Power modes | `board::Mode`, `tray::Action::Mode` | none: the server applies the mode |
| Image paste into Terminal | `clipboard::ImagePaste`, `clipboard::to_remove` | `pasteboard::SystemPasteboard`, `pasteboard::terminal_in_front` |
| Copy with formatting | `k0_desk::copying` (Markdown to HTML and to WhatsApp's marks) | `pasteboard::write_formatted` |
| Shift+Enter in Terminal | `shift_enter` (paths, commands, `apply`) | `terminal::watch_shift_enter` |
| k0 Dictate | `dictate` (bundle paths, launch agent plist, launchctl commands) | the Swift helper in `mac/dictate/` |

### Menu-bar item

`tray::model(snapshot, switch)` gives everything the item shows:

- The icon is a small rounded square. It is filled with the colour of the most urgent live session: red for a question, orange for a plan, yellow for your turn, blue for working or planning. With nothing going on it is a grey outline.
- Beside the icon is the number of stories waiting for you, and nothing when there are none.
- The menu lists the stories waiting for you, most urgent first. Below them come Open k0, Notifications (a tick, or "Notifications blocked by macOS…" when macOS refuses), the four modes Sleep, Away, Nerd and Driving as ticks with a one-line hint each, and Quit (⌘Q).
- If the board could not be read: a dark icon, "Board not responding", the modes greyed out and nothing ticked.

Compared with the Swift app, "Dashboard" became "Open k0", and "Restart" is gone because the
server now lives inside the k0 app.

### Notifications

The rules are ported from `notifyNew`:

- Only a story's move into Needs answer or Needs approval is notified.
- Each move is notified once.
- Nothing is notified on the first look after launch.
- Nothing is notified for the session you are already looking at.
- With the switch off, the moves still count as seen, so switching it back on does not deliver a backlog.

A click hands the story id back, read from the identifier `k0-<id>-<STATUS>`.

macOS delivers notifications only to a signed `.app` that LaunchServices knows about. Run
unbundled (`cargo run`), `Notifications::new` returns `None` instead of letting the
notification centre throw, and the menu then has no Notifications entry. The permission is read
again on every `refresh()`. It is requested only while it has never been asked for, and at most
once every 15 refreshes.

### Terminal helpers (behind a setting)

These two only matter for sessions still opened in Terminal.app. The app runs them only when a
setting is on.

- **Image paste:** while Terminal is in front, an image on the clipboard is saved to `<k0 home>/cache/images/clipboard-<launch>-<n>.png` and its path replaces it. When you leave Terminal, the image goes back. Images older than a day go, and so do the oldest once the folder passes 200 MB.
- **Shift+Enter:** two seconds after Terminal quits, and once at start if it is not running, Esc+Enter is written as the Shift+Enter binding in the default and startup profiles. It is written only up to macOS 26, after a one-time backup to `com.apple.Terminal.plist.k0.bak`.

### k0 Dictate

The Swift sources began as a copy of the old k0's (`mac/dictate/K0Dictate.swift`, `Info.plist`).
`mac/dictate/build.sh` builds the unsigned helper. `scripts/mac-app.sh` places it at:

```
k0.app/Contents/Library/LoginItems/k0 Dictate.app/Contents/MacOS/k0-dictate
```

`Contents/Library/LoginItems` is Apple's place for a helper app started at login. It also leaves
the door open to `SMAppService` later without moving anything.

A launch agent starts the helper: `~/Library/LaunchAgents/com.k0.dictate.plist`, whose program
is that path **inside** k0.app. Delete k0.app and the agent has nothing to start. The agent
is the same one the old k0 wrote:

- `K0_PORT` is set in its environment.
- `RunAtLoad` is on.
- `KeepAlive` restarts it after a crash, but not after a clean exit: the helper exits cleanly when another copy is already running.
- Its logs are `<k0 home>/logs/com.k0.dictate.{out,err}.log`.

The helper keeps the identifier and label `com.k0.dictate` of the old k0, on purpose:

- The Microphone and Accessibility grants are tied to that identifier (and the signature).
- The helper refuses to run beside another `com.k0.dictate`.
- Registering it from the k0 app replaces the old k0's agent instead of running two copies that would both paste.

Signed ad hoc, the helper is a stranger to those grants: launchd starts it and macOS stops it at
once (`last exit reason = OS_REASON_TCC` in `launchctl print gui/$(id -u)/com.k0.dictate`). So
`scripts/mac-app.sh` signs it with k0's local certificate ("k0 local signing", in
`<k0 home>/dictate/signing.keychain-db`) and **stops with an error** if that fails, instead of
falling back to ad hoc in silence; `--ad-hoc` is the way to accept it on purpose. A release
downloaded by the updater is signed ad hoc by CI: before it takes the running app's place, the
updater checks it, signs the helper and then the app with the same certificate (the keychain on
the user's list only while signing), and checks it again — so dictation keeps its grants across
updates. Without the certificate it installs the release as it came; if signing fails it installs
it all the same and, after the restart, the tab bar says once that `scripts/mac-app.sh --install`
is needed.

Inside `k0.app`, the helper is k0's to macOS: the microphone and speech recognition are asked
for in k0's name, so k0's own `Info.plist` carries `NSMicrophoneUsageDescription` and
`NSSpeechRecognitionUsageDescription` (the helper's words). Without them macOS stops the helper
the moment it starts, every time, with the same `OS_REASON_TCC` — however it is signed.

**Speaking and pointing.** While somebody draws on a picture in k0, the helper says when it starts and stops
listening (`/api/dictate/listening`) and the window says when each number was put (`/api/dictate/marks`). With the recording the helper
sends the moment the microphone really opened, and the server writes each number after the word being said then:
Whisper gives a time for every piece of a word, right to about half a second and least sure beside a pause, so the
end of a sentence counts as nearer (`placed` in `server/src/services/dictate.rs`). Apple's engine hears in the helper, which sends its words with their times to
have the numbers put in.

The helper still talks to the board over HTTP: `127.0.0.1:$K0_PORT`, routes `/api/dictate/*`.
The Rust server has to serve them, as `server/dictate.js` does in the old k0. Dictation needs macOS 26
(`dictate::supported`).

## The API the app calls

All on the main thread unless said otherwise.

```rust
// At launch
let tray = k0_mac::status_item::StatusItem::new(mtm, |action: k0_mac::Action| { /* send to the app */ });
let notes = k0_mac::notifications::Notifications::new(mtm, |story_id: i64| { /* open that story */ }); // Option
let mut rules = k0_mac::notify::Rules::new();

// On every look at the board (the Swift app did every 2 s)
let snapshot = k0_mac::Snapshot::from_board(&board_json);        // None for a `same: true` answer: keep the last
//   or Snapshot::from_status(&status_json); a short answer still carries the mode: last.with_mode_from(&json)
if let Some(n) = &notes { n.refresh(); }
let switch = notes.as_ref().map_or(k0_mac::NotificationsSwitch::Unavailable, |n| n.switch(settings_notifications_on));
tray.draw(&k0_mac::tray::model(snapshot.as_ref(), switch));     // None when the board could not be read
if let (Some(n), Some(s)) = (&notes, &snapshot) {
    for notice in rules.pass(s, settings_notifications_on, |story| looking_at(story)) { n.post(&notice); }
}
```

`looking_at` is true when k0 is in front on that story's tab, or when
`k0_mac::terminal::front_window_is(story.window)` says so. The second check blocks for about
50 ms through Apple Events, so call it only for a candidate.

What each `Action` asks the app to do:

- `OpenBoard`: bring k0 to the front, on the board.
- `Story(id)`: bring k0 to the front, on that story's session.
- `Mode(m)`: apply the mode in-process, or send `POST /api/mode {"mode": m.key()}`.
- `ToggleNotifications`: flip the setting.
- `OpenNotificationSettings`: call `k0_mac::notifications::open_settings()`.
- `Quit`: quit k0.

Clicking the mode that is already ticked sends nothing.

Terminal helpers, only while their setting is on:

```rust
let mut paste = k0_mac::clipboard::ImagePaste::new(k0_mac::clipboard::folder(&k0_home), launch_secs);
let mut pb = k0_mac::pasteboard::SystemPasteboard::new();
// every 0.3 s:   paste.tick(&mut pb, k0_mac::pasteboard::terminal_in_front(), k0_mac::clipboard::write_file);
// every 10 min:  k0_mac::clipboard::sweep(&k0_mac::clipboard::folder(&k0_home));
let shift_enter = k0_mac::terminal::watch_shift_enter(home_dir); // keep it; drop it to stop
```

Dictation, when its switch on the board is turned on or off. These block, so call them off the
main thread:

```rust
let desk = k0_mac::dictate::desk_bundle(&std::env::current_exe()?); // None when not run from a .app
let agent = k0_mac::dictate::Agent::new(&desk?, port, &k0_home);
if agent.differs_from(std::fs::read_to_string(k0_mac::dictate::plist_path(&home)).ok().as_deref()) {
    k0_mac::dictate::register(&agent, &home)?;   // writes the plist, bootout + bootstrap: starts now and at login
}
k0_mac::dictate::unregister(&home)?;             // switch off: bootout, quit strays, remove the plist
k0_mac::dictate::start(&home)?;                  // start a registered agent that was stopped
k0_mac::dictate::stop();                         // until the next login
k0_mac::dictate::restart()?;
```

Each sequence also exists as data, for logs and tests: `register_commands`,
`unregister_commands`, `kickstart`, `bootout`, `print`, `bootstrap`.

A new signature of the helper (a different `designated_requirement`, or ad hoc) means macOS
keeps showing the old grants switched on while refusing the new app. Running
`dictate::reset_permissions()` once makes it ask again, which is what the old k0 did after such a
rebuild.

## Building the bundle

```
scripts/mac-app.sh             # release build → dist/k0.app
scripts/mac-app.sh --install   # and copy it to ~/Applications/k0.app (plus lsregister, for notifications)
scripts/mac-app.sh --debug --no-build --ad-hoc   # bundle what is already built, never look for the certificate
```

- **Signing** works like the old k0's: the helper first, then k0.app.
  - If `<k0 home>/dictate/signing.keychain-db` and `signing.pass` exist and hold the identity "k0 local signing", both apps are signed with it, and the keychain goes on the user's search list only for the length of the signatures.
  - Otherwise both are signed ad hoc.
  - The script never creates the certificate; the old k0's `dictate/sign.sh` did.
- **Entitlements:** none. Neither app uses the hardened runtime or the sandbox, as in the old k0. Turning the hardened runtime on would need `com.apple.security.device.audio-input` on the helper, and `com.apple.security.automation.apple-events` on k0.app for Terminal.
- **Info.plist, k0.app:** `CFBundleName` and `CFBundleDisplayName` are `k0`; the identifier stays `com.k0-board.desk` and the program `k0-desk`, from when the app was called K0 Desk, so the notification permission carries over. Notifications need no usage string, and `NSAppleEventsUsageDescription` already covers asking Terminal for its front window.
- **Info.plist, helper:** the old k0's own file, with `LSUIElement`, `NSMicrophoneUsageDescription`, `NSSpeechRecognitionUsageDescription` and `LSMinimumSystemVersion` 26.0.

## Not ported

- **Putting Terminal windows back after a screen change** (`POST /api/windows/relayout`). That belongs to whoever still places Terminal windows.
- **The Restart entry.**
- **Making the local signing certificate** (`sign.sh`).
- **What a power mode does** (caffeinate, `pmset disablesleep`). That stays in the server's mode logic; this crate only reports the click.
- **The `/api/dictate/*` routes** the helper calls.

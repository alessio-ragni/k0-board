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
`scripts/mac-app.sh` signs it with the Developer ID certificate, or with k0's local one ("k0 local
signing", in `<k0 home>/dictate/signing.keychain-db`), and **stops with an error** if that fails,
instead of falling back to ad hoc in silence; `--ad-hoc` is the way to accept it on purpose.

A release carries the Developer ID signature: the updater checks it and leaves it as it came, and
the grants hold from one release to the next. Anything else — a release from before, a build of
this Mac — it signs with the local certificate when there is one (the helper, then the app, the
keychain on the user's list only while signing) and checks again; if that signing fails it installs
it all the same and, after the restart, the tab bar says once that `scripts/mac-app.sh --install`
is needed. When the new helper is signed by somebody else than the old one, the updater clears the
old grants, and macOS asks for the Microphone and Accessibility again: once, going from an older k0
to the first release with a Developer ID.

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
`dictate::reset_permissions()` once makes it ask again: the updater does it (`forget_permissions`)
when the signature it puts in place is not the one that was there.

## Building the bundle

```
scripts/mac-app.sh             # release build → dist/k0.app
scripts/mac-app.sh --install   # and copy it to ~/Applications/k0.app (plus lsregister, for notifications)
scripts/mac-app.sh --debug --no-build --ad-hoc   # bundle what is already built, never look for a certificate
scripts/mac-app.sh --release   # signed for other people's Macs, or not at all
scripts/mac-notarize.sh dist/k0.app dist/k0-x.y.z-macos.zip   # checked by Apple, and zipped
```

- **Signing**: the helper first, then k0.app, with the first of these there is.
  - The "Developer ID Application" certificate of team `9LWY4G2YYT`, in a keychain on the user's list or in `~/.config/k0-apple/signing.keychain-db`. A release accepts only this one (`--release`), with Apple's timestamp.
  - If `<k0 home>/dictate/signing.keychain-db` and `signing.pass` exist and hold the identity "k0 local signing", both apps are signed with it, and the keychain goes on the user's search list only for the length of the signatures.
  - Otherwise both are signed ad hoc.
  - The script never creates a certificate; the old k0's `dictate/sign.sh` made the local one.
- **Entitlements:** with the Developer ID certificate both apps run under the hardened runtime, which Apple asks for, and declare what it would otherwise refuse them: the microphone (`com.apple.security.device.audio-input`) on both, since macOS asks for it in k0's name, and Terminal (`com.apple.security.automation.apple-events`) on k0.app. They are in `mac/k0.entitlements` and `mac/dictate/K0Dictate.entitlements`. Signed any other way: none, and no hardened runtime. Never the sandbox.
- **Info.plist, k0.app:** `CFBundleName` and `CFBundleDisplayName` are `k0`; the identifier stays `com.k0-board.desk` and the program `k0-desk`, from when the app was called K0 Desk, so the notification permission carries over. Notifications need no usage string, and `NSAppleEventsUsageDescription` already covers asking Terminal for its front window.
- **Info.plist, helper:** the old k0's own file, with `LSUIElement`, `NSMicrophoneUsageDescription`, `NSSpeechRecognitionUsageDescription` and `LSMinimumSystemVersion` 26.0.

## The certificate and Apple's key

They belong to a personal Apple Developer account, so macOS says the name of the person: "Alessio
Ragni". The membership has to stay paid to sign new versions; the ones already out keep working. The certificate in use ends on 20 January 2028.
Only the Account Holder can make the certificate. Everything stays in `~/.config/k0-apple`, never in
the repository.

1. A private key and a request for it:
   ```
   mkdir -p ~/.config/k0-apple && chmod 700 ~/.config/k0-apple && cd ~/.config/k0-apple
   (umask 077; /usr/bin/openssl req -new -newkey rsa:2048 -nodes -keyout developer-id.key -out developer-id.csr -subj "/CN=k0 Developer ID/C=IT")
   ```
2. <https://developer.apple.com/account/resources/certificates/add> → *Developer ID Application* → *G2
   Sub-CA* → `developer-id.csr`. The download goes beside it as `developer-id.cer`.
3. <https://appstoreconnect.apple.com/access/integrations/api> → *Team Keys* → a key for the
   notarization. The `.p8` can be downloaded once only: beside the rest, with `notary.env`:
   ```
   K0_NOTARY_KEY="$HOME/.config/k0-apple/AuthKey_XXXXXXXXXX.p8"
   K0_NOTARY_KEY_ID=XXXXXXXXXX
   K0_NOTARY_ISSUER=xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx
   ```
4. The certificate, its key and Apple's intermediate in one file (`/usr/bin/openssl`: the keychain does not
   read what a newer one writes), then in a keychain of its own. In the login keychain codesign cannot use the
   key without the Mac's password (`errSecInternalComponent`); of this one the password is beside it:
   ```
   umask 077
   curl -fsSO https://www.apple.com/certificateauthority/DeveloperIDG2CA.cer
   for c in developer-id DeveloperIDG2CA; do /usr/bin/openssl x509 -inform der -in $c.cer -out $c.pem; done
   /usr/bin/openssl rand -hex 24 > p12.password
   /usr/bin/openssl rand -hex 24 > signing.pass
   /usr/bin/openssl pkcs12 -export -inkey developer-id.key -in developer-id.pem -certfile DeveloperIDG2CA.pem -passout file:p12.password -out developer-id.p12
   K="$PWD/signing.keychain-db"; P="$(cat signing.pass)"
   security create-keychain -p "$P" "$K" && security set-keychain-settings "$K" && security unlock-keychain -p "$P" "$K"
   security import developer-id.p12 -k "$K" -P "$(cat p12.password)" -T /usr/bin/codesign
   security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$P" "$K" >/dev/null
   ```
5. On GitHub, an environment called `release` that only tags `v*` can use, with the secrets
   `MACOS_CERTIFICATE` (the `.p12` in base64), `MACOS_CERTIFICATE_PASSWORD`, `APPLE_NOTARY_KEY` (what the
   `.p8` holds), `APPLE_NOTARY_KEY_ID` and `APPLE_NOTARY_ISSUER`. Without them the release workflow
   stops before publishing anything. In a private repository an environment depends on the plan of the
   GitHub account: where there is none, they are secrets of the repository, and the `environment:` lines go.
6. `RELEASES_TOKEN`, a secret beside those: it writes the downloads in `alessio-ragni/k0-releases`, the public
   repository without code. On GitHub: Settings → Developer settings → Fine-grained tokens → *Generate new
   token*, only that repository, permission *Contents: Read and write*. It expires: the release stops at its
   first step when it has, and a new one goes in its place.

## Not ported

- **Putting Terminal windows back after a screen change** (`POST /api/windows/relayout`). That belongs to whoever still places Terminal windows.
- **The Restart entry.**
- **Making the local signing certificate** (`sign.sh`).
- **What a power mode does** (caffeinate, `pmset disablesleep`). That stays in the server's mode logic; this crate only reports the click.
- **The `/api/dictate/*` routes** the helper calls.

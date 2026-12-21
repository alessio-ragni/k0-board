# k0 on a phone, a tablet, in a browser and in a car

k0 Mobile (iPhone, Android phone and tablet, web) and k0 Car (CarPlay) are for unblocking the
sessions running on the Mac while away from it. They run no Claude of their own: they connect to k0,
as any other app does (`docs/contract.md` §4.6). The names are provisional.

- [`../mockup`](../mockup/README.md): how they look and behave, beside k0 on the Mac. `#car` has every
  screen of the car side by side.
- [`carplay-request.md`](carplay-request.md): the text for asking Apple for the CarPlay
  entitlement, and where each of Apple's rules is met.

**k0 Mobile is not announced.** Nothing in k0 speaks of it until its line is in
`~/.k0/config.json`: `"mobile": false` puts it in Settings, switched off.

## How it is put together

```
 iPhone · Android · browser                     the Mac
┌────────────────────────┐   Tailscale    ┌──────────────────────────────────────────┐
│ mobile/app   (Flutter) │   https, with  │ tailscale serve ─► 127.0.0.1:4320        │
│   what is drawn        │◄──its own ────►│   server/src/mobile.rs: the second door  │
│ mobile/core    (Rust)  │   certificate  │        │ who may come in, and to what    │
│   what a session is    │                │        ▼                                 │
└────────────────────────┘                │   the relay ─► the session's tab in k0   │
                                          │   Whisper   ─► what was said, as text    │
                                          └──────────────────────────────────────────┘
```

- **`mobile/core`** is the conversation the window on the Mac keeps (`engine`), behind five C
  functions: an event of the relay goes in, what changed on screen comes out. It is linked into the
  iPhone's app, a library in Android's, WebAssembly in a browser. The car uses the same one: its
  logic is `mobile/core/src/car.rs`.
- **`mobile/app`** talks over the network and draws. One interface: narrow it is the phone's, from
  900 points up it is the tablet's, with the list always on the left.
- **The second door** (`docs/contract.md` §4.8) has a short list of routes and no other. The first
  one, `127.0.0.1:4319`, is not changed by any of this.

## Who may come in

- Only devices on the same Tailscale network reach the address at all. Nothing goes through k0 Cloud.
- Each has to be let in once, with a code read off the Mac's screen: good for five minutes, once, and
  thrown away after five wrong ones. What it then shows at every request is kept on the Mac only as a
  hash, in `~/.k0/mobile.json`, never in the database.
- *Disconnect*, in Settings or on the device, closes at once even what it was listening to.
- The app asks for a face or a finger when it opens and after five minutes it was not touched. With
  *Keep the screen on* it does not ask again until it is left. A browser has no such thing: there,
  being connected is what counts.
- What is said is kept on the device first, in a file, and goes to the Mac from there while one
  speaks: each piece says where it begins, so a piece sent twice is kept once and a gap is asked for
  again. If the Mac does not answer, the recording stays on the device — closing the app does not
  lose it — and is sent by itself when the Mac is back; its words land in the box it was said for.
  Whisper writes it down on the Mac, and then it is deleted on both.
- What is written in a box stays on the device until it is sent.
- What goes wrong with a device — an answer that is an error, a code refused, Whisper failing — is
  written in `~/.k0/logs/mobile.log` on the Mac, with the device's name.

## Switching it on

1. In Tailscale's admin page, under DNS: MagicDNS and **HTTPS Certificates** on. The name of the Mac
   goes into the public register of certificates, for good; nobody can reach it from there.
2. `"mobile": false` in `~/.k0/config.json`, then Settings → k0 Mobile → On.
3. **Connect a device**: the app reads the square, a browser opens the address and writes the code.

Before going out, leave the Mac in *Away* with k0 open: it cannot be woken from here.

## New versions on the phones

`/release-dev` ends with `scripts/mobile.sh phones`: every iPhone and Android device the Mac reaches
gets the new app, and the report says which did. An iPhone is reached by cable or on the same Wi-Fi
(once Xcode has seen it by cable). An Android device by cable, or on the same Wi-Fi once paired:
Developer options → Wireless debugging → *Pair device with pairing code*, then on the Mac
`adb pair <address:port> <code>`. The app's version is k0's.

## Building it

`scripts/mobile.sh` says what it needs and does each part: `web`, `ios`, `android`. The page a
browser opens goes into `web-mobile/`, where k0's server looks for it (beside the repository, or
where `K0_ROOT` says): a k0 built without it answers that it has none. Everything the page needs
comes from the Mac, fonts included. The apps are put on one's own devices with a cable, in developer
mode; an iPhone's lasts as long as its signature, a year with a paid account.

The first time on an iPhone: *Trust* this Mac on the phone, switch on Developer Mode (Settings →
Privacy & Security), and accept whatever agreement Apple has pending on its developer site. If
signing stops at `errSecInternalComponent`, the Mac does not let its tools use the key: run, in a
Terminal, `security set-key-partition-list -S apple-tool:,apple:,codesign: -s
~/Library/Keychains/login.keychain-db`, which asks for the Mac's password.

## Trying it

- `cargo test`: the door and who may come in (`server/src/mobile/tests.rs`), the core, the slim lines
  of the past, Settings (`app/tests/window.rs`), and the app's colours and words against the mockup's.
- `scripts/mobile-trial/run.sh start`: a k0 of its own, with a stand-in Claude, to connect to.
  `… walk <device>` goes down every screen on a simulator, an emulator or a device and photographs it.
- `mobile/app/integration_test/live_test.dart`: one session, from the code to the answer.
- What a simulator cannot show — the camera, a real microphone, a real face, the network outside —
  is tried on a real device.

## What it does not do

No notifications, no pictures, no files, no side panel, no search: it is for unblocking and
answering. A session open in a Terminal can be read and not answered. Windows has no board to
connect to yet.

## k0 Car and the driving mode

k0 on the car's screen through CarPlay, and the same screens in the app, under **Drive**, on an
iPhone, an Android phone and a tablet. There is no other app to install. What it does is the mockup's
(`#car`, and *The driving mode* on the phone and the tablet) and the skill `k0-ui-mobile`'s.

```
 what is said ─► ear.rs: it began, it ended ─► Whisper on the Mac ─► car.rs
                                                                     │  a number, a yes, a no, a stop: at once
                                                                     └─ anything else ─► drive.rs, a warm Haiku ─► what it proposes
 the device's own voice ◄─ what to say ◄─ car.rs: what is done, what needs a yes, what is on the screen
```

- **What decides** is `mobile/core/src/car.rs`: one event in (the first screen, what was pressed, what
  was heard, that k0 finished speaking or was interrupted), the whole car out (the screen, what to say
  and in which language, whether to listen, what to ask of the Mac, which sessions to follow live).
- **Who one talks with** is `server/src/mobile/drive.rs`: one Haiku at low effort, started when somebody
  begins to drive and stopped when they leave or after ten quiet minutes. No tools, none of the
  person's settings or hooks, `ANTHROPIC_API_KEY` taken out of its environment: the subscription. It
  answers, or proposes one of a short list of things; `car.rs` does it, and asks for a clear yes
  whatever it says. If it is not there in six seconds the words are taken as they are.
- **Who writes down what is said** is Whisper on the Mac, by the road the app's microphone uses. It
  tells Italian from English by itself, except in a word alone, for which the device says the language.
  On an iPhone the phone's own recognition also listens, only to catch a yes, a no, a number or a stop
  at once.
- **Who speaks** is the device: the best voice installed for the language. A better one is a free
  download in the iPhone's Settings → Accessibility → Spoken Content → Voices.
- **k0 can be spoken over.** The device takes k0's voice out of what it hears; if some of it still comes
  back, k0 notices that it heard itself, says it again, and from then on only a touch stops it.
- **What draws**: `ios/Runner/CarScene.swift` for CarPlay, `lib/drive.dart` for the driving mode. On an
  iPhone both use `CarDriver.swift` and `CarVoice.swift`, so what is tried at a desk is what is heard in
  the car; on Android it is `Here`, in `drive.dart`. With the phone locked it still works: the address
  and the key are readable after the first unlock.
- **How long it takes** (this Mac, a phrase of three seconds, 21 December 2026): 0.7 s to know that it
  ended, 1 to 1.6 s for Whisper, 0.6 to 1.4 s for Haiku. About three seconds, and half of it for a yes or
  a number.
- **What the car says of a session** when it opens it is written ahead, as soon as the session stops
  (`server/src/mobile/car.rs`, `GET /api/home?car=<language>`).
- **When something is wrong with the sound**, `~/.k0/logs/mobile.log` on the Mac says where it was going
  (`out CarAudio, in CarAudio, volume 60%, echo cancelling on, in the car`), what was refused, and why.
- **CarPlay's permission** is on the App ID `com.k0board.k0Mobile` since 19 December 2026.
  `scripts/mobile.sh ios` signs the app with it (`Runner/CarPlay.entitlements`) and says
  `carplay <iPhone>: on`, or `off` and why.
- **Trying it.** `cargo test -p k0-mobile-core` for every path. `scripts/mobile-trial/run.sh drive
  <device>` for a whole drive on an Android device or emulator, with phrases said by the Mac's voices in
  both languages, over a noise, a real Whisper and a real Haiku: it says how long each answer took and
  leaves a picture of each screen. By hand, the driving mode at a desk. The noise, the music and the
  car's own microphone, only in the car.

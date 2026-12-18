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

## k0 Car

k0 on the car's screen, inside the iPhone's app: there is no other app to install. What it does is the
mockup's (`#car`) and the skill `k0-ui-mobile`'s.

- **What decides.** Everything — the groups, what is said, the clear yes, Continuous, the new story —
  is `mobile/core/src/car.rs`: one event in (the first screen, what was pressed, what was heard, that
  k0 finished speaking), the whole car out (the screen, what to say, whether to listen, what to ask of
  the Mac, which sessions to follow live). Its tests are the car's paths, one by one.
- **What draws.** `mobile/app/ios/Runner/CarScene.swift`, the CarPlay scene: CarPlay's own grid,
  lists, voice screen and alert, which follow the car's light and dark. It speaks and listens with the
  iPhone's own voice and recognition (`PhoneVoice`, behind `CarVoice`, so the voice can be replaced),
  holds the audio only while it speaks or listens, and reaches the Mac by itself, with the phone
  locked: the address and key the app keeps are readable after the first unlock.
- **What the car says of a session** is written on the Mac as soon as the session stops
  (`server/src/mobile/car.rs`, `GET /api/home?car=<language>`): Claude, without tools, the small model,
  on the subscription — `ANTHROPIC_API_KEY` is taken out of its environment. Until it is ready the car
  says the line it already has. It costs nothing more.
- **Switching it on.** Apple's permission is on the account (16 December 2026). It is turned on for the
  app at developer.apple.com → Certificates, IDs & Profiles → Identifiers → `com.k0board.k0Mobile` →
  *Additional Capabilities* → **CarPlay Voice Based Conversation**. From then on `scripts/mobile.sh ios`
  signs the app with it (`Runner/CarPlay.entitlements`) and says `carplay <iPhone>: on`; until then it
  signs it as before and says `off`, with why.
- **Xcode.** The two big buttons under the voice wave need the SDK of iOS 26.4 (Xcode 26.4 or later).
  Built with an older one, the same buttons are in the bar at the top, and everything else is the same.
- **Trying it.** The car's paths are `cargo test -p k0-mobile-core car`. The screens are seen in the
  CarPlay Simulator (Xcode → Device Hub → CarPlay Simulator, iPhone by cable), and the rest — the phone
  locked in a pocket, the music, the noise — only in the car.

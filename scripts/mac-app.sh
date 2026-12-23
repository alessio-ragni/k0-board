#!/bin/bash
# Builds dist/k0.app, with k0 Dictate inside it, and, with --install, puts it in ~/Applications.
#
#   --install    also copy it to ~/Applications (and remove an old ~/Applications/K0 Desk.app).
#                With k0 running, the app in use is not touched: the build is left in
#                <k0-desk folder>/updates/local/, and k0 offers it as "Update ready" — Restart
#                waits until no session is working and reopens every tab (--now installs anyway).
#   --debug      a debug build instead of release
#   --no-build   bundle the k0-desk binary already built, without running cargo
#   --release    sign for other people's Macs: with the Developer ID certificate or not at all, and
#                with Apple's timestamp. `scripts/mac-notarize.sh` comes after.
#   --ad-hoc     sign ad hoc even if there is a certificate
#   --dev        build "k0 Dev" instead: the same k0 under another name and identifier, beside the
#                one you work in, on the same server and database, with no Dictate, no updates,
#                no menu bar. It goes to ~/Applications/k0 Dev.app and is started again at once,
#                minimized: whoever is working keeps the screen and the keyboard.
#   --front      with --dev, open its window in front instead
#   --promote    the build last tried in k0 Dev, made into k0 and staged for "Update k0"
#                (the same as --install --no-build).
#
# CARGO_TARGET_DIR is honoured; K0_DESK_DIST changes where the bundle is written (default dist).
#
# Signing takes the first of these there is:
#   1. the "Developer ID Application" certificate of k0's team, in a keychain on the user's list or
#      in ~/.config/k0-apple/signing.keychain-db, whose password is beside it (signing.pass). It is what a release has, so a build and a release are the same app to macOS, and k0 Dictate
#      keeps its Microphone and Accessibility grants going from one to the other;
#   2. "k0 local signing", which the old k0 made in <k0 home>/dictate/signing.keychain-db: the
#      grants last from build to build, on this Mac;
#   3. ad hoc: good for this Mac only, and every changed build asks for those again.
# This script never creates a certificate.
set -euo pipefail
cd "$(dirname "$0")/.."

install=false profile=release build=true adhoc=false release=false now=false dev=false front=false
for arg in "$@"; do
  case "$arg" in
    --install) install=true ;;
    --debug) profile=debug ;;
    --no-build) build=false ;;
    --ad-hoc) adhoc=true ;;
    --release) release=true ;;
    --now) now=true ;;
    --dev) dev=true ;;
    --front) front=true ;;
    --promote) install=true build=false ;;
    *) echo "unknown option: $arg" >&2; exit 2 ;;
  esac
done

if $release && { $adhoc || $dev || [ "$profile" = debug ]; }; then
  echo "--release goes with none of --ad-hoc, --dev, --debug" >&2
  exit 2
fi

target="${CARGO_TARGET_DIR:-target}"
# Absolute: mac/dictate/build.sh works from its own folder, so a relative "target" would land in
# mac/dictate/target and the copy below would not find the helper.
case "$target" in /*) ;; *) target="$PWD/$target" ;; esac
dist="${K0_DESK_DIST:-dist}"
if $dev; then
  name="k0 Dev" bundle_id="com.k0-board.desk.dev"
else
  name="k0" bundle_id="com.k0-board.desk"
fi
app="$dist/$name.app"
helper_dir="$app/Contents/Library/LoginItems"
helper="$helper_dir/k0 Dictate.app"

if $build; then
  if [ "$profile" = release ]; then cargo build --release -p k0-desk; else cargo build -p k0-desk; fi
fi

# The one version, from the workspace: the app shows it and the updater compares against it.
version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$target/$profile/k0-desk" "$app/Contents/MacOS/k0-desk"
# k0 Dev has its own icon, so the two are never taken for each other in the Dock.
if $dev; then cp assets/icon-dev.icns "$app/Contents/Resources/icon.icns"; else cp assets/icon.icns "$app/Contents/Resources/icon.icns"; fi
cp CHANGELOG.md "$app/Contents/Resources/CHANGELOG.md"
# The licences of what k0 is made with go with it. A build for trying does without.
if ! $dev; then node scripts/licenses.mjs "$(rustc -vV | sed -n 's/^host: //p')" "$app/Contents/Resources/THIRD-PARTY-LICENSES.txt"; fi
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleExecutable</key><string>k0-desk</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppleEventsUsageDescription</key><string>To open a conversation in Terminal when you ask for it.</string>
  <!-- k0 Dictate lives inside this bundle: macOS asks k0 for the microphone and speech on its
       behalf, and stops it on the spot if k0 does not say why it wants them. -->
  <key>NSMicrophoneUsageDescription</key><string>k0 Dictate listens while you hold Control, and turns what you say into text on this Mac. Nothing you say leaves it.</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>k0 Dictate uses the speech recognition built into macOS, on this Mac, to turn what you say into text.</string>
</dict></plist>
PLIST

# k0 Dictate: built once per change of its source (target/dictate keeps it), then copied in.
# It needs swiftc and the macOS 26 SDK; without them k0 is built without dictation.
if $dev; then
  : # k0 Dev has no Dictate: the one in k0 stays the only one.
elif command -v swiftc >/dev/null 2>&1 && mac/dictate/build.sh "$target/dictate"; then
  mkdir -p "$helper_dir"
  ditto "$target/dictate/k0 Dictate.app" "$helper"
else
  echo "warning: k0 Dictate could not be built — this k0 has no dictation" >&2
fi

# The identity to sign with. The team is the one app/src/update.rs knows a release by.
team=9LWY4G2YYT
k0_home="${K0_HOME:-$HOME/.k0}"
keychain="$k0_home/dictate/signing.keychain-db"
passfile="$k0_home/dictate/signing.pass"
apple="$HOME/.config/k0-apple"
kind="ad hoc" signer=-
developer_in() { # [keychain]
  security find-identity -v -p codesigning "$@" |
    sed -n "s/^ *[0-9]*) \([0-9A-F]\{40\}\) \"Developer ID Application: .*($team)\"\$/\1/p" | head -1
}
aside="" # the keychain to put on the user's list while signing
developer="$(developer_in)"
if ! $adhoc && [ -z "$developer" ] && [ -f "$apple/signing.keychain-db" ] && [ -f "$apple/signing.pass" ] &&
  security unlock-keychain -p "$(cat "$apple/signing.pass")" "$apple/signing.keychain-db" 2>/dev/null; then
  developer="$(developer_in "$apple/signing.keychain-db")"
  if [ -n "$developer" ]; then aside="$apple/signing.keychain-db"; fi
fi
if $adhoc; then
  :
elif [ -n "$developer" ]; then
  kind="Developer ID" signer="$developer"
elif $release; then
  echo "error: no \"Developer ID Application\" certificate of team $team here: a release is not signed any other way" >&2
  exit 1
elif [ -f "$keychain" ] && [ -f "$passfile" ] &&
  security unlock-keychain -p "$(cat "$passfile")" "$keychain" 2>/dev/null &&
  security find-identity -p codesigning "$keychain" 2>/dev/null | grep -q '"k0 local signing"'; then
  kind="k0 local signing" signer="k0 local signing" aside="$keychain"
fi

# With a fixed identifier: it is what System Settings shows the permissions under. codesign finds
# an identity only in a keychain on the user's list, so one kept aside is put on it for the length of the
# signatures and the list is put back as it was. A few minutes at most per signature: codesign
# waits for ever when macOS asks to use the key and nobody answers.
sign() { # <path> <identifier> <entitlements>
  local how=()
  case "$kind" in
    # The hardened runtime is what Apple asks of an app it checks, and it refuses the microphone and
    # Terminal to an app that does not declare them. Apple's timestamp only on a release: it takes
    # the network, and changes nothing of who the app is.
    "Developer ID")
      how=(--options runtime --entitlements "$3")
      if $release; then how+=(--timestamp); else how+=(--timestamp=none); fi
      ;;
    "k0 local signing") how=(--timestamp=none --keychain "$keychain") ;;
    *)
      codesign --force --sign - --identifier "$2" "$1"
      return
      ;;
  esac
  /usr/bin/perl -e 'alarm 180; exec @ARGV' codesign --force "${how[@]}" --sign "$signer" --identifier "$2" "$1" && return 0
  # Signed ad hoc, Dictate loses its Microphone and Accessibility grants and macOS stops it at
  # once: better no app than one whose dictation dies without a word. --ad-hoc says so on purpose.
  echo "error: signing $1 with \"$kind\" failed; run again, or pass --ad-hoc to accept losing dictation's permissions" >&2
  exit 1
}

if [ -n "$aside" ]; then
  LIST=()
  while IFS= read -r k; do LIST+=("$k"); done < <(security list-keychains -d user | sed 's/^[[:space:]]*"//; s/"$//')
  trap 'security list-keychains -d user -s "${LIST[@]}"' EXIT
  security list-keychains -d user -s "${LIST[@]}" "$aside"
fi
# Inside out: the helper first, so k0's signature seals a signed helper.
if [ -d "$helper" ]; then sign "$helper" com.k0.dictate mac/dictate/K0Dictate.entitlements; fi
sign "$app" "$bundle_id" mac/k0.entitlements
if [ -n "$aside" ]; then
  security list-keychains -d user -s "${LIST[@]}"
  trap - EXIT
fi
codesign --verify --deep --strict "$app"
echo "Signed: $kind"

# k0 at work: its sessions are not cut off. The build waits in updates/local/ for k0's Restart.
# ps, not pgrep: pgrep does not see k0 from inside a sandboxed session.
# Not `grep -q`: it stops reading early, ps dies of the closed pipe, and with pipefail the
# answer is "not running" even when k0 is.
running() { ps -axo command= | grep "/k0.app/Contents/MacOS/k0-desk" >/dev/null; }
if $dev; then
  # k0 Dev holds nothing precious: it is closed, replaced and opened again.
  installed="$HOME/Applications/$name.app"
  osascript -e "tell application id \"$bundle_id\" to quit" >/dev/null 2>&1 || true
  for _ in $(seq 1 20); do ps -axo command= | grep -q "/$name.app/Contents/MacOS/k0-desk" || break; sleep 0.5; done
  mkdir -p "$HOME/Applications"
  rm -rf "$installed"
  ditto "$app" "$installed"
  if $front; then open "$installed"; else open -g "$installed" --args --behind; fi
  echo "k0 Dev: $installed, started$($front || echo ", minimized"). When it is right: scripts/mac-app.sh --promote"
  exit 0
fi

if $install && ! $now && running; then
  local_dir="${K0_DESK_HOME:-$HOME/.k0-desk}/updates/local"
  rm -rf "$local_dir"
  mkdir -p "$local_dir"
  ditto "$app" "$local_dir/k0.app"
  date +%s > "$local_dir/stamp"
  echo "Staged: $local_dir/k0.app"
  echo "k0 is running: it now says \"Update ready\". Restart waits for the sessions at work and reopens every tab."
  install=false
  staged=true
else
  staged=false
fi

if $install; then
  installed="$HOME/Applications/k0.app"
  # The app was called K0 Desk before: that copy goes, so only one k0 is installed. The bundle
  # identifier is the same, so its permissions and notifications carry over.
  old="$HOME/Applications/K0 Desk.app"
  was="$installed"
  if [ ! -d "$was" ] && [ -d "$old" ]; then was="$old"; fi
  before="$(codesign -d -r- "$was/Contents/Library/LoginItems/k0 Dictate.app" 2>&1 | sed -n 's/^designated => //p' || true)"
  mkdir -p "$HOME/Applications"
  rm -rf "$installed"
  ditto "$app" "$installed"
  # macOS only delivers notifications to an app it has registered.
  LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
  if [ -d "$old" ]; then
    if [ -x "$LSREGISTER" ]; then "$LSREGISTER" -u "$old" >/dev/null 2>&1 || true; fi
    rm -rf "$old"
    echo "Removed: $old"
  fi
  if [ -x "$LSREGISTER" ]; then "$LSREGISTER" -f "$installed" >/dev/null 2>&1 || true; fi
  after="$(codesign -d -r- "$installed/Contents/Library/LoginItems/k0 Dictate.app" 2>&1 | sed -n 's/^designated => //p' || true)"
  if [ -n "$after" ] && { [ "$after" != "$before" ] || [[ "$after" == cdhash* ]]; }; then
    echo "k0 Dictate's signature changed: macOS will ask for Microphone and Accessibility again."
  fi
  echo "Installed: $installed"
elif ! $staged; then
  echo "Built: $app"
fi

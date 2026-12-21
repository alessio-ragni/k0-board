#!/bin/bash
# Builds k0 Mobile: the app for iPhone and Android, and the version a browser opens.
#
#   scripts/mobile.sh web                 the page k0 serves to a browser, into web-mobile/
#   scripts/mobile.sh ios [device]        built, signed and put on every iPhone this Mac reaches, by cable
#                                         or on the same Wi-Fi (or on the one named)
#   scripts/mobile.sh android [device]    the same on every Android phone and tablet: by cable, or over
#                                         Wi-Fi once paired with "Wireless debugging"
#   scripts/mobile.sh phones              both, and a line for each device: what /release-dev reports
#
# k0 Car is in the iPhone's app: it is signed with Apple's CarPlay permission when the App ID has it
# (developer.apple.com → Identifiers → the app → CarPlay Voice Based Conversation), and without it
# otherwise. Either way a line `carplay <name>: on|off <why>` says which went on the phone.
#   scripts/mobile.sh simulator           the shared core for the iOS simulator (then `flutter run`)
#   scripts/mobile.sh core                the shared core alone, for every device
#
# Needs Flutter, Xcode for the iPhone, the Android SDK with its NDK for Android, and the Rust
# targets: rustup target add aarch64-apple-ios aarch64-apple-ios-sim aarch64-linux-android \
#   x86_64-linux-android wasm32-unknown-unknown
#
# The team that signs the iPhone's app is not in the repository: K0_APPLE_TEAM says which, the first
# time, and mobile/app/ios/Flutter/Team.xcconfig remembers it.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD" app="$PWD/mobile/app"
target="${CARGO_TARGET_DIR:-$root/target}"
case "$target" in /*) ;; *) target="$root/$target" ;; esac

core() { cargo build --profile mobile -p k0-mobile-core --lib --target "$1"; }
made() { echo "$target/$1/mobile/$2"; }

core_ios() { # <rust target> <folder>
  IPHONEOS_DEPLOYMENT_TARGET=15.0 core "$1"
  mkdir -p "$app/ios/native/$2"
  cp "$(made "$1" libk0_mobile_core.a)" "$app/ios/native/$2/"
}

core_android() {
  local sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}" ndk bin
  ndk="$(ls -d "$sdk"/ndk/* 2>/dev/null | sort -V | tail -1)"
  [ -n "$ndk" ] || { echo "error: no Android NDK in $sdk/ndk" >&2; exit 1; }
  bin="$(ls -d "$ndk"/toolchains/llvm/prebuilt/*/bin | head -1)"
  CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$bin/aarch64-linux-android24-clang" core aarch64-linux-android
  CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$bin/x86_64-linux-android24-clang" core x86_64-linux-android
  local libs="$app/android/app/src/main/jniLibs"
  mkdir -p "$libs/arm64-v8a" "$libs/x86_64"
  cp "$(made aarch64-linux-android libk0_mobile_core.so)" "$libs/arm64-v8a/"
  cp "$(made x86_64-linux-android libk0_mobile_core.so)" "$libs/x86_64/"
}

core_web() {
  core wasm32-unknown-unknown
  cp "$(made wasm32-unknown-unknown k0_mobile_core.wasm)" "$app/web/"
}

team() {
  local file="$app/ios/Flutter/Team.xcconfig"
  if [ -n "${K0_APPLE_TEAM:-}" ]; then echo "DEVELOPMENT_TEAM = $K0_APPLE_TEAM" > "$file"; fi
  [ -f "$file" ] || { echo "error: say which Apple team signs it: K0_APPLE_TEAM=XXXXXXXXXX scripts/mobile.sh ios" >&2; exit 1; }
}

# The app takes k0's own version, and a build number that only grows.
version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)"
build=$(( $(date +%s) / 60 ))
named=(--build-name="$version" --build-number="$build")
adb="${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb"

# One line per device, for whoever reads the end: `phone <kind> <name>: <done|skipped|failed> <why>`.
said() { echo "phone $*"; }

iphones() { # the iPhones and iPads this Mac reaches now: "<udid> <name>"
  local list; list="$(mktemp)"
  xcrun devicectl list devices --json-output "$list" >/dev/null 2>&1 || { rm -f "$list"; return; }
  python3 - "$list" <<'PY'
import json, sys
for d in json.load(open(sys.argv[1]))["result"]["devices"]:
    c, h = d.get("connectionProperties", {}), d.get("hardwareProperties", {})
    if h.get("platform") == "iOS" and c.get("pairingState") == "paired" and c.get("transportType") in ("wired", "localNetwork"):
        print(h.get("udid", ""), d.get("deviceProperties", {}).get("name", "iPhone").replace(" ", "-"))
PY
  rm -f "$list"
}

androids() { # by cable, and those paired for Wireless debugging that are on this Wi-Fi now
  "$adb" mdns services 2>/dev/null | awk '/_adb-tls-connect/ {print $NF}' | while read -r at; do "$adb" connect "$at" >/dev/null 2>&1; done
  "$adb" devices 2>/dev/null | awk 'NR > 1 && $2 == "device" {print $1}'
}

ios_all() { # [one]
  team
  core_ios aarch64-apple-ios device
  local found; found="$(if [ -n "${1:-}" ]; then echo "$1 ${1}"; else iphones; fi)"
  [ -n "$found" ] || { said "iphone -: skipped no iPhone by cable or on this Wi-Fi"; return 0; }
  (cd "$app" && flutter build ios --release --config-only "${named[@]}" >/dev/null)
  local app_dir="$app/build/ios-device/Build/Products/Release-iphoneos/Runner.app" first=1 car="off not built"
  while read -r udid name; do
    # By xcodebuild, not by Flutter: it also puts a phone never used before on the team's list, without
    # which Apple signs nothing for it.
    if [ $first = 1 ] || [ -n "${1:-}" ]; then
      local build=(xcodebuild -quiet -workspace Runner.xcworkspace -scheme Runner -configuration Release
        -destination "id=$udid" -allowProvisioningUpdates -allowProvisioningDeviceRegistration -derivedDataPath ../build/ios-device)
      # With the car first; Apple refuses to sign it until the permission is on the App ID.
      if (cd "$app/ios" && "${build[@]}" CODE_SIGN_ENTITLEMENTS=Runner/CarPlay.entitlements build >/dev/null 2>&1); then
        car="on"
      elif (cd "$app/ios" && "${build[@]}" build); then
        car="off Apple would not sign it with CarPlay: the permission has to be on the App ID, and Xcode has to know iOS 26.4 or later"
      else
        said "iphone $name: failed could not build or sign"; continue
      fi
      first=0
    fi
    if xcrun devicectl device install app --device "$udid" "$app_dir" >/dev/null 2>&1; then
      said "iphone $name: done $version"
      echo "carplay $name: $car"
    else
      said "iphone $name: failed could not install (locked, or Developer Mode off?)"
    fi
  done <<< "$found"
}

android_all() { # [one]
  core_android
  local found; found="${1:-$(androids)}"
  [ -n "$found" ] || { said "android -: skipped nothing by cable or paired on this Wi-Fi"; return 0; }
  (cd "$app" && flutter build apk --release "${named[@]}" >/dev/null) || { said "android -: failed could not build"; return 0; }
  for serial in $found; do
    local name; name="$("$adb" -s "$serial" shell getprop ro.product.model 2>/dev/null | tr -d '\r ' )"
    if "$adb" -s "$serial" install -r "$app/build/app/outputs/flutter-apk/app-release.apk" >/dev/null 2>&1 &&
      "$adb" -s "$serial" shell dumpsys package com.k0board.k0_mobile 2>/dev/null | grep -q "versionName=$version"; then
      said "android ${name:-$serial}: done $version"
    else
      said "android ${name:-$serial}: failed could not install"
    fi
  done
}

case "${1:-}" in
  core) core_ios aarch64-apple-ios device; core_ios aarch64-apple-ios-sim simulator; core_android; core_web ;;
  simulator) core_ios aarch64-apple-ios-sim simulator ;;
  web)
    core_web
    # Everything the page needs comes from the Mac: no address outside is ever asked.
    (cd "$app" && flutter build web --release --no-web-resources-cdn --no-source-maps "${named[@]}")
    rm -rf "$root/web-mobile"
    cp -R "$app/build/web" "$root/web-mobile"
    echo "Built: $root/web-mobile"
    ;;
  ios) ios_all "${2:-}" ;;
  android) android_all "${2:-}" ;;
  phones) ios_all; android_all ;;
  *) sed -n '2,13p' "$0" >&2; exit 2 ;;
esac

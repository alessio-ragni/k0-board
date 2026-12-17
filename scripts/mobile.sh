#!/bin/bash
# Builds k0 Mobile: the app for iPhone and Android, and the version a browser opens.
#
#   scripts/mobile.sh web                 the page k0 serves to a browser, into web-mobile/
#   scripts/mobile.sh ios [device]        built, signed and put on an iPhone connected to this Mac
#   scripts/mobile.sh android [device]    the same on an Android phone or tablet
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

on() { if [ -n "${1:-}" ]; then echo "-d $1"; fi; }

case "${1:-}" in
  core) core_ios aarch64-apple-ios device; core_ios aarch64-apple-ios-sim simulator; core_android; core_web ;;
  simulator) core_ios aarch64-apple-ios-sim simulator ;;
  web)
    core_web
    # Everything the page needs comes from the Mac: no address outside is ever asked.
    (cd "$app" && flutter build web --release --no-web-resources-cdn --no-source-maps)
    rm -rf "$root/web-mobile"
    cp -R "$app/build/web" "$root/web-mobile"
    echo "Built: $root/web-mobile"
    ;;
  ios)
    team
    core_ios aarch64-apple-ios device
    phone="${2:-$(xcrun xctrace list devices 2>/dev/null | sed -n '/^== Devices ==/,/^== /p' | sed -nE 's/^.*(iPhone|iPad).*\(([0-9A-Fa-f-]{20,})\)$/\2/p' | head -1)}"
    [ -n "$phone" ] || { echo "error: no iPhone is connected to this Mac" >&2; exit 1; }
    # By xcodebuild, not by Flutter: it also puts a phone never used before on the team's list, without
    # which Apple signs nothing for it.
    (cd "$app" && flutter build ios --release --config-only)
    (cd "$app/ios" && xcodebuild -quiet -workspace Runner.xcworkspace -scheme Runner -configuration Release -destination "id=$phone" \
      -allowProvisioningUpdates -allowProvisioningDeviceRegistration -derivedDataPath ../build/ios-device build)
    xcrun devicectl device install app --device "$phone" "$app/build/ios-device/Build/Products/Release-iphoneos/Runner.app"
    ;;
  android)
    core_android
    (cd "$app" && flutter build apk --release && flutter install --release $(on "${2:-}"))
    ;;
  *) sed -n '2,10p' "$0" >&2; exit 2 ;;
esac

#!/bin/bash
# Builds "k0 Dictate.app" (unsigned) into <out-dir>: a minimal bundle, with no Xcode project.
# scripts/mac-app.sh calls it, copies the app into K0 Desk.app/Contents/Library/LoginItems and
# signs it there. Usage: build.sh <out-dir>
#
# K0Dictate.swift and Info.plist are copied unchanged from k0's dictate/ (k0 b7a788c). It is
# rebuilt only when those two files change — compared by content, not by date — because macOS ties
# the Microphone and Accessibility permissions to the signature, and an ad hoc signature changes
# with the binary.
set -euo pipefail
cd "$(dirname "$0")"

OUT="${1:?usage: build.sh <out-dir>}"
mkdir -p "$OUT"
APP="$OUT/k0 Dictate.app"
BIN="$APP/Contents/MacOS/k0-dictate"
STAMP="$OUT/k0-dictate.source.sha"

SOURCE="$(cat K0Dictate.swift Info.plist | shasum | cut -c1-40)"
if [ -x "$BIN" ] && [ "$(cat "$STAMP" 2>/dev/null)" = "$SOURCE" ]; then
  echo "k0 Dictate: already up to date"
  exit 0
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp Info.plist "$APP/Contents/Info.plist"
# -swift-version 5: Swift 6's strict concurrency is not worth it here. Needs the macOS 26 SDK
# (SpeechAnalyzer).
swiftc -O -swift-version 5 -o "$BIN" K0Dictate.swift
echo "$SOURCE" > "$STAMP"
echo "k0 Dictate: built $APP"

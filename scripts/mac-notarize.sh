#!/bin/bash
# Has Apple check an app signed by `scripts/mac-app.sh --release`, attaches Apple's answer to it, and
# makes the zip people download.
#
#   scripts/mac-notarize.sh <app> <zip>
#
# The key is an App Store Connect one: K0_NOTARY_KEY (the .p8 file), K0_NOTARY_KEY_ID and
# K0_NOTARY_ISSUER, from the environment or from ~/.config/k0-apple/notary.env.
set -euo pipefail
app="${1:?usage: mac-notarize.sh <app> <zip>}" zip="${2:?usage: mac-notarize.sh <app> <zip>}"

if [ -z "${K0_NOTARY_KEY:-}" ] && [ -f "$HOME/.config/k0-apple/notary.env" ]; then
  # shellcheck disable=SC1091
  . "$HOME/.config/k0-apple/notary.env"
fi
for name in K0_NOTARY_KEY K0_NOTARY_KEY_ID K0_NOTARY_ISSUER; do
  [ -n "${!name:-}" ] || { echo "error: $name is not set: Apple cannot be asked" >&2; exit 1; }
done
key=(--key "$K0_NOTARY_KEY" --key-id "$K0_NOTARY_KEY_ID" --issuer "$K0_NOTARY_ISSUER")

work="$(mktemp -d "${TMPDIR:-/tmp}/k0-notary.XXXXXX")"
trap 'rm -rf "$work"' EXIT
ditto -c -k --keepParent "$app" "$work/app.zip"

# The verdict is read, not taken from the exit status: a refusal is an answer like another.
xcrun notarytool submit "$work/app.zip" "${key[@]}" --wait --timeout 45m --output-format json >"$work/answer.json" || true
status="$(plutil -extract status raw -o - "$work/answer.json" 2>/dev/null || true)"
id="$(plutil -extract id raw -o - "$work/answer.json" 2>/dev/null || true)"
if [ "$status" != Accepted ]; then
  echo "error: Apple did not accept $app: ${status:-no answer}" >&2
  cat "$work/answer.json" >&2
  if [ -n "$id" ]; then xcrun notarytool log "$id" "${key[@]}" >&2 || true; fi
  exit 1
fi

# A zip cannot carry Apple's answer: the app does, and the zip is made after.
xcrun stapler staple "$app"
xcrun stapler validate "$app"
codesign --verify --deep --strict "$app"
spctl --assess --type execute --verbose=2 "$app"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "Notarized: $zip"

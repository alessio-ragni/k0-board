#!/bin/bash
# Makes the apps' icons from their drawings: assets/icon.svg (k0) and assets/icon-dev.svg (k0 Dev)
# become assets/icon.icns, assets/icon-dev.icns and assets/icon.ico (Windows). The drawings are
# rendered by Google Chrome with no window; k0 Mobile's icons come from the same key on k0's paper
# (scripts/icons.sh mobile makes those alone); sips and iconutil come with macOS. Run it after
# changing a drawing, and commit what it writes.
set -euo pipefail
cd "$(dirname "$0")/.."
chrome="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
[ -x "$chrome" ] || { echo "Google Chrome is needed to draw the icons" >&2; exit 1; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

render() { # <svg> <png 1024> [<colour behind it, the key then filling the square>]
  local size=1024 off=0
  if [ -n "${3:-}" ]; then size=1140 off=-58; fi
  cat > "$work/page.html" <<HTML
<html><body style="margin:0;overflow:hidden;background:${3:-transparent}"><img src="file://$PWD/$1" width="$size" height="$size" style="margin:${off}px"></body></html>
HTML
  "$chrome" --headless=new --disable-features=MacAppCodeSignClone --disable-gpu --hide-scrollbars --default-background-color=00000000 \
    --screenshot="$2" --window-size=1024,1024 "file://$work/page.html" >/dev/null 2>&1
}

icns() { # <svg> <icns>
  local png="$work/big.png" set="$work/icon.iconset"
  render "$1" "$png"
  rm -rf "$set" && mkdir -p "$set"
  for n in 16 32 128 256 512; do
    sips -z "$n" "$n" "$png" --out "$set/icon_${n}x${n}.png" >/dev/null
    sips -z $((n * 2)) $((n * 2)) "$png" --out "$set/icon_${n}x${n}@2x.png" >/dev/null
  done
  iconutil -c icns "$set" -o "$2"
  echo "Made: $2"
}

# k0 Mobile: a phone rounds the corners by itself and wants no transparency, so the key is on the paper.
# Every picture Flutter made keeps its name and its size.
mobile() {
  local png="$work/mobile.png" jpg="$work/mobile.jpg" each size
  render assets/icon.svg "$png" "#fffdf7"
  # Through a JPEG: the only way sips has of leaving the transparency out.
  sips -s format jpeg -s formatOptions 100 "$png" --out "$jpg" >/dev/null
  for each in mobile/app/ios/Runner/Assets.xcassets/AppIcon.appiconset/*.png mobile/app/android/app/src/main/res/mipmap-*/ic_launcher.png \
    mobile/app/web/icons/*.png mobile/app/web/favicon.png; do
    size="$(sips -g pixelWidth "$each" | awk '/pixelWidth/{print $2}')"
    sips -s format png -z "$size" "$size" "$jpg" --out "$each" >/dev/null
  done
  echo "Made: k0 Mobile's icons"
}
if [ "${1:-}" = mobile ]; then mobile; exit 0; fi

icns assets/icon.svg assets/icon.icns
icns assets/icon-dev.svg assets/icon-dev.icns

# Windows: an .ico whose images are PNGs, which every Windows since Vista reads.
render assets/icon.svg "$work/win.png"
for n in 16 32 48 256; do sips -z "$n" "$n" "$work/win.png" --out "$work/ico_$n.png" >/dev/null; done
python3 - "$work" assets/icon.ico <<'PY'
import struct, sys
work, out = sys.argv[1], sys.argv[2]
sizes = [16, 32, 48, 256]
blobs = [open(f"{work}/ico_{n}.png", "rb").read() for n in sizes]
head = struct.pack("<HHH", 0, 1, len(sizes))
offset = 6 + 16 * len(sizes)
entries = b""
for n, blob in zip(sizes, blobs):
    entries += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(blob), offset)
    offset += len(blob)
open(out, "wb").write(head + entries + b"".join(blobs))
PY
echo "Made: assets/icon.ico"

mobile

#!/bin/bash
# Makes the apps' icons from their drawings: assets/icon.svg (k0) and assets/icon-dev.svg (k0 Dev)
# become assets/icon.icns, assets/icon-dev.icns and assets/icon.ico (Windows). The drawings are
# rendered by Google Chrome with no window; sips and iconutil come with macOS. Run it after
# changing a drawing, and commit what it writes.
set -euo pipefail
cd "$(dirname "$0")/.."
chrome="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
[ -x "$chrome" ] || { echo "Google Chrome is needed to draw the icons" >&2; exit 1; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

render() { # <svg> <png 1024>
  cat > "$work/page.html" <<HTML
<html><body style="margin:0;background:transparent"><img src="file://$PWD/$1" width="1024" height="1024"></body></html>
HTML
  "$chrome" --headless=new --disable-gpu --hide-scrollbars --default-background-color=00000000 \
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

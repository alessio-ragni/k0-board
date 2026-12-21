#!/bin/bash
# A k0 of its own to try k0 Mobile against: its folder, its database, its window, and a stand-in for
# Claude. Nothing of the k0 in use is touched, and no Claude account is spent.
#
#   scripts/mobile-trial/run.sh start             starts it: k0 on port 4330, its devices on 4331
#   scripts/mobile-trial/run.sh code              a code to connect a device with
#   scripts/mobile-trial/run.sh walk <device>     goes down every screen on a device (`flutter devices`),
#                                                 with a picture of each in mobile/app/build/shots
#   scripts/mobile-trial/run.sh drive <device>    talks with k0 while driving, on an Android device: phrases said by
#                                                 the Mac's own voices, written down by a real Whisper and
#                                                 answered by the real Claude of this Mac's account (Haiku)
#   scripts/mobile-trial/run.sh sound <iPhone>    whether an iPhone's simulator speaks, with the voice of the car
#   scripts/mobile-trial/run.sh stop              stops it and deletes what it made
#
# With K0_MOBILE_ALONE=0 its devices come in through Tailscale, as with the real one: then switch k0
# Mobile off in its Settings before `stop`, or Tailscale keeps serving a port nobody is on.
#
# First: cargo build -p k0-desk -p k0-engine. An Android device reaches this Mac's ports after
# `adb reverse tcp:4331 tcp:4331`, which `walk` does by itself.
set -euo pipefail
cd "$(dirname "$0")/../.."
root="$PWD" here="$PWD/scripts/mobile-trial" trial="${TMPDIR:-/tmp}/k0-mobile-trial"
target="${CARGO_TARGET_DIR:-$root/target}"
case "$target" in /*) ;; *) target="$root/$target" ;; esac

code() { curl -sS -X POST http://127.0.0.1:4330/api/mobile/code | python3 -c 'import json,sys; print(json.load(sys.stdin)["code"])'; }

stop() {
  if [ -f "$trial/pid" ]; then kill "$(cat "$trial/pid")" 2>/dev/null || true; sleep 2; fi
  rm -rf "$trial"
}

start() {
  stop
  mkdir -p "$trial"/{home/.cache,k0,desk,repos/shop,repos/site}
  for repo in shop site; do
    (cd "$trial/repos/$repo" && git init -q -b main && git -c user.name=trial -c user.email=trial@localhost commit -q --allow-empty -m one)
  done
  # Whisper's model, when this Mac has it, so that speaking can be tried as well.
  [ -d "$HOME/.cache/whisper-models" ] && ln -sfn "$HOME/.cache/whisper-models" "$trial/home/.cache/whisper-models"
  # The one to talk with in the car is the real one, with its own account: the trial's home has none.
  printf '#!/bin/sh\nexec env -u CLAUDE_CONFIG_DIR HOME=%q %q "$@"\n' "$HOME" "$(command -v claude)" > "$trial/claude"
  chmod +x "$trial/claude"
  echo '{"terminal":"k0-desk","mobile":true}' > "$trial/k0/config.json"
  env HOME="$trial/home" K0_HOME="$trial/k0" K0_DESK_HOME="$trial/desk" CLAUDE_CONFIG_DIR="$trial/home/.claude" \
    K0_PORT=4330 K0_CLOUD=off K0_UPDATE_OFF=1 K0_MOBILE_ALONE="${K0_MOBILE_ALONE:-1}" K0_ROOT="$root" K0_DESK_CLAUDE="$target/debug/fake-claude" \
    PATH="/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin" \
    K0_CLAUDE="${driving:+$trial/claude}" nohup "$target/debug/k0-desk" --behind > "$trial/log" 2>&1 &
  echo $! > "$trial/pid"
  # Until its window takes orders, a session would be opened in a Terminal instead.
  for _ in $(seq 1 60); do
    if curl -s http://127.0.0.1:4330/api/desk | grep -q '"connected":true'; then sleep 2; python3 "$here/stories.py" "$trial"; return; fi
    sleep 1
  done
  echo "error: it did not start: $trial/log" >&2
  exit 1
}

case "${1:-}" in
  start) start; echo "Its code: $(code). In a browser: http://127.0.0.1:4331" ;;
  code) code ;;
  walk)
    [ -n "${2:-}" ] || { echo "which device? flutter devices" >&2; exit 2; }
    scripts/mobile.sh core   # the app takes it as it finds it, however old
    start
    adb="${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb"
    if [ -x "$adb" ] && "$adb" -s "$2" get-state >/dev/null 2>&1; then "$adb" -s "$2" reverse tcp:4331 tcp:4331; fi
    (cd mobile/app && flutter drive --driver test_driver/integration_test.dart --target integration_test/walk_test.dart \
      -d "$2" --dart-define=K0_ADDRESS=http://127.0.0.1:4331 --dart-define=K0_CODE="$(code)")
    ;;
  drive)
    [ -n "${2:-}" ] || { echo "which device? flutter devices" >&2; exit 2; }
    scripts/mobile.sh core
    driving=1 start
    python3 "$here/phrases.py" "$trial/sound" &
    phrases=$!
    trap 'kill $phrases 2>/dev/null || true' EXIT
    adb="${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb"
    for port in 4331 4332; do "$adb" -s "$2" reverse tcp:$port tcp:$port; done
    (cd mobile/app && flutter drive --driver test_driver/integration_test.dart --target integration_test/drive_test.dart \
      -d "$2" --dart-define=K0_ADDRESS=http://127.0.0.1:4331 --dart-define=K0_CODE="$(code)")
    ;;
  sound)
    [ -n "${2:-}" ] || { echo "which iPhone or simulator? flutter devices" >&2; exit 2; }
    start
    (cd mobile/app && flutter drive --driver test_driver/integration_test.dart --target integration_test/drive_sound_test.dart \
      -d "$2" --dart-define=K0_ADDRESS=http://127.0.0.1:4331 --dart-define=K0_CODE="$(code)") || failed=1
    echo "What it said of the sound:"
    grep -E "audio:|voice:" "$trial/k0/logs/mobile.log" || echo "nothing"
    [ -z "${failed:-}" ]
    ;;
  stop) stop ;;
  *) sed -n "2,16p" "$0" >&2; exit 2 ;;
esac

#!/bin/bash
# Takes away what building and trying k0 leaves behind, tens of gigabytes that are only good for the
# next build being quicker, and keeps the builds: dist/, the app in use, the one behind "Update k0".
# The last step of a release (.claude/skills/release-dev, release-public).
#
#   scripts/clean.sh          do it
#   scripts/clean.sh --dry    only say what would go
#
# What goes: target/ and mobile/app/build; the same folders of a worktree nobody has built in for two
# days; any other build folder of k0's under the temporary folders; what the tests left there more than
# a day ago. Every one of them is made again by a build. Nothing goes while something is being built,
# or runs from there: other sessions work in this same folder.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$(pwd -P)"
common="$(cd "$(git rev-parse --git-common-dir)" && pwd -P)"
[ "$common" = "$root/.git" ] || { echo "error: run it in the repository, not in a worktree" >&2; exit 2; }
dry=false
[ "${1:-}" = "--dry" ] && dry=true

busy="$(ps -axo pid=,command= | grep -E '(^|/| )(cargo|rustc|xcodebuild|gradle|flutter)( |$)|/target/(debug|release|mobile)/' | grep -vE 'grep|clean\.sh' | cut -c1-140 || true)"
if [ -n "$busy" ] && ! $dry; then
  echo "error: something is being built, or runs from a build. Nothing was taken away; run it again later:" >&2
  echo "$busy" >&2
  exit 3
fi

kb() { du -sk "$1" 2>/dev/null | cut -f1; }
free() { df -k "$root" | awk 'NR==2 {print $4}'; }
gb() { awk -v k="$1" 'BEGIN {printf "%.1f GB", k / 1048576}'; }
total=0
gone() { # <folder>
  local size; size="$(kb "$1")"; size="${size:-0}"
  total=$((total + size))
  echo "$(gb "$size")  ${1/#$HOME/~}"
  $dry || rm -rf "$1"
}
# Cargo signs the folders it fills: nothing without that name is taken for one.
made_by_cargo() { [ -f "$1/CACHEDIR.TAG" ] && grep -q cargo "$1/CACHEDIR.TAG"; }

before="$(free)"
if made_by_cargo target; then gone "$root/target"; fi
[ -d mobile/app/build ] && gone "$root/mobile/app/build"

while read -r tree; do
  [ "$tree" = "$root" ] && continue
  if made_by_cargo "$tree/target" && [ -z "$(find "$tree/target" -maxdepth 3 -mmin -2880 -print -quit)" ]; then gone "$tree/target"; fi
done < <(git worktree list --porcelain | sed -n 's/^worktree //p')

temp="$(cd "${TMPDIR:-/tmp}" && pwd -P)"
last="//"
while read -r tag; do
  dir="$(dirname "$tag")"
  # Sorted, a folder comes before the ones inside it: they went with it.
  case "$dir/" in "$last"*) continue ;; esac
  if made_by_cargo "$dir"; then gone "$dir"; last="$dir/"; fi
done < <(find "$temp" /private/tmp -maxdepth 5 -path '*/k0*' -name CACHEDIR.TAG 2>/dev/null | sed 's|/CACHEDIR.TAG$|/|' | sort -u | sed 's|$|CACHEDIR.TAG|')

# The names the tests and the trials give their folders: thousands of them, small.
old="$(mktemp)"
find "$temp" -maxdepth 1 -type d -mtime +0 \( -name 'k0-test-*' -o -name 'k0-desk-*' -o -name 'k0-board-*' -o -name 'k0-http-*' \
  -o -name 'k0-update-*' -o -name 'k0-trial-*' -o -name 'k0-contract-*' -o -name 'k0-mockup-*' \) -print0 > "$old"
many="$(tr -cd '\0' < "$old" | wc -c | tr -d ' ')"
if [ "$many" -gt 0 ]; then
  echo "$many folders left by the tests"
  $dry || xargs -0 rm -rf < "$old"
fi
rm -f "$old"

if $dry; then echo "would give back about $(gb "$total")"; else echo "$(gb "$total") taken away; free now: $(gb "$(free)") (it was $(gb "$before"))"; fi

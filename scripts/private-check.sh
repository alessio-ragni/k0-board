#!/bin/bash
# Nothing private leaves this machine: looked for before a push, because this repository is public
# and what reached it once cannot be called back.
#
#   scripts/private-check.sh          the tree, and every line added by commits not yet on origin
#   scripts/private-check.sh --tree   the tree alone
#
# It looks for keys and tokens, for a home folder with somebody's name in it, for e-mail
# addresses that are not examples, and for the words in ~/.k0/private-words: names of customers,
# people and projects, one per line (a regular expression, upper and lower case alike; # comments).
# That list is private itself, so it lives there and never here; without it the check fails.
# A line that is public on purpose is let through by the list of exceptions below.
set -uo pipefail
cd "$(dirname "$0")/.."

words_file="${K0_PRIVATE_WORDS:-$HOME/.k0/private-words}"
words="$(sed -e 's/#.*//' -e 's/[[:space:]]*$//' "$words_file" 2>/dev/null | grep -v '^$' | paste -sd'|' -)"
if [ -z "$words" ]; then
  echo "private-check: $words_file is missing or empty. Write there the names that must stay private, one per line." >&2
  exit 2
fi

secrets='-----BEGIN [A-Z ]*PRIVATE KEY|sk-ant-[A-Za-z0-9_-]{8}|gh[pousr]_[A-Za-z0-9]{20}|github_pat_[A-Za-z0-9_]{20}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{30}|sb_secret_[A-Za-z0-9_-]{8}|eyJ[A-Za-z0-9_-]{20,}\.eyJ|xox[abp]-[0-9A-Za-z-]{10}'
home='/(Users|home)/[A-Za-z][A-Za-z0-9._-]*'
mail='[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}'
# Made up, or public on purpose: the names used in examples, and how to write to k0's author.
fine='/(Users|home)/(a|me|you|someone|somebody|name|user|runner|ada|x|u|anna|test|repo)([^A-Za-z0-9._-]|$)|@([a-z0-9-]+\.)*(example|test|invalid)(\.[a-z]+)?|noreply@|git@[Gg]it[Hh]ub\.com|user:secret@github\.com|@email\.com|@(mail\.)?k0-board\.com|a@gmail\.com|@types/|@[123]x\.png|@[0-9]+\.[0-9]'

# Reads `place<TAB>line`, prints what must not go out.
judge() {
  awk -F'\t' 'length($0) < 4000' | while IFS=$'\t' read -r place line; do
    rest="$(printf '%s' "$line" | sed -E "s#$fine# #g")"
    if printf '%s' "$rest" | grep -qE -e "$secrets"; then why="a key or a token"
    elif printf '%s' "$rest" | grep -qiE -e "$words"; then why="a private word"
    elif printf '%s' "$rest" | grep -qE -e "$home"; then why="a home folder"
    elif printf '%s' "$rest" | grep -qE -e "$mail"; then why="an e-mail address"
    else continue; fi
    printf '%s: %s: %.160s\n' "$why" "$place" "$(printf '%s' "$line" | sed 's/^[[:space:]]*//')"
  done
}

every="$secrets|$home|$mail"
found="$(
  { git grep -nIE -e "$every" -- . ':!vendor' ':!Cargo.lock'; git grep -nIiE -e "$words" -- . ':!vendor' ':!Cargo.lock'; } |
    sort -u | sed -E $'s/^([^:]*:[0-9]+):/\\1\t/' | judge
)"
if [ "${1:-}" != --tree ]; then
  # Gone from the tree is not gone from the history a push carries.
  found+=$'\n'"$(
    git log --no-merges --format='commit %h%n+%s%n' -p HEAD --not --remotes=origin -- . ':!vendor' ':!Cargo.lock' |
      awk '/^commit /{c=$2; next} /^\+\+\+ /{f=substr($0,7); next} /^\+/{print c " " f "\t" substr($0,2)}' |
      grep -iE -e "$every|$words" | judge
  )"
fi
found="$(printf '%s\n' "$found" | grep -v '^$')"
if [ -n "$found" ]; then
  printf '%s\n' "$found"
  echo "private-check: this must not be pushed as it is." >&2
  exit 1
fi
echo "private-check: nothing private."

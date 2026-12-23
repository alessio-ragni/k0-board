#!/bin/bash
# The Windows k0 is tried on, from this Mac: a VirtualBox machine nobody has to sit at.
#   vm.sh up | down | reset            start it, turn it off, back to the snapshot "clean"
#   vm.sh ps <file.ps1> [args…]        run a script there, unseen (its output comes back)
#   vm.sh desk <file.ps1> [args…]      run it on the desktop, where windows, clicks and keys are real
#   vm.sh admin <file.ps1> [args…]     run it as administrator
#   vm.sh steps <sheet.png> "steps…"… real clicks and keys (act.ps1 lists them), a picture after each group
#   vm.sh put <file> [folder]          copy a file there (C:\trial when no folder is said)
#   vm.sh get <file there> <folder>    copy one back
#   vm.sh signin                     signs Claude Code in: opens its page here, asks for the code, says how it went
#   vm.sh photo <file.png>             what is on its screen
set -euo pipefail
vm=k0-windows
pass="$HOME/VirtualBox VMs/$vm/password"
guest() { local verb=$1; shift; VBoxManage guestcontrol $vm "$verb" --username=k0 --passwordfile="$pass" "$@"; }
powershell='C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe'
there='C:\trial'
ready() { guest run --timeout=8000 --exe='C:\Windows\System32\cmd.exe' -- cmd /c "echo ok" >/dev/null 2>&1; }
put() { guest mkdir --parents "${2:-$there}" >/dev/null 2>&1 || true; guest copyto --target-directory="${2:-$there}\\" "$(cd "$(dirname "$1")" && pwd)/$(basename "$1")" >/dev/null; }
case "${1:-}" in
  up) VBoxManage list runningvms | grep -q "\"$vm\"" || VBoxManage startvm $vm --type headless >/dev/null
      for _ in $(seq 60); do ready && exit 0; sleep 2; done; echo "it does not answer" >&2; exit 1 ;;
  down) VBoxManage controlvm $vm shutdown >/dev/null
      for _ in $(seq 45); do VBoxManage list runningvms | grep -q "\"$vm\"" || exit 0; sleep 2; done; echo "still on" >&2; exit 1 ;;
  reset) VBoxManage controlvm $vm poweroff >/dev/null 2>&1 || true; sleep 2; VBoxManage snapshot $vm restore clean ;;
  ps) f=$2; shift 2; put "$f"
      guest run --exe="$powershell" --wait-stdout --wait-stderr -- powershell -NoProfile -ExecutionPolicy Bypass -File "$there\\$(basename "$f")" "$@" ;;
  desk) f=$2; shift 2; put "$f"; put "$(cd "$(dirname "$0")" && pwd)/desk.ps1"
      guest run --exe="$powershell" --wait-stdout --wait-stderr -- powershell -NoProfile -ExecutionPolicy Bypass -File "$there\\desk.ps1" "$there\\$(basename "$f")" "$@" ;;
  admin) f=$2; shift 2; put "$f"; put "$(cd "$(dirname "$0")" && pwd)/admin.ps1"
      guest run --exe="$powershell" --wait-stdout --wait-stderr -- powershell -NoProfile -ExecutionPolicy Bypass -File "$there\\admin.ps1" "$there\\$(basename "$f")" "$@" ;;
  put) put "$2" "${3:-}" ;;
  get) guest copyfrom --target-directory="$3" "$2" ;;
  signin) "$0" up; dir=$(mktemp -d); trap 'rm -rf "$dir"' EXIT; here="$(cd "$(dirname "$0")" && pwd)"
      put "$here/signin.ps1"
      # One left waiting by a time before would answer with its own address.
      cat >"$dir/start.ps1" <<'PS'
Get-CimInstance Win32_Process -Filter "Name='powershell.exe'" | Where-Object { $_.CommandLine -match '(signin|login)\.ps1' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
Get-Process claude -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep 1; Remove-Item C:\trial\login.out, C:\trial\code.txt -ErrorAction SilentlyContinue
Start-Process powershell.exe '-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File C:\trial\signin.ps1'
PS
      "$0" desk "$dir/start.ps1"
      said() { guest copyfrom --target-directory="$dir/" "$there\\login.out" >/dev/null 2>&1 || true; cat "$dir/login.out" 2>/dev/null || true; }
      page=""; for _ in $(seq 20); do page=$(said | grep -o 'https://[^[:space:]]*' | head -1 || true); [ -n "$page" ] && break; sleep 1; done
      [ -n "$page" ] || { echo "Claude Code gave no address" >&2; exit 1; }
      open "$page"; echo "Say yes on the page that opened, copy the code it gives, and paste it here (it is not shown):"
      read -rs code; printf '%s' "$code" >"$dir/code.txt"; unset code; put "$dir/code.txt"; rm -f "$dir/code.txt"
      for _ in $(seq 30); do case "$(said)" in *"ended 0"*) echo "Signed in."; exit 0 ;; *"ended "*) break ;; esac; sleep 1; done
      said | tail -3 >&2; echo "Not signed in: run it again." >&2; exit 1 ;;
  steps) sheet=$2; shift 2; n=0; all=(); dir=$(mktemp -d)
      for group in "$@"; do read -ra some <<<"$group"; all+=("${some[@]}" "shot:$n"); n=$((n + 1)); done
      "$0" desk "$(cd "$(dirname "$0")" && pwd)/act.ps1" "${all[@]}"
      in=(); lay=""; names=""
      for ((k = 0; k < n; k++)); do
        guest copyfrom --target-directory="$dir/" "$there\\s_$k.png"
        in+=(-i "$dir/s_$k.png"); lay+="$((k % 2 * 1024))_$((k / 2 * 768))|"; names+="[$k:v]"
      done
      if [ $n = 1 ]; then cp "$dir/s_0.png" "$sheet"
      else ffmpeg -v error -y "${in[@]}" -filter_complex "${names}xstack=inputs=$n:layout=${lay%|}:fill=black" "$sheet"; fi ;;
  photo) VBoxManage controlvm $vm screenshotpng "$2" ;;
  *) sed -n '2,12p' "$0"; exit 2 ;;
esac

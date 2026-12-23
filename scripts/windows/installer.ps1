# Makes the installer out of target\release\k0-desk.exe, signs both when there is a certificate, has
# Microsoft Defender look at both, and tries it: installed, opened on a home of its own where nobody has
# used k0, asked, updated by itself from a release made up here, uninstalled.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) {
  choco install innosetup --no-progress -y | Out-Null
  $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
}

# K0_SIGN is the command that signs the file named after it. Until there is a certificate it is empty.
function Sign($file) {
  if (-not $env:K0_SIGN) { Write-Host "not signed: $file"; return }
  & cmd /c "$env:K0_SIGN `"$file`""
  if ($LASTEXITCODE) { throw "$file could not be signed" }
}

# A Windows nobody has put anything on has no Microsoft C library: a k0 that asks for it does not open there.
# Every machine of GitHub's has it, so nothing else here would notice. What a program asks for ends with a
# zero: the same name in the changelog k0 carries does not.
$asks = [regex]::Matches([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$PWD\target\release\k0-desk.exe")), '(?i)(vcruntime|msvcp)\d+\w*\.dll\x00')
if ($asks.Count) { throw "k0-desk.exe asks for $($asks[0].Value.TrimEnd([char]0)), which a new Windows does not have" }

Sign 'target\release\k0-desk.exe'
& node scripts\licenses.mjs x86_64-pc-windows-msvc target\release\THIRD-PARTY-LICENSES.txt
if ($LASTEXITCODE) { throw 'the licences were not written' }
& $iscc /Qp "/DVersion=$version" scripts\windows\k0.iss
if ($LASTEXITCODE) { throw 'the installer was not made' }
$setup = "dist\k0-$version-windows-setup.exe"
Sign $setup

# What Defender says of a file: 0 clean, 2 a threat. Nothing is taken away, and the folders the machine
# excludes (GitHub's excludes its whole disk) are looked at all the same.
$defender = Get-ChildItem "$env:ProgramData\Microsoft\Windows Defender\Platform\*\MpCmdRun.exe" -ErrorAction SilentlyContinue |
  Where-Object { $_.Directory.Name -match '^\d+(\.\d+)+' } | Sort-Object { [version]($_.Directory.Name -replace '-.*') } | Select-Object -Last 1 -ExpandProperty FullName
if (-not $defender) { $defender = "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" }
if (-not (Test-Path $defender)) { throw 'no Microsoft Defender here: the installer cannot be checked' }
function Look($file) {
  $out = & $defender -Scan -ScanType 3 -File $file -DisableRemediation 2>&1 | Out-String
  @{ Code = $LASTEXITCODE; Said = $out }
}
& $defender -SignatureUpdate | Out-Null
if ($LASTEXITCODE) { Write-Warning 'Defender could not be brought up to date: it looks with what it knows' }

# First a file made to be found (EICAR, harmless, in two halves so that this script is not it): a check
# that finds nothing in it would find nothing in k0 either.
$bait = Join-Path ([IO.Path]::GetTempPath()) 'k0-defender-bait.com'
[IO.File]::WriteAllText($bait, 'X5O!P%@AP[4\PZX54(P^)7CC)7}$EICAR-STANDARD-' + 'ANTIVIRUS-TEST-FILE!$H+H*')
$found = Look $bait
$taken = -not (Test-Path $bait)
Remove-Item $bait -Force -ErrorAction SilentlyContinue
if ($found.Code -ne 2 -and -not $taken) { throw "Defender does not work here, the installer is not checked: $($found.Said)" }

foreach ($file in 'target\release\k0-desk.exe', $setup) {
  $seen = Look (Resolve-Path $file).Path
  if ($seen.Code) { throw "Defender does not pass ${file} ($($seen.Code)): $($seen.Said)" }
  Write-Host "Defender finds nothing in $file"
}

$run = Start-Process $setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
if ($run.ExitCode) { throw "it did not install: $($run.ExitCode)" }
$app = "$env:LOCALAPPDATA\Programs\k0"
if (-not (Test-Path "$app\k0-desk.exe")) { throw 'k0 is not where it should be' }
if (-not (Test-Path "$app\THIRD-PARTY-LICENSES.txt")) { throw 'the licences are not with it' }

$fresh = Join-Path $env:RUNNER_TEMP 'fresh'
New-Item -ItemType Directory -Force "$fresh\Contacts", "$fresh\work\shop", "$fresh\work\notes" | Out-Null
$was = $env:USERPROFILE, $env:HOME
$env:USERPROFILE = $fresh; $env:HOME = $fresh; $env:K0_PORT = '47319'; $env:K0_UPDATE_OFF = '1'; $env:K0_CLOUD = 'off'
$k0 = Start-Process "$app\k0-desk.exe" -PassThru
try {
  $said = $null
  foreach ($i in 1..60) {
    try { $said = Invoke-RestMethod 'http://127.0.0.1:47319/api/setup'; break } catch { Start-Sleep 1 }
  }
  if (-not $said) { throw 'k0 did not start' }
  if ($said.folder -ne 'unchosen') { throw "it did not ask for the folder: $($said | ConvertTo-Json)" }
  $before = @(Invoke-RestMethod 'http://127.0.0.1:47319/api/projects' | ForEach-Object { $_ })
  if ($before.Count) { throw "it read folders nobody chose: $($before.name)" }
  $body = @{ projects_root = "$fresh\work" } | ConvertTo-Json
  Invoke-RestMethod 'http://127.0.0.1:47319/api/setup' -Method Post -ContentType 'application/json' -Body $body | Out-Null
  $names = (Invoke-RestMethod 'http://127.0.0.1:47319/api/projects' | ForEach-Object { $_.name } | Sort-Object) -join ' '
  if ($names -ne 'notes shop') { throw "not the folders of the one chosen: $names" }
  if (-not (Test-Path "$fresh\.claude\skills\k0-plan\SKILL.md")) { throw "Claude Code was not given k0's commands" }
  # A console that k0 opened by mistake would be a window of a program under it.
  $kids = Get-CimInstance Win32_Process -Filter "ParentProcessId=$($k0.Id)"
  $seen = $kids | Where-Object { (Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue).MainWindowHandle -gt 0 }
  if ($seen) { throw "a window of its own: $($seen.Name)" }
  & "$PSScriptRoot\strip.ps1" -Id $k0.Id
  Write-Host "k0 $version installs, opens and asks for the folder"
} finally {
  if (-not $k0.HasExited) { Stop-Process -Id $k0.Id -Force; $k0.WaitForExit() }
  $env:USERPROFILE, $env:HOME = $was
}

# k0 updating itself. The release is made up and served here: 99.0.0 is the same program with a few
# bytes after its end, so that it can be told from the one installed.
$trial = Join-Path $env:RUNNER_TEMP 'update'
New-Item -ItemType Directory -Force $trial | Out-Null
$next = "$trial\k0-desk.exe"
Copy-Item 'target\release\k0-desk.exe' $next
$end = [IO.File]::Open($next, 'Append'); $mark = [Text.Encoding]::ASCII.GetBytes('k0 99.0.0'); $end.Write($mark, 0, $mark.Length); $end.Close()
& $iscc /Qp '/DVersion=99.0.0' "/DExe=$next" "/O$trial\good" scripts\windows\k0.iss
if ($LASTEXITCODE) { throw 'the installer of 99.0.0 was not made' }
& $iscc /Qp '/DVersion=99.0.0' "/DExe=$next" /DBroken "/O$trial\broken" scripts\windows\k0.iss
if ($LASTEXITCODE) { throw 'the broken installer was not made' }

# GitHub, as far as k0 asks it. What was asked is written in a file.
$github = {
  param($port, $file, $digest, $log)
  $on = [Net.HttpListener]::new(); $on.Prefixes.Add("http://127.0.0.1:$port/"); $on.Start()
  while ($true) {
    # Waited for a little at a time: a job stuck in GetContext cannot be stopped, and holds the whole script.
    $next = $on.GetContextAsync(); while (-not $next.Wait(300)) {}
    $c = $next.Result; $path = $c.Request.Url.AbsolutePath
    if ($path -like '*/releases/latest') {
      $asset = @{ name = 'k0-99.0.0-windows-setup.exe'; browser_download_url = "http://127.0.0.1:$port/setup.exe"; digest = "sha256:$digest" }
      $body = [Text.Encoding]::UTF8.GetBytes((@{ tag_name = 'v99.0.0'; draft = $false; prerelease = $false; assets = @($asset) } | ConvertTo-Json -Depth 5))
    } else { $body = [IO.File]::ReadAllBytes($file) }
    $c.Response.ContentLength64 = $body.Length
    $c.Response.OutputStream.Write($body, 0, $body.Length); $c.Response.Close()
    Add-Content $log $path
  }
}
function Hash($file) { (Get-FileHash $file -Algorithm SHA256).Hash.ToLower() }
function Answers {
  foreach ($i in 1..60) { try { return Invoke-RestMethod 'http://127.0.0.1:47319/api/setup' } catch { Start-Sleep 1 } }
  throw 'k0 does not answer'
}
# The k0 the installer started again: not the one that asked for it, and told to bring the tabs back.
function Again($before) {
  foreach ($i in 1..120) {
    $w = Get-Process | Where-Object { $_.ProcessName -like 'k0-99*' -and $_.MainWindowHandle -ne 0 }
    if ($w) { throw "the installer shows a window: $($w.MainWindowTitle)" }
    $new = Get-CimInstance Win32_Process -Filter "Name='k0-desk.exe'" | Where-Object { $_.ProcessId -ne $before -and $_.CommandLine -like '*--restore-tabs*' }
    if ($new) { return $new }
    Start-Sleep -Milliseconds 500
  }
  Get-Content "$fresh\desk\updates\install.log" -ErrorAction SilentlyContinue | Select-Object -Last 40 | Out-Host
  throw 'k0 did not come back'
}
function Close-K0 {
  Get-Process k0-desk -ErrorAction SilentlyContinue | ForEach-Object { Stop-Process $_ -Force; $_.WaitForExit() }
}

$old = Hash "$app\k0-desk.exe"; $new = Hash $next
if ($old -eq $new) { throw 'the two programs are the same' }
$rounds = @(
  @{ name = 'not the file that was published'; port = 47331; file = "$trial\good\k0-99.0.0-windows-setup.exe"; digest = '0' * 64 }
  @{ name = 'an installer that installs nothing'; port = 47332; file = "$trial\broken\k0-99.0.0-windows-setup.exe" }
  @{ name = 'a new version'; port = 47333; file = "$trial\good\k0-99.0.0-windows-setup.exe" }
)
$env:USERPROFILE = $fresh; $env:HOME = $fresh; $env:K0_DESK_HOME = "$fresh\desk"; $env:K0_UPDATE_NOW = '1'
Remove-Item Env:K0_UPDATE_OFF
try {
  foreach ($r in $rounds) {
    $log = "$trial\asked-$($r.port).txt"
    $digest = if ($r.digest) { $r.digest } else { Hash $r.file }
    $job = Start-ThreadJob $github -ArgumentList $r.port, $r.file, $digest, $log
    $env:K0_UPDATE_API = "http://127.0.0.1:$($r.port)"
    $k0 = Start-Process "$app\k0-desk.exe" -PassThru
    foreach ($i in 1..120) {
      if ((Test-Path $log) -and (Select-String -Path $log -Pattern '/setup.exe' -SimpleMatch -Quiet)) { break }
      if ($job.State -eq 'Failed') { Receive-Job $job }
      Start-Sleep -Milliseconds 500
    }
    if (-not (Test-Path $log) -or -not (Select-String -Path $log -Pattern '/setup.exe' -SimpleMatch -Quiet)) { throw "$($r.name): k0 did not download it" }
    if ($r.digest) {
      Start-Sleep 10
      if ($k0.HasExited) { throw "$($r.name): k0 closed" }
      if (Test-Path "$fresh\desk\updates\99.0.0") { throw "$($r.name): it was kept" }
    } else {
      $back = Again $k0.Id
      if (-not $k0.WaitForExit(1000)) { throw "$($r.name): two k0 are open" }
    }
    $said = Answers
    if ($said.folder -eq 'unchosen') { throw "$($r.name): it forgot the folder" }
    $names = (Invoke-RestMethod 'http://127.0.0.1:47319/api/projects' | ForEach-Object { $_.name } | Sort-Object) -join ' '
    if ($names -ne 'notes shop') { throw "$($r.name): not the projects of before: $names" }
    $wanted = if ($r.port -eq 47333) { $new } else { $old }
    if ((Hash "$app\k0-desk.exe") -ne $wanted) { throw "$($r.name): not the program that should be there" }
    Write-Host "update, $($r.name): as it should be"
    Close-K0
  }
  if ((Hash "$fresh\desk\updates\previous\k0-desk.exe") -ne $old) { throw 'the version before was not kept' }
  $listed = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object { $_.DisplayName -eq 'k0' }
  if ($listed.DisplayVersion -ne '99.0.0') { throw "Windows lists k0 as $($listed.DisplayVersion)" }
} finally {
  Close-K0
  Get-Job | Remove-Job -Force
  $env:USERPROFILE, $env:HOME = $was
  $env:K0_UPDATE_OFF = '1'
}

$gone = Start-Process "$app\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait -PassThru
if ($gone.ExitCode) { throw "it did not uninstall: $($gone.ExitCode)" }
foreach ($i in 1..20) { if (-not (Test-Path "$app\k0-desk.exe")) { break }; Start-Sleep 1 }
if (Test-Path "$app\k0-desk.exe") { throw 'k0 is still there after uninstalling' }
if (-not (Test-Path "$fresh\.k0\k0.db")) { throw 'the stories went with it' }

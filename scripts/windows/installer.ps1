# Makes the installer out of target\release\k0-desk.exe, signs both when there is a certificate, has
# Microsoft Defender look at both, and tries it: installed, opened on a home of its own where nobody has used k0, asked, uninstalled.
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

Sign 'target\release\k0-desk.exe'
& $iscc /Qp "/DVersion=$version" scripts\windows\k0.iss
if ($LASTEXITCODE) { throw 'the installer was not made' }
$setup = "dist\k0-$version-windows-setup.exe"
Sign $setup

# What Defender says of a file: 0 clean, 2 a threat. Nothing is taken away, and the folders the machine
# excludes (GitHub's excludes its whole disk) are looked at all the same.
$defender = Get-ChildItem "$env:ProgramData\Microsoft\Windows Defender\Platform\*\MpCmdRun.exe" -ErrorAction SilentlyContinue |
  Sort-Object { [version]($_.Directory.Name -replace '-.*') } | Select-Object -Last 1 -ExpandProperty FullName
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
  Write-Host "k0 $version installs, opens and asks for the folder"
} finally {
  if (-not $k0.HasExited) { Stop-Process -Id $k0.Id -Force; $k0.WaitForExit() }
  $env:USERPROFILE, $env:HOME = $was
}

$gone = Start-Process "$app\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait -PassThru
if ($gone.ExitCode) { throw "it did not uninstall: $($gone.ExitCode)" }
foreach ($i in 1..20) { if (-not (Test-Path "$app\k0-desk.exe")) { break }; Start-Sleep 1 }
if (Test-Path "$app\k0-desk.exe") { throw 'k0 is still there after uninstalling' }
if (-not (Test-Path "$fresh\.k0\k0.db")) { throw 'the stories went with it' }

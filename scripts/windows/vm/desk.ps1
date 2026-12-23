# Runs a script on the desktop of whoever is signed in and gives back what it wrote: what VirtualBox
# starts runs beside the desktop, where no window is seen and no click arrives.
param([Parameter(Mandatory)][string]$Script, [Parameter(ValueFromRemainingArguments)][string[]]$Rest)
$out = 'C:\trial\desk.out'; $done = 'C:\trial\desk.done'
Remove-Item $out, $done -ErrorAction SilentlyContinue
$line = (@($Rest) | Where-Object { $_ } | ForEach-Object { if ($_ -like '-*') { $_ } else { "'" + $_.Replace("'", "''") + "'" } }) -join ' '
"try { & '$Script' $line *> '$out' } catch { `$_ | Out-String | Add-Content '$out' }; 'x' | Set-Content '$done'" | Set-Content C:\trial\desk-run.ps1
$act = New-ScheduledTaskAction -Execute powershell.exe -Argument '-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File C:\trial\desk-run.ps1'
$who = New-ScheduledTaskPrincipal -UserId k0 -LogonType Interactive
Register-ScheduledTask -TaskName k0-trial -Action $act -Principal $who -Force | Out-Null
Start-ScheduledTask -TaskName k0-trial
foreach ($i in 1..600) { if (Test-Path $done) { break }; Start-Sleep -Milliseconds 200 }
if (Test-Path $out) { Get-Content $out }
if (-not (Test-Path $done)) { Write-Output 'not finished after two minutes'; exit 1 }

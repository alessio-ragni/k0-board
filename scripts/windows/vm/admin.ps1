# Runs a script as administrator with nobody to press Yes: the task k0-admin was made once, by hand.
param([Parameter(Mandatory)][string]$Script, [Parameter(ValueFromRemainingArguments)][string[]]$Rest)
$out = 'C:\trial\admin.out'; $done = 'C:\trial\admin.done'
Remove-Item $out, $done -ErrorAction SilentlyContinue
$line = (@($Rest) | Where-Object { $_ } | ForEach-Object { if ($_ -like '-*') { $_ } else { "'" + $_.Replace("'", "''") + "'" } }) -join ' '
"try { & '$Script' $line *> '$out' } catch { `$_ | Out-String | Add-Content '$out' }; 'x' | Set-Content '$done'" | Set-Content C:\trial\admin-run.ps1
Start-ScheduledTask -TaskName k0-admin
foreach ($i in 1..3000) { if (Test-Path $done) { break }; Start-Sleep -Milliseconds 200 }
if (Test-Path $out) { Get-Content $out }
if (-not (Test-Path $done)) { Write-Output 'not finished after ten minutes'; exit 1 }

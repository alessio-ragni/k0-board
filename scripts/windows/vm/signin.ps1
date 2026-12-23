# Signs Claude Code in on the trial machine, with nobody at it: the address goes in login.out, the code is waited for
# in code.txt and thrown away once read. `vm.sh signin` is the other half.
[Environment]::SetEnvironmentVariable('K0_CLOUD', 'off', 'User')
Remove-Item C:\trial\code.txt, C:\trial\login.out -ErrorAction SilentlyContinue
$p = New-Object Diagnostics.Process
$p.StartInfo.FileName = "$env:APPDATA\npm\node_modules\@anthropic-ai\claude-code\bin\claude.exe"; $p.StartInfo.Arguments = 'auth login'
$p.StartInfo.UseShellExecute = $false; $p.StartInfo.RedirectStandardInput = $true; $p.StartInfo.RedirectStandardOutput = $true; $p.StartInfo.RedirectStandardError = $true
Register-ObjectEvent $p OutputDataReceived -Action { Add-Content C:\trial\login.out $EventArgs.Data } | Out-Null
Register-ObjectEvent $p ErrorDataReceived -Action { Add-Content C:\trial\login.out $EventArgs.Data } | Out-Null
$p.Start() | Out-Null; $p.BeginOutputReadLine(); $p.BeginErrorReadLine()
while (-not $p.HasExited) {
  if (Test-Path C:\trial\code.txt) { Start-Sleep -Milliseconds 300; $p.StandardInput.WriteLine((Get-Content C:\trial\code.txt -Raw).Trim()); $p.StandardInput.Flush(); Remove-Item C:\trial\code.txt }
  Start-Sleep -Milliseconds 300
}
Add-Content C:\trial\login.out "ended $($p.ExitCode)"

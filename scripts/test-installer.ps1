# Installs, updates and uninstalls PlayScope on a disposable Windows machine, such as a GitHub runner.
# Not for a PC you use: it removes PlayScope at the end and leaves the PawnIO driver installed.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:ProgramFiles 'PlayScope'
$key = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PlayScope'
function Check($what, $ok) { if (-not $ok) { throw "Failed: $what" }; Write-Output "ok: $what" }
function Install($options) {
  $p = Start-Process $Setup -ArgumentList $options -Wait -PassThru
  Check "installer finished ($options), exit code $($p.ExitCode)" ($p.ExitCode -in 0, 3010)
}

# As on a PC that still has the app from before the rename.
$null = Register-ScheduledTask -TaskName Hopwatch -Action (New-ScheduledTaskAction -Execute cmd.exe)
Install '/S /NODRIVER'
& sc.exe query PawnIO | Out-Null
Check 'driver left out when asked' ($LASTEXITCODE -ne 0)
Remove-Item -Recurse -Force $dir # so that the next one is a first install again
Install '/S'
Check 'AMD helper left out unless its terms are accepted' (-not (Test-Path "$dir\playscope-amd.exe"))
Install '/S /AMD'
Check 'AMD helper runs, and says so when there is no AMD driver' ((& "$dir\playscope-amd.exe") -match "^info`ttuning_status=")
Check 'AMD terms installed with it' (Test-Path "$dir\licenses\AMD-helper-EULA.txt")
Check 'old Hopwatch task turned off' ((Get-ScheduledTask -TaskName Hopwatch).State -eq 'Disabled')
foreach ($f in 'playscope.exe', 'PresentMon.exe', 'WinSparkle.dll', 'sensors.ps1', 'setup.ps1', 'uninstall.exe', 'lhm\LibreHardwareMonitorLib.dll', 'licenses\THIRD-PARTY.txt', 'licenses\LibreHardwareMonitor-LICENSE.txt', 'licenses\PresentMon-LICENSE.txt') {
  Check "$f installed" (Test-Path (Join-Path $dir $f))
}
Check 'listed in Installed apps' ((Get-ItemProperty $key).DisplayVersion -eq $Version)
Check 'Connect links open PlayScope' ((Get-ItemProperty 'HKLM:\SOFTWARE\Classes\playscope\shell\open\command').'(default)' -eq "`"$dir\playscope.exe`" `"%1`"")
$task = Get-ScheduledTask -TaskName PlayScope
Check 'starts at sign-in as administrator, with no time limit' ($task.Principal.RunLevel -eq 'Highest' -and $task.Actions[0].Execute -eq "$dir\playscope.exe" -and $task.Settings.ExecutionTimeLimit -eq 'PT0S')
# PowerShell 7's Get-Service may not list kernel drivers, so ask Windows itself.
& sc.exe query PawnIO
if ($LASTEXITCODE -ne 0) {
  Write-Output 'The driver is missing. The installer logged:'
  Get-Content "$env:ProgramData\Hopwatch\install-log.txt"
  Write-Output 'Trying again directly:'
  & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot '../installer/setup.ps1') driver $dir
  Write-Output "setup.ps1 driver exited with $LASTEXITCODE"
  & sc.exe query PawnIO
  throw 'Failed: PawnIO driver installed'
}
Write-Output 'ok: PawnIO driver installed'

# The bundled tools really run.
& "$dir\PresentMon.exe" --help | Out-Null
Check 'PresentMon runs' ($LASTEXITCODE -in 0, 1)
$data = Join-Path $env:TEMP 'playscope-sensors'
$null = New-Item -ItemType Directory -Force $data
# As the app runs it. -Parent names no process, so it stops once it has found the sensors.
$out = & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$dir\sensors.ps1" -Dir "$dir\lhm" -Data $data -Parent 999999
Check 'sensor library loads in Windows PowerShell' (($out -join "`n") -match 'sensors_status=available')

# Updating replaces the sensor library instead of mixing versions.
Set-Content "$dir\lhm\old.dll" 'old'
# A stand-in for the app, with a child process like PresentMon. Exactly one copy, as on a real PC.
$fake = Join-Path $env:TEMP 'playscope.exe'
Copy-Item "$env:SystemRoot\System32\cmd.exe" $fake -Force
$app = Start-Process $fake -ArgumentList '/c ping -t 127.0.0.1' -PassThru -WindowStyle Hidden
Start-Sleep 2
$child = Get-CimInstance Win32_Process -Filter "ParentProcessId=$($app.Id) AND Name='PING.EXE'"
Check 'stand-in app is running' ($null -ne $child -and -not $app.HasExited)
Install '/S'
Check 'running copy closed' ($app.HasExited)
Check 'its helper closed' ($null -eq (Get-Process -Id $child.ProcessId -ErrorAction SilentlyContinue))
Check 'AMD helper kept when updating' (Test-Path "$dir\playscope-amd.exe")
Check 'sign-in task kept' ($null -ne (Get-ScheduledTask -TaskName PlayScope -ErrorAction SilentlyContinue))
$bundled = (Get-FileHash "$dir\PresentMon.exe").Hash
Remove-Item "$dir\PresentMon.exe"
Install '/S'
Check 'a part that was left out stays out' (-not (Test-Path "$dir\PresentMon.exe"))
# As the app's Fix button runs it.
$repair = { & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$dir\setup.ps1" -Action presentmon -Dir $dir | Out-Host; $LASTEXITCODE }
Check 'the Fix button puts a missing PresentMon back' ((& $repair) -eq 0 -and (Get-FileHash "$dir\PresentMon.exe").Hash -eq $bundled)
Set-Content "$dir\PresentMon.exe" 'damaged'
Check 'and replaces a damaged one' ((& $repair) -eq 0 -and (Get-FileHash "$dir\PresentMon.exe").Hash -eq $bundled)
Check 'old sensor files removed' (-not (Test-Path "$dir\lhm\old.dll"))

$history = Join-Path $env:ProgramData 'Hopwatch'
$null = New-Item -ItemType Directory -Force $history
Set-Content "$history\matches.csv" 'kept'
# _?= makes the uninstaller run in place, so it can be waited for. It can't delete itself that way.
$p = Start-Process "$dir\uninstall.exe" -ArgumentList "/S _?=$dir" -Wait -PassThru
Check 'uninstaller finished' ($p.ExitCode -eq 0)
Check 'program removed' (-not (Test-Path "$dir\playscope.exe") -and -not (Test-Path "$dir\sensors.ps1") -and -not (Test-Path "$dir\setup.ps1") -and -not (Test-Path "$dir\playscope-amd.exe") -and -not (Test-Path "$dir\lhm"))
Check 'sign-in task removed' ($null -eq (Get-ScheduledTask -TaskName PlayScope -ErrorAction SilentlyContinue))
Check 'registry entries removed' (-not (Test-Path $key) -and -not (Test-Path 'HKLM:\SOFTWARE\Classes\playscope'))
Check 'match history kept' (Test-Path "$history\matches.csv")

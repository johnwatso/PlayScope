# The parts of installing that NSIS can't do itself. Called by playscope.nsi.
param([string]$Action, [string]$Dir)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$names = 'playscope.exe', 'hopwatch.exe'
# A silent install shows nothing, so keep a record beside the app's own log.
$data = Join-Path $env:ProgramData 'Hopwatch'
function Log($text) {
  Write-Output $text
  try {
    $null = New-Item -ItemType Directory -Force $data
    Add-Content (Join-Path $data 'install-log.txt') ('{0:yyyy-MM-dd HH:mm:ss}  {1}: {2}' -f (Get-Date), $Action, $text)
  } catch {}
}
# Not Get-FileHash: Windows PowerShell can't find it when the installer is started from PowerShell 7.
function Sha($file) { [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash([IO.File]::ReadAllBytes($file))) -replace '-' }
# Opens with read sharing only, so no writer or pathname replacement can survive while these bytes are checked and started.
function Start-Verified($file, $want, [string[]]$arguments) {
  $stream = [IO.File]::Open($file, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
  try {
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $got = [BitConverter]::ToString($sha.ComputeHash($stream)) -replace '-' } finally { $sha.Dispose() }
    if ($got -ne $want) { throw 'The PawnIO download is not the expected file.' }
    $process = Start-Process $file -ArgumentList $arguments -PassThru
  } finally { $stream.Dispose() }
  $process.WaitForExit()
  $process
}
# Wrap calls in @(): one process comes back as a bare object, which has no Count in Windows PowerShell.
function Running { @(Get-CimInstance Win32_Process | Where-Object { $names -contains $_.Name }) }
try {
  switch ($Action) {
    'running' { if (@(Running).Count) { Log 'PlayScope is running'; exit 10 } }
    'stop' {
      # PresentMon and the sensor helper are children of the app, and would keep their files locked.
      $app = @(Running)
      $ids = @($app | ForEach-Object { $_.ProcessId })
      $children = @(Get-CimInstance Win32_Process | Where-Object { $ids -contains $_.ParentProcessId })
      $all = @($app + $children | ForEach-Object { $_.ProcessId } | Select-Object -Unique)
      $all | ForEach-Object { Stop-Process -Id $_ -Force -ErrorAction SilentlyContinue }
      $all | ForEach-Object { Wait-Process -Id $_ -Timeout 10 -ErrorAction SilentlyContinue }
    }
    'autostart' {
      $exe = Join-Path $Dir 'playscope.exe'
      $user = [Security.Principal.WindowsIdentity]::GetCurrent().Name
      $settings = New-ScheduledTaskSettingsSet -MultipleInstances IgnoreNew -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero)
      $null = Register-ScheduledTask -TaskName 'PlayScope' -Force -Description 'Starts PlayScope in the system tray.' `
        -Action (New-ScheduledTaskAction -Execute $exe -WorkingDirectory $Dir) `
        -Trigger (New-ScheduledTaskTrigger -AtLogOn -User $user) `
        -Principal (New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest) -Settings $settings
      # Two copies would fight over the same capture session, so turn off the one from before the rename.
      Get-ScheduledTask -TaskName 'Hopwatch' -ErrorAction SilentlyContinue | Disable-ScheduledTask | Out-Null
    }
    'remove-autostart' {
      Get-ScheduledTask -TaskName 'PlayScope' -ErrorAction SilentlyContinue | Unregister-ScheduledTask -Confirm:$false
    }
    'driver' {
      if (Get-Service PawnIO -ErrorAction SilentlyContinue) { Log 'PawnIO is already installed.'; exit 0 }
      $file = Join-Path $PSScriptRoot 'PawnIO_setup.exe'
      [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
      Invoke-WebRequest -UseBasicParsing 'https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe' -OutFile $file
      $p = Start-Verified $file '1F519A22E47187F70A1379A48CA604981C4FCF694F4E65B734AAA74A9FBA3032' '-install', '-silent'
      Log "PawnIO's installer finished with code $($p.ExitCode)."
      exit $p.ExitCode
    }
    'presentmon' {
      # The app's Fix button. The same file as in scripts/build-installer.sh: change both together.
      $want = 'B2A706BC6AD475749E3B7E3409263AA1E6906D45BDCF993F6DBC0F660188F1AF'
      $exe = Join-Path $Dir 'PresentMon.exe'
      if ((Test-Path $exe) -and (Sha $exe) -eq $want) { Log 'PresentMon is already in place.'; exit 0 }
      $new = Join-Path $Dir 'PresentMon.download'
      try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        Invoke-WebRequest -UseBasicParsing -TimeoutSec 60 'https://github.com/GameTechDev/PresentMon/releases/download/v2.6.0/PresentMon-2.6.0-x64.exe' -OutFile $new
        if ((Sha $new) -ne $want) { throw 'The PresentMon download is not the expected file.' }
        Get-Process PresentMon -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | Stop-Process -Force -PassThru | Wait-Process -Timeout 10
        Move-Item -Force $new $exe
      } finally { Remove-Item -Force $new -ErrorAction SilentlyContinue }
      Start-Sleep 2 # antivirus software may take it away again
      if (-not (Test-Path $exe)) { throw 'PresentMon was removed again, probably by antivirus software. Allow PresentMon.exe there, then try again.' }
      Log 'PresentMon was put back.'
    }
    default { throw "Unknown action: $Action" }
  }
  Log 'done'
  exit 0
} catch {
  Log "failed: $($_.Exception.Message)"
  exit 1
}

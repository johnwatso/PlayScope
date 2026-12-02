param([string]$SourcePath = (Join-Path $PSScriptRoot '../app/src/sensors.ps1'))
$ErrorActionPreference = 'Stop'
$source = Get-Content -Raw $SourcePath
$tokens = $null; $errors = $null
$null = [System.Management.Automation.Language.Parser]::ParseInput($source, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw ($errors | Out-String) }
# Inventory runs independently of the LHM DLL. Test its data contract with bounded fixtures.
function Get-CimInstance($ClassName) {
  if ($ClassName -eq 'Win32_Processor') { return [pscustomobject]@{Name='Test CPU';NumberOfCores=8;NumberOfLogicalProcessors=16} }
  return [pscustomobject]@{TotalVisibleMemorySize=33554432;Caption='Windows test';BuildNumber='26100'}
}
function Get-ItemProperty($Path, $ErrorAction) {
  if ($Path -like '*Uninstall*') {
    return @([pscustomobject]@{DisplayName='Fan Control';DisplayVersion='1.0'}, [pscustomobject]@{DisplayName='MSI Afterburner';DisplayVersion='4.6'}, [pscustomobject]@{DisplayName='Unrelated private app';DisplayVersion='9'})
  }
  return [pscustomobject]@{ActivePowerScheme='test-scheme';FriendlyName='Balanced'}
}
function Get-Process($ErrorAction) {
  return @([pscustomobject]@{ProcessName='FanControl'}, [pscustomobject]@{ProcessName='MSIAfterburner'}, [pscustomobject]@{ProcessName='UnrelatedPrivateProcess'})
}
$temp = Join-Path ([IO.Path]::GetTempPath()) ('playscope-diagnostics-test-' + [guid]::NewGuid())
$null = New-Item -ItemType Directory $temp
try {
  $inventory = $source.Substring(0, $source.IndexOf('# Prefer the graphics card')).Replace('__DATA__', $temp.Replace("'", "''"))
  & ([scriptblock]::Create($inventory))
  $data = Get-Content -Raw (Join-Path $temp 'diagnostics-latest.json') | ConvertFrom-Json
  if ($data.cpu -ne 'Test CPU' -or $data.ram_gb -ne 32) { throw 'CPU/memory inventory failed' }
  if ($data.tools_installed -notmatch 'Fan Control 1.0' -or $data.tools_installed -notmatch 'MSI Afterburner 4.6') { throw 'Installed tool detection failed' }
  if ($data.tools_running -notmatch 'Fan Control' -or $data.tools_running -notmatch 'MSI Afterburner') { throw 'Running tool detection failed' }
  if (($data | ConvertTo-Json) -match 'UnrelatedPrivate|Unrelated private') { throw 'Unrelated inventory leaked' }
  if ($data.diagnostics_status -ne 'available') { throw 'Inventory output missing status' }
  Write-Output 'Sensor script syntax and diagnostic inventory checks passed.'
} finally { Remove-Item -Recurse -Force $temp }

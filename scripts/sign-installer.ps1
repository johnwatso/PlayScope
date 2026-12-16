param([Parameter(Mandatory)][string]$Path)

$ErrorActionPreference = 'Stop'
$hasCertificate = -not [string]::IsNullOrEmpty($env:WINDOWS_SIGNING_CERTIFICATE)
$hasPassword = -not [string]::IsNullOrEmpty($env:WINDOWS_SIGNING_PASSWORD)
if (-not $hasCertificate -and -not $hasPassword) {
  Write-Host 'No Authenticode credentials configured. GitHub attestations remain required for release.'
  'authenticode=false' >> $env:GITHUB_OUTPUT
  return
}
if (-not $hasCertificate -or -not $hasPassword) {
  throw 'Set both WINDOWS_SIGNING_CERTIFICATE and WINDOWS_SIGNING_PASSWORD or leave both unset.'
}

$certificate = Join-Path $env:RUNNER_TEMP 'playscope-signing.pfx'
try {
  [IO.File]::WriteAllBytes($certificate, [Convert]::FromBase64String($env:WINDOWS_SIGNING_CERTIFICATE))
  $signTool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Filter signtool.exe -Recurse |
    Where-Object FullName -Match '\\x64\\signtool\.exe$' | Sort-Object FullName -Descending | Select-Object -First 1
  if (-not $signTool) { throw 'signtool.exe was not found on the Windows runner.' }
  & $signTool.FullName sign /fd SHA256 /td SHA256 /tr http://timestamp.digicert.com /f $certificate /p $env:WINDOWS_SIGNING_PASSWORD $Path
  if ($LASTEXITCODE -ne 0) { throw "signtool failed with exit code $LASTEXITCODE." }
  & $signTool.FullName verify /pa /all /tw $Path
  if ($LASTEXITCODE -ne 0) { throw "signtool verification failed with exit code $LASTEXITCODE." }
  & "$PSScriptRoot/verify-installer-signature.ps1" -Path $Path
} finally {
  Remove-Item -LiteralPath $certificate -Force -ErrorAction SilentlyContinue
}
'authenticode=true' >> $env:GITHUB_OUTPUT

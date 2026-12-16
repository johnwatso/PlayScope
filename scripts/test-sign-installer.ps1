# Exercise release policy without a publisher certificate or access to secrets.
$ErrorActionPreference = 'Stop'
$work = New-Item -ItemType Directory -Path ([IO.Path]::Combine([IO.Path]::GetTempPath(), [IO.Path]::GetRandomFileName()))
$original = @{}
foreach ($name in 'RUNNER_TEMP','GITHUB_OUTPUT','WINDOWS_SIGNING_CERTIFICATE','WINDOWS_SIGNING_PASSWORD') {
  $original[$name] = [Environment]::GetEnvironmentVariable($name)
}

function Check-Configuration($cert, $password, $expectedError) {
  $env:WINDOWS_SIGNING_CERTIFICATE = $cert
  $env:WINDOWS_SIGNING_PASSWORD = $password
  [IO.File]::WriteAllText($env:GITHUB_OUTPUT, '')
  $caught = $null
  try { & "$PSScriptRoot/sign-installer.ps1" -Path $installer } catch { $caught = $_ }
  $result = [IO.File]::ReadAllText($env:GITHUB_OUTPUT).Trim()
  if ($expectedError) {
    if (-not $caught -or $caught.Exception.Message -notmatch $expectedError -or $result) {
      throw "Expected a signing error matching '$expectedError', got '$caught' and '$result'"
    }
  } elseif ($caught -or $result -ne 'authenticode=false') {
    throw "Expected attestation-only release, got '$caught' and '$result'"
  }
  if (Test-Path (Join-Path $work 'playscope-signing.pfx')) { throw 'Signing file was left behind' }
  if ([IO.File]::ReadAllText($installer) -ne 'test installer') { throw 'Unexpected installer change' }
}

try {
  $env:RUNNER_TEMP = $work.FullName
  $env:GITHUB_OUTPUT = Join-Path $work 'output'
  $installer = Join-Path $work 'test setup.exe'
  [IO.File]::WriteAllText($installer, 'test installer')
  Check-Configuration $null $null $null
  Check-Configuration '' '' $null
  Check-Configuration 'test' '' 'Set both'
  Check-Configuration '' 'test' 'Set both'
  Check-Configuration 'invalid!' 'test' 'FromBase64String'
  if ($IsWindows) {
    # Let the Windows SDK reject a malformed PFX. Never fall back to unsigned.
    Check-Configuration 'dGVzdA==' 'test' 'signtool failed'
  }
  Write-Host 'Installer signing policy checks passed.'
} finally {
  foreach ($name in $original.Keys) { [Environment]::SetEnvironmentVariable($name, $original[$name]) }
  Remove-Item -LiteralPath $work.FullName -Recurse -Force
}
# GitHub's pwsh wrapper propagates the last native exit code. The final test
# deliberately makes SignTool fail and has already checked that exact error.
exit 0

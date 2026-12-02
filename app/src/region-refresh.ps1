$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding($false)
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
try { [Diagnostics.Process]::GetCurrentProcess().PriorityClass = 'BelowNormal' } catch {}
function Download($url) {
  $request = [Net.WebRequest]::Create($url)
  $request.UserAgent = 'PlayScope-region-data/1.0 (+https://github.com/johnwatso/PlayScope)'
  $request.Timeout = 30000; $request.ReadWriteTimeout = 30000
  $response = $request.GetResponse()
  try { $reader = New-Object IO.StreamReader($response.GetResponseStream()); try { return $reader.ReadToEnd() } finally { $reader.Dispose() } }
  finally { $response.Dispose() }
}
# Bulk provider feeds only. No game-server address, telemetry or credentials are sent.
$cloud = (Download 'https://www.gstatic.com/ipranges/cloud.json') | ConvertFrom-Json
$feed = Download 'https://geofeed.constant.com/'
foreach ($range in $cloud.prefixes) {
  if ($range.scope -and $range.scope -ne 'global') {
    $prefix = if ($range.ipv4Prefix) { $range.ipv4Prefix } else { $range.ipv6Prefix }
    [Console]::WriteLine($prefix + "`t" + $range.scope + "`tGoogle Cloud`t" + $range.scope)
  }
}
foreach ($line in ($feed -split "`n")) {
  if (-not $line.Trim() -or $line.StartsWith('#')) { continue }
  $row = $line | ConvertFrom-Csv -Header 'prefix','country','subdivision','city','postal'
  if ($row.city) { [Console]::WriteLine($row.prefix + "`t" + $row.city.Trim() + ', ' + ([string]$row.country).Trim() + "`tVultr`t" + ([string]$row.subdivision).Trim()) }
}

# The caller supplies a bounded recording window and numeric process ID via environment.
# Never emit messages, dump paths, application names or raw event data.
$ErrorActionPreference = 'Stop'
$from = [DateTimeOffset]::FromUnixTimeSeconds([long]$env:PS_BEGIN).UtcDateTime
$until = [DateTimeOffset]::FromUnixTimeSeconds([long]$env:PS_END).UtcDateTime
$game = [long]$env:PS_GAME
$complete = $true
foreach ($log in 'System','Application') {
    $ids = if ($log -eq 'System') { @(1,13,17,18,19,20,37,41,42,47,1001,1074,4101,6008) } else { @(1000,1001,1002) }
    try {
        $events = @(Get-WinEvent -FilterHashtable @{ LogName=$log; Id=$ids; StartTime=$from; EndTime=$until } -MaxEvents 257)
        if ($events.Count -gt 256) { $complete = $false }
        foreach ($e in $events) {
            $key = "$($e.ProviderName)/$($e.Id)"
            $code = switch -Exact ($key) {
                'Display/4101' { 'display' }
                'Microsoft-Windows-Kernel-Power/41' { 'power' }
                'Microsoft-Windows-WER-SystemErrorReporting/1001' { 'bugcheck' }
                'EventLog/6008' { 'shutdown' }
                'Microsoft-Windows-Kernel-Processor-Power/37' { 'firmware' }
                'Microsoft-Windows-Kernel-Power/42' { 'sleep' }
                'Microsoft-Windows-Kernel-General/13' { 'planned' }
                'User32/1074' { 'restart' }
                default { '' }
            }
            if ($e.ProviderName -eq 'Microsoft-Windows-WHEA-Logger' -and $e.Id -in 1,17,18,19,20,47) {
                $code = "whea$($e.Id)"
            }
            if ($key -in 'Application Error/1000','Application Hang/1002','Windows Error Reporting/1001') {
                $fields = @{}
                foreach ($item in ([xml]$e.ToXml()).Event.EventData.Data) {
                    if ($item.Name -in 'ProcessId','EventName','P1') { $fields[$item.Name] = $item.InnerText }
                }
                if ($key -eq 'Windows Error Reporting/1001') {
                    if ($fields.EventName -eq 'LiveKernelEvent' -and $fields.P1 -in '141','117') { $code = "live$($fields.P1)" }
                } elseif ($game -gt 0 -and $fields.ProcessId -match '^(0x[0-9a-f]+|[0-9]+)$' -and [long]$fields.ProcessId -eq $game) {
                    $code = if ($e.Id -eq 1000) { 'crash' } else { 'hang' }
                }
            }
            if ($code) { "$(([DateTimeOffset]$e.TimeCreated).ToUnixTimeSeconds()),$code,$($e.RecordId)" }
        }
    } catch {
        if ($_.FullyQualifiedErrorId -notlike 'NoMatchingEventsFound*') { $complete = $false }
    }
}
if ($complete) { 'complete' }

# Exercise the production parser without touching a Windows event log.
$ErrorActionPreference = 'Stop'
$env:PS_BEGIN = '1000'
$env:PS_END = '1600'
$env:PS_GAME = '42'
function MockEvent($provider, $id, $fields) {
    $event = [pscustomobject]@{
        ProviderName=$provider; Id=$id; RecordId=123
        TimeCreated=[DateTimeOffset]::FromUnixTimeSeconds(1400).UtcDateTime
        Payload="<Event><EventData>$fields</EventData></Event>"
    }
    $event | Add-Member -MemberType ScriptMethod -Name ToXml -Value { $this.Payload }
    $event
}
function Get-WinEvent($FilterHashtable, $MaxEvents) {
    if ($MaxEvents -ne 257) { throw 'unbounded query' }
    if ($FilterHashtable.LogName -eq 'System') {
        MockEvent 'Display' 4101 ''
        MockEvent 'Unknown' 4101 ''
        MockEvent 'Microsoft-Windows-WHEA-Logger' 17 ''
        MockEvent 'Microsoft-Windows-Kernel-Power' 41 ''
    } else {
        MockEvent 'Application Error' 1000 '<Data Name="ProcessId">0x2a</Data>'
        MockEvent 'Application Hang' 1002 '<Data Name="ProcessId">43</Data>'
        MockEvent 'Windows Error Reporting' 1001 '<Data Name="EventName">LiveKernelEvent</Data><Data Name="P1">141</Data><Data Name="Path">private</Data>'
        MockEvent 'Windows Error Reporting' 1001 '<Data Name="EventName">APPCRASH</Data><Data Name="P1">117</Data>'
    }
}
$observed = @(& (Join-Path $PSScriptRoot '../app/src/stability.ps1'))
$expected = @('1400,display,123','1400,whea17,123','1400,power,123','1400,crash,123','1400,live141,123','complete')
if (($observed -join '|') -ne ($expected -join '|')) { throw "Incorrect event selection: $observed" }
function Get-WinEvent { throw 'permission denied' }
if (@(& (Join-Path $PSScriptRoot '../app/src/stability.ps1')).Count) { throw 'Access errors must leave a coverage gap' }
Write-Output 'Event source, PID, WER, privacy and permission fixtures passed.'

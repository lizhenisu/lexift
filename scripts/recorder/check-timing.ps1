#Requires -Version 7.4
# Offline positive and negative examples only. No application or input access.
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'host-trace.ps1')

$name='timing-both-20261224T010203.001122Z.json'
foreach ($first in 'Host timing failed','') {
    if ((Get-SeriesReportName @($first,$name,'{}')) -cne $name) {throw 'missing report'}
}
foreach ($bad in @(@($name,$name),@('text','{}'),@((('../')+$name),'{}'),(@($name)*13))) {
    $rejected=$false
    try {[void](Get-SeriesReportName $bad)}
    catch {if ($_.Exception.Message -cne 'incomplete comparison') {throw};$rejected=$true}
    if (!$rejected) {throw 'unexpected comparison accepted'}
}

$row=@{encoded_100ns=81L;sealed_100ns=99L}
$valid='71 3 81 99 1 2 3 4 5 6'
Add-OpeningCounters $valid 71 3 $row
if (($row.opening_100ns -join ',') -cne '1,2,3,4,5,6') {throw 'incorrect counter order'}
foreach ($i in 0,1,2,3) {
    $fields=$valid.Split(' ')
    $fields[$i]='9'
    $rejected=$false
    try {Add-OpeningCounters ($fields -join ' ') 71 3 $row}
    catch {if ($_.Exception.Message -cne 'opening trace for another measurement') {throw};$rejected=$true}
    if (!$rejected) {throw 'other measurement accepted'}
}
foreach ($bad in ($valid+' 7'),$valid.Substring(0,$valid.Length-2),($valid+'x'),('0'+$valid)) {
    $rejected=$false
    try {Add-OpeningCounters $bad 71 3 $row}
    catch {if ($_.Exception.Message -cne 'invalid opening counters') {throw};$rejected=$true}
    if (!$rejected) {throw 'invalid counters accepted'}
}
Write-Host 'Checked 6 comparison outputs and 9 counter records'

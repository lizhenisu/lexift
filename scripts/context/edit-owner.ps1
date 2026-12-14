#Requires -Version 7.4
using namespace Lexift.Appearance
# A separate process owns the EDIT and pumps its UIA messages continuously.
# The optional control handle travels only through a private child stdout pipe.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^Local\\LexiftContext-[0-9a-f]{32}$')][string]$StopEvent,
    [Parameter(Mandatory)][ValidateSet(96,120)][int]$MonitorDpi,
    [switch]$IdentifyEdit
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
trap {
    [Console]::Out.WriteLine("failed $($_.InvocationInfo.ScriptLineNumber) $($_.Exception.GetBaseException().GetType().Name)")
    exit 1
}
Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Desktop.cs'), (Join-Path $PSScriptRoot '../selection/Source.cs')
$finished = [Threading.EventWaitHandle]::OpenExisting($StopEvent)
$previous = [Desktop]::UsePhysicalCoordinates()
$owner = $null
try {
    $screen = [Desktop]::Displays() | Where-Object Dpi -eq $MonitorDpi | Select-Object -First 1
    if ($null -eq $screen) { throw 'controlled display unavailable' }
    $launch = [Desktop]::PrepareLaunch()
    try {
        $owner = [Lexift.SelectionTests.Source]::new()
        [Desktop]::Place($PID,$owner.Root,$screen,570,190)
        $owner.Select('plain')
    } finally { [Desktop]::Release($launch) }
    if ($IdentifyEdit) { [Console]::Out.WriteLine("ready $($owner.Edit.ToInt64())") }
    else { [Console]::Out.WriteLine('ready') }
    $limit = [Diagnostics.Stopwatch]::StartNew()
    $timeout = if ($IdentifyEdit) { 160 } else { 45 }
    while (-not $finished.WaitOne(0)) {
        if ($limit.Elapsed.TotalSeconds -gt $timeout) { throw 'fixture controller timed out' }
        $owner.Wait()
    }
} finally {
    if ($null -ne $owner) { $owner.Dispose() }
    [Desktop]::RestoreCoordinates($previous)
    $finished.Dispose()
}

#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.TrayTest

<#
.SYNOPSIS
    Runs both launch orders with the private rc.18 companion on an exclusive Windows desktop.
.DESCRIPTION
    No formal old installation or normal legacy binary is allowed.
    Requires scripts/coexist/build.py and a local native-tests Next Release build.
    Presses Alt+A, Alt+Space, Ctrl+F9 only after proving availability and ownership.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [ValidateSet('old-first','next-first')][string[]]$Orders = @('old-first','next-first')
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'load.ps1')
if ($Orders.Count -lt 1 -or @($Orders | Select-Object -Unique).Count -ne $Orders.Count) { throw 'invalid order selection' }
$executable = [IO.Path]::GetFullPath($Binary,$root)
$stamp = Confirm-PairBuild
$nextHash = Confirm-NextBuild
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence = Join-Path $base "evidence/$run"
Assert-LocalArtifact $evidence
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/m7/legacy/evidence/$run"
Write-Record 'session.json' @{
    legacy_revision=$stamp.commit; legacy_sha256=$stamp.legacy_sha256; next_sha256=$nextHash
    orders=$Orders; old_companion=$true; formal_install=$false; os_build=[Environment]::OSVersion.Version.Build
    clipboard=$false; network_services=$false; signed_in_user_settings=$false
}

$script:app = $null
$script:legacy = $null
$script:legacyKey = $false
$script:legacyHost = [IntPtr]::Zero
$script:trayHost = [IntPtr]::Zero
$script:hotkeyActive = $false
$script:source = $null
$script:stage = 'session'
$script:settingsTitle = 'Lexift Next · Settings'
$script:locale = 'en'
$script:Conflict = $false
$script:reserved = $false
$script:lastTree = @{}
$uiaCache = New-Cache
$clock = [Diagnostics.Stopwatch]::StartNew()
$completed = 0
$cursor = $null
$previous = [Desktop]::UsePhysicalCoordinates()
try {
    $cursor = [Desktop]::Cursor()
    $source = [Lexift.Background.Source]::new()
    foreach ($order in $Orders) {
        Test-Pair
        ++$completed
        Write-Host "Passed $order"
    }
    $result = [ordered]@{
        status='passed'; orders=$Orders; completed=$completed; elapsed_ms=$clock.ElapsedMilliseconds
        native_desktop=$true; isolated_legacy=$true; installed_legacy=$false; visual_review='separate'
    }
    Write-Record 'result.json' $result
    $result | ConvertTo-Json
} catch {
    $errorObject = $_.Exception.GetBaseException()
    $reason = $errorObject.Message
    if ($reason -cnotmatch '^[a-zA-Z0-9+ _-]{1,90}$') { $reason = $errorObject.GetType().Name }
    $scriptName = [IO.Path]::GetFileName($_.InvocationInfo.ScriptName)
    if ($scriptName -notmatch '^[a-z-]+\.ps1$') { $scriptName = 'script' }
    $foreground = [Desktop]::GetForegroundWindow()
    $focus = if ($foreground -eq [IntPtr]::Zero) { 'none' }
        elseif ($null -ne $source -and $foreground -eq $source.Window) { 'fixture' }
        elseif ($null -ne $app -and [Lexift.TrayTest.TrayProbe]::ProcessId($foreground) -eq $app.Id) { 'next' }
        elseif ($null -ne $legacy -and [Lexift.TrayTest.TrayProbe]::ProcessId($foreground) -eq $legacy.Id) { 'legacy' }
        elseif ($foreground -eq [Lexift.TrayTest.TrayProbe]::Shell($true) -or
            $foreground -eq [Lexift.TrayTest.TrayProbe]::Shell($false)) { 'shell' }
        else { 'unowned' }
    Write-Record 'failure.json' @{
        stage=$stage; reason=$reason; script=$scriptName; line=$_.InvocationInfo.ScriptLineNumber
        completed=$completed; elapsed_ms=$clock.ElapsedMilliseconds; focus=$focus
    }
    throw "Coexistence test failed at $stage, $reason"
} finally {
    try {
        try { Close-PairChild $app }
        finally { Close-PairChild $legacy }
    } finally {
        try {
            try { Close-PairOverflow }
            finally { if ($null -ne $source) { $source.Dispose() } }
        }
        finally {
            if ($null -ne $cursor) { [Desktop]::Move($cursor.X,$cursor.Y) }
            [Desktop]::RestoreCoordinates($previous)
        }
    }
}

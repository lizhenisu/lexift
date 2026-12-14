#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background

<#
.SYNOPSIS
    Exercises the real Windows Save As dialog on a native-tests Release binary.
.DESCRIPTION
    Requires an unlocked, exclusive desktop and available Alt+Space hotkey.
    The script never reads the clipboard, shell sidebar or arbitrary window titles.
    Dialog output is confined to target/m6/export/<random test profile>.
    Use -Check before desktop use to run offline checks without opening windows.
.EXAMPLE
    pwsh -NoProfile -File scripts/export/run.ps1 -Check
.EXAMPLE
    pwsh -NoProfile -File scripts/export/run.ps1 -Binary target/m6/lexift-next-native.exe
.EXAMPLE
    pwsh -NoProfile -File scripts/export/run.ps1 -LateImage
.EXAMPLE
    pwsh -NoProfile -File scripts/export/run.ps1 -PendingOverwrite
#>
[CmdletBinding()]
param(
    [string]$Binary='target/m6/lexift-next-native.exe',
    [ValidateSet('en','zh')][string[]]$Languages=@('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [switch]$Quick,
    [switch]$LateImage,
    [switch]$PendingOverwrite,
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ([int][bool]$Quick + [int][bool]$LateImage + [int][bool]$PendingOverwrite -gt 1) {
    throw 'choose a single scenario'
}
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../context/inspect.ps1')
. (Join-Path $PSScriptRoot '../context/fixture.ps1')
. (Join-Path $PSScriptRoot 'dialog.ps1')
. (Join-Path $PSScriptRoot 'matrix.ps1')
Add-Type -Path (Join-Path $PSScriptRoot 'DialogProbe.cs')
$reference = python -I -B (Join-Path $PSScriptRoot 'verify.py') --check
if ($LASTEXITCODE) { throw 'decoder unavailable' }
$reference = $reference | ConvertFrom-Json
if ($Check) {
    if ($reference.compared -ne 54000 -or
        $reference.rgba_sha256 -cne 'eb110ece983a4e86a61858e227376ccefcc01705abf0353f5d9c5627061fa227') {
        throw 'unexpected reference pixels'
    }
    Write-Host 'Passed offline checks for the desktop helpers and independent decoder'
    return
}

$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable = [IO.Path]::GetFullPath($Binary,$root)
if (-not $executable.StartsWith((Join-Path $root 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($executable) -ine '.exe' -or -not [IO.File]::Exists($executable)) {
    throw 'native-tests binary missing from target'
}
$digest = (Get-FileHash -LiteralPath $executable).Hash
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence = Join-Path $root "target/m6/verification/$run"
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/m6/verification/$run"
$stage = 'initialization'
$observed = @{}
$mismatch = ''
$profiles = 0
$app = $null
$source = $null
$cursor = $null
$uiaCache = New-Cache
$contextCache = New-ContextCache
$NativeSelection = 'None'
$previous = [Desktop]::UsePhysicalCoordinates()
try {
    $cursor = [Desktop]::Cursor()
    $displays = @([Desktop]::Displays() | Sort-Object Primary -Descending)
    Write-Record 'session.json' @{
        release_sha256=$digest; languages=$Languages; dpis=$Dpi; quick=[bool]$Quick
        late=[bool]$LateImage; pending=[bool]$PendingOverwrite; pending_external=[bool]$PendingOverwrite
        native_windows=$true; synthetic=$true; system_clipboard=$false; real_ime=$false
    }
    foreach ($requestedDpi in $Dpi) {
        if ($displays.Dpi -notcontains $requestedDpi) { throw 'requested display unavailable' }
    }
    if (-not [Lexift.Background.Source]::Free(1,32)) { throw 'hotkey unavailable' }
    $source = [Lexift.Background.Source]::new()
    foreach ($locale in $Languages) {
        foreach ($requestedDpi in $Dpi) {
            $stage = "start-$locale-$requestedDpi"
            $display = $displays | Where-Object Dpi -eq $requestedDpi | Select-Object -First 1
            Set-TestProfile "exp$locale$requestedDpi"
            $folder = Join-Path $root "target/m6/export/$identity"
            if ((Test-Path -LiteralPath $directory) -or (Test-Path -LiteralPath $folder)) { throw 'profile collision' }
            if ((Get-FileHash -LiteralPath $executable).Hash -ne $digest) { throw 'binary changed' }
            $settings = Start-PreferenceProcess -Language $locale
            $theme = if (($requestedDpi -eq 96) -eq ($locale -eq 'en')) { 'light' } else { 'dark' }
            Set-PreferenceLayout $settings $requestedDpi $theme
            if ($LateImage) { Test-LateImage }
            elseif ($PendingOverwrite) { Test-PendingOverwrite }
            else { Test-SaveMatrix }
            $stage = 'quit'
            Close-PreferenceProcess $settings
            ++$profiles
            Write-Host "Passed $locale $requestedDpi DPI $theme"
        }
    }
} catch {
    # Keep shell names, values, paths, window titles and exceptions out of evidence.
    $sites = @($_.ScriptStackTrace -split '\r?\n' | ForEach-Object {
        if ($_ -match '([a-z0-9_-]+\.ps1): line (\d+)') { "$($Matches[1])@$($Matches[2])" }
    })
    Write-Record 'result.json' @{
        status='failed'; stage=$stage; mismatch=$mismatch; checks=$observed; sites=$sites
        line=$_.InvocationInfo.ScriptLineNumber; error=$_.Exception.GetBaseException().GetType().Name
    }
    throw "Export check failed at $stage ($mismatch)"
} finally {
    try {
        if ($null -ne $app) {
            if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(3000) }
            $app.Dispose()
        }
    } finally {
        try {
            if ($null -ne $source) { $source.Dispose() }
        } finally {
            if ($null -ne $cursor) { [Desktop]::Move($cursor.X,$cursor.Y) }
            [Desktop]::RestoreCoordinates($previous)
        }
    }
}
Write-Record 'result.json' @{status='passed'; profiles=$profiles; released=$true; quick=[bool]$Quick}

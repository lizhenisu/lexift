#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background

<#
.SYNOPSIS
    Runs the M5 and M6 desktop matrices against an isolated native-tests Release build.
.DESCRIPTION
    Requires an unlocked desktop, Alt+Space, Python and the requested displays.
    All input targets are owned test windows. Synthetic context is supplied by
    the native-tests profile, without reading or changing the real clipboard.
    Evidence in target/context contains only metadata and checked app clients.
.EXAMPLE
    pwsh -NoProfile -File scripts/context/run.ps1 -Binary target/m6/lexift-next-native.exe
.EXAMPLE
    pwsh -NoProfile -File scripts/context/run.ps1 -Languages zh -Dpi 120
.EXAMPLE
    pwsh -NoProfile -File scripts/context/run.ps1 -Samples 25
.EXAMPLE
    pwsh -NoProfile -File scripts/context/run.ps1 -NativeSelection Edit
.EXAMPLE
    pwsh -NoProfile -File scripts/context/run.ps1 -NativeSelection Browser
#>
[CmdletBinding()]
param(
    [string]$Binary = 'target/m6/lexift-next-native.exe',
    [ValidateSet('All','Context','Tools')][string]$Suite='All',
    [ValidateSet('en','zh')][string[]]$Languages = @('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi = @(96,120),
    [ValidateRange(0,500)][int]$Samples = 0,
    [ValidateSet('None','Edit','Browser')][string]$NativeSelection = 'None',
    [switch]$ForceAccessibility,
    [switch]$BrowserDiagnostic
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($Samples -and $NativeSelection -ne 'None') { throw 'run the two probes separately' }
if ($Suite -ne 'All' -and ($Samples -or $NativeSelection -ne 'None')) { throw 'suite applies to synthetic tests only' }
if (($ForceAccessibility -or $BrowserDiagnostic) -and $NativeSelection -ne 'Browser') { throw 'browser diagnostic only' }
if ($Samples) {
    . (Join-Path $PSScriptRoot '../resident/load.ps1')
    Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Pixels.cs')
    . (Join-Path $PSScriptRoot 'timing.ps1')
} else { . (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1') }
. (Join-Path $PSScriptRoot 'inspect.ps1')
. (Join-Path $PSScriptRoot 'fixture.ps1')
. (Join-Path $PSScriptRoot 'matrix.ps1')
. (Join-Path $PSScriptRoot 'tools.ps1')
if ($NativeSelection -ne 'None') { . (Join-Path $PSScriptRoot 'selection.ps1') }
elseif (-not $Samples) { . (Join-Path $PSScriptRoot 'preview.ps1') }
if ($BrowserDiagnostic) { . (Join-Path $PSScriptRoot 'browser-focus.ps1') }

$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable = [IO.Path]::GetFullPath($Binary,$root)
if (-not [IO.File]::Exists($executable) -or [IO.Path]::GetExtension($executable) -ine '.exe' -or
    -not $executable.StartsWith((Join-Path $root 'target/'), [StringComparison]::OrdinalIgnoreCase)) {
    throw 'build the native-tests Release binary under this worktree target directory'
}
if (-not (Get-Command python -CommandType Application -ErrorAction SilentlyContinue)) { throw 'Python is required' }
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence = Join-Path $root "target/context/$run"
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/context/$run"
$stage = 'initialization'
$observed = @{}
$mismatch = ''
$lastTree = @{}
$profiles = 0
$app = $null
$source = $null
$cursor = $null
$uiaCache = New-Cache
$contextCache = New-ContextCache
$previous = [Desktop]::UsePhysicalCoordinates()
try {
    $cursor = [Desktop]::Cursor()
    $displays = @([Desktop]::Displays() | Sort-Object Primary -Descending)
    $digest = (Get-FileHash -LiteralPath $executable).Hash
    Write-Record 'session.json' @{
        release_sha256=$digest; languages=$Languages; dpis=$Dpi; native_windows=$true
        synthetic=($NativeSelection -eq 'None'); selection=$NativeSelection; samples=$Samples; suite=$Suite
        system_clipboard=$false; real_ime=$false
    }
    foreach ($requestedDpi in $Dpi) {
        if ($displays.Dpi -notcontains $requestedDpi) { throw 'requested display unavailable' }
    }
    if (-not [Lexift.Background.Source]::Free(1,32)) { throw 'Alt+Space already registered' }
    $source = [Lexift.Background.Source]::new()
    foreach ($locale in $Languages) {
        foreach ($requestedDpi in $Dpi) {
            $stage = "start-$locale-$requestedDpi"
            $display = $displays | Where-Object Dpi -eq $requestedDpi | Select-Object -First 1
            Set-TestProfile "c$locale$requestedDpi"
            ++$profiles
            if (Test-Path -LiteralPath $directory) { throw 'profile collision' }
            if ((Get-FileHash -LiteralPath $executable).Hash -ne $digest) { throw 'binary changed during run' }
            if ($Samples) {
                Test-ContextTiming
                Write-Host "Passed $locale $requestedDpi DPI $Samples timed trials"
                continue
            }
            $settings = Start-PreferenceProcess -Language $locale
            $theme = if (($requestedDpi -eq 96) -eq ($locale -eq 'en')) { 'light' } else { 'dark' }
            Set-PreferenceLayout $settings $requestedDpi $theme
            if ($NativeSelection -ne 'None') { Test-ContextSelection }
            elseif ($Suite -ne 'Tools') {
                $split = -not $display.Work.Contains([Desktop]::Client($PID,$source.Window))
                Write-Record 'checks.jsonl' @{test='monitors'; locale=$locale; dpi=$requestedDpi; source_on_other_display=$split}
                Test-ContextMatrix
            }
            if ($NativeSelection -eq 'None' -and $Suite -ne 'Context') {
                if ($Suite -eq 'All') {
                    $stage = "tools-$locale-$requestedDpi"
                    Set-TestProfile "t$locale$requestedDpi"
                    ++$profiles
                    if (Test-Path -LiteralPath $directory) { throw 'tools profile collision' }
                    $settings = Start-PreferenceProcess -Language $locale
                    Set-PreferenceLayout $settings $requestedDpi $theme
                }
                Test-ToolMatrix
            }
            Write-Host "Passed $locale $requestedDpi DPI $theme"
        }
    }
} catch {
    # Neither raw exception text nor UIA names, search terms or paths are
    # suitable evidence. Store the failed predicate, known IDs and call sites.
    $sites = @($_.ScriptStackTrace -split "`n" | ForEach-Object {
        if ($_ -match '([a-z0-9_-]+\.ps1): line (\d+)') { "$($Matches[1])@$($Matches[2])" }
    })
    Write-Record 'result.json' @{
        status='failed'; stage=$stage; mismatch=$mismatch; controls=$observed; sites=$sites
        line=$_.InvocationInfo.ScriptLineNumber; error=$_.Exception.GetBaseException().GetType().Name
    }
    throw "Context check failed at $stage ($mismatch)"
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
Write-Record 'result.json' @{status='passed'; profiles=$profiles; released=$true}

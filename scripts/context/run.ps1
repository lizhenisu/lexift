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

    Code and Terminal use a new, dedicated VS Code profile and a synthetic file.
    Both require a verified publisher, no running Code instance, and the two
    executable digests. The terminal uses a fixed text source without input.
    See editor.md for the selection check, privacy boundaries and usage.

    The optional BrowserCase matrix exercises P-12 and passive P-15.
    Run each case in a fresh PowerShell process on an exclusive desktop.
    Each language/DPI combination launches a private Chrome or Edge app,
    local file, new user-data directory and isolated native-tests profile.
    The two monitors must be 96 and 120 DPI. Do not use an existing browser
    session, a personal profile, accessibility overrides or prior UIA probes.

    Article, Code, Input and Textarea require exact selections, including
    whitespace. Empty verifies the opt-in entry without activating it.
    Password requires no selection or acquisition entry. Focus checks two
    controls in order, then switches to another test process. Frames
    requires two selected sibling documents to stay private. Pdf requires
    the built-in viewer and an exact full line. Chrome uses Ctrl+A. Edge
    uses a guarded triple-click on the synthetic paragraph. A missing
    viewer, incomplete result or ambiguous document is never a pass.

    HTML guards reject copy/cut/paste events or the associated keydowns.
    Pdf has no script or DOM counter. No case observes system clipboard
    contents, versions or formats, triggers active acquisition, measures
    physical selection rectangles or certifies a provider's clipboard path.
    Keep the first failed result and its stage. Timings include the panel
    and observation cost, not just the native text provider.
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
.EXAMPLE
    pwsh -NoProfile -File scripts/context/run.ps1 -NativeSelection Browser -BrowserCase Code -Binary $exe -Sha256 $hash
.EXAMPLE
    pwsh -NoProfile -File scripts/context/run.ps1 -NativeSelection Browser -BrowserCase Article -BrowserProduct Edge -Binary $exe -Sha256 $hash
.EXAMPLE
    foreach ($case in 'Article','Code','Input','Textarea','Empty','Password','Focus','Frames','Pdf') {
        pwsh -NoProfile -File scripts/context/run.ps1 -NativeSelection Browser -BrowserCase $case -Binary $exe -Sha256 $hash
        if ($LASTEXITCODE) { Write-Warning "Review evidence for $case" }
    }
#>
[CmdletBinding()]
param(
    [string]$Binary = 'target/m6/lexift-next-native.exe',
    [ValidateSet('All','Context','Tools')][string]$Suite='All',
    [ValidateSet('en','zh')][string[]]$Languages = @('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi = @(96,120),
    [ValidateRange(0,500)][int]$Samples = 0,
    [ValidateSet('None','Edit','Browser','Code','Terminal')][string]$NativeSelection = 'None',
    [ValidatePattern('^[0-9A-F]{64}$')][string]$CodeSha256,
    [switch]$InspectEditor,
    [switch]$EditorScreenReader,
    [ValidateSet('Plain','Article','Code','Input','Textarea','Empty','Password','Focus','Frames','Pdf')][string]$BrowserCase='Plain',
    [ValidateSet('Chrome','Edge')][string]$BrowserProduct='Chrome',
    [ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$Sha256,
    [switch]$ForceAccessibility,
    [switch]$BrowserDiagnostic
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($Samples -and $NativeSelection -ne 'None') { throw 'run the two probes separately' }
if ($Suite -ne 'All' -and ($Samples -or $NativeSelection -ne 'None')) { throw 'suite applies to synthetic tests only' }
if (($ForceAccessibility -or $BrowserDiagnostic) -and $NativeSelection -ne 'Browser') { throw 'browser diagnostic only' }
$editorCase=$NativeSelection -in 'Code','Terminal'
if ($editorCase -ne [bool]$CodeSha256 -or ($editorCase -and (!$Sha256 -or $BrowserCase -ne 'Plain')) -or
    (($InspectEditor -or $EditorScreenReader) -and !$editorCase)) {
    throw 'isolated Code and Terminal tests require both application digests'
}
$expandedBrowser=$BrowserCase -ne 'Plain'
if ($BrowserProduct -eq 'Edge' -and !$expandedBrowser) {throw 'Edge requires a controlled browser case'}
if ($expandedBrowser -and ($NativeSelection -ne 'Browser' -or $ForceAccessibility -or $BrowserDiagnostic -or !$Sha256)) {
    throw 'additional cases require -NativeSelection Browser, -Sha256 and default accessibility without diagnostics'
}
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
if ($editorCase) { . (Join-Path $PSScriptRoot 'editor.ps1') }
if ($BrowserDiagnostic -or $expandedBrowser) { . (Join-Path $PSScriptRoot 'browser-focus.ps1') }
if ($expandedBrowser) {
    . (Join-Path $PSScriptRoot 'browser-cases.ps1')
    . (Join-Path $PSScriptRoot 'browser-runtime.ps1')
}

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
    if ($Sha256 -and $digest -ine $Sha256) { throw 'unexpected application build' }
    Write-Record 'session.json' @{
        release_sha256=$digest; languages=$Languages; dpis=$Dpi; native_windows=$true
        synthetic=($NativeSelection -eq 'None'); selection=$NativeSelection; samples=$Samples; suite=$Suite
        system_clipboard=$false; real_ime=$false
        browser_case=$BrowserCase; forced_accessibility=[bool]$ForceAccessibility
        editor_diagnostic=[bool]$InspectEditor; editor_screen_reader=[bool]$EditorScreenReader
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
            if ($editorCase) { Test-EditorSelection }
            elseif ($NativeSelection -ne 'None') { Test-ContextSelection }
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

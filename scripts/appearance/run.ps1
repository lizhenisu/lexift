#Requires -Version 7.4
using namespace Lexift.Appearance

[CmdletBinding()]
param(
    [ValidateSet('zh','en')][string[]]$Languages = @('zh','en'),
    [ValidateSet('normal','narrow')][string[]]$Sizes = @('normal','narrow'),
    [string]$Binary = 'target/release/lexift-next.exe',
    [switch]$Quick,
    [switch]$SettingsOnly
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or [IntPtr]::Size -ne 8) { throw '64-bit Windows required' }
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Drawing.Common
Add-Type -Path (Join-Path $PSScriptRoot 'Desktop.cs'), (Join-Path $PSScriptRoot 'Pixels.cs')
. (Join-Path $PSScriptRoot 'automation.ps1')
. (Join-Path $PSScriptRoot 'matrix.ps1')
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable = (Resolve-Path -LiteralPath (Join-Path $root $Binary)).Path
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence = Join-Path $root "target/appearance/$run"
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/appearance/$run"
$script:app = $null
$script:stage = 'setup'
$script:lastTree = @{}
$script:settingsCount = 0
$script:panelCount = 0
$script:linkedCount = 0
$previous = [Desktop]::UsePhysicalCoordinates()
$cursor = [Desktop]::Cursor()
try {
    $uiaCache = New-Cache
    $displays = @([Desktop]::Displays() | Sort-Object Primary -Descending)
    $appearance = Get-SystemChoice
    Write-Record 'session.json' ([ordered]@{
        release_sha256 = (Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash
        os = [Environment]::OSVersion.Version.Build
        system_appearance = $appearance
        displays = $displays
        languages = $Languages
        sizes = $Sizes
        quick = $Quick.IsPresent
        settings_only = $SettingsOnly.IsPresent
    })
    if ($displays.Count -ne 2 -or $displays.Dpi -notcontains 96 -or $displays.Dpi -notcontains 120) {
        throw 'requires two displays at 96 and 120 DPI'
    }
    $swatches = $accents
    if ($Quick) {
        $Languages = @($Languages[0])
        $Sizes = @($Sizes[0])
        $swatches = @('lavender','lake')
    }
    foreach ($language in $Languages) {
        if (-not $SettingsOnly) { Test-PanelLaunch $language }
        $settings = Start-Lexift $language -Settings
        $initial = Wait-Controls $settings $choices
        Save-Client $settings "$language-initial" | Out-Null
        if (-not $initial['accent-lavender'].selected) { throw 'unexpected initial accent' }
        foreach ($index in 0,1) {
            foreach ($size in $Sizes) {
                Test-Layout $settings $displays[$index] $displays[1 - $index] $size $swatches
                Write-Host "Checked $language $($displays[$index].Dpi) DPI $size"
            }
            if ($Quick) { break }
        }
        Stop-Lexift
    }
    if ($appearance -ne (Get-SystemChoice)) { throw 'system theme changed during measurement' }
    $result = [ordered]@{
        status = if ($Quick -or $SettingsOnly -or $Languages.Count -lt 2 -or $Sizes.Count -lt 2) {
            'diagnostic'
        } else { 'measured' }
        settings_screens = $settingsCount
        panel_screens = $panelCount
        linked_updates = $linkedCount
        real_system_change = 'uncovered'
        visual_review = 'separate'
    }
    Write-Record 'result.json' $result
    $result | ConvertTo-Json -Depth 6
} catch {
    $failure = $_.Exception.GetBaseException()
    $reason = $failure.Message
    if ($reason -notmatch '^[a-zA-Z0-9 _-]{1,110}$') { $reason = $failure.GetType().Name }
    $record = [ordered]@{
        stage = $stage
        line = $_.InvocationInfo.ScriptLineNumber
        reason = $reason
        controls = $lastTree
        completed = $linkedCount
    }
    Write-Record 'failure.json' $record
    if ($null -ne $app -and -not $app.HasExited) {
        foreach ($title in 'Lexift Next', $settingsTitle) {
            try {
                $window = [Desktop]::Find($app.Id, $title)
                if ($window -ne [IntPtr]::Zero) {
                    Save-Client $window "failure-$($title.Length)" | Out-Null
                }
            } catch { Write-Warning 'Capture skipped for unavailable or covered client' }
        }
    }
    throw "Appearance check failed at $stage, $reason"
} finally {
    try { Stop-Lexift } finally {
        [Desktop]::Move($cursor.X, $cursor.Y)
        [Desktop]::RestoreCoordinates($previous)
    }
}

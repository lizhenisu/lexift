#Requires -Version 7.4
using namespace Lexift.Appearance
[CmdletBinding()]
param([string]$Binary = 'target/release/lexift-next.exe')

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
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
$previous = [Desktop]::UsePhysicalCoordinates()
$cursor = [Desktop]::Cursor()

function Test-Language {
    param([IntPtr]$Window, [Desktop+Display]$Display, [string]$Language)
    $prefix = "$Language-$($Display.Dpi)"
    $script:stage = "language $prefix"
    $code = if ($Language -eq 'zh') { 'zh-CN' } else { 'en' }
    $title = if ($Language -eq 'zh') { 'Lexift Next · 设置' } else { 'Lexift Next · Settings' }
    $general = if ($Language -eq 'zh') { '通用' } else { 'General' }
    $appearance = if ($Language -eq 'zh') { '外观' } else { 'Appearance' }
    $search = if ($Language -eq 'zh') { '搜索命令' } else { 'Search commands' }
    Invoke-Control $Window 'nav-general'
    Wait-Controls $Window @('zh-CN', 'en', 'open-panel') | Out-Null
    Invoke-Control $Window $code
    $script:settingsTitle = $title
    if ((Wait-Window $title) -ne $Window) { throw 'unexpected settings replacement' }
    $tree = Wait-Controls $Window @('nav-general','nav-appearance','open-panel','zh-CN','en') @($code)
    if ($tree['nav-general'].name -cne $general -or $tree['nav-appearance'].name -cne $appearance -or
        $tree['zh-CN'].selected -eq $tree['en'].selected) { throw 'language did not reach navigation' }
    Save-Client $Window "$prefix-general" | Out-Null
    $script:stage = "open-panel $prefix"
    $button = $tree['open-panel']
    Invoke-Control $Window 'open-panel'
    $panel = Wait-Window 'Lexift Next'
    $commands = Wait-Controls $panel @('panel-search','app.settings','app.toggle-theme')
    if ($commands['panel-search'].name -cne $search -or -not $commands['panel-search'].focused) {
        throw 'language or focus did not reach panel'
    }
    if ([Desktop]::GetDpiForWindow($panel) -ne $Display.Dpi) { throw 'panel on wrong screen' }
    Save-Client $panel "$prefix-panel" | Out-Null
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    if ((Wait-Window $title) -ne $Window) { throw 'lost settings focus' }
    $script:stage = "restore $prefix"
    Invoke-Control $Window 'nav-appearance'
    Wait-Controls $Window $choices @('theme-light', 'accent-teal') | Out-Null
    [Desktop]::MinimizeAndRestore($app.Id, $Window)
    $after = Wait-Controls $Window $choices @('theme-light','accent-teal')
    Test-Controls $Window $after 'light' 'teal'
    Save-Client $Window "$prefix-restored" | Out-Null
    Write-Record 'navigation.jsonl' ([ordered]@{
        language = $Language
        dpi = $Display.Dpi
        button = $button
        settings_reused = $true
        panel_focused = $true
        restored = $true
        retained_appearance = $true
    })
}

try {
    $uiaCache = New-Cache
    $displays = @([Desktop]::Displays() | Sort-Object Primary -Descending)
    if ($displays.Count -ne 2 -or $displays.Dpi -notcontains 96 -or $displays.Dpi -notcontains 120) {
        throw 'two DPI levels required'
    }
    Write-Record 'session.json' ([ordered]@{ release_sha256 = (Get-FileHash $executable).Hash })
    $settings = Start-Lexift 'zh' -Settings
    Wait-Controls $settings $choices | Out-Null
    Invoke-Control $settings 'theme-light'
    Invoke-Control $settings 'accent-teal'
    foreach ($display in $displays) {
        [Desktop]::Place($app.Id, $settings, $display, 688, 500)
        [Threading.Thread]::Sleep(200)
        foreach ($locale in 'en','zh') { Test-Language $settings $display $locale }
    }
    Stop-Lexift
    Write-Record 'result.json' ([ordered]@{ status = 'measured'; transitions = 4 })
    Write-Output 'Both languages, panel entry and minimize/restore verified on both displays.'
} catch {
    Write-Record 'failure.json' ([ordered]@{
        stage = $stage
        line = $_.InvocationInfo.ScriptLineNumber
        exception = $_.Exception.GetBaseException().GetType().Name
        controls = $lastTree
    })
    throw
} finally {
    try { Stop-Lexift } finally {
        [Desktop]::Move($cursor.X, $cursor.Y)
        [Desktop]::RestoreCoordinates($previous)
    }
}

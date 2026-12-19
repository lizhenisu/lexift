#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.TrayTest
using namespace System.Windows.Automation

# Compile and exercise pure predicates. No desktop query, app launch or registration.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
foreach ($file in Get-ChildItem -LiteralPath $PSScriptRoot -Filter '*.ps1' -File) {
    $errors = $null
    [void][Management.Automation.Language.Parser]::ParseFile($file.FullName, [ref]$null, [ref]$errors)
    if ($errors.Count) { throw "Syntax error in $($file.Name) at $($errors[0].Extent.StartLineNumber)" }
}
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase, System.Drawing.Common
Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Desktop.cs'),
    (Join-Path $PSScriptRoot '../background/Entry.cs'),
    (Join-Path $PSScriptRoot '../appearance/Pixels.cs'), (Join-Path $PSScriptRoot 'TrayProbe.cs')
. (Join-Path $PSScriptRoot '../appearance/automation.ps1')
. (Join-Path $PSScriptRoot 'notification.ps1')
. (Join-Path $PSScriptRoot 'menu.ps1')
. (Join-Path $PSScriptRoot 'conflict.ps1')
. (Join-Path $PSScriptRoot 'guide.ps1')
. (Join-Path $PSScriptRoot 'scenario.ps1')
. (Join-Path $PSScriptRoot 'keys.ps1')
if($rows.Count -ne 14 -or @($rows.Keys)[-1] -cne 'tray-app.quit'){throw 'tray groups unexpected'}
foreach ($values in $rows.Values) {
    if ($values.Count -notin 2,3 -or !$values[0] -or !$values[1]){throw 'invalid bilingual tray entry'}
}

$cache = New-Cache
if ($null -eq $cache) { throw 'UIA cache missing' }
$names = [OrCondition]::new(
    [PropertyCondition]::new([AutomationElement]::NameProperty, '显示隐藏的图标'),
    [PropertyCondition]::new([AutomationElement]::NameProperty, 'Show hidden icons'))
if ($names.GetConditions().Count -ne 2) { throw 'UIA overflow condition' }
$rect = [Desktop+Rect]::new()
$rect.Left = -116
$rect.Top = 12
$rect.Right = -78
$rect.Bottom = 50
if (-not [TrayProbe]::SameBounds($rect, -118, 14, -80, 48) -or
    [TrayProbe]::SameBounds($rect, -115, 12, -75, 50) -or
    [TrayProbe]::SameBounds([Desktop+Rect]::new(), 0, 0, 0, 0)) { throw 'unsafe icon bounds' }
$point = [Windows.Point]::new(-97, 31)
if (-not [Windows.Rect]::new(-116,12,38,38).Contains($point)) { throw 'UIA item center' }
$keys = @(Get-TestKeys)
if ($keys.Count -ne 6 -or $keys[1].Key -ne 0x87 -or $keys[-1].Name -cne 'Ctrl+Alt+Shift+F20') {
    throw 'conflict fixture bindings'
}
foreach ($locale in 'en','zh') {
    foreach ($key in $keys) {
        $shortcut = $key.Name
        $caption = $captions[$locale][1]
        $tip = 'Lexift Next' + [char]10 + $caption
        if (-not (Test-IconName $tip $locale) -or -not (Test-IconName "$tip  $shortcut" $locale) -or
            -not (Test-IconName "$tip $tip  $shortcut" $locale) -or
            (Test-IconName "Other $tip" $locale) -or (Test-IconName "$tip Alt+Q" $locale) -or
            (Test-IconName 'Lexift' $locale) -or (Test-IconName 'Lexift Next' $locale)) {
            throw 'notification predicate'
        }
        foreach ($id in 1..4) {
            if (-not (Test-MenuCaption $captions[$locale][$id] $id)) { throw 'caption mismatch' }
        }
        if (-not (Test-MenuCaption ($caption + [char]9 + $shortcut) 1) -or
            (Test-MenuCaption "$caption Extra" 1) -or (Test-MenuCaption $caption 4)) { throw 'unexpected caption' }
        if (-not (Test-GuideShortcut @() '') -or -not (Test-GuideShortcut @($shortcut) $shortcut) -or
            (Test-GuideShortcut @($shortcut) '') -or (Test-GuideShortcut @() $shortcut) -or
            (Test-GuideShortcut @($shortcut,$shortcut) $shortcut) -or
            (Test-GuideShortcut @('Ctrl+Alt+F16') $shortcut)) { throw 'effective guide key' }
        $text = New-ConflictConfig $locale $shortcut
        if ($text -cnotmatch '(?m)^first_tip_shown = false\r?$' -or
            -not $text.Contains('hotkey = "' + $shortcut + '"')) { throw 'conflict config' }
    }
}
Write-Output 'Tray script syntax, native probe compilation, guide key, UIA predicates, coordinates and fixtures passed.'

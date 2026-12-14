#Requires -Version 7.4
#Requires -PSEdition Core
<#
.SYNOPSIS
Runs one opt-in Windows Release suite from the repository root.
.DESCRIPTION
Credential touches only one temporary GUID target. Shell requires exclusive
access to an unlocked desktop and the Windows 11 overflow chevron in zh-CN
or en-US. It uses real mouse clicks and test hotkeys. Run it separately.
.EXAMPLE
pwsh -NoProfile -File scripts/platform/native.ps1 -Suite Credential
.EXAMPLE
pwsh -NoProfile -File scripts/platform/native.ps1 -Suite Shell
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('Credential', 'Shell')]
    [string]$Suite
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if (!$IsWindows) { throw 'The platform tests require Windows.' }

function Get-LexiftTrayChevron {
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
    Add-Type -Path "$PSScriptRoot/../native/ShellProbe.cs"
    $previous = [ShellProbe]::SetThreadDpiAwarenessContext([IntPtr](-4))
    if ($previous -eq [IntPtr]::Zero) { throw 'Per-monitor DPI context unavailable.' }
    try {
        $bridge = [ShellProbe]::TaskbarBridge()
        if ($bridge -eq [IntPtr]::Zero) { throw 'The taskbar UI Automation bridge was not found.' }
        $root = [Windows.Automation.AutomationElement]::FromHandle($bridge)
        $condition = [Windows.Automation.PropertyCondition]::new(
            [Windows.Automation.AutomationElement]::AutomationIdProperty, 'SystemTrayIcon')
        $items = $root.FindAll([Windows.Automation.TreeScope]::Descendants, $condition)
        $buttons = @($items | Where-Object {
            $_.Current.ClassName -eq 'SystemTray.NormalButton' -and
            $_.Current.Name -match '显示隐藏的图标|Show hidden icons'
        })
        if ($buttons.Count -ne 1) { throw 'Cannot uniquely identify the notification overflow button.' }
        $box = $buttons[0].Current.BoundingRectangle
        if ($box.IsEmpty -or $box.Width -le 0 -or $box.Height -le 0) {
            throw 'The tray chevron is unavailable.'
        }
        return "$([int]($box.Left + $box.Width / 2)),$([int]($box.Top + $box.Height / 2))"
    } finally {
        [void][ShellProbe]::SetThreadDpiAwarenessContext($previous)
    }
}

$workspace = (Resolve-Path -LiteralPath "$PSScriptRoot/../..").Path
$manifest = (Resolve-Path -LiteralPath "$PSScriptRoot/../../crates/platform/Cargo.toml").Path
$directory = 'target/platform-check'
$log = "$directory/m3-$Suite-$(Get-Date -Format yyyyMMdd-HHmmssfff).log"
$oldIcon = $env:LEXIFT_TEST_TRAY_ICO
$oldChevron = $env:LEXIFT_TEST_TRAY_CHEVRON
Push-Location -LiteralPath $workspace
try {
    $null = New-Item -ItemType Directory -Force -Path $directory
    $flags = @('test', '--locked', '--release', '--manifest-path', $manifest, '--target-dir',
        $directory, '--features', 'native-tests', '--lib')
    if ($Suite -eq 'Shell') {
        $icon = Get-ChildItem -Path 'target/debug/build/lexift-next', 'target/release/build/lexift-next' -Recurse -File `
            -Filter lexift-next.ico -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1
        if (!$icon) { throw 'Build lexift-next first to generate the product icon.' }
        $env:LEXIFT_TEST_TRAY_ICO = $icon.FullName
        $env:LEXIFT_TEST_TRAY_CHEVRON = Get-LexiftTrayChevron
        $filter = 'native::shell::tests::'
        $count = 3
    } else {
        $filter = 'native::credentials::tests::temporary_credential_isolated_round_trip'
        $count = 1
    }
    $flags += @($filter, '--', '--ignored', '--nocapture', '--test-threads=1')
    cargo @flags 2>&1 | ForEach-Object {
        $_.ToString().Replace($workspace, '<workspace>').Replace($env:USERPROFILE, '%USERPROFILE%')
    } | Tee-Object -FilePath $log
    if ($LASTEXITCODE -ne 0 -or !(Select-String -Path $log -SimpleMatch -Quiet `
        -Pattern "test result: ok. $count passed; 0 failed; 0 ignored;")) {
        throw "Expected $count passing Release tests. See $log."
    }
    Write-Output "Evidence saved to $log"
} finally {
    if ($Suite -eq 'Shell') {
        $env:LEXIFT_TEST_TRAY_ICO = $oldIcon
        $env:LEXIFT_TEST_TRAY_CHEVRON = $oldChevron
    }
    Pop-Location
}

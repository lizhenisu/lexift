# Load types and functions only. No target creation or foreground activity here.
if (-not $IsWindows -or [IntPtr]::Size -ne 8) { throw '64-bit Windows required' }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase, System.Drawing.Common
Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Desktop.cs'),
    (Join-Path $PSScriptRoot '../appearance/Pixels.cs'),
    (Join-Path $PSScriptRoot '../background/Entry.cs'),
    (Join-Path $PSScriptRoot '../tray/TrayProbe.cs'),
    (Join-Path $PSScriptRoot 'LegacyTray.cs')
. (Join-Path $PSScriptRoot '../appearance/automation.ps1')
. (Join-Path $PSScriptRoot '../background/fixture.ps1')
. (Join-Path $PSScriptRoot '../tray/notification.ps1')
. (Join-Path $PSScriptRoot '../tray/menu.ps1')
foreach ($scriptFile in 'proof','launch','legacy','next','pair') {
    . (Join-Path $PSScriptRoot "$scriptFile.ps1")
}
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$base = Join-Path $root 'target/m7/legacy'
$companion = Join-Path $base 'build/release/lexift-coexist-rc18.exe'

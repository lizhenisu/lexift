# Definitions only. This file never starts the app or any installer.
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase,System.Drawing.Common
Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Desktop.cs'),
    (Join-Path $PSScriptRoot '../appearance/Pixels.cs'),
    (Join-Path $PSScriptRoot '../tray/TrayProbe.cs'),
    (Join-Path $PSScriptRoot 'Native.cs')
. (Join-Path $PSScriptRoot '../appearance/automation.ps1')
. (Join-Path $PSScriptRoot 'guards.ps1')
. (Join-Path $PSScriptRoot 'packages.ps1')
. (Join-Path $PSScriptRoot 'fixtures.ps1')
. (Join-Path $PSScriptRoot 'app.ps1')

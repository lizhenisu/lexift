# Shared native primitives are compiled together so no DLL or generated code
# needs to be installed. Loading these helpers does not touch the desktop.
param([switch]$SkipUia)
if (-not $SkipUia) { Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Drawing.Common }
Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Desktop.cs'),
    (Join-Path $PSScriptRoot '../background/Entry.cs'),
    (Join-Path $PSScriptRoot '../lifecycle/Counters.cs'),
    (Join-Path $PSScriptRoot 'Gesture.cs')
. (Join-Path $PSScriptRoot '../appearance/automation.ps1')
. (Join-Path $PSScriptRoot '../background/fixture.ps1')
. (Join-Path $PSScriptRoot '../lifecycle/metrics.ps1')
. (Join-Path $PSScriptRoot '../lifecycle/probe.ps1')
. (Join-Path $PSScriptRoot 'snapshot.ps1')
. (Join-Path $PSScriptRoot 'exercise.ps1')
. (Join-Path $PSScriptRoot 'measure.ps1')

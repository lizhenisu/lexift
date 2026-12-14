#Requires -Version 7.4
<#
.SYNOPSIS
    Compare per-process allocations after retiring the shared GPU session.
.DESCRIPTION
    Requires the same exclusive interactive desktop as run.ps1. A warm-up
    and every measured batch finish on the secondary monitor, followed by
    a two-second suspended sample. The final idle interval stays suspended.
#>
[CmdletBinding()]
param(
    [ValidateRange(1, 20)][int]$Batches = 6,
    [ValidateRange(2, 100)][int]$RoundsPerBatch = 50,
    [ValidateRange(1, 600)][int]$IdleSeconds = 15
)

$ErrorActionPreference = 'Stop'
$total = 1 + $Batches * $RoundsPerBatch
if ($total -gt 1000 -or $RoundsPerBatch % 2 -ne 0) { throw 'Use even batches and fewer than 1000 measured rounds' }
& (Join-Path $PSScriptRoot 'run.ps1') -Rounds $total -BatchSize $RoundsPerBatch -LaunchTrials 1 -IdleSeconds $IdleSeconds

#Requires -Version 7.4
# Compare GPU resume with and without idle page eviction. Only the child
# launched here is affected. Private bytes remain a separate measurement.
[CmdletBinding()]
param([ValidateRange(4,100)][int]$Pairs=15)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'probe.ps1')
. (Join-Path $PSScriptRoot 'metrics.ps1')
Add-Type -Path (Join-Path $PSScriptRoot 'Counters.cs')
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable = Join-Path $root 'target/release/lexift-next-probe.exe'
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$output = Join-Path $root "target/lifecycle/$run"
New-Item -ItemType Directory -Path $output | Out-Null
Write-Host "Evidence target/lifecycle/$run"
$sessionClock = [Diagnostics.Stopwatch]::StartNew()
$script:child = $null
$script:drain = $null
$script:iteration = 0
$script:step = 'configure'
$query = $null

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LexiftReclaimExperiment {
    [DllImport("psapi.dll", SetLastError=true)]
    public static extern bool EmptyWorkingSet(IntPtr process);
}
'@
$results = @{ resident=[Collections.Generic.List[object]]::new(); evict=[Collections.Generic.List[object]]::new() }
try {
    $query = [Lexift.Lifecycle.GpuCounters]::new()
    Write-Evidence 'session.json' @{pairs=$Pairs; probe_sha256=(Get-FileHash $executable).Hash}
    Start-Probe | Out-Null
    for ($i=0; $i -lt $Pairs*2; $i++) {
        # Swap order between pairs to balance changes in thermal load.
        $case = @('resident','evict','evict','resident')[$i%4]
        if ((Get-LiveStats).windows -ne 0) { throw 'unexpected live window' }
        if ((Invoke-Probe 'suspend').rendering) { throw 'failed to suspend graphics' }
        [Threading.Thread]::Sleep(300)
        $before=Get-ProcessSnapshot $i "$case-before" (Wait-Retirement 0)
        if ($before.gpu_dedicated_bytes -gt 0 -or $before.gpu_shared_bytes -gt 0) { throw 'device still allocated' }
        if ($case -eq 'evict' -and -not [LexiftReclaimExperiment]::EmptyWorkingSet($child.Handle)) {
            throw 'test-only child did not release its idle pages'
        }
        [Threading.Thread]::Sleep(120)
        $after=Get-ProcessSnapshot $i "$case-after" (Wait-Retirement 0)
        $clock=[Diagnostics.Stopwatch]::StartNew()
        $active=Invoke-Probe 'resume'
        $delay=$clock.Elapsed.TotalMilliseconds
        if (-not $active.rendering) { throw 'failed to resume graphics' }
        $record=[ordered]@{ pair=[Math]::Floor($i/2); case=$case; recovery_ms=$delay
            private_mib=$after.private_bytes/1MB; working_set_mib=$after.working_set_bytes/1MB
            private_delta_mib=($before.private_bytes-$after.private_bytes)/1MB
            ws_delta_mib=($before.working_set_bytes-$after.working_set_bytes)/1MB }
        $results[$case].Add($record)
        Write-Evidence 'observations.jsonl' $record
    }
    Stop-Probe
    $summary=[ordered]@{}
    foreach ($case in 'resident','evict') {
        $arm=[ordered]@{}
        foreach ($metric in 'recovery_ms','private_mib','working_set_mib','private_delta_mib','ws_delta_mib') {
            $arm[$metric]=Measure-Series @($results[$case] | ForEach-Object { $_[$metric] })
        }
        $summary[$case]=$arm
    }
    Write-Evidence 'result.json' $summary
    $summary | ConvertTo-Json -Depth 4 -Compress
} catch {
    Write-Evidence 'failure.json' @{step=$step; line=$_.InvocationInfo.ScriptLineNumber; error=$_.Exception.GetBaseException().GetType().Name}
    throw
} finally {
    try { Stop-Probe } finally { if ($null -ne $query) { $query.Dispose() } }
}

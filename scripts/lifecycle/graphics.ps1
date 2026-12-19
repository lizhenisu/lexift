#Requires -Version 7.4
# Separate timing control. No GPUI window, user input or desktop capture.
[CmdletBinding()]
param(
    [ValidateRange(2, 50)][int]$Cycles = 10,
    [ValidateRange(200, 5000)][int]$PauseMs = 700,
    [switch]$Adapters
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'probe.ps1')
. (Join-Path $PSScriptRoot 'metrics.ps1')
Add-Type -Path (Join-Path $PSScriptRoot 'Counters.cs')
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable = Join-Path $root 'target/platform-check/release/examples/graphics_cost.exe'
if (-not [IO.File]::Exists($executable)) { throw 'build graphics_cost with native-tests first' }
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$output = Join-Path $root "target/lifecycle/$run"
New-Item -ItemType Directory -Path $output | Out-Null
Write-Host "Evidence target/lifecycle/$run"
$script:child = $script:drain = $null
$script:step = 'setup'
$query = $null
$rows = [Collections.Generic.List[object]]::new()
$modes = if ($Adapters) { 'system','low-power','performance','warp' }
    else { 'none','factory','adapter','device','trim' }
function Measure-Adapter {
    param([string]$Mode, [int]$Trial)
    $sample = Invoke-Probe $Mode
    if (!$sample.available) {throw "adapter unavailable for $Mode"}
    [Threading.Thread]::Sleep($PauseMs)
    $child.Refresh()
    $gpu = $query.Read($child.Id)
    $row = [ordered]@{
        mode=$Mode; trial=$Trial; index=$sample.index
        matches_default=[int]$sample.matches_default; software=[int]$sample.software
        total_ms=$sample.total_us / 1000; device_ms=$sample.device_us / 1000
        release_ms=$sample.release_us / 1000
        handles=$child.HandleCount; threads=$child.Threads.Count
        private_bytes=$child.PrivateMemorySize64; working_set_bytes=$child.WorkingSet64
        gpu_dedicated_bytes=$gpu.DedicatedBytes; gpu_shared_bytes=$gpu.SharedBytes
        gpu_committed_bytes=$gpu.CommittedBytes
    }
    Write-Evidence 'controls.jsonl' $row
    $rows.Add($row)
}
function Measure-Control {
    param([string]$Mode, [int]$Trial)
    $prepare = Invoke-Probe $Mode
    [Threading.Thread]::Sleep($PauseMs)
    $child.Refresh()
    $gpu = $query.Read($child.Id)
    $handles = $child.HandleCount
    $threads = $child.Threads.Count
    $memory = $child.PrivateMemorySize64
    $sample = Invoke-Probe 'none'
    if ($prepare.index -ne $sample.index -or $sample.index -ne 0) {
        throw 'timing would include fallback adapters'
    }
    $row = [ordered]@{
        mode = $Mode
        trial = $Trial
        factory_ms = $sample.factory_us / 1000
        adapter_ms = $sample.adapter_us / 1000
        device_ms = $sample.device_us / 1000
        release_ms = $sample.release_us / 1000
        total_ms = ($sample.factory_us + $sample.adapter_us + $sample.device_us) / 1000
        handles = $handles
        threads = $threads
        private_bytes = $memory
        gpu_instances = $gpu.MemoryInstances
        gpu_retried_status = $gpu.RetriedStatus
        gpu_dedicated_bytes = $gpu.DedicatedBytes
        gpu_shared_bytes = $gpu.SharedBytes
        gpu_committed_bytes = $gpu.CommittedBytes
    }
    Write-Evidence 'controls.jsonl' $row
    $rows.Add($row)
}
try {
    Write-Evidence 'session.json' ([ordered]@{
        utc=$run; cycles=$Cycles; pause_ms=$PauseMs; adapters=[bool]$Adapters
        sha256=(Get-FileHash $executable).Hash
        script_sha256=(Get-FileHash $PSCommandPath).Hash
    })
    $query = [Lexift.Lifecycle.GpuCounters]::new()
    Start-Probe | Out-Null
    $cold = Invoke-Probe 'none'
    Write-Evidence 'cold.json' $cold
    for($trial=1; $trial -le $Cycles; $trial++) {
        # Vary order. All previous references are retired before the next pair.
        for($i=0; $i -lt $modes.Count; $i++) {
            $mode=$modes[($trial-1+$i)%$modes.Count]
            if($Adapters){Measure-Adapter $mode $trial}
            else{Measure-Control $mode $trial}
        }
    }
    Stop-Probe
    $report = [ordered]@{}
    foreach($mode in $modes) {
        $subset = @($rows | Where-Object {$_.mode -eq $mode})
        if ($subset.Count -ne $Cycles) {throw 'missing sample'}
        $report[$mode] = [ordered]@{}
        foreach($field in $subset[0].Keys) {
            if($field -notin 'mode','trial','gpu_retried_status'){
                $series = @($subset | ForEach-Object {$_[$field]})
                $report[$mode][$field] = Measure-Series $series
            }
        }
    }
    Write-Evidence 'graphics.json' $report
    foreach ($mode in $modes) {Write-Host "$mode P50 / P95 ms" $report[$mode].total_ms.median $report[$mode].total_ms.p95}
} catch {
    Write-Evidence 'failure.json' @{step=$step; samples=$rows.Count; line=$_.InvocationInfo.ScriptLineNumber; error=$_.Exception.GetBaseException().GetType().Name}
    throw
} finally {
    try { Stop-Probe } finally { if($null -ne $query){ $query.Dispose() } }
}

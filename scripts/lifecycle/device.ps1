#Requires -Version 7.4
# Control: repeatedly release and reconstruct GPUI's shared graphics device
# without any application window, keyboard or mouse event.
[CmdletBinding()]
param(
    [ValidateRange(1, 500)][int]$Cycles = 60,
    [string]$Probe = 'target/release/lexift-next-probe.exe'
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'probe.ps1')
. (Join-Path $PSScriptRoot 'metrics.ps1')
Add-Type -Path (Join-Path $PSScriptRoot 'Counters.cs')
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable = (Resolve-Path -LiteralPath (Join-Path $root $Probe)).Path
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
$recovered = [Collections.Generic.List[double]]::new()
$paused = [Collections.Generic.List[object]]::new()
try {
    $query = [Lexift.Lifecycle.GpuCounters]::new()
    Write-Evidence 'session.json' ([ordered]@{
        utc = $run
        cycles = $Cycles
        executable_sha256 = (Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash
        active_toolchain = (rustc -V)
    })
    Start-Probe | Out-Null
    $start = Wait-Retirement 0
    Get-ProcessSnapshot 0 'background' $start | Out-Null
    if ($start.rendering) { Invoke-Probe 'suspend' | Out-Null }
    [Threading.Thread]::Sleep(250)
    $initial = Get-ProcessSnapshot 0 'suspended' (Wait-Retirement 0)
    for ($script:iteration = 1; $script:iteration -le $Cycles; $script:iteration++) {
        $n = $script:iteration
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $reply = Invoke-Probe 'resume'
        $recovered.Add($timer.Elapsed.TotalMilliseconds)
        if (-not $reply.rendering) { throw 'device did not resume' }
        Get-ProcessSnapshot $n 'resumed' (Wait-Retirement 0) | Out-Null
        $reply = Invoke-Probe 'suspend'
        if ($reply.rendering) { throw 'device did not suspend' }
        [Threading.Thread]::Sleep(200)
        $sample = Get-ProcessSnapshot $n 'suspended' (Wait-Retirement 0)
        $paused.Add($sample)
        if ($n % 10 -eq 0) { Write-Host "Suspended $n of $Cycles times, handles $($sample.handles)" }
    }
    [Threading.Thread]::Sleep(6000)
    $end = Get-ProcessSnapshot $Cycles 'idle' (Wait-Retirement 0)
    Stop-Probe
    $report = [ordered]@{
        cycles = $Cycles
        initial = $initial
        final = $end
        resume_ms = Measure-Series $recovered.ToArray()
        trends = [ordered]@{}
    }
    foreach ($metric in 'handles', 'threads', 'gdi', 'user', 'top_level_windows', 'working_set_bytes', 'private_bytes',
        'gpu_committed_bytes', 'gpu_dedicated_bytes', 'gpu_shared_bytes') {
        $report.trends[$metric] = Measure-RetiredSeries $paused.ToArray() $metric
    }
    Write-Evidence 'result.json' $report
    $report | ConvertTo-Json -Depth 10
} catch {
    Write-Evidence 'failure.json' ([ordered]@{
        step = $script:step
        cycle = $script:iteration
        line = $_.InvocationInfo.ScriptLineNumber
        reason = $_.Exception.GetBaseException().GetType().Name
    })
    throw
} finally {
    try { Stop-Probe } finally { if ($null -ne $query) { $query.Dispose() } }
}

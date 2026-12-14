#Requires -Version 7.4
<#
.SYNOPSIS
    Exercise the Windows Release M1 probe on two monitors.
.DESCRIPTION
    Uses native keyboard input. Run on an available interactive desktop.
    Each round opens all four window roles, verifies a rendered input revision,
    then waits for teardown. Short runs are diagnostic only.
#>
[CmdletBinding()]
param(
    [ValidateRange(1, 1000)][int]$Rounds = 100,
    [ValidateRange(1, 600)][int]$IdleSeconds = 15,
    [ValidateRange(1, 100)][int]$LaunchTrials = 5,
    [switch]$CheckSuspension,
    [ValidateRange(0, 500)][int]$BatchSize = 0
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or [IntPtr]::Size -ne 8) { throw 'Requires 64-bit Windows' }
$compare = $BatchSize -gt 0
if ($compare -and ($CheckSuspension -or $BatchSize % 2 -ne 0 -or ($Rounds - 1) % $BatchSize -ne 0 -or $Rounds -le $BatchSize)) {
    throw 'Batch mode requires one warm-up, complete even batches, and no additional suspension cycle'
}
. (Join-Path $PSScriptRoot 'metrics.ps1')
. (Join-Path $PSScriptRoot 'probe.ps1')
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
$script:panelState = $null
$query = $null
$launch = [Collections.Generic.List[double]]::new()
$panels = [Collections.Generic.List[object]]::new()
$retired = [Collections.Generic.List[object]]::new()
$open = [Collections.Generic.List[object]]::new()
$idle = [Collections.Generic.List[object]]::new()
$review = [Collections.Generic.List[string]]::new()
$boundaries = [Collections.Generic.List[object]]::new()
$recoveries = [Collections.Generic.List[object]]::new()

try {
    if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) { throw 'release probe not built' }
    $query = [Lexift.Lifecycle.GpuCounters]::new()
    $compiler = (rustc -V)
    for ($trial = 1; $trial -le $LaunchTrials; $trial++) {
        $ready = Start-Probe
        $launch.Add($ready)
        Write-Evidence 'launch.jsonl' ([ordered]@{ trial = $trial; ready_ms = $ready })
        if ($trial -lt $LaunchTrials) { Stop-Probe }
    }
    Write-Evidence 'session.json' ([ordered]@{
        utc = $run
        os_build = [Environment]::OSVersion.Version.Build
        runtime = $PSVersionTable.PSVersion.ToString()
        active_toolchain = $compiler
        executable_sha256 = (Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash
        rounds = $Rounds
        launch_trials = $LaunchTrials
        idle_seconds = $IdleSeconds
        check_suspension = $CheckSuspension.IsPresent
        batch_size = $BatchSize
    })
    $initial = Wait-Retirement 0
    $baseline = Get-ProcessSnapshot 0 'background' $initial
    for ($script:iteration = 1; $script:iteration -le $Rounds; $script:iteration++) {
        $n = $script:iteration
        # The comparison's warm-up ends on the same DPI as every batch.
        $index = if ($compare) { $n - 1 } else { $n }
        $display = if ($index % 2) { 'primary' } else { 'secondary' }
        $latency = Measure-Panel $display
        $panels.Add($latency)
        Write-Evidence 'panel.jsonl' $latency
        if ($compare -and $index % $BatchSize -eq 1) {
            $recoveries.Add($latency)
            Write-Evidence 'recovery.jsonl' $latency
        }
        $script:panelState = $null
        foreach ($role in 'hint', 'settings', 'overlay') { Invoke-Probe "open $role $display" | Out-Null }
        $watch = [Diagnostics.Stopwatch]::StartNew()
        do {
            $stats = Get-LiveStats
            $visible = [Lexift.Lifecycle.Desktop]::Count($child.Id).Visible
            if ($stats.windows -eq 4 -and $stats.created -eq (4 * $n) -and $visible -eq 4) { break }
            if ($watch.ElapsedMilliseconds -gt 3000) {
                Get-ProcessSnapshot $n 'failed_open' $stats | Out-Null
                throw 'window visibility timeout'
            }
            [Threading.Thread]::Sleep(10)
        } while ($true)
        $open.Add((Get-ProcessSnapshot $n 'open' $stats))
        foreach ($role in 'overlay', 'settings', 'hint', 'panel') { Invoke-Probe "close $role" | Out-Null }
        $stats = Wait-Retirement (4 * $n)
        # The framework schedules native window destruction after the view drops.
        [Threading.Thread]::Sleep(60)
        $sample = Get-ProcessSnapshot $n 'retired' $stats
        if ($sample.visible_windows -ne 0) { throw 'retired window reappeared' }
        $retired.Add($sample)
        if ($compare -and $index % $BatchSize -eq 0) {
            if (-not $stats.rendering) { throw 'GPU session ended before batch boundary' }
            $paused = Suspend-ProbeGraphics $n
            $pausedStats = Wait-Retirement (4 * $n)
            if ($pausedStats.rendering) { throw 'graphics restarted at batch boundary' }
            $boundary = [ordered]@{
                batch = [int]($index / $BatchSize)
                completed = $index
                retired = $sample
                suspended = $paused.sample
                elapsed_ms = $paused.elapsed_ms
            }
            $boundaries.Add($boundary)
            Write-Evidence 'batches.jsonl' $boundary
        }
        if ($n % 10 -eq 0) { Write-Host "Retired $n of $Rounds rounds" }
    }

    # During idle, read only OS counters. No probe requests or timers are sent
    # to the application until the final snapshot has been recorded.
    $script:iteration = $Rounds
    $idleClock = [Diagnostics.Stopwatch]::StartNew()
    $idle.Add((Get-ProcessSnapshot $Rounds 'idle' $null))
    do {
        [Threading.Thread]::Sleep(250)
        $idle.Add((Get-ProcessSnapshot $Rounds 'idle' $null))
    } while ($idleClock.Elapsed.TotalSeconds -lt $IdleSeconds)
    $final = Wait-Retirement (4 * $Rounds)
    $suspension = $null
    if ($CheckSuspension) {
        $suspension = Measure-GraphicsSuspension $Rounds
        if ($suspension.final_gpu_committed_bytes -gt $idle[-1].gpu_committed_bytes) {
            $review.Add('gpu_memory_higher_after_suspend')
        }
    }
    $script:step = 'shutdown'
    Stop-Probe
    $script:step = 'report'

    $usage = Get-IdleUsage $idle[0] $idle[-1] ([Environment]::ProcessorCount)
    $batches = $null
    if ($compare) {
        $batches = Measure-BatchRelease $boundaries.ToArray() $recoveries.ToArray()
        foreach ($finding in $batches.review) { $review.Add($finding) }
    }
    $trends = [ordered]@{}
    foreach ($metric in 'handles', 'threads', 'gdi', 'user', 'top_level_windows', 'working_set_bytes', 'private_bytes',
        'gpu_committed_bytes', 'gpu_dedicated_bytes', 'gpu_shared_bytes') {
        $trends[$metric] = Measure-RetiredSeries $retired.ToArray() $metric
        if ($trends[$metric].sustained_rise) { $review.Add("sustained_$metric") }
    }
    $primary = @($panels | Where-Object { $_.display -eq 'primary' })
    $secondary = @($panels | Where-Object { $_.display -eq 'secondary' })
    $dpi = @($panels | ForEach-Object { $_.dpi } | Sort-Object -Unique)
    if ($dpi -notcontains 96 -or $dpi -notcontains 120) { $review.Add('missing_96_or_120_dpi') }
    $gpuUsage = Measure-Series @($open | ForEach-Object { $_.gpu_busiest_engine_pct })
    $gpuBytes = Measure-Series @($open | ForEach-Object { $_.gpu_committed_bytes })
    if ($gpuUsage.n -eq 0 -or $gpuBytes.n -eq 0 -or $gpuBytes.max -le 0) { $review.Add('gpu_counters_incomplete') }

    $result = [ordered]@{
        status = if ($Rounds -lt 100 -or $IdleSeconds -lt 15) { 'diagnostic' }
            elseif ($review.Count) { 'review' } else { 'measured' }
        review = $review.ToArray()
        rounds = $Rounds
        created = $final.created
        released = $final.released
        callbacks = $final.callbacks
        inputs = $final.inputs
        startup_ms = Measure-Series $launch.ToArray()
        first_start_ms = $launch[0]
        first_panel = $panels[0]
        dpi = $dpi
        primary = Measure-PanelLatency $primary
        secondary = Measure-PanelLatency $secondary
        reopen = Measure-PanelLatency @($panels | Select-Object -Skip 1)
        open_gpu_committed_bytes = $gpuBytes
        open_gpu_busiest_engine_pct = $gpuUsage
        graphics = Measure-GraphicsLifecycle $open.ToArray() $retired.ToArray() $panels.ToArray()
        suspension = $suspension
        batches = $batches
        initial_background = $baseline
        idle = $usage
        retirement = $trends
    }
    Write-Evidence 'result.json' $result
    $result | ConvertTo-Json -Depth 10
} catch {
    # Keep a structured failure without copying arbitrary diagnostics, text or
    # paths from the tested process. No evidence directory is ever overwritten.
    $reason = $_.Exception.GetBaseException().Message
    if ($reason -notmatch '^[a-zA-Z0-9 _-]{1,100}$') { $reason = $_.Exception.GetBaseException().GetType().Name }
    $failure = [ordered]@{
        status = 'failed'
        round = $script:iteration
        retired_rounds = $retired.Count
        step = $script:step
        reason = $reason
        line = $_.InvocationInfo.ScriptLineNumber
    }
    if ($null -ne $child -and $child.HasExited) { $failure['exit_code'] = $child.ExitCode }
    if ($null -ne $script:panelState) { $failure['panel'] = $script:panelState }
    Write-Evidence 'failure.json' $failure
    throw "Lifecycle failed at round $script:iteration ($script:step), $reason"
} finally {
    try { Stop-Probe } finally { if ($null -ne $query) { $query.Dispose() } }
}

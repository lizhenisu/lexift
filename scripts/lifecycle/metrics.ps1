# All durations use monotonic elapsed time. Use nearest-rank P95 and the
# midpoint of the two middle values for medians of even-length samples.
function Measure-Series {
    param([AllowEmptyCollection()][object[]]$Values)
    $sorted = [double[]]@($Values | Where-Object { $null -ne $_ })
    [Array]::Sort($sorted)
    $n = $sorted.Count
    if ($n -eq 0) { return [ordered]@{ n = 0; median = $null; p95 = $null; max = $null } }
    $middle = [int][math]::Floor($n / 2)
    $median = ($sorted[$middle] + $sorted[$n - 1 - $middle]) / 2
    return [ordered]@{
        n = $n
        median = [math]::Round($median, 4)
        p95 = [math]::Round($sorted[[int][math]::Ceiling(0.95 * $n) - 1], 4)
        max = [math]::Round($sorted[-1], 4)
    }
}

function Measure-PanelLatency {
    param([object[]]$Trials)
    $measurements = [ordered]@{}
    foreach ($metric in @('open_to_focus_ms', 'open_to_input_ms', 'input_to_revision_ms', 'input_to_render_ms')) {
        $measurements[$metric] = Measure-Series @($Trials | ForEach-Object { $_[$metric] })
    }
    return $measurements
}

function Measure-RetiredSeries {
    param([object[]]$Samples, [string]$Metric)
    # Include every round in raw evidence. Exclude just the first round of
    # one-time allocations from the five trend buckets.
    $series = [ordered]@{
        distribution = Measure-Series @($Samples | ForEach-Object { $_[$Metric] })
        bucket_medians = @()
        change = $null
        sustained_rise = $null
    }
    $count = $Samples.Count - 1
    if ($count -lt 10) { return $series }
    for ($i = 0; $i -lt 5; $i++) {
        $start = 1 + [int][math]::Floor($i * $count / 5)
        $end = [int][math]::Floor(($i + 1) * $count / 5)
        $bucket = Measure-Series @($Samples[$start..$end] | ForEach-Object { $_[$Metric] })
        $series.bucket_medians += $bucket.median
    }
    $m = $series.bucket_medians
    if ($m -contains $null) { return $series }
    $series.change = $m[4] - $m[0]
    # No absolute allowance for leaked objects. Identify sustained growth and
    # leave irregular or small changes visible for inspection in the report.
    $series.sustained_rise = $m[0] -lt $m[2] -and $m[2] -lt $m[4] -and $m[1] -lt $m[3]
    return $series
}

function Get-IdleUsage {
    param([object]$First, [object]$Last, [int]$LogicalProcessors)
    $wall = $Last.elapsed_ms - $First.elapsed_ms
    if ($wall -le 0 -or $LogicalProcessors -lt 1) { throw 'invalid idle interval' }
    $core = 100 * ($Last.cpu_ms - $First.cpu_ms) / $wall
    return [ordered]@{
        interval_ms = [math]::Round($wall, 3)
        logical_processors = $LogicalProcessors
        one_core_pct = [math]::Round($core, 5)
        machine_pct = [math]::Round($core / $LogicalProcessors, 5)
        working_set_mib = [math]::Round($Last.working_set_bytes / 1MB, 3)
        private_mib = [math]::Round($Last.private_bytes / 1MB, 3)
        handles = $Last.handles
        threads = $Last.threads
        gdi = $Last.gdi
        user = $Last.user
        top_level_windows = $Last.top_level_windows
        gpu_committed_bytes = $Last.gpu_committed_bytes
        gpu_dedicated_bytes = $Last.gpu_dedicated_bytes
        gpu_shared_bytes = $Last.gpu_shared_bytes
    }
}

function Measure-GraphicsLifecycle {
    param([object[]]$Opened, [object[]]$Closed, [object[]]$Trials)
    if ($Opened.Count -ne $Closed.Count -or $Closed.Count -ne $Trials.Count) {
        throw 'incomplete GPU samples'
    }
    $report = [ordered]@{}
    foreach ($monitor in 'primary', 'secondary') {
        $values = [Collections.Generic.List[object]]::new()
        $savings = [Collections.Generic.List[long]]::new()
        for ($ix = 0; $ix -lt $Trials.Count; $ix++) {
            if ($Trials[$ix].display -ne $monitor) { continue }
            if ($Trials[$ix].round -ne $Opened[$ix].round -or $Opened[$ix].round -ne $Closed[$ix].round) {
                throw 'misaligned GPU samples'
            }
            $values.Add($Closed[$ix])
            $before = $Opened[$ix].gpu_committed_bytes
            $after = $Closed[$ix].gpu_committed_bytes
            if ($null -ne $before -and $null -ne $after) { $savings.Add($before - $after) }
        }
        $report[$monitor] = [ordered]@{
            rounds = $values.Count
            decrease_count = @($savings | Where-Object { $_ -gt 0 }).Count
            open_minus_retired_bytes = Measure-Series $savings.ToArray()
            retired_committed_bytes = Measure-RetiredSeries $values.ToArray() 'gpu_committed_bytes'
            retired_dedicated_bytes = Measure-RetiredSeries $values.ToArray() 'gpu_dedicated_bytes'
            retired_shared_bytes = Measure-RetiredSeries $values.ToArray() 'gpu_shared_bytes'
        }
    }
    return $report
}

function Measure-BatchRelease {
    param([object[]]$Boundaries, [object[]]$Recoveries)
    if ($Boundaries.Count -ne $Recoveries.Count + 1 -or $Boundaries[0].batch -ne 0) {
        throw 'incomplete suspension samples'
    }
    $table = [ordered]@{}
    $review = [Collections.Generic.List[string]]::new()
    # Keep the warm-up as the baseline and expose each subsequent difference,
    # including negative values when deferred work or driver caches are released.
    foreach ($metric in 'working_set_bytes', 'private_bytes', 'handles', 'threads', 'gdi', 'user',
        'top_level_windows', 'gpu_committed_bytes', 'gpu_dedicated_bytes', 'gpu_shared_bytes') {
        $values = @($Boundaries | ForEach-Object { $_.suspended[$metric] })
        if ($values -contains $null -or $values.Count -ne $Boundaries.Count) {
            $review.Add("incomplete_suspended_$metric")
            continue
        }
        $diff = @(for ($i = 1; $i -lt $values.Count; $i++) { $values[$i] - $values[$i - 1] })
        $positive = @($diff | Where-Object { $_ -gt 0 }).Count
        if ($positive -eq $diff.Count -and $diff.Count -ge 3) { $review.Add("suspended_rise_$metric") }
        if ($metric -in 'gpu_dedicated_bytes', 'gpu_shared_bytes' -and ($values | Measure-Object -Maximum).Maximum -gt 0) {
            $review.Add("nonzero_suspended_$metric")
        }
        $table[$metric] = [ordered]@{
            values = $values
            differences = $diff
            positive_steps = $positive
            change_from_warmup = $values[-1] - $values[0]
            change_from_first_batch = $values[-1] - $values[1]
        }
    }
    return [ordered]@{
        groups = $Recoveries.Count
        measured_rounds = $Boundaries[-1].completed
        suspended = $table
        recovery = Measure-PanelLatency $Recoveries
        review = $review.ToArray()
    }
}

using namespace Lexift.Appearance

function Write-ObserverSample {
    param([int]$Round, [string]$Phase)
    $observer = [Diagnostics.Process]::GetCurrentProcess()
    try {
        if ($null -ne $app -and $observer.Id -eq $app.Id) { throw 'invalid observer PID' }
        $loaded = [AppDomain]::CurrentDomain.GetAssemblies().GetName().Name -contains 'UIAutomationClient'
        Write-Evidence 'observer.jsonl' ([ordered]@{
            round = $Round
            phase = $Phase
            elapsed_ms = $sessionClock.Elapsed.TotalMilliseconds
            uia_client_loaded = $loaded
            apartment = [Threading.Thread]::CurrentThread.GetApartmentState().ToString()
            working_set_bytes = $observer.WorkingSet64
            private_bytes = $observer.PrivateMemorySize64
            handles = $observer.HandleCount
            threads = $observer.Threads.Count
            managed_bytes = [GC]::GetTotalMemory($false)
            major_collections = [GC]::CollectionCount(2)
        })
    } finally { $observer.Dispose() }
}

function Measure-ResidentLatency {
    param([object[]]$Samples)
    $result = [ordered]@{}
    foreach ($metric in 'foreground_ms', 'native_frame_ms', 'editable_ms', 'hotkey_to_value_ms',
        'input_to_value_ms', 'input_to_result_ms', 'input_to_flush_ms',
        'click_to_theme_ms', 'dismiss_to_source_ms', 'field_read_ms', 'tree_read_ms') {
        $result[$metric] = Measure-Series @($Samples | ForEach-Object { $_[$metric] })
    }
    return $result
}

function Measure-ObserverPhases {
    param([object[]]$Trials)
    # Sampled only by TraceObserver. All differences use signed arithmetic.
    # The observer may legitimately release handles in any interval.
    $keys = 'before','foreground','bound','editable','verified','dismiss','retired'
    if ($Trials.Count -eq 0) { throw 'missing observer trials' }
    $deltas = [ordered]@{}
    foreach ($name in $keys[1..($keys.Count-1)]) {
        $deltas[$name] = [Collections.Generic.List[long]]::new()
    }
    for ($i=0; $i -lt $Trials.Count; ++$i) {
        $trial=$Trials[$i]
        $h=$trial.observer_handles
        if ($trial.kind -cne 'reopen' -or $trial.round -ne $i+1 -or $h.Count -ne $keys.Count) {
            throw 'unexpected observer sequence'
        }
        $prior=0L
        foreach ($name in $keys) {
            if ($h[$name] -isnot [uint32] -or $h[$name] -eq 0) { throw 'invalid observer handle count' }
            $current=[long]$h[$name]
            if ($prior) { $deltas[$name].Add($current-$prior) }
            $prior=$current
        }
    }
    $summary=[ordered]@{}
    foreach ($name in $deltas.Keys) {
        $summary[$name]=Measure-Series $deltas[$name].ToArray()
    }
    return $summary
}

function Measure-ResidentCycles {
    param([object[]]$Trials, [object[]]$Active, [object[]]$Closed)
    $timing = [ordered]@{}
    foreach ($monitor in 'primary', 'secondary') {
        $timing[$monitor] = Measure-ResidentLatency @($Trials | Where-Object display -eq $monitor)
    }
    $metrics = @('top_level_windows', 'visible_windows', 'threads', 'handles',
        'gdi', 'user', 'working_set_bytes', 'private_bytes', 'gpu_committed_bytes',
        'gpu_dedicated_bytes', 'gpu_shared_bytes')
    $trend = [ordered]@{}
    foreach ($metric in $metrics) {
        $trend[$metric] = Measure-RetiredSeries $Closed $metric
    }
    # Aggregate after shutdown. Adding delays every 50 rounds would give the
    # allocator and graphics drivers extra time to retire objects mid-test.
    $batches = [Collections.Generic.List[object]]::new()
    $prior = $null
    for ($start = 0; $start -lt $Closed.Count; $start += 50) {
        $end = [math]::Min($start + 50, $Closed.Count) - 1
        $span = $Closed[$start..$end]
        $batch = [ordered]@{
            first = $Closed[$start].round
            last = $Closed[$end].round
            median = [ordered]@{}
            change_from_previous_median = [ordered]@{}
            final_sample = [ordered]@{}
        }
        foreach ($metric in $metrics) {
            $values = Measure-Series @($span | ForEach-Object { $_[$metric] })
            $batch.median[$metric] = $values.median
            $batch.final_sample[$metric] = $Closed[$end][$metric]
            $batch.change_from_previous_median[$metric] = if ($null -ne $prior -and
                $null -ne $prior[$metric] -and $null -ne $values.median) {
                $values.median - $prior[$metric]
            } else { $null }
        }
        $prior = $batch.median
        $batches.Add($batch)
    }
    return [ordered]@{
        rounds = $Trials.Count
        focus_restored = $Trials.Count
        latency = Measure-ResidentLatency $Trials
        by_display = $timing
        trend = $trend
        batches = $batches.ToArray()
        active_gpu_bytes = Measure-Series @($Active | ForEach-Object { $_['gpu_committed_bytes'] })
        active_gpu_pct = Measure-Series @($Active | ForEach-Object { $_['gpu_busiest_engine_pct'] })
        graphics = Measure-GraphicsLifecycle $Active $Closed $Trials
        review_rising = @($trend.Keys | Where-Object { $trend[$_].sustained_rise })
    }
}

# A changed tick can also come from injected input. It proves neither a
# physical gesture nor which process was in front. Retain no raw identities.
function Get-ResidentInterruption {
    param([IntPtr]$Fixture,[IntPtr]$Foreground,[int]$Visible,[uint32]$Initial,[uint32]$Last)
    if ($Fixture -eq [IntPtr]::Zero -or $Visible -lt 0) {throw 'invalid resident sample'}
    if ($Visible -eq 0 -and $Fixture -eq $Foreground -and $Initial -eq $Last) {return}
    return [ordered]@{
        foreground = if ($Foreground -eq [IntPtr]::Zero) {'none'} elseif ($Fixture -eq $Foreground) {'fixture'} else {'changed'}
        visible_windows = $Visible
        last_input_changed = $Initial -ne $Last
    }
}

function Get-QuietSample {
    param([string]$Phase, [uint32]$Initial)
    $sample = Get-ProcessSnapshot 0 $Phase $null
    $front = [Desktop]::GetForegroundWindow()
    $tick = [Lexift.Resident.Gesture]::LastInputTick()
    $cause = Get-ResidentInterruption $source.Window $front $sample.visible_windows $Initial $tick
    if ($null -ne $cause) {
        $script:quietFailure = $cause
        throw 'interrupted resident interval'
    }
    return $sample
}

function Measure-QuietInterval {
    param([string]$Phase, [int]$Seconds, [uint32]$Initial)
    $start = Get-QuietSample "$Phase-start" $Initial
    [Threading.Thread]::Sleep($Seconds * 1000)
    $end = Get-QuietSample "$Phase-end" $Initial
    $usage = Get-IdleUsage $start $end ([Environment]::ProcessorCount)
    $usage.gpu_memory_instances = $end.gpu_memory_instances
    $usage.gpu_engine_instances = $end.gpu_engine_instances
    $usage.gpu_busiest_engine_pct = $end.gpu_busiest_engine_pct
    Write-Evidence 'idle.jsonl' ([ordered]@{ phase = $Phase; usage = $usage })
    return $usage
}

function Measure-RecoverySeries {
    param([object[]]$Samples, [int]$Expected)
    if ($Samples.Count -ne $Expected -or $Expected -lt 1) { throw 'wrong recovery sample count' }
    for ($i = 0; $i -lt $Samples.Count; $i++) {
        $screen = if ($i % 2) { 'secondary' } else { 'primary' }
        $s = $Samples[$i]
        if ($s.round -ne ($i + 1) -or $s.kind -cne 'recovery' -or $s.display -cne $screen) {
            throw 'invalid recovery sequence'
        }
    }
    return [ordered]@{
        count = $Samples.Count
        latency = Measure-ResidentLatency $Samples
        primary = Measure-ResidentLatency @($Samples | Where-Object display -eq 'primary')
        secondary = Measure-ResidentLatency @($Samples | Where-Object display -eq 'secondary')
    }
}

function Measure-ResidentIdle {
    param([switch]$Quick, [switch]$LongIdle, [ValidateRange(1,100)][int]$Round = 1)
    $result = [ordered]@{ headless_after_ms = $null; headless = $null; recovery = $null }
    # The application replaces each PID marker atomically. Real idle intervals
    # are over a minute apart. Never remove evidence or reuse the last signal.
    $lastHeadless = $lastPages = 0L
    if ($Round -gt 1) {
        $lastHeadless = Get-ResidentStamp 'headless'
        $lastPages = Get-ResidentStamp 'pages'
        if ($lastHeadless -eq 0 -or $lastPages -eq 0) { throw 'previous interval lost a marker' }
    }
    # One input boundary covers the full wait, including the gaps between samples.
    $initial = [Lexift.Resident.Gesture]::LastInputTick()
    # Let pending writes and UIA disconnects finish before observing idle CPU.
    [Threading.Thread]::Sleep(1000)
    $result.warm = Measure-QuietInterval 'warm' $(if ($Quick) { 1 } elseif ($LongIdle) { 30 } else { 15 }) $initial
    if ($Quick) { return $result }
    $script:step = 'wait for automatic headless transition'
    # Any earlier transition than 60 s, allowing 1 s for the last dismissal,
    # is unexpected. Do not treat a stale marker as a successful suspension.
    if (Test-ResidentMarker 'headless' $lastHeadless) { throw 'unexpected early suspension' }
    while (-not (Test-ResidentMarker 'headless' $lastHeadless)) {
        if ($app.HasExited -or $lastClose.Elapsed.TotalSeconds -gt 75) { throw 'missing suspension marker' }
        [Threading.Thread]::Sleep(100)
    }
    $result.headless_after_ms = $lastClose.Elapsed.TotalMilliseconds
    if ($result.headless_after_ms -lt 59000) { throw 'suspended before the configured timeout' }
    Write-Host 'Headless transition observed, measuring idle CPU and recovery'
    [Threading.Thread]::Sleep(1600)
    $before = Get-QuietSample 'untrimmed' $initial
    if ($before.gpu_dedicated_bytes -gt 0 -or $before.gpu_shared_bytes -gt 0) { throw 'GPU pages remain before working set release' }
    $result.untrimmed = [ordered]@{
        working_set_mib = [Math]::Round($before.working_set_bytes / 1MB,3)
        private_mib = [Math]::Round($before.private_bytes / 1MB,3)
        gpu_committed_bytes = $before.gpu_committed_bytes
        gpu_dedicated_bytes = $before.gpu_dedicated_bytes
        gpu_shared_bytes = $before.gpu_shared_bytes
        handles = $before.handles
        threads = $before.threads
    }
    if ($Round -eq 1) { Write-Evidence 'untrimmed.json' $result.untrimmed }
    else { Write-Evidence "untrimmed-$Round.json" $result.untrimmed }
    if (Test-ResidentMarker 'pages' $lastPages) { throw 'unexpected working set operation before graphics retirement sample' }
    [Threading.Thread]::Sleep(4800)
    $result.idle_pages_offered = Test-ResidentMarker 'pages' $lastPages
    $result.headless_stamp = Get-ResidentStamp 'headless'
    $result.pages_stamp = Get-ResidentStamp 'pages'
    $result.headless = Measure-QuietInterval 'headless' 15 $initial
    if ($LongIdle) {
        $script:step = 'measure settled idle after two minutes'
        $remaining = [Math]::Max(0, 121000 - $lastClose.Elapsed.TotalMilliseconds)
        [Threading.Thread]::Sleep([int]$remaining)
        $result.settled_after_ms = $lastClose.Elapsed.TotalMilliseconds
        $result.settled = Measure-QuietInterval 'settled' 15 $initial
        $end = Get-QuietSample 'post-settle' $initial
        $result.settled_objects = @{
            handles=$end.handles; threads=$end.threads; gdi=$end.gdi; user=$end.user
            top_level_windows=$end.top_level_windows; visible_windows=$end.visible_windows
        }
    }
    $result.recovery = Invoke-ResidentTrial $Round (($Round - 1) % 2) 'recovery'
    return $result
}

# An explicit diagnostic only. Always keep the ordinary 75 ms retirement
# sample. Extra snapshots have a separate phase and are not warm trials.
function Measure-RetirementBreak {
    param([int]$Round)
    $script:step = 'quiet retirement'
    $tick = [Lexift.Resident.Gesture]::LastInputTick()
    foreach ($age in 2000,12000) {
        $remaining = $age - $lastClose.Elapsed.TotalMilliseconds
        if ($remaining -gt 0) { [Threading.Thread]::Sleep([int][math]::Ceiling($remaining)) }
        if ($app.HasExited -or [Lexift.Resident.Gesture]::LastInputTick() -ne $tick) {
            throw 'operator input active during quiet interval'
        }
        $sample=Get-ProcessSnapshot $Round "quiet-$age" $null
        $elapsed=$lastClose.Elapsed.TotalMilliseconds
        $at=[Desktop]::Cursor()
        if ($at.X -ne $lastPointer.X -or $at.Y -ne $lastPointer.Y -or
            $sample.visible_windows -ne 0 -or [Desktop]::GetForegroundWindow() -ne $source.Window -or
            $elapsed -lt $age -or $elapsed -ge $age+3000) { throw 'interrupted retirement interval' }
        Write-Evidence 'quiet.jsonl' @{round=$Round; delay_ms=$elapsed; sample=$sample}
    }
}

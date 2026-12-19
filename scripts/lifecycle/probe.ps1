# The runner owns exactly one child. Keep the wire format out of the evidence
# files: only explicitly chosen counts and booleans are persisted.
function Write-Evidence {
    param([string]$Name, [object]$Record)
    $json = ConvertTo-Json -InputObject $Record -Compress -Depth 10
    [IO.File]::AppendAllText((Join-Path $output $Name), $json + [Environment]::NewLine)
}

function Read-ProbeLine {
    param([int]$Timeout = 8000)
    $pending = $script:child.StandardOutput.ReadLineAsync()
    $line = $pending.WaitAsync([TimeSpan]::FromMilliseconds($Timeout)).GetAwaiter().GetResult()
    if ([string]::IsNullOrWhiteSpace($line)) { throw 'probe closed stdout' }
    return $line
}

function Start-Probe {
    $script:step = 'start'
    $child = [Diagnostics.Process]::new()
    $child.StartInfo.FileName = $executable
    $child.StartInfo.ArgumentList.Add('--probe')
    $child.StartInfo.WorkingDirectory = $output
    $child.StartInfo.UseShellExecute = $false
    $child.StartInfo.CreateNoWindow = $true
    $child.StartInfo.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $child.StartInfo.RedirectStandardInput = $true
    $child.StartInfo.RedirectStandardOutput = $true
    $child.StartInfo.RedirectStandardError = $true
    $child.StartInfo.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $child.StartInfo.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    $start = [Diagnostics.Stopwatch]::StartNew()
    if (-not $child.Start()) { throw 'probe launch failed' }
    $script:child = $child
    # Drain stderr continuously without persisting paths, user input or logs.
    $script:drain = $child.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    $child.StandardInput.AutoFlush = $true
    $line = Read-ProbeLine 15000
    $ready = $start.Elapsed.TotalMilliseconds
    $reply = ConvertFrom-Json -InputObject $line -AsHashtable
    if ($reply['ready'] -ne $true) { throw 'probe handshake failed' }
    return [math]::Round($ready, 4)
}

function Stop-Probe {
    if ($null -eq $script:child) { return }
    try {
        if (-not $script:child.HasExited) {
            $script:child.StandardInput.WriteLine('quit')
            if (-not $script:child.WaitForExit(5000)) { throw 'probe shutdown timeout' }
        }
        if ($script:child.ExitCode -ne 0) { throw 'abnormal probe exit' }
        if ($null -ne $script:drain) { $script:drain.Wait(1000) | Out-Null }
    } finally {
        # Only the child started above may be reaped, even on timeout.
        if (-not $script:child.HasExited) {
            $script:child.Kill()
            $script:child.WaitForExit(3000) | Out-Null
        }
        $script:child.Dispose()
        $script:child = $null
        $script:drain = $null
    }
}

function Invoke-Probe {
    param([string]$Command)
    $script:step = $Command
    $script:child.StandardInput.WriteLine($Command)
    $reply = ConvertFrom-Json -InputObject (Read-ProbeLine) -AsHashtable
    if ($reply['ok'] -ne $true) { throw 'probe command rejected' }
    return $reply
}

function Get-LiveStats {
    $counts = Invoke-Probe 'stats'
    foreach ($field in 'windows', 'created', 'released', 'callbacks', 'inputs') {
        if ($null -eq $counts[$field]) { throw 'missing probe statistic' }
    }
    return $counts
}

function Get-ProcessSnapshot {
    param([int]$Round, [string]$Phase, [System.Collections.IDictionary]$Stats)
    $script:step = "sample $Phase"
    $child.Refresh()
    $elapsed = $sessionClock.Elapsed.TotalMilliseconds
    $cpu = $child.TotalProcessorTime.TotalMilliseconds
    $native = [Lexift.Lifecycle.Desktop]::Count($child.Id)
    $gpu = $query.Read($child.Id)
    $record = [ordered]@{
        round = $Round
        phase = $Phase
        elapsed_ms = [math]::Round($elapsed, 4)
        cpu_ms = $cpu
        working_set_bytes = $child.WorkingSet64
        private_bytes = $child.PrivateMemorySize64
        handles = $child.HandleCount
        threads = $child.Threads.Count
        gdi = [Lexift.Lifecycle.Desktop]::Objects($child, 0)
        user = [Lexift.Lifecycle.Desktop]::Objects($child, 1)
        top_level_windows = $native.Total
        visible_windows = $native.Visible
        gpu_memory_instances = $gpu.MemoryInstances
        gpu_retried_status = $gpu.RetriedStatus
        gpu_engine_instances = $gpu.EngineInstances
        gpu_committed_bytes = $gpu.CommittedBytes
        gpu_dedicated_bytes = $gpu.DedicatedBytes
        gpu_shared_bytes = $gpu.SharedBytes
        gpu_busiest_engine_pct = $gpu.BusiestEnginePct
    }
    if ($null -ne $Stats) {
        foreach ($key in 'windows', 'created', 'released', 'callbacks', 'inputs') {
            $record[$key] = $Stats[$key]
        }
    }
    Write-Evidence 'samples.jsonl' $record
    return $record
}

function Wait-Retirement {
    param([int]$Expected)
    $stopwatch = [Diagnostics.Stopwatch]::StartNew()
    do {
        $stats = Get-LiveStats
        $windows = [Lexift.Lifecycle.Desktop]::Count($child.Id)
        if ($stats.windows -eq 0 -and $stats.created -eq $Expected -and $stats.released -eq $Expected -and
            $stats.callbacks -eq 0 -and $stats.inputs -eq 0 -and $windows.Visible -eq 0) {
            return $stats
        }
        [Threading.Thread]::Sleep(10)
    } while ($stopwatch.ElapsedMilliseconds -lt 3000)
    Get-ProcessSnapshot $script:iteration 'failed_retirement' $stats | Out-Null
    throw 'window retirement timeout'
}

function Measure-Panel {
    param([string]$Display)
    $grant = [Lexift.Lifecycle.Desktop]::GrantForeground($child, $script:iteration -eq 1)
    $script:panelState = [ordered]@{ display = $Display; foreground_granted = $grant }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Invoke-Probe "open panel $Display" | Out-Null
    $open = $clock.Elapsed.TotalMilliseconds
    do {
        $state = Invoke-Probe 'status panel'
        foreach ($key in 'visible', 'active', 'focused', 'frames', 'chars', 'revision', 'rendered_revision') {
            $script:panelState[$key] = $state[$key]
        }
        if ($state.visible -and $state.active -and $state.focused -and $state.frames -gt 0) { break }
        if ($clock.ElapsedMilliseconds -gt 3000) { throw 'panel focus timeout' }
        [Threading.Thread]::Sleep(1)
    } while ($true)
    $focus = $clock.Elapsed.TotalMilliseconds
    $native = [Lexift.Lifecycle.Desktop]::Count($child.Id)
    $script:panelState['foreground_dpi'] = $native.ForegroundDpi
    $script:panelState['visible_windows'] = $native.Visible
    if ($null -eq $native.Primary -or $native.Primary -ne ($Display -eq 'primary')) { throw 'wrong panel monitor' }
    if ($state.chars -ne 0 -or $null -eq $state['revision'] -or $null -eq $state['rendered_revision']) {
        throw 'invalid initial panel state'
    }
    $script:step = 'native input'
    $beforeInput = $clock.Elapsed.TotalMilliseconds
    [Lexift.Lifecycle.Desktop]::TypeDigit($child.Id)
    $changed = $null
    do {
        $current = Invoke-Probe 'status panel'
        foreach ($key in 'active', 'focused', 'chars', 'frames', 'revision', 'rendered_revision') {
            $script:panelState[$key] = $current[$key]
        }
        if ($current.chars -eq 1 -and $current.revision -gt $state.revision) {
            if ($null -eq $changed) { $changed = $clock.Elapsed.TotalMilliseconds }
            if ($current.rendered_revision -ge $current.revision -and $current.frames -gt $state.frames) { break }
        }
        if ($clock.Elapsed.TotalMilliseconds - $beforeInput -gt 3000) { throw 'native input render timeout' }
        [Threading.Thread]::Sleep(1)
    } while ($true)
    $render = $clock.Elapsed.TotalMilliseconds
    return [ordered]@{
        round = $script:iteration
        display = $Display
        dpi = $native.ForegroundDpi
        foreground_granted = $grant
        open_reply_ms = [math]::Round($open, 4)
        open_to_focus_ms = [math]::Round($focus, 4)
        open_to_input_ms = [math]::Round($changed, 4)
        input_to_revision_ms = [math]::Round($changed - $beforeInput, 4)
        input_to_render_ms = [math]::Round($render - $beforeInput, 4)
    }
}

function Suspend-ProbeGraphics {
    param([int]$Round)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $reply = Invoke-Probe 'suspend'
    $request = $timer.Elapsed.TotalMilliseconds
    if ($reply.rendering -ne $false) { throw 'renderer still active' }
    # GPUI's vsync worker retires asynchronously. Observe the release curve
    # before measuring recovery without sending any other command in between.
    foreach ($delay in 100, 250, 650, 1000) {
        [Threading.Thread]::Sleep($delay)
        $sample = Get-ProcessSnapshot $Round 'suspended' $null
        if ($sample.visible_windows -ne 0) { throw 'visible window during suspension' }
    }
    return [ordered]@{
        suspend_ms = [math]::Round($request, 4)
        elapsed_ms = [math]::Round($timer.Elapsed.TotalMilliseconds, 4)
        sample = $sample
    }
}

function Measure-GraphicsSuspension {
    param([int]$Rounds)
    $cycle = [ordered]@{}
    $cycle.before = Suspend-ProbeGraphics $Rounds
    $next = $Rounds + 1
    # Opening directly from headless includes device reconstruction in the
    # same latency measurement as the normal panel invocation.
    $script:iteration = $next
    $cycle.recovered = Measure-Panel 'primary'
    Write-Evidence 'recovery.jsonl' $cycle.recovered
    $script:panelState = $null
    $live = Get-LiveStats
    if (-not $live.rendering -or $live.windows -ne 1) { throw 'renderer did not recover' }
    $cycle.active = Get-ProcessSnapshot $next 'recovered' $live
    Invoke-Probe 'close panel' | Out-Null
    $closed = Wait-Retirement (4 * $Rounds + 1)
    $cycle.after = Suspend-ProbeGraphics $next
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $resumed = Invoke-Probe 'resume'
    $cycle.explicit_resume_ms = [math]::Round($timer.Elapsed.TotalMilliseconds, 4)
    if ($resumed.rendering -ne $true) { throw 'explicit resume failed' }
    $cycle.final = Suspend-ProbeGraphics $next
    $stats = Wait-Retirement (4 * $Rounds + 1)
    if ($stats.rendering) { throw 'renderer restarted during suspension' }
    $cycle.final_gpu_committed_bytes = $cycle.final.sample.gpu_committed_bytes
    $cycle.created = $stats.created
    $cycle.released = $stats.released
    return $cycle
}

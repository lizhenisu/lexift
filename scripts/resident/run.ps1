#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace System.Windows.Automation
<#
.SYNOPSIS
    Measure an isolated native-tests Release build on an available desktop.
.DESCRIPTION
    Sends Ctrl+F9, Unicode input, Escape and Enter to controlled windows.
    Quick mode skips GPU suspension and never counts as a full run.
#>
[CmdletBinding()]
param(
    [string]$Binary = 'target/m3/lexift-next-native.exe',
    [ValidateRange(100, 5000)][int]$Rounds = 100,
    [ValidateRange(5, 100)][int]$Launches = 5,
    [ValidateRange(1, 100)][int]$RecoveryRounds = 1,
    [switch]$Quick,
    [switch]$NoSuspend,
    [switch]$LongIdle,
    [switch]$NoUia,
    [switch]$NoToggle,
    [switch]$SnapshotUia,
    [switch]$TraceObserver,
    [switch]$RetirementBreaks,
    [switch]$CollectObserver
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or [IntPtr]::Size -ne 8) { throw '64-bit Windows required' }
if ($Quick -and ($NoSuspend -or $PSBoundParameters.ContainsKey('Rounds'))) {
    throw 'Quick mode always uses four cycles without suspension'
}
if (!$Quick -and $Rounds % 2 -ne 0) { throw 'Use complete alternating display pairs' }
if ($RetirementBreaks -and (!$NoSuspend -or $Rounds % 200 -ne 0)) {
    throw 'RetirementBreaks requires NoSuspend with a whole number of 200-round batches'
}
if ($LongIdle -and ($Quick -or $NoSuspend)) { throw 'LongIdle requires suspension' }
if ($SnapshotUia -and $NoUia) { throw 'SnapshotUia requires an active UIA observer' }
if ($TraceObserver -and !($Quick -or $NoSuspend)) {
    throw 'Observer handle tracing is a diagnostic and requires Quick or NoSuspend'
}
if (($Quick -or $NoSuspend) -and
    ($PSBoundParameters.ContainsKey('Launches') -or $PSBoundParameters.ContainsKey('RecoveryRounds'))) {
    throw 'Repeated startup and recovery measurements require the full run'
}
$preloadedUia = [AppDomain]::CurrentDomain.GetAssemblies().GetName().Name -contains 'UIAutomationClient'
. (Join-Path $PSScriptRoot 'load.ps1') -SkipUia:$NoUia
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$inputBinary = [IO.Path]::GetFullPath($Binary, $root)
$target = Join-Path $root 'target/'
if (-not $inputBinary.StartsWith($target, [StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($inputBinary) -ne '.exe' -or -not [IO.File]::Exists($inputBinary)) {
    throw 'expected a native-tests executable under this worktree target directory'
}
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$output = Join-Path $root "target/resident/$run"
$evidence = $output
New-Item -ItemType Directory -Path $output | Out-Null
Write-Host "Evidence target/resident/$run"
$executable = Join-Path $output 'lexift-next-native.exe'
[IO.File]::Copy($inputBinary, $executable)
$sessionClock = [Diagnostics.Stopwatch]::StartNew()
$short = $Quick -or $NoSuspend
$diagnostic = $short -or $NoUia -or $NoToggle -or $CollectObserver -or $SnapshotUia -or $TraceObserver
$processCount = if ($short) { 1 } else { $Launches }
$recoveries = if ($short) { 0 } else { $RecoveryRounds }
$cycleCount = if ($Quick) { 4 } else { $Rounds }
$launch = [Collections.Generic.List[double]]::new()
$first = [Collections.Generic.List[object]]::new()
$trials = [Collections.Generic.List[object]]::new()
$opened = [Collections.Generic.List[object]]::new()
$retired = [Collections.Generic.List[object]]::new()
$query = $source = $child = $app = $lastPointer = $poll = $null
$iteration = 0
$startupFocusChanges = 0
$quietFailure = $null
$fieldReads = $treeReads = 0
$step = 'initialize'
$previous = [Desktop]::UsePhysicalCoordinates()
$cursor = [Desktop]::Cursor()
try {
    if (-not $NoUia) {
        $uiaCache = New-Cache
        $searchId = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty, 'panel-search')
        if ($SnapshotUia) {
            $residentFieldCache=New-ResidentCache -Search
            $residentRowCache=New-ResidentCache
        }
    }
    $displays = @([Desktop]::Displays() | Sort-Object Primary -Descending)
    $poll = [Lexift.Resident.Poll]::new()
    $polls = foreach ($i in 1..20) {
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $poll.Once()
        $watch.Elapsed.TotalMilliseconds
    }
    Write-Evidence 'session.json' ([ordered]@{
        utc = $run
        executable_sha256 = (Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash
        os_build = [Environment]::OSVersion.Version.Build
        runtime = $PSVersionTable.PSVersion.ToString()
        displays = $displays
        launches = $processCount
        recoveries = $recoveries
        rounds = $cycleCount
        quick = $Quick.IsPresent
        no_suspend = $NoSuspend.IsPresent
        long_idle = $LongIdle.IsPresent
        no_uia = $NoUia.IsPresent
        uia_client_preloaded = $preloadedUia
        snapshot_uia = $SnapshotUia.IsPresent
        trace_observer = $TraceObserver.IsPresent
        read_counts_version = 1
        logical_processors = [Environment]::ProcessorCount
        observer_apartment = [Threading.Thread]::CurrentThread.GetApartmentState().ToString()
        no_toggle = $NoToggle.IsPresent
        retirement_breaks = $RetirementBreaks.IsPresent
        collect_observer = $CollectObserver.IsPresent
        hotkey = 'Ctrl+F9'
        sleep_one_ms = Measure-Series $polls
    })
    if ($displays.Count -ne 2 -or $displays.Dpi -notcontains 96 -or $displays.Dpi -notcontains 120) {
        throw 'requires two displays at 96 and 120 DPI'
    }
    if (-not [Lexift.Background.Source]::Free(2, 0x78)) { throw 'Ctrl+F9 unavailable' }
    $query = [Lexift.Lifecycle.GpuCounters]::new()
    $source = [Lexift.Background.Source]::new()
    # Initialize the runner's UIA client against its own fixture before timing
    # any app. The app's first UIA provider request remains part of the trial.
    if (-not $NoUia) { [void][System.Windows.Automation.AutomationElement]::FromHandle($source.Window) }
    for ($iteration = 1; $iteration -le $processCount; $iteration++) {
        $launch.Add((Start-Resident $iteration))
        $first.Add((Invoke-ResidentTrial $iteration (($iteration - 1) % 2) 'first'))
        if ($iteration -lt $processCount) { Invoke-ResidentTrial $iteration 0 'quit' }
    }
    Write-Host "Verified $processCount launches and first activations"
    Write-ObserverSample 0 'start'
    for ($iteration = 1; $iteration -le $cycleCount; $iteration++) {
        $trials.Add((Invoke-ResidentTrial $iteration (($iteration - 1) % 2) 'reopen'))
        if ($iteration % 50 -eq 0 -or $iteration -eq $cycleCount) {
            Write-ObserverSample $iteration 'retired'
            if ($CollectObserver) {
                [GC]::Collect()
                [GC]::WaitForPendingFinalizers()
                [GC]::Collect()
                Write-ObserverSample $iteration 'collected'
                $null = Get-ProcessSnapshot $iteration 'after-observer-gc' $null
            }
        }
        if ($RetirementBreaks -and $iteration % 200 -eq 0) {
            Measure-RetirementBreak $iteration
        }
        if ($iteration % 20 -eq 0) { Write-Host "Verified $iteration reopen cycles" }
    }
    $idle = Measure-ResidentIdle -Quick:$short -LongIdle:$LongIdle
    $resumes = [Collections.Generic.List[object]]::new()
    if (-not $short) {
        $resumes.Add($idle.recovery)
        Write-Evidence 'recoveries.jsonl' $idle
        for ($iteration = 2; $iteration -le $recoveries; $iteration++) {
            $another = Measure-ResidentIdle -LongIdle:$LongIdle -Round $iteration
            $resumes.Add($another.recovery)
            Write-Evidence 'recoveries.jsonl' $another
            Write-Host "Verified $iteration real idle transitions and recoveries"
        }
    }
    Invoke-ResidentTrial 0 1 'quit'
    Write-ObserverSample $cycleCount 'exit'
    $step = 'summarize'
    $reopen = Measure-ResidentCycles $trials.ToArray() $opened.ToArray() $retired.ToArray()
    $review = [Collections.Generic.List[string]]::new()
    if ($startupFocusChanges) { $review.Add('external_startup_focus_change') }
    foreach ($name in $reopen.review_rising) { $review.Add("sustained_$name") }
    if ($reopen.active_gpu_bytes.max -le 0 -or $reopen.active_gpu_pct.n -eq 0) {
        $review.Add('incomplete_active_gpu_counters')
    }
    if (-not $short -and $null -ne $idle.headless.gpu_committed_bytes -and
        $idle.headless.gpu_committed_bytes -gt $idle.warm.gpu_committed_bytes) {
        $review.Add('gpu_memory_higher_after_suspend')
    }
    $report = [ordered]@{
        status = if ($diagnostic) { 'diagnostic' } elseif ($review.Count) { 'review' } else { 'measured' }
        review = $review.ToArray()
        quick = $Quick.IsPresent
        no_suspend = $NoSuspend.IsPresent
        long_idle = $LongIdle.IsPresent
        no_uia = $NoUia.IsPresent
        snapshot_uia = $SnapshotUia.IsPresent
        trace_observer = $TraceObserver.IsPresent
        read_counts_version = 1
        logical_processors = [Environment]::ProcessorCount
        observer_handle_deltas = if ($TraceObserver) { Measure-ObserverPhases $trials.ToArray() } else { $null }
        observer_apartment = [Threading.Thread]::CurrentThread.GetApartmentState().ToString()
        no_toggle = $NoToggle.IsPresent
        retirement_breaks = $RetirementBreaks.IsPresent
        collect_observer = $CollectObserver.IsPresent
        startup_ms = Measure-Series $launch.ToArray()
        first = Measure-ResidentLatency $first.ToArray()
        reopen = $reopen
        idle = $idle
        recovery_series = if ($recoveries -gt 0) { Measure-RecoverySeries $resumes.ToArray() $recoveries } else { $null }
        clean_exits = $processCount
        startup_focus_changes = $startupFocusChanges
        uia_field_reads = $fieldReads
        uia_tree_reads = $treeReads
    }
    Write-Evidence 'report.json' $report
    if ($review.Count -gt 0) { Write-Warning "Review $($review -join ', ')" }
    Write-Host "Measured $cycleCount reopen cycles and verified $processCount normal exits"
} catch {
    $failure = [ordered]@{
        step = $step
        iteration = $iteration
        exception = $_.Exception.GetType().Name
        script = [IO.Path]::GetFileName($_.InvocationInfo.ScriptName)
        line = $_.InvocationInfo.ScriptLineNumber
        app_exited = if ($null -ne $app) { $app.HasExited } else { $null }
    }
    if ($null -ne $quietFailure) { $failure.quiet = $quietFailure }
    Write-Evidence 'failure.json' $failure
    throw
} finally {
    try {
        if ($null -ne $app) {
            if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(3000) }
            $app.Dispose()
        }
        if ($null -ne $query) { $query.Dispose() }
        if ($null -ne $poll) { $poll.Dispose() }
        if ($null -ne $source) {
            $pointer = [Desktop]::Cursor()
            if ($null -eq $quietFailure -and $null -ne $lastPointer -and $pointer.X -eq $lastPointer.X -and $pointer.Y -eq $lastPointer.Y) {
                [Desktop]::Move($cursor.X, $cursor.Y)
            }
            $source.Dispose()
        }
    } finally { [Desktop]::RestoreCoordinates($previous) }
}

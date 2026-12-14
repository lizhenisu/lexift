using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Windows.Automation

# Use exactly the high-resolution poll timer, focused-field read and latency
# aggregation used for the resident baseline. Keep the timed path independent
# of the matrix's screenshots, correctness waits and diagnostic journal.
function Wait-ContextRows {
    param([IntPtr]$Window, [bool]$Filtered)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ([Desktop]::GetForegroundWindow() -ne $Window) { throw 'lost foreground panel' }
        try { $tree = Read-Controls $Window }
        catch [ElementNotAvailableException] { $tree = @{} }
        if ($tree.ContainsKey($selectionRow) -and $tree.ContainsKey($clipboardRow) -and
            $tree.ContainsKey('panel-search') -and $tree['panel-search'].focused -and
            $tree[$selectionRow].selected -and -not $tree[$clipboardRow].selected -and
            -not $tree[$selectionRow].offscreen -and -not $tree[$clipboardRow].offscreen -and
            $tree[$selectionRow].y -lt $tree[$clipboardRow].y -and
            $tree.ContainsKey('app.settings') -ne $Filtered -and
            $tree.ContainsKey('source-selection') -ne $Filtered -and
            $tree.ContainsKey('source-clipboard') -ne $Filtered -and
            -not $tree.ContainsKey('panel-preview')) { return }
        $poll.Once()
    } while ($timer.ElapsedMilliseconds -lt 3200)
    throw 'dual source result not presented'
}

function Invoke-TimedContext {
    param([int]$Round)
    $script:stage = 'timed-open'
    if ($app.HasExited -or [Lexift.Background.Source]::Free(1,32) -or -not (Test-ResidentMarker 'ready')) {
        throw 'owned shortcut unavailable'
    }
    Wait-TestFocus
    $clock = [Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($PID,$source.Window,32,18)
    do {
        $window = [Desktop]::GetForegroundWindow()
        if ($window -ne $settings -and [Desktop]::Owned($app.Id,$window)) { break }
        if ($clock.ElapsedMilliseconds -gt 3200) { throw 'panel not activated' }
        $poll.Once()
    } while ($true)
    $foreground = $clock.Elapsed.TotalMilliseconds
    Wait-EditableField $window ''
    $editable = $clock.Elapsed.TotalMilliseconds
    Wait-ContextRows $window $false
    $ready = $clock.Elapsed.TotalMilliseconds
    $full = [Desktop]::Client($app.Id,$window)
    if (-not $display.Work.Contains($full) -or [Desktop]::GetDpiForWindow($window) -ne $display.Dpi) {
        throw 'unexpected panel placement'
    }
    $script:stage = 'timed-filter'
    $lookup = [Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Unicode($app.Id,$window,'preview')
    Wait-EditableField $window 'preview'
    $input = $lookup.Elapsed.TotalMilliseconds
    Wait-ContextRows $window $true
    $result = $lookup.Elapsed.TotalMilliseconds
    if ([Desktop]::DwmFlush() -ne 0) { throw 'compositor unavailable' }
    $flush = $lookup.Elapsed.TotalMilliseconds
    $narrow = [Desktop]::Client($app.Id,$window)
    if (-not $display.Work.Contains($narrow) -or $narrow.Height -ge $full.Height -or
        $narrow.Top -ne $full.Top -or $narrow.Left -ne $full.Left) { throw 'filtered geometry changed' }
    $script:stage = 'timed-dismiss'
    [Desktop]::Key($app.Id,$window,32,18)
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    return [ordered]@{
        round=$Round; locale=$locale; dpi=$display.Dpi; synthetic_dual=$true; restored=$true
        foreground_ms=$foreground; editable_ms=$editable; dual_ms=$ready
        input_to_value_ms=$input; input_to_result_ms=$result; input_to_flush_ms=$flush
    }
}

function Test-ContextTiming {
    $script:stage = 'timing-startup'
    $noUia = $false
    $script:fieldReads = 0
    $searchId = [PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'panel-search')
    if (-not [Lexift.Background.Source]::Free(1,32)) { throw 'shortcut already in use' }
    Start-Background -Settings -Language $locale
    $settings = Wait-Window $settingsTitle
    Wait-Controls $settings @('nav-general') | Out-Null
    while (-not (Test-ResidentMarker 'ready')) {
        if ($startTimer.ElapsedMilliseconds -gt 5500) { throw 'profile handshake unavailable' }
        [Threading.Thread]::Sleep(20)
    }
    Wait-KeyState 32 $false
    Set-ContextScene dual
    [Desktop]::Place($app.Id,$settings,$display,810,570)
    Set-TestFocus
    $client = [Desktop]::Client($app.Id,$settings)
    [Desktop]::Move(($client.Left + 20),($client.Top + 20))
    $poll = [Lexift.Resident.Poll]::new()
    try {
        $warm = Invoke-TimedContext 0
        Write-Record 'warmup.jsonl' $warm
        $data = for ($i = 1; $i -le $Samples; ++$i) {
            $trial = Invoke-TimedContext $i
            Write-Record 'trials.jsonl' $trial
            $trial
        }
        $report = @{locale=$locale; dpi=$display.Dpi; synthetic_dual=$true; samples=$Samples}
        foreach ($metric in 'foreground_ms','editable_ms','dual_ms','input_to_value_ms','input_to_result_ms','input_to_flush_ms') {
            $report[$metric] = Measure-Series @($data | ForEach-Object { $_[$metric] })
        }
        Write-Record 'timing.jsonl' $report
    } finally { $poll.Dispose() }
    Set-ContextScene empty
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Quit-FromPanel
}

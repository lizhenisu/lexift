using namespace System.Windows.Automation
using namespace Lexift.Appearance

. (Join-Path $PSScriptRoot '../panel-catalog.ps1')

function Test-ResidentMarker {
    param([string]$Name, [long]$After = 0)
    $file = Join-Path $directory $Name
    if (-not [IO.File]::Exists($file)) { return $false }
    if ($After -gt 0 -and [IO.File]::GetLastWriteTimeUtc($file).Ticks -le $After) { return $false }
    try { $value = [IO.File]::ReadAllText($file) }
    catch [IO.IOException] { return $false }
    if ($value.Length -eq 0) { return $false }
    if ($value -cne [string]$app.Id) { throw 'marker belongs to a different process' }
    return $true
}

function Get-ResidentStamp {
    param([ValidateSet('headless','pages')][string]$Name)
    if (-not (Test-ResidentMarker $Name)) { return 0L }
    return [IO.File]::GetLastWriteTimeUtc((Join-Path $directory $Name)).Ticks
}

function Start-Resident {
    param([int]$Sequence)
    $script:step = 'prepare isolated profile'
    Set-TestProfile 'perf'
    New-Item -ItemType Directory -Path $directory | Out-Null
    $script:dark = $false
    [IO.File]::WriteAllText($configuration, @'
version = 1
language = "en"
theme = "light"
accent = "lavender"
hotkey = "Ctrl+F9"
first_tip_shown = true
show_recent = true
recent_limit = 5
'@)
    $fixture = [Desktop]::Client($PID, $source.Window)
    [Desktop]::Move(($fixture.Left + [int]($fixture.Width / 2)), ($fixture.Top + [int]($fixture.Height / 2)))
    $script:lastPointer = [Desktop]::Cursor()
    Set-TestFocus
    if (-not [Lexift.Background.Source]::Free(2, 0x78)) { throw 'Ctrl+F9 already in use' }
    $inputTick = [Lexift.Resident.Gesture]::LastInputTick()
    $script:step = 'launch process and wait for both entries'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $script:app = New-Launch @('--en')
    $script:child = $app
    do {
        if ($app.HasExited) { throw 'test process exited before startup completed' }
        if (Test-ResidentMarker 'ready') { break }
        if ($clock.ElapsedMilliseconds -gt 10000) { throw 'missing startup marker' }
        $poll.Once()
    } while ($true)
    $duration = $clock.Elapsed.TotalMilliseconds
    if ([Lexift.Background.Source]::Free(2, 0x78)) { throw 'hotkey unavailable after startup' }
    if ([Desktop]::GetForegroundWindow() -ne $source.Window) {
        $foreground = [Desktop]::GetForegroundWindow()
        $pointer = [Desktop]::Cursor()
        $interrupted = [Lexift.Resident.Gesture]::LastInputTick() -ne $inputTick -or
            $pointer.X -ne $lastPointer.X -or $pointer.Y -ne $lastPointer.Y
        Write-Evidence 'focus.jsonl' ([ordered]@{
            launch = $Sequence
            input_changed = $interrupted
            child = [Desktop]::Owned($app.Id, $foreground)
            own = [Desktop]::Owned($PID, $foreground)
            empty = $foreground -eq [IntPtr]::Zero
            visible_child_windows = [Lexift.Lifecycle.Desktop]::Count($app.Id).Visible
        })
        if ($interrupted) { throw 'desktop input changed during startup' }
        # A foreground change outside both test processes while starting a
        # fresh child is recorded separately. Start a new controlled gesture
        # only after verifying that the child has not opened any windows.
        if ([Lexift.Lifecycle.Desktop]::Count($app.Id).Visible -eq 0) {
            $script:startupFocusChanges++
            Set-TestFocus
        }
    }
    Wait-TestFocus
    $sample = Get-ProcessSnapshot $Sequence 'startup' $null
    if ($sample.visible_windows -ne 0) { throw 'startup unexpectedly opened a window' }
    Write-Evidence 'startup.jsonl' ([ordered]@{ launch = $Sequence; ready_ms = $duration })
    return $duration
}

function Wait-EditableField {
    param([IntPtr]$Window, [string]$Expected, [hashtable]$Scope, [System.Collections.IDictionary]$Trace)
    if ($NoUia) { throw 'unexpected UIA field read during native-only test' }
    $timeout = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (-not [Desktop]::Owned($app.Id, $Window) -or [Desktop]::GetForegroundWindow() -ne $Window) {
            throw 'lost foreground panel'
        }
        try {
            $script:fieldReads++
            if ($null -ne $Scope) {
                if (Test-ResidentFieldSnapshot $Scope $Window $Expected) { return }
            } else {
                if ($null -ne $Trace -and !$Trace.Contains('bound')) {
                    $observerRoot = [System.Windows.Automation.AutomationElement]::FromHandle($Window)
                    $Trace.bound = [Lexift.Resident.Gesture]::ObserverHandles()
                    $field = $observerRoot.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $searchId)
                } else {
                    $field = [System.Windows.Automation.AutomationElement]::FromHandle($Window).FindFirst(
                        [System.Windows.Automation.TreeScope]::Descendants, $searchId)
                }
                if ($null -ne $field -and $field.Current.HasKeyboardFocus -and $field.Current.IsEnabled -and
                    -not $field.Current.IsOffscreen -and $field.Current.BoundingRectangle.Width -gt 0 -and
                    $field.GetCurrentPropertyValue([System.Windows.Automation.ValuePattern]::ValueProperty) -ceq $Expected) { return }
            }
        } catch [ElementNotAvailableException] { if ($null -ne $Scope) { $Scope.root=$null } }
        $poll.Once()
    } while ($timeout.ElapsedMilliseconds -lt 4000)
    throw 'focused editable field with expected value not observed'
}

function Wait-ResultRow {
    param([IntPtr]$Window, [string]$Command, [hashtable]$Scope)
    if ($NoUia) { throw 'unexpected UIA result read during native-only test' }
    $timeout = [Diagnostics.Stopwatch]::StartNew()
    do {
        $script:treeReads++
        try {
            if ($null -ne $Scope) { $tree=Read-ResidentResultSnapshot $Scope $Window }
            else { $tree = Read-Controls $Window }
        } catch [ElementNotAvailableException] {
            if ($null -ne $Scope) { $Scope.root=$null }
            $tree = @{}
        }
        $row = $tree[$Command]
        # The theme and multiple-capture pinyin aliases match by subsequence.
        # Check both rows below the exact match, regardless of recency.
        $matchesQuery = if ($Command -eq 'app.quit') {
            $null -ne $row -and $tree.ContainsKey('app.toggle-theme') -and
                $tree.ContainsKey('capture.multiple') -and
                $tree['app.toggle-theme'].y -gt $row.y -and
                $tree['capture.multiple'].y -gt $row.y -and
                $tree['app.toggle-theme'].selected -ne $true -and
                $tree['capture.multiple'].selected -ne $true
        } else {
            !$tree.ContainsKey('app.quit') -and !$tree.ContainsKey('capture.multiple')
        }
        if ($null -ne $row -and $row.enabled -and -not $row.offscreen -and $row.width -gt 0 -and
            $row.height -gt 0 -and $row.selected -ne $false -and -not $tree.ContainsKey('app.settings') -and
            $matchesQuery) {
            return $row
        }
        $poll.Once()
    } while ($timeout.ElapsedMilliseconds -lt 4000)
    throw 'filtered command unavailable'
}

function Wait-SavedTheme {
    param([string]$Theme)
    $timeout = [Diagnostics.Stopwatch]::StartNew()
    # Readers must let the writer atomically replace the old file. Otherwise
    # the benchmark itself could cause a transient Windows sharing violation.
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    do {
        $file = [IO.File]::Open($configuration, 'Open', 'Read', $share)
        try {
            $reader = [IO.StreamReader]::new($file)
            try { $contents = $reader.ReadToEnd() }
            finally { $reader.Dispose() }
        } finally { $file.Dispose() }
        if ($contents.Contains('theme = "' + $Theme + '"') -and $contents.Contains('hotkey = "Ctrl+F9"')) {
            return
        }
        [Threading.Thread]::Sleep(10)
    } while ($timeout.ElapsedMilliseconds -lt 3000)
    throw 'theme or command hotkey not persisted'
}

function Wait-NativePanel {
    param([IntPtr]$Window, [Desktop+Display]$Display, [int[]]$Heights)
    $timeout = [Diagnostics.Stopwatch]::StartNew()
    $allowed = @($Heights | ForEach-Object { $Display.Scale($_) })
    do {
        if ([Desktop]::GetForegroundWindow() -ne $Window) { throw 'lost foreground panel' }
        $client = [Desktop]::Client($app.Id, $Window)
        if ($client.Width -eq $Display.Scale(568) -and $allowed -contains $client.Height -and
            [Desktop]::GetDpiForWindow($Window) -eq $Display.Dpi -and $Display.Work.Contains($client)) {
            if ([Desktop]::DwmFlush() -ne 0) { throw 'compositor sync failed' }
            if ([Lexift.Resident.Gesture]::ShowsTheme($app.Id, $Window, $dark)) { return $client }
        }
        $poll.Once()
    } while ($timeout.ElapsedMilliseconds -lt 4000)
    if ([Desktop]::Owned($app.Id,$Window)) {
        $diagnosis = @{
            expected = $allowed
            dpi = [Desktop]::GetDpiForWindow($Window)
            expected_dpi = $Display.Dpi
            width = $client.Width
            height = $client.Height
            in_work_area = $Display.Work.Contains($client)
        }
        $diagnosis | ConvertTo-Json -Compress | Set-Content -LiteralPath (Join-Path $output 'geometry-failure.json')
    }
    throw 'native panel bounds or background did not reach the expected state'
}

function Open-ResidentPanel {
    param([Desktop+Display]$Display, [System.Collections.IDictionary]$Trial)
    $script:step = 'press verified shortcut'
    if ($app.HasExited -or -not (Test-ResidentMarker 'ready') -or [Lexift.Background.Source]::Free(2, 0x78)) {
        throw 'test process no longer owns a registered shortcut'
    }
    if ([Desktop]::GetForegroundWindow() -ne $source.Window) { throw 'controlled source not focused' }
    $pointer = [Desktop]::Cursor()
    if ($pointer.X -ne $lastPointer.X -or $pointer.Y -ne $lastPointer.Y) { throw 'operator moved the pointer' }
    [Desktop]::Move(($Display.Work.Left + 380), ($Display.Work.Top + 200))
    $script:lastPointer = [Desktop]::Cursor()
    $trace=$TraceObserver -and $Trial.kind -eq 'reopen'
    $stages=$null
    if ($trace) {
        $Trial.observer_handles=[ordered]@{before=[Lexift.Resident.Gesture]::ObserverHandles()}
        $stages=$Trial.observer_handles
    }
    $scope=$null
    $clock = [Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($PID, $source.Window, 0x78, 0x11)
    do {
        $panel = [Desktop]::GetForegroundWindow()
        if ([Desktop]::Owned($app.Id, $panel)) { break }
        if ($clock.ElapsedMilliseconds -gt 5000 -or $app.HasExited) { throw 'hotkey did not show panel' }
        $poll.Once()
    } while ($true)
    $Trial.foreground_ms = $clock.Elapsed.TotalMilliseconds
    if ($trace) { $Trial.observer_handles.foreground=[Lexift.Resident.Gesture]::ObserverHandles() }
    if ($NoUia) {
        $script:step = 'observe native panel without UIA'
        if ($trace) { $stages.bound=[Lexift.Resident.Gesture]::ObserverHandles() }
        $client = Wait-NativePanel $panel $Display @($panelInitialHeight)
        $Trial.native_frame_ms = $clock.Elapsed.TotalMilliseconds
    } else {
        $script:step = 'observe editable panel'
        if ($SnapshotUia) { $scope=@{owner=$app.Id;window=$panel;root=$null;trace=$stages} }
        Wait-EditableField $panel '' $scope $stages
        $Trial.editable_ms = $clock.Elapsed.TotalMilliseconds
        $client = [Desktop]::Client($app.Id, $panel)
    }
    if (-not $Display.Work.Contains($client) -or [Desktop]::GetDpiForWindow($panel) -ne $Display.Dpi) {
        throw 'panel missed target display or DPI'
    }
    if ($trace) { $Trial.observer_handles.editable=[Lexift.Resident.Gesture]::ObserverHandles() }
    $script:step = 'verify search text and filtered command'
    $quit = $Trial.kind -eq 'quit'
    if ($NoToggle -and -not $quit) {
        if ($null -ne $scope) { $scope.root=$null }
        return [pscustomobject]@{ Window = $panel }
    }
    $text = if ($quit) { 'quit' } else { 'theme' }
    $id = if ($quit) { 'app.quit' } else { 'app.toggle-theme' }
    $lookupFields=$fieldReads
    $lookupTrees=$treeReads
    $lookup = [Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Unicode($app.Id, $panel, $text)
    if ($NoUia) {
        # Verified independently by the application catalog regression test.
        $heights = if ($quit) { @(280) } else { @(176) }
        $visible = Wait-NativePanel $panel $Display $heights
        $Trial.input_to_flush_ms = $lookup.Elapsed.TotalMilliseconds
        $row = @{ x = 0; y = $Display.Scale(72); width = $visible.Width; height = $Display.Scale(48) }
        return [pscustomobject]@{ Window = $panel; Row = $row; Client = $visible }
    }
    Wait-EditableField $panel $text $scope
    $Trial.hotkey_to_value_ms = $clock.Elapsed.TotalMilliseconds
    $Trial.input_to_value_ms = $lookup.Elapsed.TotalMilliseconds
    $row = Wait-ResultRow $panel $id $scope
    $Trial.input_to_result_ms = $lookup.Elapsed.TotalMilliseconds
    if ([Desktop]::DwmFlush() -ne 0) { throw 'compositor sync failed' }
    $Trial.input_to_flush_ms = $lookup.Elapsed.TotalMilliseconds
    $Trial.lookup_field_reads=$fieldReads-$lookupFields
    $Trial.lookup_tree_reads=$treeReads-$lookupTrees
    # Release the per-open reference before the independent full reread.
    if ($null -ne $scope) { $scope.root=$null }
    $visible = [Desktop]::Client($app.Id, $panel)
    if ($visible.Height -ge $client.Height -or -not $Display.Work.Contains($visible)) {
        throw 'filtered panel geometry did not follow results'
    }
    $observation = [Diagnostics.Stopwatch]::StartNew()
    Wait-EditableField $panel $text
    $Trial.field_read_ms = $observation.Elapsed.TotalMilliseconds
    $observation.Restart()
    $row = Wait-ResultRow $panel $id
    $Trial.tree_read_ms = $observation.Elapsed.TotalMilliseconds
    return [pscustomobject]@{ Window = $panel; Row = $row; Client = $visible }
}

function Invoke-ResidentTrial {
    param([int]$Round, [int]$Screen, [string]$Kind)
    $display = $displays[$Screen]
    $trial = [ordered]@{
        round = $Round
        kind = $Kind
        display = if ($display.Primary) { 'primary' } else { 'secondary' }
        dpi = $display.Dpi
        snapshot_uia = $SnapshotUia.IsPresent
    }
    $beforeFields=$fieldReads
    $beforeTrees=$treeReads
    $trace=$TraceObserver -and $Kind -eq 'reopen'
    $view = Open-ResidentPanel $display $trial
    if ($trace) { $trial.observer_handles.verified=[Lexift.Resident.Gesture]::ObserverHandles() }
    $panel = $view.Window
    if ($Kind -eq 'quit') {
        $script:step = 'exit from command panel'
        [Desktop]::Key($app.Id, $panel, 13, 0)
        Confirm-Exit
        $script:child = $null
        if (-not [Lexift.Background.Source]::Free(2, 0x78)) { throw 'hotkey retained after exit' }
        $trial.field_reads=$fieldReads-$beforeFields
        $trial.tree_reads=$treeReads-$beforeTrees
        Write-Evidence 'quit.jsonl' $trial
        return
    }
    $active = Get-ProcessSnapshot $Round "$Kind-open" $null
    if ($active.visible_windows -ne 1) { throw 'expected exactly one visible panel' }
    if (-not $NoToggle) {
        $script:step = 'observe theme command on screen and disk'
        $x = $view.Client.Left + $view.Row.x + [int]($view.Row.width / 2)
        $y = $view.Client.Top + $view.Row.y + [int]($view.Row.height / 2)
        $trial.click_to_theme_ms = [Lexift.Resident.Gesture]::ClickToTheme($app.Id, $panel, $x, $y, $dark, $poll)
        $script:lastPointer = [pscustomobject]@{ X = $x; Y = $y }
        $script:dark = -not $dark
        $theme = if ($dark) { 'dark' } else { 'light' }
        Wait-SavedTheme $theme
        $script:step = 'clear query'
        [Desktop]::Key($app.Id, $panel, 27, 0)
        if ($NoUia) { $null = Wait-NativePanel $panel $display @($panelInitialHeight) }
        else { Wait-EditableField $panel '' }
    }
    $script:step = 'restore source'
    if ($trace) { $trial.observer_handles.dismiss=[Lexift.Resident.Gesture]::ObserverHandles() }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($app.Id, $panel, 27, 0)
    do {
        if ([Desktop]::GetForegroundWindow() -eq $source.Window -and -not [Desktop]::Owned($app.Id, $panel)) {
            break
        }
        if ($clock.ElapsedMilliseconds -gt 3500 -or $app.HasExited) { throw 'panel did not return focus to source' }
        $poll.Once()
    } while ($true)
    $trial.dismiss_to_source_ms = $clock.Elapsed.TotalMilliseconds
    $script:lastClose = [Diagnostics.Stopwatch]::StartNew()
    [Threading.Thread]::Sleep(75)
    $closed = Get-ProcessSnapshot $Round "$Kind-retired" $null
    if ($closed.visible_windows -ne 0 -or [Desktop]::GetForegroundWindow() -ne $source.Window) {
        throw 'panel did not retire or focus moved again'
    }
    if ($trace) { $trial.observer_handles.retired=[Lexift.Resident.Gesture]::ObserverHandles() }
    $trial.field_reads=$fieldReads-$beforeFields
    $trial.tree_reads=$treeReads-$beforeTrees
    Write-Evidence 'trials.jsonl' $trial
    if ($Kind -eq 'reopen') {
        $opened.Add($active)
        $retired.Add($closed)
    }
    return $trial
}

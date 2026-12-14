# These are the documented M1 outer dimensions in DIPs. Compare both the
# window's report and actual Win32 geometry to a separately computed layout.
function Test-Placement([string]$Role, [IntPtr]$Handle, [string]$Display, [string]$Name) {
    $spec = switch ($Role) {
        'Panel'    { @(568, 92, 0.23) }
        'Settings' { @(540, 260, 0.5) }
        'Hint'     { @(288, 72, 0.88) }
    }
    $screen = [Windows.Forms.Screen]::FromHandle($Handle)
    $work = $screen.WorkingArea
    $dpi = [ShellProbe]::GetDpiForWindow($Handle)
    $scale = $dpi / 96
    $width = [Math]::Min([int][Math]::Round($spec[0] * $scale, [MidpointRounding]::AwayFromZero), $work.Width)
    $height = [Math]::Min([int][Math]::Round($spec[1] * $scale, [MidpointRounding]::AwayFromZero), $work.Height)
    $left = $work.Left + [int][Math]::Floor(($work.Width - $width) / 2)
    $top = $work.Top + [int][Math]::Round(($work.Height - $height) * $spec[2], [MidpointRounding]::AwayFromZero)
    $expected = @($left, $top, $width, $height)
    $outer = [ShellProbe]::Rect($Handle)
    $client = [ShellProbe]::Client($Handle)
    $native = @($outer.Left, $outer.Top, ($outer.Right - $outer.Left), ($outer.Bottom - $outer.Top))
    $state = Invoke-Probe "status $($Role.ToLowerInvariant())"
    $placed = $screen.Primary -eq ($Display -eq 'primary') -and $state.dpi -eq $dpi -and $state.scale -eq $scale -and
        ($expected -join ',') -eq ($native -join ',') -and ($state.bounds -join ',') -eq ($native -join ',') -and
        [Math]::Round($state.viewport[0] * $scale) -eq $client.Right -and
        [Math]::Round($state.viewport[1] * $scale) -eq $client.Bottom
    Add-Check "$Name.geometry" $placed @{
        expected = $expected; native = $native; reported = $state.bounds
        dpi = $dpi; scale = $state.scale; client = @($client.Right, $client.Bottom); viewport = $state.viewport
        primary = $screen.Primary
    }
    $preserved = switch ($Role) {
        'Panel'    { $state.active -and $state.focused -and $state.chars -eq 1 }
        'Hint'     { !$state.active -and !$events.Activated($Handle) -and [ShellProbe]::GetForegroundWindow() -eq $sourceWindow.Handle }
        'Settings' { $state.active }
    }
    Add-Check "$Name.owner" ($preserved -and $state.visible -and (Find-ProbeWindow $Role) -eq $Handle)
    Test-Role $Role $Handle $Name
    return $dpi
}

function Test-RoundTrip {
    foreach ($role in 'Panel', 'Settings', 'Hint') {
        $handle = Open-ProbeWindow $role 'primary' "dpi.$role.new"
        if ($role -eq 'Panel') {
            # A stateful field must survive both WM_DPICHANGED transitions.
            [ShellProbe]::Chord($handle, $probe.Id, 55)
            Wait-Events 150
        }
        $first = Test-Placement $role $handle 'primary' "dpi.$role.start"
        $null = Invoke-Probe "move $($role.ToLowerInvariant()) secondary"
        Wait-Events 250
        Save-WindowFrame $handle "dpi.$role.secondary"
        $second = Test-Placement $role $handle 'secondary' "dpi.$role.secondary"
        $null = Invoke-Probe "move $($role.ToLowerInvariant()) primary"
        Wait-Events 250
        Save-WindowFrame $handle "dpi.$role.return"
        $last = Test-Placement $role $handle 'primary' "dpi.$role.return"
        Add-Check "dpi.$role.roundTrip" ($first -eq $last -and 120 -in @($first, $second) -and 96 -in @($first, $second))
        Close-ProbeWindow $role
    }
}

function Get-Control([IntPtr]$Handle, [string]$Name) {
    # AccessKit initializes on demand. Re-read the provider after each action.
    $root = [Windows.Automation.AutomationElement]::FromHandle($Handle)
    $named = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty, $Name)
    return $root.FindFirst([Windows.Automation.TreeScope]::Descendants, $named)
}

function Test-Controls {
    $panel = Open-ProbeWindow 'Panel' 'primary' 'keyboard.panel'
    $searchName = if ($English) { 'Search commands' } else { '搜索命令' }
    Wait-Condition { $null -ne (Get-Control $panel $searchName) }
    $edit = (Get-Control $panel $searchName).Current
    Add-Check 'keyboard.search' ($edit.ControlType -eq [Windows.Automation.ControlType]::Edit -and $edit.HasKeyboardFocus -and $edit.IsEnabled) @{
        edit = $edit.ControlType -eq [Windows.Automation.ControlType]::Edit
        focused = $edit.HasKeyboardFocus
        enabled = $edit.IsEnabled
    }
    Close-ProbeWindow 'Panel'
    $window = Open-ProbeWindow 'Settings' 'secondary' 'keyboard.settings'
    Wait-Condition { $null -ne (Get-Control $window 'English') }
    $zh = (Get-Control $window '简体中文').Current
    $en = (Get-Control $window 'English').Current
    Add-Check 'keyboard.buttons' ($zh.ControlType -eq [Windows.Automation.ControlType]::Button -and
        $en.ControlType -eq [Windows.Automation.ControlType]::Button -and $zh.IsEnabled -and $en.IsEnabled)
    foreach ($language in '简体中文', 'English') {
        [ShellProbe]::Chord($window, $probe.Id, 9)
        Wait-Events 120
        $tag = if ($language -eq 'English') { 'en' } else { 'zh-CN' }
        Save-WindowFrame $window "keyboard.tab.$tag"
        Add-Check "keyboard.tab.$tag" (Get-Control $window $language).Current.HasKeyboardFocus
        [ShellProbe]::Chord($window, $probe.Id, 13)
        Wait-Events 150
        Add-Check "keyboard.enter.$tag" ((Invoke-Probe 'status settings').language -eq $tag)
    }
    # The preceding two eligible windows are this settings window and the
    # owned source fixture. Never send another key if one of them loses focus.
    [ShellProbe]::Chord($window, $probe.Id, 18, 9)
    Wait-Events 400
    Add-Check 'keyboard.altTabOut' ([ShellProbe]::GetForegroundWindow() -eq $sourceWindow.Handle)
    [ShellProbe]::Chord($sourceWindow.Handle, $PID, 18, 9)
    Wait-Events 400
    Add-Check 'keyboard.altTabBack' ([ShellProbe]::GetForegroundWindow() -eq $window -and
        (Invoke-Probe 'status settings').language -eq 'en')
    $target = (Get-Control $window '简体中文').Current.BoundingRectangle
    [ShellProbe]::ClickFixture($window, $probe.Id, ($target.X + $target.Width / 2), ($target.Y + $target.Height / 2))
    Wait-Events 180
    Add-Check 'keyboard.pointer' ((Invoke-Probe 'status settings').language -eq 'zh-CN')
    Save-WindowFrame $window 'keyboard.pointer'
    Close-ProbeWindow 'Settings'
}

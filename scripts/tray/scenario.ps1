using namespace System.Windows.Automation
using namespace Lexift.Appearance
using namespace Lexift.TrayTest

function Write-Step {
    param([string]$Name, [hashtable]$Details)
    Write-Record 'events.jsonl' ([ordered]@{
        profile = $profileId
        locale = $locale
        round = $round
        elapsedMs = $clock.ElapsedMilliseconds
        action = $Name
        checks = $Details
    })
}

function Assert-Background {
    $script:stage = 'background'
    [Threading.Thread]::Sleep(110)
    if ($app.HasExited -or [TrayProbe]::Host($app.Id) -ne $trayHost -or
        [Desktop]::Find($app.Id, 'Lexift Next') -ne [IntPtr]::Zero -or
        [Desktop]::Find($app.Id, $settingsTitle) -ne [IntPtr]::Zero) { throw 'unexpected background state' }
}

function Save-TestSurface {
    param([IntPtr]$Window, [ValidateSet('tip', 'guide', 'menu')][string]$Surface, [string]$Stem)
    $script:stage = "$Surface-capture"
    $shield = [IntPtr]::Zero
    try {
        # A visible UIA tree can precede the compositor's final frame.
        # Hold a neutral backing through the opening animation as well as
        # the shared helper's pre/post checks. Never capture through a gap.
        $bounds = [Desktop]::Client($app.Id, $Window)
        $shield = [Desktop]::Backdrop($Window, $bounds)
        [Threading.Thread]::Sleep(350)
        [void][Desktop]::DwmFlush()
        [Desktop]::EnsureClear($app.Id, $Window, $bounds)
        if (-not [TrayProbe]::Shielded($Window, $shield, $bounds)) {
            Write-Step $stage @{ captured = $false; reason = 'backdrop' }
            return $false
        }
        Save-Client $Window $Stem | Out-Null
        Write-Step $stage @{ captured = $true; dpi = [Desktop]::GetDpiForWindow($Window) }
        return $true
    } catch {
        if ($_.Exception.GetBaseException().Message -cne 'another window obscures the capture') { throw }
        Write-Step $stage @{ captured = $false; reason = 'occluded' }
        return $false
    } finally { if ($shield -ne [IntPtr]::Zero) { [Desktop]::Release($shield) } }
}

function Start-Background {
    $script:stage = 'launch'
    $proc = [Diagnostics.Process]::new()
    $proc.StartInfo.FileName = $executable
    $proc.StartInfo.WorkingDirectory = $root
    $proc.StartInfo.UseShellExecute = $false
    $proc.StartInfo.CreateNoWindow = $true
    $proc.StartInfo.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    foreach ($arg in '--test-profile', $profileId, "--$locale") { $proc.StartInfo.ArgumentList.Add($arg) }
    $fixture = [Desktop]::Client($PID,$source.Window)
    [Desktop]::Move(($fixture.Left+30),($fixture.Top+20))
    $launcher = [Desktop]::PrepareLaunch()
    try {
        if (-not $source.Active()) { throw 'controlled source unavailable' }
    } finally { [Desktop]::Release($launcher) }
    $previousForeground = [Desktop]::GetForegroundWindow()
    if ($previousForeground -ne $source.Window) { throw 'initial foreground guard failed' }
    if (-not $proc.Start()) { throw 'child launch failed' }
    $script:app = $proc
    $script:stage = 'passive-tip'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw 'child ended before tip' }
        $window = [Desktop]::Find($app.Id, 'Lexift Next')
        if ($window -ne [IntPtr]::Zero) { break }
        [Threading.Thread]::Sleep(25)
    } while ($timer.ElapsedMilliseconds -lt 7000)
    if (-not [TrayProbe]::IsPassiveHint($app.Id, $window)) { throw 'missing tip or incorrect native styles' }
    if ([Desktop]::GetForegroundWindow() -ne $previousForeground) { throw 'foreground changed on launch' }
    $started = $timer.ElapsedMilliseconds
    $script:trayHost = [TrayProbe]::Host($app.Id)
    if ($trayHost -eq [IntPtr]::Zero) { throw 'hidden notification host missing' }
    $script:stage = 'tip-status'
    $tree = Wait-Controls $window @('tip-status')
    $ready = if ($locale -eq 'zh') { 'Lexift Next 已就绪' } else { 'Lexift Next is ready' }
    $script:hotkeyActive = $tree['tip-status'].name -ceq $ready
    if ($Conflict) {
        $expected = if ($locale -eq 'zh') { '面板快捷键已被占用' } else { 'Panel shortcut already in use' }
        if ($tree['tip-status'].name -cne $expected) { throw 'tip failed to identify conflict' }
    }
    $stem = if ($Conflict) { "$locale-conflict-tip" } else { "$locale-tip" }
    if (Save-TestSurface $window 'tip' $stem) { $script:tipImages++ }
    $script:stage = 'tip-dismiss'
    while ([Desktop]::Owned($app.Id, $window)) {
        if ([Desktop]::GetForegroundWindow() -ne $previousForeground) { throw 'foreground changed during tip' }
        if ($timer.ElapsedMilliseconds - $started -gt 7000) { throw 'tip did not dismiss' }
        [Threading.Thread]::Sleep(35)
    }
    $duration = $timer.ElapsedMilliseconds - $started
    if ($duration -lt 4300) { throw 'tip dismissed too early' }
    $script:stage = 'tip-saved'
    $config = [IO.File]::ReadAllText((Join-Path $profileDir 'config.toml'))
    if ($config -cnotmatch '(?m)^first_tip_shown = true\r?$' -or
        -not $config.Contains('hotkey = "' + $shortcut + '"')) { throw 'tip or binding not persisted' }
    Assert-Background
    Write-Step 'tip' @{ appearedMs = $started; durationMs = $duration; foregroundUnchanged = $true; persisted = $true }
}

function Test-Panel {
    param([string]$Source)
    $script:stage = "panel-$Source"
    $panel = Wait-Window 'Lexift Next'
    $tree = Wait-Controls $panel @('panel-search')
    # Verify real keyboard input as well as focus metadata. Escape clears a
    # populated search first, then a second Escape closes the empty panel.
    $query = if ($locale -eq 'zh') { '设置' } else { 'Settings' }
    [Desktop]::Unicode($app.Id, $panel, $query)
    $condition = [PropertyCondition]::new([AutomationElement]::AutomationIdProperty, 'panel-search')
    foreach ($expected in $query, '') {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do {
            $field = [AutomationElement]::FromHandle($panel).FindFirst([TreeScope]::Descendants, $condition)
            if ($null -ne $field -and $field.GetCurrentPropertyValue([ValuePattern]::ValueProperty) -ceq $expected) { break }
            if ($timer.ElapsedMilliseconds -gt 1800) { throw 'panel search input mismatch' }
            [Threading.Thread]::Sleep(30)
        } while ($true)
        Send-Key $panel 0x1b
    }
    Wait-Window 'Lexift Next' -Closed
    Assert-Background
    Write-Step 'panel' @{ source = $Source; focused = $tree['panel-search'].focused; input = $true; dismissed = $true }
}

function Test-TrayRound {
    Invoke-Notification 'left'
    Test-Panel 'icon'
    Select-Command (Open-Popup 'right') 1
    Test-Panel 'menu'
    Select-Command (Open-Popup 'keyboard') 0
    Assert-Background
    Test-Guide
    Select-Command (Open-Popup 'right') 2
    $script:stage = 'settings'
    $settings = Wait-Window $settingsTitle
    Wait-Controls $settings @('nav-shortcuts') | Out-Null
    if ($Conflict -and $round -eq 1) { Test-Recovery $settings }

    Select-Command (Open-Popup 'keyboard') 2 -Keyboard
    $script:stage = 'settings-reuse'
    $again = Wait-Window $settingsTitle
    if ($again -ne $settings) { throw 'duplicate settings window' }
    Wait-Controls $again @('nav-shortcuts') | Out-Null
    Test-Guide $again
    $script:stage = 'close-settings'
    Send-Key $again 0x73 0x12
    Wait-Window $settingsTitle -Closed
    Assert-Background
    Write-Step 'settings' @{ reused = $true; background = $true }
}

function Stop-Background {
    Select-Command (Open-Popup 'right') 4 -Keyboard:($locale -eq 'en')
    $script:stage = 'quit'
    if (-not $app.WaitForExit(6000) -or $app.ExitCode -ne 0) { throw 'tray quit failed' }
    Write-Step 'quit' @{ exitCode = $app.ExitCode }
    if ($Conflict) { Test-Released }
}

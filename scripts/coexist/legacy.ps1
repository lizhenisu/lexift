using namespace Lexift.Appearance
using namespace Lexift.TrayTest
using namespace Lexift.Coexist
using namespace System.Windows.Automation

$script:pairOverflow = [IntPtr]::Zero

function Close-PairOverflow {
    if ($pairOverflow -eq [IntPtr]::Zero) { return }
    # Explorer may leave its flyout open after selecting a Slint popup.
    # Only collapse the exact flyout expanded for this notification.
    $active = [TrayProbe]::Shell($true)
    if ($active -eq [IntPtr]::Zero) { $script:pairOverflow = [IntPtr]::Zero; return }
    if ($active -ne $pairOverflow) { throw 'notification overflow changed' }
    $shell = [TrayProbe]::Shell($false)
    if ($shell -eq [IntPtr]::Zero) { throw 'notification area unavailable' }
    $rootNode = [AutomationElement]::FromHandle($shell)
    $names = [OrCondition]::new(
        [PropertyCondition]::new([AutomationElement]::NameProperty,'显示隐藏的图标'),
        [PropertyCondition]::new([AutomationElement]::NameProperty,'Show hidden icons'))
    foreach ($button in $rootNode.FindAll([TreeScope]::Descendants,$names)) {
        $info = $button.Current
        $bounds = $info.BoundingRectangle
        if ($info.IsOffscreen -or -not $info.IsEnabled -or $bounds.IsEmpty -or
            $info.ProcessId -ne [TrayProbe]::ProcessId($shell) -or
            -not [TrayProbe]::Hit($shell,($bounds.Left+$bounds.Width/2),($bounds.Top+$bounds.Height/2))) { continue }
        $pattern = $null
        if (-not $button.TryGetCurrentPattern([InvokePattern]::Pattern,[ref]$pattern)) { continue }
        if ([TrayProbe]::Shell($true) -eq $active) { $pattern.Invoke() }
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do {
            if ([TrayProbe]::Shell($true) -eq [IntPtr]::Zero) {
                $script:pairOverflow = [IntPtr]::Zero
                Write-Step 'overflow-closed' @{own_flyout=$true}
                return
            }
            [Threading.Thread]::Sleep(40)
        } while ($timer.ElapsedMilliseconds -lt 1000)
        break
    }
    throw 'notification overflow did not close'
}

function Find-LegacyNotification {
    $bounds = [LegacyTray]::Bounds($legacy.Id,$legacyHost)
    if ($bounds.Width -lt 1 -or $bounds.Height -lt 1) { return }
    $x = $bounds.Left + [int]($bounds.Width / 2)
    $y = $bounds.Top + [int]($bounds.Height / 2)
    foreach ($hidden in $false,$true) {
        $surface = [TrayProbe]::Shell($hidden)
        if (-not [TrayProbe]::Hit($surface,$x,$y)) { continue }
        $shellNode = [AutomationElement]::FromHandle($surface)
        $buttons = $shellNode.FindAll([TreeScope]::Descendants,[PropertyCondition]::new(
            [AutomationElement]::ClassNameProperty,'SystemTray.NormalButton'))
        foreach ($button in $buttons) {
            $info = $button.Current
            $b = $info.BoundingRectangle
            if ($info.IsOffscreen -or -not $info.IsEnabled -or $b.IsEmpty -or
                $info.ProcessId -ne [TrayProbe]::ProcessId($surface) -or
                -not [TrayProbe]::SameBounds($bounds,$b.Left,$b.Top,$b.Right,$b.Bottom)) { continue }
            if ($info.Name.Trim() -cne 'Lexift') { return }
            return @{bounds=$bounds; shell=$surface; x=$x; y=$y; overflow=$hidden}
        }
    }
}

function Invoke-LegacyIcon {
    param([switch]$Right)
    $script:stage = 'legacy-icon'
    $last = $null
    $opened = $false
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($legacy.HasExited) { throw 'legacy exited before notification' }
        try { $icon = Find-LegacyNotification }
        catch [ElementNotAvailableException] { $icon = $null }
        if ($null -ne $icon) {
            if ($null -ne $last -and $last.bounds.Equals($icon.bounds) -and $last.shell -eq $icon.shell) {
                if ($opened -and $icon.overflow) { $script:pairOverflow = $icon.shell }
                [LegacyTray]::Press($legacy.Id,$legacyHost,$icon.shell,$icon.bounds,$Right.IsPresent)
                Write-Step 'legacy-icon' @{right=$Right.IsPresent; overflow=$icon.overflow; shell_verified=$true}
                return
            }
            [Desktop]::Move($icon.x,$icon.y)
        } elseif (-not $opened -and $timer.ElapsedMilliseconds -gt 300 -and
            [TrayProbe]::Shell($true) -eq [IntPtr]::Zero) {
            Show-Overflow
            $opened = $true
        }
        $last = $icon
        [Threading.Thread]::Sleep(75)
    } while ($timer.ElapsedMilliseconds -lt 5200)
    throw 'controlled legacy icon unavailable'
}

function Wait-LegacyWindow {
    param(
        [ValidateSet('Guide','Menu','Settings','Annotation')][string]$Role,
        [switch]$Closed
    )
    $script:stage = "legacy-window-$Role"
    $title = switch ($Role) {
        Settings { 'Lexift Settings' }
        Annotation { 'Lexift Annotation Preview' }
        default { 'Lexift' }
    }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($legacy.HasExited) { throw 'legacy exited before expected window transition' }
        $window = [Desktop]::Find($legacy.Id,$title)
        if ($Closed) {
            if ($window -eq [IntPtr]::Zero) { return }
        } elseif ($window -ne [IntPtr]::Zero -and [LegacyTray]::IsOwnedRole($legacy.Id,$window,($Role -eq 'Settings'))) {
            if ($Role -eq 'Annotation' -or [Desktop]::GetForegroundWindow() -eq $window) {
                $client = [Desktop]::Client($legacy.Id,$window)
                $dpi = [Desktop]::GetDpiForWindow($window)
                $guide = $Role -eq 'Guide'
                # Legacy menu and guide both have the caption "Lexift". Do
                # not send menu commands to the larger usage guide.
                if ($Role -notin 'Guide','Menu' -or ($client.Width * 96 / $dpi -gt 510) -eq $guide) {
                    Write-Step "legacy-$Role" @{width=$client.Width; height=$client.Height; dpi=$dpi; role_ok=$true}
                    return $window
                }
            }
        }
        [Threading.Thread]::Sleep(30)
    } while ($timer.ElapsedMilliseconds -lt 6800)
    throw 'legacy window or role mismatch'
}

function Save-LegacyClient {
    param([IntPtr]$Window,[ValidateSet('Guide','Settings','Menu')][string]$Role)
    # The existing capture API scopes all title and pixel reads to $app.
    # Limit its local binding to the fixture and shield all translucent edges.
    $app = $legacy
    $script:stage = "legacy-capture-$Role"
    [Threading.Thread]::Sleep(300)
    $client = [Desktop]::Client($app.Id,$Window)
    $back = [Desktop]::Backdrop($Window,$client)
    try {
        if ($Role -eq 'Menu') { [LegacyTray]::BackMenu($app.Id,$Window,$back) }
        [Threading.Thread]::Sleep(75)
        [void][Desktop]::DwmFlush()
        [Desktop]::EnsureClear($app.Id,$Window,$client)
        if (-not [TrayProbe]::Shielded($Window,$back,$client)) { throw 'incomplete client backing' }
        $state = if ($legacyKey) { 'active' } else { 'conflict' }
        Save-Client $Window "$order-legacy-$Role-$state" | Out-Null
    } finally { [Desktop]::Release($back) }
}

function Invoke-LegacyMenu {
    param([ValidateSet('Settings','Quit','Cancel')][string]$Command,[switch]$Capture)
    if ([Desktop]::Find($legacy.Id,'Lexift') -ne [IntPtr]::Zero) { throw 'guide or menu already open' }
    Invoke-LegacyIcon -Right
    $menu = Wait-LegacyWindow Menu
    [Threading.Thread]::Sleep(180)
    if ($Capture) { Save-LegacyClient $menu Menu }
    $script:stage = "legacy-menu-$Command"
    $keys = switch ($Command) {
        Settings { 36,40,13 } # Home, Down, Enter
        Quit { 35,13 }       # End, Enter
        Cancel { 27 }
    }
    foreach ($key in $keys) {
        [Desktop]::Key($legacy.Id,$menu,$key,0)
        [Threading.Thread]::Sleep(65)
    }
    if ($Command -ne 'Quit') { Wait-LegacyWindow Menu -Closed }
}

function Test-LegacyWindows {
    Invoke-LegacyIcon
    $guide = Wait-LegacyWindow Guide
    Save-LegacyClient $guide Guide
    [Desktop]::Close($legacy.Id,$guide)
    Wait-LegacyWindow Guide -Closed
    Close-PairOverflow
    Invoke-LegacyMenu Cancel
    Close-PairOverflow
    Invoke-LegacyMenu Settings -Capture
    $window = Wait-LegacyWindow Settings
    Save-LegacyClient $window Settings
    [Desktop]::Close($legacy.Id,$window)
    Wait-LegacyWindow Settings -Closed
    Close-PairOverflow
    Write-Step 'legacy-guide-menu-settings' @{successful=$true}
}

function Test-LegacyKey {
    $script:stage = 'legacy-key'
    if ($legacy.HasExited -or -not $legacyKey -or [Lexift.Background.Source]::Free(1,65)) {
        throw 'unverified annotation shortcut'
    }
    Set-TestFocus
    [Desktop]::Key($PID,$source.Window,65,18)
    $toolbar = Wait-LegacyWindow Annotation
    [Threading.Thread]::Sleep(140)
    if ($null -ne $app -and [Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero) {
        throw 'next responded to the legacy key'
    }
    $front = [Desktop]::GetForegroundWindow()
    if ($front -eq $source.Window) { [Desktop]::Key($PID,$front,65,18) }
    elseif ([Desktop]::Owned($legacy.Id,$front)) { [Desktop]::Key($legacy.Id,$front,65,18) }
    else { throw 'unexpected foreground during annotation' }
    Wait-LegacyWindow Annotation -Closed
    if ([Desktop]::Owned($legacy.Id,$toolbar)) { throw 'old toolbar survived dismissal' }
    Write-Step 'legacy-hotkey' @{key='Alt+A'; real_toolbar=$true; retired=$true}
}

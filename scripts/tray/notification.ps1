using namespace System.Windows.Automation
using namespace Lexift.Appearance
using namespace Lexift.TrayTest

# Never enumerate the desktop or log a foreign accessibility tree. Explorer may
# return the overflow chevron rectangle for a notification that is still hidden.
function Test-IconName {
    param([string]$Name, [string]$Locale)
    $title = if ($Locale -eq 'zh') { '打开快捷面板' } else { 'Open command panel' }
    $tip = ($Name -replace '\s+', ' ').Trim()
    # Windows 11 can join the original and updated tooltips into one UIA name.
    $prefix = "Lexift Next $title "
    if ($tip.StartsWith($prefix + 'Lexift Next ')) { $tip = $tip.Substring($prefix.Length) }
    return $tip -ceq "Lexift Next $title" -or $tip -ceq "Lexift Next $title $shortcut"
}

function Test-IconNode {
    param([AutomationElement]$Node, $Bounds, [IntPtr]$Surface)
    if ($null -eq $Node) { return $false }
    $info = $Node.Current
    if ($info.ProcessId -ne [TrayProbe]::ProcessId($Surface) -or
        $info.ClassName -cne 'SystemTray.NormalButton' -or
        $info.IsOffscreen -or -not $info.IsEnabled -or
        -not (Test-IconName $info.Name $locale)) { return $false }
    $b = $info.BoundingRectangle
    return [TrayProbe]::SameBounds($Bounds, $b.Left, $b.Top, $b.Right, $b.Bottom)
}

function Find-Notification {
    $rect = [TrayProbe]::Registered($app.Id, $trayHost)
    $script:iconChecks = @{ registered = $rect.Width -gt 0; overflow = [TrayProbe]::Shell($true) -ne [IntPtr]::Zero }
    if ($rect.Width -le 0 -or $rect.Height -le 0) { return }
    $x = [int]($rect.Left + $rect.Width / 2)
    $y = [int]($rect.Top + $rect.Height / 2)
    foreach ($overflow in $false, $true) {
        $surface = [TrayProbe]::Shell($overflow)
        if (-not [TrayProbe]::Hit($surface, $x, $y)) { continue }
        $iconChecks.hit = $true
        $iconChecks.hitOverflow = $overflow
        $element = [AutomationElement]::FromPoint([Windows.Point]::new($x, $y))
        $iconChecks.explorerPoint = $element.Current.ProcessId -eq [TrayProbe]::ProcessId($surface)
        $rootNode = [AutomationElement]::FromHandle($surface)
        $buttons = $rootNode.FindAll([TreeScope]::Descendants, [PropertyCondition]::new(
            [AutomationElement]::ClassNameProperty, 'SystemTray.NormalButton'))
        foreach ($button in $buttons) {
            $b = $button.Current.BoundingRectangle
            if (-not [TrayProbe]::SameBounds($rect, $b.Left, $b.Top, $b.Right, $b.Bottom)) { continue }
            $iconChecks.registeredNode = $true
            $iconChecks.targetName = Test-IconName $button.Current.Name $locale
            $iconChecks.expectedApp = $button.Current.Name.StartsWith('Lexift Next')
            $iconChecks.nodeVisible = -not $button.Current.IsOffscreen
            if ($iconChecks.explorerPoint -and (Test-IconNode $button $rect $surface)) {
                return [pscustomobject]@{
                    Bounds = $rect; X = $x; Y = $y; Shell = $surface
                    Overflow = $overflow; Element = $button
                }
            }
        }
    }
}

function Show-Overflow {
    $shell = [TrayProbe]::Shell($false)
    if ($shell -eq [IntPtr]::Zero) { throw 'notification area unavailable' }
    $rootNode = [AutomationElement]::FromHandle($shell)
    $names = [OrCondition]::new(
        [PropertyCondition]::new([AutomationElement]::NameProperty, '显示隐藏的图标'),
        [PropertyCondition]::new([AutomationElement]::NameProperty, 'Show hidden icons'))
    $buttons = $rootNode.FindAll([TreeScope]::Descendants, $names)
    foreach ($button in $buttons) {
        $info = $button.Current
        $b = $info.BoundingRectangle
        if ($info.IsOffscreen -or -not $info.IsEnabled -or $b.IsEmpty -or
            $info.ProcessId -ne [TrayProbe]::ProcessId($shell) -or
            -not [TrayProbe]::Hit($shell, ($b.Left + $b.Width / 2), ($b.Top + $b.Height / 2))) { continue }
        $invoke = $null
        if ($button.TryGetCurrentPattern([InvokePattern]::Pattern, [ref]$invoke)) {
            if ([TrayProbe]::Shell($true) -eq [IntPtr]::Zero) { $invoke.Invoke() }
            return
        }
    }
    throw 'no supported overflow control'
}

function Wait-Notification {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $stable = 0
    $previous = $null
    $expanded = $false
    do {
        if ($app.HasExited) { throw 'child exited before notification' }
        try { $icon = Find-Notification }
        catch [ElementNotAvailableException] { $icon = $null }
        if ($null -ne $icon) {
            if ($null -ne $previous -and $icon.Bounds.Equals($previous.Bounds) -and
                $icon.Shell -eq $previous.Shell) {
                $stable++
            } else {
                $stable = 1
                [Desktop]::Move($icon.X, $icon.Y)
            }
            if ($stable -ge 3) {
                if ($expanded -and $icon.Overflow){$script:trayOpened = $icon.Shell}
                return $icon
            }
        } elseif (-not $expanded -and $timer.ElapsedMilliseconds -gt 250 -and
            [TrayProbe]::Shell($true) -eq [IntPtr]::Zero) {
            $script:stage = 'show-overflow'
            Show-Overflow
            $expanded = $true
            $script:stage = 'find-overflow-icon'
        }
        $previous = $icon
        [Threading.Thread]::Sleep(40)
    } while ($timer.ElapsedMilliseconds -lt 5000)
    Write-Step 'icon-mismatch' $iconChecks
    throw 'no stable registered notification'
}

function Invoke-Notification {
    param([ValidateSet('left','right','keyboard','appkey')][string]$Mode)
    # Changing the tooltip on a successful rebind may recycle the shell
    # element during SetFocus. Reacquire the exact registration before any
    # physical input. No key, click or command is retried.
    $live=$null
    foreach($attempt in 1..3){
        $script:stage='find-icon'
        $target=Wait-Notification
        $keyboard=$Mode -in 'keyboard','appkey'
        try {
            if ($keyboard){
                $script:stage='focus-icon'
                $target.Element.SetFocus()
                $timer=[Diagnostics.Stopwatch]::StartNew()
                do {
                    if (Test-IconNode ([AutomationElement]::FocusedElement) $target.Bounds $target.Shell) {break}
                    [Threading.Thread]::Sleep(25)
                }while($timer.ElapsedMilliseconds -lt 1050)
            }
            $script:stage="input-icon-$Mode"
            $check=Find-Notification
            if($null -ne $check -and $check.Shell -eq $target.Shell -and $check.Bounds.Equals($target.Bounds) -and
                (!$keyboard -or (Test-IconNode ([AutomationElement]::FocusedElement) $check.Bounds $check.Shell))){
                $live=$check
                break
            }
        }catch [ElementNotAvailableException]{}
        Write-Step 'icon-reacquire' @{input=$Mode;attempt=$attempt}
        [Threading.Thread]::Sleep(140)
    }
    if($null -eq $live){throw 'notification changed'}
    if ($Mode -in 'keyboard','appkey') {
        if (-not (Test-IconNode ([AutomationElement]::FocusedElement) $live.Bounds $live.Shell)) {
            throw 'lost notification keyboard focus'
        }
        [TrayProbe]::OpenWithKeyboard($app.Id, $trayHost, $live.Shell, $live.X, $live.Y, ($Mode -eq 'appkey'))
    } else {
        [TrayProbe]::PressIcon($app.Id, $trayHost, $live.Shell, $live.X, $live.Y, ($Mode -eq 'right'))
    }
    Write-Step 'notification' @{ input = $Mode; overflow = $live.Overflow; dpi = [Desktop]::GetDpiForWindow($live.Shell) }
}

function Close-TrayOverflow {
    param([IntPtr]$Opened,[switch]$FinalAttempt)
    if ($Opened -eq [IntPtr]::Zero) { return }
    # Explorer may leave its flyout open after selecting a custom popup.
    # Only collapse the exact flyout expanded for this notification.
    $active = [TrayProbe]::Shell($true)
    if ($active -eq [IntPtr]::Zero) { return }
    if ($active -ne $Opened) { throw 'notification overflow changed' }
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
                Write-Step 'overflow-closed' @{own_flyout=$true}
                return
            }
            [Threading.Thread]::Sleep(40)
        } while ($timer.ElapsedMilliseconds -lt 1000)
        break
    }
    if(!$FinalAttempt -and [TrayProbe]::Shell($true) -eq $Opened -and [Desktop]::GetForegroundWindow() -eq $Opened){
        Write-Step 'overflow-recheck' @{owned=$true}
        Close-TrayOverflow $Opened -FinalAttempt
        return
    }
    throw 'notification overflow did not close'
}

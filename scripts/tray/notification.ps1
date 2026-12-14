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
            if ($stable -ge 3) { return $icon }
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
    param([ValidateSet('left','right','keyboard')][string]$Mode)
    $script:stage = 'find-icon'
    $target = Wait-Notification
    if ($Mode -eq 'keyboard') {
        $script:stage = 'focus-icon'
        $target.Element.SetFocus()
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do {
            if (Test-IconNode ([AutomationElement]::FocusedElement) $target.Bounds $target.Shell) { break }
            [Threading.Thread]::Sleep(25)
        } while ($timer.ElapsedMilliseconds -lt 1500)
    }
    $script:stage = "input-icon-$Mode"
    $live = Find-Notification
    if ($null -eq $live -or $live.Shell -ne $target.Shell -or -not $live.Bounds.Equals($target.Bounds)) {
        throw 'notification changed'
    }
    if ($Mode -eq 'keyboard') {
        if (-not (Test-IconNode ([AutomationElement]::FocusedElement) $live.Bounds $live.Shell)) {
            throw 'lost notification keyboard focus'
        }
        [TrayProbe]::OpenWithKeyboard($app.Id, $trayHost, $live.Shell, $live.X, $live.Y)
    } else {
        [TrayProbe]::PressIcon($app.Id, $trayHost, $live.Shell, $live.X, $live.Y, ($Mode -eq 'right'))
    }
    Write-Step 'notification' @{ input = $Mode; overflow = $live.Overflow; dpi = [Desktop]::GetDpiForWindow($live.Shell) }
}

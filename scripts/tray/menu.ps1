using namespace System.Windows.Automation
using namespace Lexift.Appearance
using namespace Lexift.TrayTest

$captions = @{
    en = @{ 1 = 'Open command panel'; 2 = 'Open settings…'; 3 = 'Open user guide…'; 4 = 'Quit Lexift Next' }
    zh = @{ 1 = '打开快捷面板'; 2 = '打开设置…'; 3 = '打开使用指南…'; 4 = '退出 Lexift Next' }
}

function Test-MenuCaption {
    param([string]$Name, [int]$Item)
    $label = $captions[$locale][$Item]
    $normalized = ($Name.Replace('&', '') -replace '\s+', ' ').Trim().Replace('...', '…')
    return $normalized -ceq $label -or
        ($Item -eq 1 -and $normalized -ceq "$label $shortcut") -or
        ($Item -in 2,3 -and $normalized -ceq $label.TrimEnd('…'))
}

function Test-Popup {
    param([IntPtr]$Window)
    $script:stage = 'popup-ownership'
    if (-not [TrayProbe]::MenuActive($app.Id, $trayHost, $Window)) { return $false }
    $script:stage = 'popup-uia'
    $popup = [AutomationElement]::FromHandle($Window)
    $condition = [PropertyCondition]::new([AutomationElement]::ControlTypeProperty, [ControlType]::MenuItem)
    $nodes = $popup.FindAll([TreeScope]::Descendants, $condition)
    if ($nodes.Count -ne 4) {
        $script:stage = "popup-uia-$($nodes.Count)"
        if ($nodes.Count -ne 0) { return $false }
    }
    $position = 0
    foreach ($id in 1..4) {
        $script:stage = "popup-native-$id"
        $rect = [TrayProbe]::Item($Window, $id)
        if ($rect.Width -le 0 -or $rect.Height -le 0) { return $false }
        $name = [TrayProbe]::Label($Window, $id)
        $caption = $captions[$locale][$id]
        if ($id -eq 1) {
            $active = $name -ceq ($caption + [char]9 + $shortcut)
            if (-not $active -and $name -cne $caption) { return $false }
            if ($Conflict -and $active -eq $reserved) { return $false }
            if ($active -ne $hotkeyActive) { return $false }
        } elseif ($name -cne $caption) { return $false }

        # Some Windows builds expose only the popup itself in UIA. Verify
        # its native item ID at the actionable point on every build.
        $script:stage = "popup-label-$id"
        $center = [Windows.Point]::new(($rect.Left + $rect.Width / 2), ($rect.Top + $rect.Height / 2))
        if (-not [TrayProbe]::ItemHit($Window, $id, $center.X, $center.Y)) { return $false }
        $script:popupUia = $nodes.Count
        if ($nodes.Count -eq 0) { continue }
        $node = $nodes[$position++].Current
        if ($node.ProcessId -ne $app.Id -or $node.IsOffscreen -or -not $node.IsEnabled -or
            -not (Test-MenuCaption $node.Name $id) -or -not $node.BoundingRectangle.Contains($center)) {
            return $false
        }
    }
    return $true
}

function Open-Popup {
    param([ValidateSet('right','keyboard')][string]$Mode)
    if ([TrayProbe]::Menu($app.Id, $trayHost) -ne [IntPtr]::Zero) { throw 'unclosed menu' }
    Invoke-Notification $Mode
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $script:stage = "popup-open-$Mode"
    do {
        if ($app.HasExited) { throw 'child exited before popup appeared' }
        $menu = [TrayProbe]::Menu($app.Id, $trayHost)
        if ($menu -ne [IntPtr]::Zero) {
            try {
                if (Test-Popup $menu) {
                    $readyMs = $timer.ElapsedMilliseconds
                    # Avoid dispatch during the shell's popup animation.
                    [Threading.Thread]::Sleep(150)
                    Write-Step 'popup' @{
                        input = $Mode
                        labels = 4
                        menuUiaNodes = $popupUia
                        readyMs = $readyMs
                        shortcutVisible = [TrayProbe]::Label($menu, 1).Contains([char]9)
                        dpi = [Desktop]::GetDpiForWindow($menu)
                    }
                    return $menu
                }
            } catch [ElementNotAvailableException] {}
        }
        [Threading.Thread]::Sleep(30)
    } while ($timer.ElapsedMilliseconds -lt 4000)
    throw 'native popup not accessible'
}

function Send-MenuKey {
    param([IntPtr]$Window, [int]$Key, [int]$Expected)
    $script:stage = "popup-key-$Key-$Expected"
    [TrayProbe]::MenuKey($app.Id, $trayHost, $Window, $Key, $Expected)
    if ($Key -eq 13 -or $Key -eq 27) { return }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ([TrayProbe]::Highlighted($Window, $Expected)) { return }
        [Threading.Thread]::Sleep(20)
    } while ($timer.ElapsedMilliseconds -lt 1000)
    Write-Step 'keyboard-mismatch' @{
        highlighted = @(foreach ($id in 1..4) { [TrayProbe]::Highlighted($Window, $id) })
        state = @(foreach ($id in 1..4) { [TrayProbe]::ItemState($Window, $id) })
        bar = @(foreach ($id in 1..4) { [TrayProbe]::BarState($Window, $id) })
        active = [TrayProbe]::MenuActive($app.Id, $trayHost, $Window)
    }
    throw 'incorrect highlighted menu command'
}

function Select-Command {
    param([IntPtr]$Window, [ValidateRange(0,4)][int]$Item, [switch]$Keyboard)
    if ($Item -eq 0) {
        Send-MenuKey $Window 27 0
    } elseif ($Keyboard) {
        if (-not [TrayProbe]::Highlighted($Window, 1)) { Send-MenuKey $Window 0x28 1 }
        for ($next = 2; $next -le $Item; $next++) { Send-MenuKey $Window 0x28 $next }
        Send-MenuKey $Window 13 $Item
    } else {
        $script:stage = "popup-mouse-$Item"
        $rect = [TrayProbe]::Item($Window, $Item)
        $x = [int]($rect.Left + $rect.Width / 2)
        $y = [int]($rect.Top + $rect.Height / 2)
        if (-not [TrayProbe]::Hit($Window, $x, $y)) { throw 'menu obscured' }
        [Desktop]::Move($x, $y)
        [Threading.Thread]::Sleep(40)
        if (-not [TrayProbe]::ItemHit($Window, $Item, $x, $y)) { throw 'menu point mismatch' }
        [TrayProbe]::PressItem($app.Id, $trayHost, $Window, $Item, $x, $y)
    }
    $script:stage = "popup-dismiss-$Item"
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ([TrayProbe]::Menu($app.Id, $trayHost) -ne [IntPtr]::Zero) {
        if ($timer.ElapsedMilliseconds -gt 2500) { throw 'popup did not close' }
        [Threading.Thread]::Sleep(20)
    }
    Write-Step 'selection' @{ command = $Item; keyboard = ($Keyboard.IsPresent -or $Item -eq 0) }
}

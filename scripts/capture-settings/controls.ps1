using namespace Lexift.Appearance
using namespace System.Windows.Automation

# Some Kit widgets expose Name and Role, but have no AutomationId API.
# Resolve only exact localized names within this fixture's owned HWND.
function Read-CaptureControls {
    if (-not [Desktop]::Owned($app.Id,$window) -or [Desktop]::GetForegroundWindow() -ne $window) {
        throw 'settings not foreground'
    }
    $element=[AutomationElement]::FromHandle($window)
    if ($element.Current.ProcessId -ne $app.Id) { throw 'UI provider identity' }
    $scope=$uiaCache.Activate()
    try { $nodes=$element.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition) }
    finally { $scope.Dispose() }
    $controls=@{}
    foreach ($node in $nodes) {
        $item=$node.Cached
        $id=$item.AutomationId
        $name=$item.Name
        if ($item.ControlType -eq [ControlType]::TreeItem) {
            if ($name -cin '截图','Screenshots') { $id='nav-capture' }
            if ($name -cin '外观','Appearance') { $id='nav-appearance' }
        }
        if ($item.ControlType -eq [ControlType]::TabItem) {
            if ($name -cin '复制与保存','Copy & save') { $id='tab-saving' }
            if ($name -cin '选区','Selection') { $id='tab-selection' }
            if ($name -cin '长截图','Scrolling') { $id='tab-scrolling' }
        }
        if ($item.ControlType -eq [ControlType]::Slider -and $name -cin '多边形圆角','Polygon corner radius') {
            $id='capture-slider'
        }
        if ($item.ControlType -in [ControlType]::Button,[ControlType]::CheckBox,[ControlType]::ComboBox) {
            if ($name -cin '贴图时同时复制','Copy when pinning') { $id='capture-pin-copy' }
            if ($name -cin '复制截图后自动保存 PNG','Auto-save copied screenshots as PNG') { $id='capture-auto-save' }
            if ($name -cin '默认选区模式','Default selection mode') { $id='capture-mode' }
            if ($name -cin '询问是否记住本次模式','Ask to remember the current mode') { $id='capture-ask-mode' }
            if ($name -cin '小尺寸贴图前确认','Confirm before pinning a small image') { $id='capture-confirm-pin' }
            if ($name -cin '进入长截图时','When starting a scrolling capture') { $id='capture-entry' }
            if ($name -cin '反向滚动时自动裁剪','Trim when scrolling back') { $id='capture-auto-trim' }
            if ($name -cin '响应长截图快捷键','Use scrolling capture shortcuts') { $id='capture-shortcuts' }
            if ($name -cin '清空长截图前确认','Confirm before clearing a scrolling capture') { $id='capture-confirm-clear' }
        }
        if ($id -cnotmatch '^(?:capture-[a-z0-9-]+|nav-(?:capture|appearance)|tab-(?:saving|selection|scrolling)|theme-(?:light|dark))$') { continue }
        if ($controls.ContainsKey($id)) { throw 'ambiguous control' }
        $toggle=$node.GetCachedPropertyValue([TogglePattern]::ToggleStateProperty,$true)
        $controls[$id]=@{
            bounds=$item.BoundingRectangle; visible=(-not $item.IsOffscreen)
            name=$name; enabled=$item.IsEnabled; focused=$item.HasKeyboardFocus
            checked=if ($toggle -is [ToggleState]) {$toggle -eq [ToggleState]::On} else {$null}
        }
    }
    $script:observed=@($controls.Keys|Sort-Object)
    return $controls
}

function Wait-CaptureControls {
    param([string[]]$Present,[string[]]$Absent=@(),[string[]]$Enabled=@(),[int]$Timeout=4400)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw 'process exited early' }
        try {
            $tree=Read-CaptureControls
            $ready=$true
            foreach ($id in $Present) { if (-not $tree.ContainsKey($id)) { $ready=$false } }
            foreach ($id in $Absent) { if ($tree.ContainsKey($id)) { $ready=$false } }
            foreach ($id in $Enabled) { if (-not $tree.ContainsKey($id) -or -not $tree[$id].enabled) { $ready=$false } }
            if ($ready) { return $tree }
        } catch [ElementNotAvailableException] { }
        [Threading.Thread]::Sleep(25)
    } while ($timer.ElapsedMilliseconds -lt $Timeout)
    throw 'missing control'
}

function Get-CaptureTarget {
    param([string]$Id)
    $client=[Desktop]::Client($app.Id,$window)
    for ($i=0;$i -lt 14;++$i) {
        $tree=Wait-CaptureControls @($Id) -Enabled @($Id)
        $control=$tree[$Id]
        $bounds=$control.bounds
        $top=$client.Top+28
        $bottom=$client.Bottom-4
        $content=$Id.StartsWith('capture-') -and $Id -ne 'capture-retry'
        if ($content) {
            $view=$tree['capture-viewport'].bounds
            if ($view.IsEmpty -or $view.Height -lt 110) { throw 'invalid viewport' }
            $top=$view.Top
            $bottom=$view.Bottom
        }
        if (-not $bounds.IsEmpty -and $control.visible -and $bounds.Top -ge $top-1 -and $bounds.Bottom -le $bottom+1) {
            if ($bounds.Left -lt $client.Left -or $bounds.Right -gt $client.Right+1 -or
                $bounds.Width -lt 1 -or $bounds.Height -lt 1) { throw 'invalid hit target' }
            return $bounds
        }
        if (-not $content) { throw 'control outside window' }
        $direction=if ($bounds.Top -lt $top) {1} else {-1}
        $x=[int]($view.Left+36)
        $y=[int]($view.Bottom-26)
        [Desktop]::Move($x,$y)
        [Threading.Thread]::Sleep(18)
        [Lexift.Context.Wheel]::Turn($app.Id,$window,$x,$y,$direction)
        [Threading.Thread]::Sleep(70)
    }
    throw 'control outside viewport'
}

function Click-Capture {
    param([string]$Id)
    $script:stage="click/$Id"
    $bounds=Get-CaptureTarget $Id
    [Desktop]::Click($app.Id,$window,[int]($bounds.Left+$bounds.Width/2),[int]($bounds.Top+$bounds.Height/2))
    [Threading.Thread]::Sleep(85)
}

function Focus-Capture {
    param([string]$Id)
    $script:stage="focus/$Id"
    for ($i=0;$i -lt 34;++$i) {
        $tree=Wait-CaptureControls @($Id) -Enabled @($Id)
        if ($tree[$Id].focused) { return }
        Send-Key $window 9
    }
    throw 'tab traversal failed'
}

function Save-CaptureView {
    param([string]$Name)
    $script:stage="image/$Name"
    # Only synthetic form values may be present. After a directory is
    # accepted all snapshots are forbidden, even on failures and restart.
    if ($directoryChosen) { throw 'capture after selecting a folder' }
    Wait-CaptureControls @('capture-viewport') @('capture-directory-name') | Out-Null
    $stem="$locale-$requestedDpi-$Name"
    $client=[Desktop]::Client($app.Id,$window)
    [Desktop]::Move($client.Left+10,$client.Top+40)
    [Threading.Thread]::Sleep(180)
    Save-Client $window $stem | Out-Null
    Write-Record 'checks.jsonl' @{test=$Name; image=$stem; language=$locale; dpi=$requestedDpi}
}

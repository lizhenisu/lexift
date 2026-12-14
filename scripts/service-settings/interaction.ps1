using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Read-Services {
    if (-not [Desktop]::Owned($app.Id,$settings) -or [Desktop]::GetForegroundWindow() -ne $settings) {
        throw 'settings not foreground'
    }
    $rootElement = [AutomationElement]::FromHandle($settings)
    if ($rootElement.Current.ProcessId -ne $app.Id) { throw 'UI provider' }
    $scope = $serviceCache.Activate()
    try { $nodes = $rootElement.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition) }
    finally { $scope.Dispose() }
    $tree = @{}
    foreach ($node in $nodes) {
        $item = $node.Cached
        $name = $item.Name
        $value = $node.GetCachedPropertyValue([ValuePattern]::ValueProperty,$true)
        foreach ($field in $name,$item.HelpText,$item.ItemStatus,$item.AutomationId,$value) {
            if ($field -is [string] -and ($field.Contains($probeKey) -or $field.Contains($probeHeader))) {
                throw 'private field exposed'
            }
        }
        $id = $item.AutomationId
        if ($item.ControlType -eq [ControlType]::TreeItem -and $name -in '翻译','Translation') { $id='go-translation' }
        if ($item.ControlType -in [ControlType]::TabItem,[ControlType]::Button) {
            if ($name -in '模型','Models') { $id='go-models' }
            if ($name -in '连接','Connection') { $id='go-connection' }
            if ($name -in '开始检测','Run tests') { $id='confirm-batch' }
            if ($name -in '删除','Delete') { $id='confirm-delete' }
        }
        if ($name -in '启用服务 Ollama','Enable service Ollama') { $id='enable-ollama' }
        if ($name -in '流式输出','Stream translation') { $id='model-stream' }
        if ($name -in '温度 · 模型默认','Temperature · Model default') { $id='default-temperature' }
        if ($id -cnotmatch '^(?:services?-[a-z0-9-]+|model-[a-z0-9-]+|default-temperature|go-(?:translation|connection|models)|enable-ollama|confirm-(?:batch|delete))$') { continue }
        if ($tree.ContainsKey($id)) { throw 'duplicate control' }
        $checked = $node.GetCachedPropertyValue([TogglePattern]::ToggleStateProperty,$true)
        $selected = $node.GetCachedPropertyValue([SelectionItemPattern]::IsSelectedProperty,$true)
        $tree[$id] = @{
            bounds=$item.BoundingRectangle; enabled=$item.IsEnabled; visible=(-not $item.IsOffscreen)
            focused=$item.HasKeyboardFocus; name=$name; value=$value
            selected=if ($checked -is [ToggleState]) { $checked -eq [ToggleState]::On }
                elseif ($selected -is [bool]) { $selected } else { $null }
        }
    }
    $script:observed = @($tree.Keys | Sort-Object)
    return $tree
}

function Wait-Services {
    param([string[]]$Ids,[switch]$Idle,[string[]]$Absent=@(),[int]$Timeout=4800)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw 'app exited' }
        try {
            $tree=Read-Services
            $ready=-not ($Idle -and $tree.ContainsKey('services-progress'))
            foreach ($id in $Ids) { if (-not $tree.ContainsKey($id)) { $ready=$false } }
            foreach ($id in $Absent) { if ($tree.ContainsKey($id)) { $ready=$false } }
            if ($ready) { return $tree }
        } catch [ElementNotAvailableException] { }
        [Threading.Thread]::Sleep(35)
    } while ($timer.ElapsedMilliseconds -lt $Timeout)
    throw 'service controls not ready'
}

function Click-Service {
    param([string]$Id)
    $script:stage="control/$Id"
    $client=[Desktop]::Client($app.Id,$settings)
    $x=$client.Right - 60
    $y=$client.Bottom - 82
    $scale=[Desktop]::GetDpiForWindow($settings)/96.0
    if ($Id -match '^(confirm-|service-dialog-)') {
        Wait-Services @($Id) | Out-Null
        [Threading.Thread]::Sleep(260)
    }
    for ($move=0;$move -lt 15;++$move) {
        $tree=Wait-Services @($Id)
        $item=$tree[$Id]
        $bounds=$item.bounds
        $top=$client.Top+24*$scale
        $bottom=$client.Bottom-6*$scale
        if ($Id -notmatch '^(go-translation|confirm-|service-dialog-)') {
            $view=$tree['services-viewport'].bounds
            if ($view.IsEmpty -or $view.Height -lt 160*$scale) { throw 'content bounds' }
            $top=$view.Top
            $bottom=$view.Bottom
        }
        if ($item.visible -and -not $bounds.IsEmpty -and
            $bounds.Top -ge $top-1 -and $bounds.Bottom -le $bottom+1) {
            if (-not $item.enabled -or $bounds.Width -lt 1 -or $bounds.Height -lt 1 -or
                $bounds.Left -lt $client.Left -or $bounds.Right -gt $client.Right+1) { throw 'invalid hit target' }
            [Desktop]::Click($app.Id,$settings,[int]($bounds.Left+$bounds.Width/2),[int]($bounds.Top+$bounds.Height/2))
            [Threading.Thread]::Sleep(100)
            return
        }
        $direction = if ($bounds.Top -lt $top) {1} else {-1}
        [Desktop]::Move($x,$y)
        [Threading.Thread]::Sleep(30)
        [Lexift.Context.Wheel]::Turn($app.Id,$settings,$x,$y,$direction)
        [Threading.Thread]::Sleep(95)
    }
    throw 'control outside visible content'
}

function Enter-Service {
    param([string]$Id,[string]$Value)
    Click-Service $Id
    if (-not (Wait-Services @($Id))[$Id].focused) { throw 'focus' }
    Send-Key $settings 65 17
    [Desktop]::Unicode($app.Id,$settings,$Value)
    [Threading.Thread]::Sleep(90)
}

function Save-Service {
    param([string]$Check)
    $script:stage="capture/$Check"
    $tree=Read-Services
    if ($tree.ContainsKey('service-key-input') -or $tree.ContainsKey('service-key-visible') -or
        $tree.ContainsKey('services-progress')) { throw 'sensitive capture prevented' }
    $stem="$locale-$requestedDpi-$Check"
    Save-Client $settings $stem | Out-Null
    Write-Record 'checks.jsonl' @{test=$Check; locale=$locale; dpi=$requestedDpi; capture=$stem}
}

function Invoke-Fixture {
    param([ValidateSet('stats','normal','partial','hold','offline')][string]$Command)
    $server.StandardInput.WriteLine($Command)
    $server.StandardInput.Flush()
    $line=$server.StandardOutput.ReadLineAsync()
    if (-not $line.Wait(1500)) { throw 'fixture timeout' }
    $stats=$line.Result | ConvertFrom-Json
    if ($stats.rejected -ne 0) { throw 'unexpected network request' }
    return $stats
}

function Wait-Probe {
    param([string]$Field,[int]$Target)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $counts=Invoke-Fixture stats
        if ($counts.$Field -ge $Target) { return }
        [Threading.Thread]::Sleep(30)
    } while ($timer.ElapsedMilliseconds -lt 3500)
    throw 'missing request'
}

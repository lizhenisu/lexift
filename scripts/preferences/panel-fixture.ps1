using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Wait-CountText {
    param([IntPtr]$Window, [AllowEmptyString()][string]$Text, [switch]$Focused)
    $selector = [PropertyCondition]::new([AutomationElement]::AutomationIdProperty, 'panel-recent-limit')
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (-not [Desktop]::Owned($app.Id, $Window) -or [Desktop]::GetForegroundWindow() -ne $Window) {
            throw 'lost controlled settings window'
        }
        try {
            $edit = [AutomationElement]::FromHandle($Window).FindFirst([TreeScope]::Descendants, $selector)
            if ($null -ne $edit -and $edit.Current.IsEnabled -and -not $edit.Current.IsOffscreen -and
                (-not $Focused -or $edit.Current.HasKeyboardFocus) -and
                $edit.GetCurrentPropertyValue([ValuePattern]::ValueProperty) -ceq $Text) { return }
        } catch [ElementNotAvailableException] { }
        [Threading.Thread]::Sleep(18)
    } while ($timer.ElapsedMilliseconds -lt 3200)
    throw 'editable value or focus did not match'
}

function Set-CountDraft {
    param([IntPtr]$Window, [AllowEmptyString()][string]$Text)
    Invoke-Control $Window 'panel-recent-limit'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $tree = Wait-Controls $Window @('panel-recent-limit')
        if ($tree['panel-recent-limit'].focused) { break }
        if ($timer.ElapsedMilliseconds -gt 2500) { throw 'count field was not focused' }
        [Threading.Thread]::Sleep(20)
    } while ($true)
    Send-Key $Window 0x41 0x11
    if ($Text.Length -eq 0) { Send-Key $Window 0x08 }
    else { [Desktop]::Unicode($app.Id, $Window, $Text) }
    Wait-CountText $Window $Text -Focused
}

function Wait-PanelConfig {
    param([bool]$Show, [int]$Count)
    $expected = $Show.ToString().ToLowerInvariant()
    $timer = [Diagnostics.Stopwatch]::StartNew()
    # Do not block the app's atomic replacement except during fault injection.
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    do {
        if ([IO.File]::Exists($configuration)) {
            $file = [IO.File]::Open($configuration, 'Open', 'Read', $share)
            try {
                $reader = [IO.StreamReader]::new($file)
                try { $toml = $reader.ReadToEnd() }
                finally { $reader.Dispose() }
            } finally { $file.Dispose() }
            if ($toml -match "(?m)^show_recent = $expected\s*$" -and
                $toml -match "(?m)^recent_limit = $Count\s*$" -and
                $toml -match '(?m)^accent = "lake"\s*$') { return }
        }
        [Threading.Thread]::Sleep(20)
    } while ($timer.ElapsedMilliseconds -lt 3600)
    throw "unconfirmed panel preference or unrelated field changed ($Show, $Count)"
}

function Assert-PanelPreferences {
    param([IntPtr]$Window, [bool]$Show, [int]$Count, [string]$Label)
    Wait-PanelConfig $Show $Count
    Wait-Absent $Window @('panel-limit-error','panel-show-error','panel-retry')
    $toggleName = if ($locale -eq 'zh') { '显示最近使用的命令' } else { 'Show recently used commands' }
    $numberName = if ($locale -eq 'zh') { '显示条数' } else { 'Number of commands' }
    $ids = @('panel-show-recent')
    if ($Show) {
        $ids += 'panel-recent-limit'
        Wait-CountText $Window ([string]$Count)
    } else { Wait-Absent $Window @('panel-recent-limit') }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $tree = Wait-Controls $Window $ids
        $toggle = $tree['panel-show-recent']
        if ($toggle.name -cne $toggleName) { throw 'incorrect localized switch name' }
        if ($toggle.enabled -and $toggle.selected -is [bool] -and $toggle.selected -eq $Show) { break }
        if ($timer.ElapsedMilliseconds -gt 3200) { throw 'switch did not reflect confirmed preference' }
        [Threading.Thread]::Sleep(28)
    } while ($true)
    if ($Show) {
        $number = $tree['panel-recent-limit']
        if ($number.name -cne $numberName -or -not $number.focusable -or $number.y -le $toggle.y) {
            throw 'incorrect count label, interaction or layout'
        }
    }
    $client = [Desktop]::Client($app.Id, $Window)
    foreach ($id in $ids) {
        $item = $tree[$id]
        if ($item.x -lt 0 -or $item.y -lt 0 -or $item.x + $item.width -gt $client.Width -or
            $item.y + $item.height -gt $client.Height) { throw 'preference control clipped' }
    }
    Write-Record 'checks.jsonl' @{test=$Label; locale=$locale; show=$Show; count=$Count; dpi=[Desktop]::GetDpiForWindow($Window)}
}

function Set-PanelLanguage {
    param([IntPtr]$Window, [ValidateSet('en','zh')][string]$Language)
    Invoke-Control $Window 'nav-general'
    $code = if ($Language -eq 'zh') { 'zh-CN' } else { 'en' }
    Invoke-Control $Window $code
    $script:settingsTitle = if ($Language -eq 'zh') { 'Lexift Next · 设置' } else { 'Lexift Next · Settings' }
    $script:locale = $Language
    if ((Wait-Window $settingsTitle) -ne $Window) { throw 'language replaced settings window' }
    Wait-TestValue ('language = "' + $code + '"')
    Invoke-Control $Window 'nav-panel'
}

function Assert-RecentRows {
    param([IntPtr]$Panel, [string[]]$Expected, [string]$Label)
    . (Join-Path $PSScriptRoot '../panel-catalog.ps1')
    $commands = $appRows
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $stable = 0
    do {
        $tree = Wait-Controls $Panel (@('panel-search') + $commands)
        if (-not $tree['panel-search'].focused) { throw 'search did not retain focus' }
        $found = @($commands | Where-Object { $tree.ContainsKey("recent-$_") })
        $unknown = @($found | Where-Object { $Expected -notcontains $_ })
        if ($found.Count -eq $Expected.Count -and $unknown.Count -eq 0) { $stable++ }
        else { $stable = 0 }
        if ($stable -ge 3) { break }
        if ($timer.ElapsedMilliseconds -gt 3000) { throw 'recent markers did not match recorded commands' }
        [Threading.Thread]::Sleep(45)
    } while ($true)
    $markerName = if ($locale -eq 'zh') { '最近' } else { 'Recent' }
    # A fresh panel applies the stored most-recent-first ranking. Unused
    # commands retain registration order, and Quit never becomes the default.
    $ordered = @($Expected | Where-Object { $_ -ne 'app.quit' })
    $ordered += @($commands | Where-Object { $_ -ne 'app.quit' -and $_ -notin $Expected })
    $ordered += 'app.quit'
    if ($ordered.Count -ne $commands.Count) { throw 'expected ordering is incomplete' }
    $lastY = -1
    foreach ($id in $ordered) {
        $row = $tree[$id]
        if ($row.y -le $lastY) { throw 'recent command ordering is incorrect' }
        $lastY = $row.y
        if ($Expected -notcontains $id) { continue }
        $marker = $tree["recent-$id"]
        if ($marker.name -cne $markerName -or $marker.offscreen -or $marker.width -lt 1 -or
            $marker.x -lt $row.x -or $marker.y -lt $row.y -or
            $marker.x + $marker.width -gt $row.x + $row.width + 1 -or
            $marker.y + $marker.height -gt $row.y + $row.height + 1) {
            throw 'incorrect or clipped recent marker'
        }
    }
    Write-Record 'checks.jsonl' @{test=$Label; locale=$locale; recent=$found; order=$ordered; dpi=[Desktop]::GetDpiForWindow($Panel)}
}

function Open-PreferencePanel {
    param([IntPtr]$Window, [string[]]$Expected, [string]$Label)
    $client = [Desktop]::Client($app.Id, $Window)
    [Desktop]::Move(($client.Left + 30), ($client.Top + 25))
    if ($ButtonOnly) { Invoke-Control $Window 'open-panel' }
    else { Send-Key $Window 0x4b 0x11 }
    $panel = Wait-Window 'Lexift Next'
    if ([Desktop]::GetDpiForWindow($panel) -ne [Desktop]::GetDpiForWindow($Window)) {
        throw 'panel opened on unexpected display'
    }
    Assert-RecentRows $panel $Expected $Label
    return $panel
}

function Wait-PreferenceReturn {
    param([IntPtr]$Window)
    Wait-Window 'Lexift Next' -Closed
    if ((Wait-Window $settingsTitle) -ne $Window) { throw 'settings focus or window identity changed' }
}

function Close-PreferencePanel {
    param([IntPtr]$Window, [IntPtr]$Panel)
    Send-Key $Panel 0x1b
    Wait-PreferenceReturn $Window
}

function Assert-PanelHistory {
    param([string[]]$Expected)
    $check = Join-Path $PSScriptRoot '../background/check-history.py'
    $database = Join-Path $directory 'recent.sqlite3'
    $result = python -I -B $check $database @Expected
    if ($LASTEXITCODE -ne 0) { throw 'independent SQLite inspection failed' }
    Write-Record 'checks.jsonl' @{test='history'; expected=$Expected; schema_and_timestamps=$true}
}

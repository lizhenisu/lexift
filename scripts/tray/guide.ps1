using namespace Lexift.Appearance
using namespace Lexift.TrayTest

function Test-GuideShortcut {
    param([string[]]$Labels, [string]$Active)
    if ([string]::IsNullOrEmpty($Active)) { return $Labels.Count -eq 0 }
    return $Labels.Count -eq 1 -and $Labels[0] -ceq $Active
}

function Get-GuideInstructions {
    param([string]$Language, [bool]$Enabled)
    if ($Language -eq 'zh') {
        return @{
            'guide-access' = if ($Enabled) { '按下快捷键或单击托盘图标。' } else { '单击托盘图标。当前快捷键不可用。' }
            'guide-type' = '输入命令名称、拼音或首字母搜索。'
            'guide-select' = '按向上或向下方向键选择命令。'
            'guide-run' = '按 Enter 执行所选命令。'
            'guide-escape' = '按 Esc 清空搜索。搜索框为空时，按 Esc 关闭面板。'
            'guide-tray' = '右键单击托盘图标可打开设置或退出应用。'
        }
    }
    return @{
        'guide-access' = if ($Enabled) { 'Press the shortcut or click the tray icon.' }
            else { 'Click the tray icon. The shortcut is unavailable.' }
        'guide-type' = 'Search by name, pinyin or initials.'
        'guide-select' = 'Press Up or Down to select a command.'
        'guide-run' = 'Press Enter to run the selected command.'
        'guide-escape' = 'Press Esc to clear the search. If the search is empty, Esc closes the panel.'
        'guide-tray' = 'Right-click the tray icon to open settings or quit.'
    }
}

function Assert-Guide {
    param([IntPtr]$Window, [string]$Active)
    $page = if ($locale -eq 'zh') { '使用指南' } else { 'User guide' }
    $manage = if ($locale -eq 'zh') { '管理快捷键' } else { 'Manage shortcuts' }
    $script:stage = 'guide-navigation'
    $instructions = Get-GuideInstructions $locale ([bool]$Active)
    $ids = @('nav-guide', 'guide-shortcuts') + @($instructions.Keys)
    if ($Active) { $ids += 'guide-key' }
    # Check the active sidebar entry and loaded page before treating an
    # absent key as evidence. The shared reader rejects duplicate IDs.
    $tree = Wait-Controls $Window $ids @('nav-guide')
    if ($tree['nav-guide'].name -cne $page -or $tree['guide-shortcuts'].name -cne $manage -or
        -not $tree['guide-shortcuts'].enabled) { throw 'guide controls unavailable' }
    $script:stage = 'guide-instructions'
    foreach ($id in $instructions.Keys) {
        $role = if ($id -eq 'guide-access') { 'ControlType.StatusBar' } else { 'ControlType.Group' }
        if ($tree[$id].role -cne $role -or $tree[$id].name -cne $instructions[$id]) {
            throw "incorrect $id"
        }
    }
    $script:stage = 'guide-shortcut'
    $labels = @()
    if ($tree.ContainsKey('guide-key')) {
        $key = $tree['guide-key']
        if ($key.role -cne 'ControlType.StatusBar' -or $key.offscreen) { throw 'invalid guide shortcut control' }
        $labels += $key.name
    }
    if (-not (Test-GuideShortcut $labels $Active)) { throw 'guide shortcut mismatch' }
}

function Test-Guide {
    param([IntPtr]$Existing = [IntPtr]::Zero)
    $script:stage = 'guide-start'
    $reuse = $Existing -ne [IntPtr]::Zero
    if ([Desktop]::Find($app.Id, $settingsTitle) -ne $Existing) { throw 'unexpected initial settings window' }
    $mode = if ($reuse) { 'keyboard' } else { 'right' }
    $popup = Open-Popup $mode
    # The menu has already been checked against the fixture and registration.
    # Compare the guide to that actual native shortcut, including its absence.
    $panel = [TrayProbe]::Label($popup, 1)
    $key = if ($panel.Contains([char]9)) { $panel.Split([char]9)[1] } else { '' }
    Select-Command $popup 3 -Keyboard:$reuse
    $script:stage = 'guide-window'
    $window = Wait-Window $settingsTitle
    if ($reuse -and $window -ne $Existing) { throw 'guide did not reuse settings' }
    Assert-Guide $window $key
    if ($round -eq 1 -and (-not $reuse -or $Conflict)) {
        $stem = if ($hotkeyActive) { "$locale-guide" } else { "$locale-inactive-guide" }
        if (Save-TestSurface $window 'guide' $stem) { $script:guideImages++ }
    }
    $script:stage = 'guide-manage-shortcuts'
    if ([Desktop]::GetForegroundWindow() -ne $window) { throw 'guide lost foreground' }
    Invoke-Control $window 'guide-shortcuts'
    $tree = Wait-Controls $window @('shortcut-current', 'shortcut-record')
    $status = if ($hotkeyActive) {
        if ($locale -eq 'zh') { '当前快捷键' } else { 'Current shortcut' }
    } else {
        if ($locale -eq 'zh') { '未启用' } else { 'Inactive' }
    }
    if ($tree['shortcut-current'].name -cne $status) { throw 'guide and shortcut status disagree' }
    Write-Step 'guide' @{ reused = $reuse; input = $mode; effective = $key; manage = $true; descriptions = 6 }
    if (-not $reuse) {
        Send-Key $window 0x73 0x12
        Wait-Window $settingsTitle -Closed
        Assert-Background
    }
}

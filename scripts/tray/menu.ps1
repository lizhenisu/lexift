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

# The order comes from the approved menu groups, independent of the widget.
$script:captureTrayMenus=$false
$rows=[ordered]@{
    'tray-panel'=@('打开快捷面板','Open command panel')
    'tray-app.settings'=@('打开设置…','Open settings…')
    'tray-app.guide'=@('打开使用指南…','Open user guide…')
    'tray-capture.annotate'=@('屏幕标注','Annotate screen','Alt+A')
    'tray-capture.screen'=@('截图','Take screenshot','Alt+S')
    'tray-capture.custom'=@('自定义截图…','Custom screenshot…','Alt+1')
    'tray-capture.regions'=@('区域预设…','Saved regions…')
    'tray-capture.multiple'=@('多区域截图','Capture multiple regions')
    'tray-image.open'=@('打开图片…','Open image…')
    'tray-history.images'=@('图片历史','Image history')
    'tray-history.clipboard'=@('剪贴板历史','Clipboard history')
    'tray-pin.image'=@('贴出剪贴板图片','Pin clipboard image')
    'tray-pin.text'=@('文字贴图','Pin text')
    'tray-app.quit'=@('退出 Lexift Next','Quit Lexift Next')
}
$commands=@('','tray-panel','tray-app.settings','tray-app.guide','tray-app.quit')
function Get-TrayTitle {
    if($locale -eq 'zh'){'Lexift Next · 菜单'}else{'Lexift Next · Menu'}
}
function Assert-MenuOwner([IntPtr]$Window) {
    if($app.HasExited -or [Desktop]::Find($app.Id,(Get-TrayTitle)) -ne $Window -or
        ![TrayProbe]::AppMenu($app.Id,$trayHost,$Window)){throw 'tray menu lost ownership'}
}
function Test-Popup([IntPtr]$Window) {
    $script:stage='popup-ownership'
    Assert-MenuOwner $Window
    $client=[Desktop]::Client($app.Id,$Window)
    $monitors=@([Desktop]::Displays()|Where-Object {$_.Work.Contains($client)})
    if($monitors.Count -ne 1 -or $monitors[0].Dpi -ne [Desktop]::GetDpiForWindow($Window)){
        throw 'menu not within one work area'
    }
    $script:stage='popup-uia'
    $tree=Wait-Controls $Window (@('tray-menu')+@($rows.Keys))
    if($tree['tray-menu'].role -cne 'ControlType.Menu'){throw 'incorrect menu role'}
    $names=@($tree.Keys|Where-Object{$_ -like 'tray-*' -and $tree[$_].role -ceq 'ControlType.MenuItem'})
    if($names.Count -ne $rows.Count){throw 'unexpected hidden or duplicate command'}
    $last=-1
    $column=if($locale -eq 'zh'){0}else{1}
    foreach($id in $rows.Keys) {
        $script:stage="popup-label-$id"
        $node=$tree[$id]
        $labels=$rows[$id]
        $name=$labels[$column]
        if($id -eq 'tray-panel' -and $hotkeyActive){$name+=' '+$shortcut}
        if($labels.Count -eq 3){$name+=' '+$labels[2]}
        if($node.role -cne 'ControlType.MenuItem' -or !$node.enabled -or
            ($node.name -replace '\s+',' ').Trim() -cne $name){throw 'menu label or role mismatch'}
        if($node.x -lt 0 -or $node.y -lt $last -or $node.width -lt 120 -or $node.height -lt 26 -or
            $node.x+$node.width -gt $client.Width+1 -or $node.y+$node.height -gt $client.Height+1){
            throw 'menu item clipped or overlapping'
        }
        $x=[int]($client.Left+$node.x+$node.width/2)
        $y=[int]($client.Top+$node.y+$node.height/2)
        if(![TrayProbe]::Hit($Window,$x,$y)){throw 'inaccessible menu item'}
        $last=$node.y+$node.height
    }
    $script:panelShortcut=if($hotkeyActive){$shortcut}else{''}
}
function Open-Popup {
    param([ValidateSet('right','keyboard','appkey')][string]$Mode)
    $title=Get-TrayTitle
    if ([TrayProbe]::Menu($app.Id,$trayHost) -ne [IntPtr]::Zero -or [Desktop]::Find($app.Id,$title) -ne [IntPtr]::Zero){
        throw 'unclosed menu'
    }
    Invoke-Notification $Mode
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $script:stage="popup-open-$Mode"
    $window=Wait-Window $title
    Test-Popup $window
    $duration=$timer.Elapsed.TotalMilliseconds
    $scale=[Desktop]::GetDpiForWindow($window)
    if($script:captureTrayMenus -and $round -eq 1 -and !(Test-Path -LiteralPath (Join-Path $evidence "$locale-menu-$Mode.png"))){
        [void](Save-TestSurface $window 'menu' "$locale-menu-$Mode")
    }
    Write-Step 'popup' @{input=$Mode;labels=$rows.Count;shortcutVisible=$hotkeyActive;dpi=$scale;readyMs=$duration}
    return $window
}
function Wait-MenuFocus([IntPtr]$Window,[string]$Id){
    $script:stage="popup-focus-$Id"
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do{
        Assert-MenuOwner $Window
        $tree=Read-Controls $Window
        if($tree.ContainsKey($Id) -and $tree[$Id].focused){return}
        [Threading.Thread]::Sleep(21)
    }while($clock.ElapsedMilliseconds -lt 1600)
    Write-Step 'menu-state' @{focus=@($rows.Keys |Where-Object {$tree.ContainsKey($_) -and $tree[$_].focused})}
    throw 'wrong highlighted menu item'
}
function Send-MenuKey([IntPtr]$Window,[int]$Key,[string]$Id){
    $script:stage="popup-key-$Key"
    Assert-MenuOwner $Window
    Send-Key $Window $Key
    if($Id){Wait-MenuFocus $Window $Id}
}
function Wait-MenuClose([IntPtr]$Window) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while([Desktop]::Owned($app.Id,$Window) -and !$app.HasExited) {
        if ($timer.ElapsedMilliseconds -gt 2500){throw 'menu failed to retire'}
        [Threading.Thread]::Sleep(20)
    }
}
function Select-Command {
    param([IntPtr]$Window,[ValidateRange(0,4)][int]$Item,[switch]$Keyboard)
    $id=$commands[$Item]
    if ($Item -eq 0) {
        Send-MenuKey $Window 27 ''
    }elseif($Keyboard){
        if($Item -eq 4){Send-MenuKey $Window 35 $id}
        else{
            Send-MenuKey $Window 36 'tray-panel'
            for($n=2;$n -le $Item;$n++){Send-MenuKey $Window 40 $commands[$n]}
        }
        Send-MenuKey $Window 13 ''
    }else{
        $script:stage="popup-mouse-$Item"
        Assert-MenuOwner $Window
        Invoke-Control $Window $id
    }
    $script:stage="popup-dismiss-$Item"
    Wait-MenuClose $Window
    Write-Step 'selection' @{command=$Item;keyboard=($Keyboard.IsPresent -or $Item -eq 0)}
}

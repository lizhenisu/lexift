using namespace Lexift.Appearance
using namespace Lexift.TrayTest
using namespace System.Windows.Automation

function Assert-ShellFocus {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $bar=[TrayProbe]::Shell($false)
    do {
        $active=[Desktop]::GetForegroundWindow()
        if ($bar -ne [IntPtr]::Zero -and $active -ne [IntPtr]::Zero -and
            [TrayProbe]::ProcessId($active) -eq [TrayProbe]::ProcessId($bar)) {
            $node=[AutomationElement]::FocusedElement
            if($null -ne $node -and $node.Current.ProcessId -eq [TrayProbe]::ProcessId($bar)){return}
        }
        [Threading.Thread]::Sleep(25)
    }while($timer.ElapsedMilliseconds -lt 1800)
    throw 'notification area did not regain focus'
}
function Close-FromOutside([IntPtr]$Window){
    Assert-MenuOwner $Window
    $area=[Desktop]::Client($app.Id,$Window)
    $other=@([Desktop]::Displays()|Where-Object {!$_.Work.Overlaps($area)})[0]
    [Desktop]::Move(($other.Work.Left+237),($other.Work.Top+222))
    $replacement=[Desktop]::PrepareLaunch()
    try{
        Wait-MenuClose $Window
        [Threading.Thread]::Sleep(180)
        if([Desktop]::GetForegroundWindow() -ne $replacement){throw 'dismissal stole focus'}
    }finally{[Desktop]::Release($replacement)}
}
function Test-TrayKeys {
    $script:stage='notification-keyboard'
    $pos=[Desktop]::Client($PID,$source.Window)
    [Desktop]::Move(($pos.Left+65),($pos.Top+21))
    $launch=[Desktop]::PrepareLaunch()
    try{if(!$source.Active()){throw 'lost fixture'}}finally{[Desktop]::Release($launch)}
    [Desktop]::Key($PID,$source.Window,66,91)
    Assert-ShellFocus
    $popup=Open-Popup 'appkey'
    Send-MenuKey $popup 35 'tray-app.quit'
    Send-MenuKey $popup 40 'tray-panel'
    Send-MenuKey $popup 38 'tray-app.quit'
    Send-MenuKey $popup 36 'tray-panel'
    Send-MenuKey $popup 32 ''
    Wait-MenuClose $popup
    Test-Panel 'space'
    $popup=Open-Popup 'keyboard'
    Select-Command $popup 0
    Assert-ShellFocus
    $popup=Open-Popup 'right'
    Close-FromOutside $popup
    Assert-Background
    Write-Step 'tray-keys' @{win_b=$true;app_key=$true;shift_f10=$true;wrap=$true;space=$true;outside=$true}
    $popup=Open-Popup 'keyboard'
    Send-MenuKey $popup 36 'tray-panel'
    $initial=if($locale -eq 'zh'){'打'}else{'o'}
    foreach($id in 'tray-app.settings','tray-app.guide','tray-image.open','tray-panel'){
        Assert-MenuOwner $popup
        if($locale -eq 'zh'){[Desktop]::Unicode($app.Id,$popup,$initial)}else{Send-Key $popup 79}
        Wait-MenuFocus $popup $id
    }
    Assert-MenuOwner $popup
    if($locale -eq 'zh'){[Desktop]::Unicode($app.Id,$popup,'图')}else{Send-Key $popup 73}
    Wait-MenuClose $popup
    $history=if($locale -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $window=Wait-Window $history
    [Desktop]::Close($app.Id,$window)
    Wait-Window $history -Closed
    Assert-Background
    Write-Step 'tray-initial' @{cycle=4;single='history.images';selection=$true}
}
function Test-TrayStress([int]$Cycles){
    foreach($i in 1..$Cycles){
        foreach($entry in 'right','keyboard'){
            $script:stage="repeat-$i-$entry"
            $popup=Open-Popup $entry
            if($entry -eq 'right' -and $i % 2 -eq 0){
                Close-FromOutside $popup
            }else{
                Send-MenuKey $popup 36 'tray-panel'
                Send-MenuKey $popup 38 'tray-app.quit'
                Select-Command $popup 0
            }
            Assert-Background
        }
    }
    Write-Step 'tray-stress' @{mouse=$Cycles;keyboard=$Cycles;source='Explorer'}
}

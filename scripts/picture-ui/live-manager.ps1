using namespace Lexift.Appearance
using namespace Lexift.PictureTests

function Measure-ManagerCover([string]$Moment){
    Confirm-PictureFixture
    $box=[Desktop]::Client($app.Id,$manager)
    $x=$box.Left+[int]($box.Width/2)
    $y=$box.Top+[int]($box.Height/2)
    $managerHit=[Pin]::HitOwner($app.Id,$PID,$manager,$x,$y)
    $pinHit=[Pin]::HitOwner($app.Id,$PID,$pin,$x,$y)
    Write-Record 'checks.jsonl' @{test=$stage;moment=$Moment;foreground=[Desktop]::GetForegroundWindow() -eq $manager;manager_hit=$managerHit -eq 'pin';live_hit=$pinHit -eq 'pin'}
    if($managerHit -ne 'pin' -or [Desktop]::GetForegroundWindow() -ne $manager){throw 'visible pin obscured its active manager'}
}

function Test-LiveManager {
    $script:stage="$tag/mixed"
    Confirm-PictureFixture
    Invoke-PictureAction 'clipboard-pin.text' 'wztt'
    $text=Wait-VisiblePin $textTitle
    Wait-TestFocus
    Invoke-PictureAction 'pin.manage' 'pin manager'
    $manager=Wait-Window $managerTitle
    $tree=Wait-Controls $manager @('picture-manager','picture-manager-close')
    $rows=@($tree.Keys|Where-Object {$_ -match '^picture-row-[0-9]+$'}|Sort-Object {$tree[$_].y})
    $liveName=if($zh){'实时贴图'}else{'Live pin'}
    $textName=if($zh){'文字贴图'}else{'Text pin'}
    if($rows.Count -ne 2 -or $tree[$rows[0]].name -cne $liveName -or $tree[$rows[1]].name -cne $textName){throw 'mixed pin row mismatch'}
    $row=$rows[0]
    [void](Wait-Controls $manager @($row) @($row))
    Save-PictureFrame $manager 'selection'
    $script:stage="$tag/cancel"
    Send-Key $manager 46
    [void](Wait-Controls $manager @('picture-manager-confirm'))
    Save-PictureFrame $manager 'confirm'
    Send-Key $manager 27
    Wait-Absent $manager @('picture-manager-confirm')
    [void](Wait-Controls $manager @($row) @($row))
    if((Wait-ImagePin 450 380) -ne $pin -or (Wait-VisiblePin $textTitle) -ne $text){throw 'live confirmation discarded a pin'}
    $script:stage="$tag/single-hide"
    Send-Key $manager 32
    Wait-Window $pinTitle -Closed
    if((Wait-VisiblePin $textTitle) -ne $text){throw 'unrelated text visibility'}
    Send-Key $manager 32
    if((Wait-ImagePin 450 380) -ne $pin){throw 'manager replaced the live pin'}
    if([Desktop]::GetForegroundWindow() -ne $manager){throw 'manager lost foreground'}
    Measure-ManagerCover 'after-reveal'
    if ($case -eq 'closeLive') {
        $script:stage="$tag/close-confirmed"
        Send-Key $manager 46
        [void](Wait-Controls $manager @('picture-manager-confirm'))
        Send-Key $manager 13
        Wait-Window $pinTitle -Closed
        Wait-Absent $manager @($row)
        [void](Wait-Controls $manager @($rows[1]) @($rows[1]))
        if([Desktop]::Alive($app.Id,$pin)){throw 'live pin still allocated'}
        [void](Set-CaptureDocument $desktopSource -Axis Vertical -Dpi $scale -Offset 355)
        Write-Record 'checks.jsonl' @{test=$stage;retired=$true;source_alive=$true;next_selected=$true}
        Save-PictureFrame $manager 'remaining'
    } else {
        $script:stage="$tag/freeze-selected"
        # Closing only the owned probe triggers automatic freeze. Keep the
        # manager open and verify no new identity or selection is introduced.
        Stop-OcrSource $desktopSource
        $staticName=if($zh){'图片贴图'}else{'Image pin'}
        $clock=[Diagnostics.Stopwatch]::StartNew()
        do {
            $tree=Wait-Controls $manager @($row,$rows[1]) @($row)
            if($tree[$row].name -ceq $staticName){break}
            if($clock.ElapsedMilliseconds -gt 4100){throw 'managed freeze timeout'}
            [Threading.Thread]::Sleep(40)
        }while($true)
        if((Wait-ImagePin 450 380) -ne $pin){throw 'managed freeze identity'}
        Measure-ManagerCover 'after-freeze'
        Save-PictureFrame $manager 'frozen'
        Write-Record 'checks.jsonl' @{test=$stage;same_row=$true;selected=$true;visible_text=$true}
    }
    if((Wait-VisiblePin $textTitle) -ne $text){throw 'lost text identity'}
    Send-Key $manager 35
    [void](Wait-Controls $manager @($rows[1]) @($rows[1]))
    Send-Key $manager 46
    Wait-Window $textTitle -Closed
    Wait-Absent $manager @($rows[1])
    Send-Key $manager 27
    Wait-Window $managerTitle -Closed
}

function Test-LiveShutdown {
    $script:stage="$tag/quit"
    Confirm-PictureFixture
    $owner=$app.Id
    $targets=@($pin)
    foreach($side in 'Top','Bottom','Left','Right'){
        $strip=[Pin]::Edge($owner,$pin,$side,$true)
        if ($strip -eq [IntPtr]::Zero){throw 'live shadow missing'}
        $targets+=$strip
    }
    Quit-FromPanel
    foreach($target in $targets){if([Desktop]::Alive($owner,$target)){throw 'owned window survived controlled shutdown'}}
    [void](Set-CaptureDocument $desktopSource -Axis Vertical -Dpi $scale -Offset 263)
    Write-Record 'checks.jsonl' @{test=$stage;source_alive=$true;retired=$targets.Count;exit_code=0}
}

function Test-FreezeFromPin {
    $script:stage="$tag/stream-menu"
    Set-TestFocus
    Invoke-PinPointer 'right'
    $popup=Wait-Window $popupTitle
    $live=Wait-Controls $popup @('picture-menu-freeze','picture-menu-zoom')
    if($live.ContainsKey('picture-menu-copy') -or $live.ContainsKey('picture-menu-edit')){throw 'unexpected static operation'}
    Save-Client $popup "$tag-stream-menu"|Out-Null
    $script:stage="$tag/freeze"
    if($case -eq 'client'){
        Invoke-Control $popup 'picture-menu-freeze'
        Wait-Window $popupTitle -Closed
        [Threading.Thread]::Sleep(360)
        [void](Set-CaptureDocument $desktopSource -Axis Clear -Dpi $scale)
        [Threading.Thread]::Sleep(200)
        Stop-OcrSource $desktopSource
    }else{
        Send-Key $popup 27
        Wait-Window $popupTitle -Closed
        Stop-OcrSource $desktopSource
        [Threading.Thread]::Sleep(630)
    }
}

function Remove-MixedStill([IntPtr]$Still,[switch]$Frozen) {
    Confirm-PictureFixture
    Invoke-PictureAction 'pin.manage' 'pin manager'
    $manager=Wait-Window $managerTitle
    $tree=Wait-Controls $manager @('picture-manager','picture-manager-close')
    $rows=@($tree.Keys|Where-Object {$_ -match '^picture-row-[0-9]+$'}|Sort-Object {$tree[$_].y})
    $ordinary=if($zh){'图片贴图'}else{'Image pin'}
    $first=if($Frozen){$ordinary}elseif($zh){'实时贴图'}else{'Live pin'}
    if($rows.Count -ne 2 -or $tree[$rows[0]].name -cne $first -or $tree[$rows[1]].name -cne $ordinary){
        throw 'wrong mixed pin order'
    }
    Assert-ManagerSpacing $manager $tree $rows
    Send-Key $manager 35
    $selected=Wait-Controls $manager @($rows[0],$rows[1]) @($rows[1])
    $kind=if($Frozen){'frozen'}else{'live'}
    Save-PictureFrame $manager "$kind-order"
    Assert-ManagerSpacing $manager $selected $rows
    $settled=Wait-Controls $manager @($rows[0],$rows[1]) @($rows[1])
    Assert-ManagerSpacing $manager $settled $rows
    if($settled[$rows[0]].y -ne $tree[$rows[0]].y){throw 'manager row padding changed'}
    Send-Key $manager 46
    Wait-Absent $manager @($rows[1])
    [void](Wait-Controls $manager @($rows[0]) @($rows[0]))
    $set=Wait-ImageSet 1
    if($set[0] -ne $pin -or [Desktop]::Alive($app.Id,$Still)){throw 'ordinary pin identity changed'}
    Send-Key $manager 27
    Wait-Window $managerTitle -Closed
}

function Test-MixedLive {
    $script:stage="$tag/coexist"
    $other=@($desktopSource.Displays|Where-Object Dpi -ne $scale)
    if($other.Count -ne 1){throw 'wrong mixed pin screen'}
    $other=$other[0]
    Confirm-PictureFixture
    $original=Wait-Sibling $pin 450 380
    Invoke-PictureAction 'pin.toggle-visibility' 'toggle pins'
    [void](Wait-ImageSet 0)
    if(![Desktop]::Alive($app.Id,$pin)){throw 'live identity lost'}
    $shots=Open-Screen $other.Dpi
    Select-Block $shots 700 440 420 260
    Send-Key $shots.main 84 17
    Wait-RegionClosed $shots
    $visible=Wait-ImageSet 1
    $still=$visible[0]
    $area=Wait-Sibling $still 420 260
    if($still -eq $pin -or [Desktop]::Owned($app.Id,$pin) -or ![Desktop]::Alive($app.Id,$pin)){
        throw 'hidden pin became visible'
    }
    if([Desktop]::GetDpiForWindow($still) -ne $other.Dpi){throw 'wrong mixed pin screen'}
    $color=if($desktopSource.Displays[0].Hwnd -eq $other.Hwnd){'29485F'}else{'55416E'}
    [Threading.Thread]::Sleep(220)
    $sample=Save-Client $still "$tag-ordinary"
    if($sample.Count($color,3) -ne 420*260){throw 'mixed pin pixels differ'}
    Write-Record 'checks.jsonl' @{test=$stage;source_dpi=$scale;second_dpi=$other.Dpi;hidden_stayed_hidden=$true;visible_pixels=420*260}

    $script:stage="$tag/show-all"
    Invoke-PictureAction 'pin.toggle-visibility' 'toggle pins'
    [void](Wait-ImageSet 0)
    Invoke-PictureAction 'pin.toggle-visibility' 'toggle pins'
    $both=Wait-ImageSet 2
    if($pin -notin $both -or $still -notin $both -or
        !$original.Equals([Desktop]::Client($app.Id,$pin)) -or !$area.Equals([Desktop]::Client($app.Id,$still))){
        throw 'live identity lost'
    }
    Remove-MixedStill $still
    Write-Record 'checks.jsonl' @{test=$stage;two_screens=$true;removed_still=$true;live_retained=$true}
    Test-FreezeFromPin

    $script:stage="$tag/restore-after-freeze"
    Invoke-PictureAction 'pin.restore' 'reopen pin'
    $both=Wait-ImageSet 2
    $fresh=@($both|Where-Object {$_ -ne $pin})
    if($fresh.Count -ne 1 -or $fresh[0] -eq $still -or $pin -notin $both){throw 'restored an unrelated frame'}
    $again=Wait-Sibling $fresh[0] 420 260
    if(!$again.Equals($area) -or !$original.Equals([Desktop]::Client($app.Id,$pin))){throw 'restored an unrelated frame'}
    Wait-TestFocus
    [Threading.Thread]::Sleep(175)
    $sample=Save-Client $fresh[0] "$tag-restored-ordinary"
    if($sample.Count($color,3) -ne 420*260){throw 'mixed pin pixels differ'}
    Remove-MixedStill $fresh[0] -Frozen
    Write-Record 'checks.jsonl' @{test=$stage;new_still_hwnd=$true;frozen_owner_same=$true;
        exact_restored=420*260;live_did_not_replace_last_closed=$true}
}

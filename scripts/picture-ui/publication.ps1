using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Set-HeldCopy {
    Confirm-PictureFixture
    $marker=Join-Path $directory 'picture-copy-delay'
    if([Native]::Inspect($marker,$false)){throw 'copy marker collision'}
    $file=[IO.File]::Open($marker,[IO.FileMode]::CreateNew,[IO.FileAccess]::ReadWrite,[IO.FileShare]::Read)
    try {
        $payload=[Text.Encoding]::ASCII.GetBytes('hold')
        $file.Write($payload,0,$payload.Length)
        $file.Flush($true)
        $script:holdIdentity=[Native]::FileIdentity($file.SafeFileHandle)
    } finally {$file.Dispose()}
}

function Enable-FreshCopy {
    Confirm-PictureFixture
    $marker=Join-Path $directory 'picture-copy-delay'
    $prior=Join-Path $directory 'picture-copy-delay-retired'
    if([Native]::Inspect($marker,$false) -cne $holdIdentity -or [IO.File]::ReadAllText($marker) -cne 'hold' -or
       [Native]::Inspect($prior,$false) -or [IO.Path]::GetDirectoryName($marker) -cne $directory -or
       [IO.Path]::GetDirectoryName($prior) -cne $directory){throw 'changed copy marker'}
    Move-Item -LiteralPath $marker -Destination $prior
    if([Native]::Inspect($prior,$false) -cne $holdIdentity){throw 'changed copy marker'}
}

function Test-FreshCopy {
    $script:stage="$tag/hold"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    Set-HeldCopy
    Send-Key $editor 67 17
    Wait-PinMark 'picture-copy-ready'
    $actions=Wait-Controls $editor @('picture-copy','picture-feedback')
    # Read-Controls normalizes localized Cancel buttons to dialog-cancel.
    $cancelId=if($actions.ContainsKey('picture-output-cancel')){'picture-output-cancel'}else{'dialog-cancel'}
    if(!$actions.ContainsKey($cancelId) -or !$actions[$cancelId].enabled -or
       $actions[$cancelId].offscreen -or $actions[$cancelId].name -notin 'Cancel','取消'){
        throw 'missing cancel action'
    }
    if($actions['picture-copy'].enabled){throw 'another copy remained enabled'}
    Save-PictureFrame $editor 'held'
    [Desktop]::Key($app.Id,$editor,67,17)
    $script:stage="$tag/retry"
    Enable-FreshCopy
    $elapsed=[Diagnostics.Stopwatch]::StartNew()
    if($zh){Invoke-Control $editor $cancelId}else{[Desktop]::Key($app.Id,$editor,27,0)}
    [Desktop]::Key($app.Id,$editor,67,17)
    Wait-PinMark 'picture-copy-cancelled'
    Assert-FixturePixels 'copied' 'source'
    Wait-Absent $editor @('picture-output-cancel','dialog-cancel','picture-feedback')
    Wait-Window 'Lexift Next' -Closed
    Assert-CopyDirectory -Published
    [void](Wait-PictureReady $editor '400 × 240 px')
    if([Native]::Inspect((Join-Path $directory 'picture-copy-timeout'),$false)){throw 'copy delayed desktop command'}
    Write-Record 'checks.jsonl' @{test=$stage;elapsed_ms=$elapsed.ElapsedMilliseconds;mouse=$zh;
        cancelled=$true;retry_succeeded=$true;owner_retained=$true}
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
}

function Confirm-BusyVisibility([string]$Sample) {
    Confirm-PictureFixture
    $alive=@($owners|Where-Object {[Desktop]::Alive($ownerId,$_)}).Count
    $hidden=![Desktop]::Owned($ownerId,$first)
    $through=[Desktop]::Owned($ownerId,$second) -and [Pin]::Transparent($ownerId,$second)
    $shown=[Desktop]::Owned($ownerId,$third)
    $expired=[bool][Native]::Inspect((Join-Path $directory 'picture-copy-timeout'),$false)
    Write-Record 'checks.jsonl' @{test=$stage;sample=$Sample;alive=$alive;hidden=$hidden;
        through=$through;shown=$shown;timed_out=$expired}
    if($expired){throw 'copy delayed desktop command'}
    if($alive -ne 15 -or !$hidden -or !$through -or !$shown){throw 'busy visibility changed owners'}
    if(![Desktop]::Client($ownerId,$second).Equals($secondBounds) -or
       ![Desktop]::Client($ownerId,$third).Equals($thirdBounds)){throw 'busy visibility moved a pin'}
    foreach($pin in $first,$second,$third){
        Assert-PinEdges -Hidden:($pin -eq $first)
        if(@($heldEdges|Where-Object {$_ -notin $owners}).Count){throw 'busy visibility replaced an edge'}
    }
}

function Test-BusyVisibility {
    # Three real pin windows, twelve shadow windows and an in-flight copy.
    # The hot panel is a separate controlled HWND and must remain responsive.
    $script:stage="$tag/visibility"
    $secondBounds=[Desktop]::Client($ownerId,$second)
    $thirdBounds=[Desktop]::Client($ownerId,$third)
    [void](Wait-Controls $pin @('picture-pin-copying'))
    Confirm-BusyVisibility 'before'
    Set-TestFocus
    $panel=Open-HotPanel 32
    Invoke-PanelCommand $panel 'toggle pins' 'pin.toggle-visibility'
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while([Desktop]::Alive($ownerId,$panel)){
        if($watch.ElapsedMilliseconds -gt 1450){throw 'panel did not release visibility command'}
        [Threading.Thread]::Sleep(20)
    }
    [Threading.Thread]::Sleep(180)
    Confirm-BusyVisibility 'command'
    $notice=Wait-VisiblePin 'Lexift Next'
    $status=Wait-Controls $notice @('tip-status')
    $expected=if($zh){'无法完成操作，请重试。'}else{"Couldn’t finish the action. Try again."}
    if($status['tip-status'].name -cne $expected -or [Desktop]::GetForegroundWindow() -eq $notice){
        throw 'wrong blocked visibility feedback'
    }
    Save-PictureFrame $notice 'blocked'
    Wait-TestFocus
    $menu=Open-ActiveCopyMenu
    Invoke-Control $menu 'picture-menu-cancel-copy'
    Wait-Window $popupTitle -Closed
    Wait-PinMark 'picture-copy-cancelled'
    Wait-Absent $pin @('picture-pin-copying')
    Wait-Window 'Lexift Next' -Closed
    Assert-CancelledCopy 400
    Confirm-BusyVisibility 'cancelled'
    $script:stage="$tag/visibility-retry"
    Invoke-PictureAction 'pin.toggle-visibility' 'toggle pins'
    Wait-Window $pinTitle -Closed
    foreach($item in $owners){
        if(![Desktop]::Alive($ownerId,$item) -or [Desktop]::Owned($ownerId,$item)){
            throw 'visibility retry did not hide the group'
        }
    }
    Assert-PinEdges -Hidden
    Assert-CopyDirectory
    Write-Record 'checks.jsonl' @{test=$stage;visible_before=2;visible_after=0;
        cancelled=$true;retained=15;late_toggle=$false;retry=$true}
}

function Test-PicturePublicationExit {
    $script:stage="$tag/mixed"
    $first=$pin=Wait-ImagePin 400 240
    Wait-TestFocus
    Invoke-PinChoice @('hide')
    Wait-Window $pinTitle -Closed
    Assert-PinEdges -Hidden
    $edges=@($heldEdges)
    Invoke-PictureAction 'pin.image' 'pin image'
    $second=$pin=Wait-ImagePin 400 240
    Wait-TestFocus
    Invoke-PinChoice @('window','passthrough')
    Wait-Window 'Lexift Next' -Closed
    if(![Pin]::Transparent($app.Id,$second)){throw 'expected a passive transparent image'}
    Assert-PinEdges
    $edges+=@($heldEdges)
    Invoke-PictureAction 'pin.image' 'pin image'
    $visible=Wait-ImageSet 2
    $third=$pin=@($visible|Where-Object {$_ -ne $second})[0]
    Wait-TestFocus
    Assert-PinEdges
    $edges+=@($heldEdges)
    $owners=@($first,$second,$third)+$edges
    if($owners.Count -ne 15 -or @($owners|Sort-Object -Unique).Count -ne 15){throw 'mixed picture owner mismatch'}
    $ownerId=$app.Id
    $script:stage="$tag/hold"
    $isPreview=$suite -eq 'previewExit'
    $isClose=$suite -eq 'copyClose'
    if($isPreview){
        $menu=Open-ImageMenu
        Invoke-Control $menu 'picture-menu-save'
        Wait-Window $popupTitle -Closed
        $dialog=Wait-Window $saveTitle
        [void](Wait-Controls $dialog @('picture-save-name','picture-save-submit'))
        Save-PictureFrame $dialog 'preview'
        $owners+=@($dialog)
    }else{
        Set-HeldCopy
        Invoke-PinChoice @('copy')
        Wait-PinMark 'picture-copy-ready'
    }
    if(![Desktop]::Alive($ownerId,$first) -or [Desktop]::Owned($ownerId,$first) -or
       ![Pin]::Transparent($ownerId,$second) -or ![Desktop]::Owned($ownerId,$third)){
        throw 'mixed picture owner mismatch'
    }
    $timer=[Diagnostics.Stopwatch]::StartNew()
    if($suite -eq 'copyVisibility'){
        Test-BusyVisibility
        return
    }
    if($isClose){
        $script:stage="$tag/close"
        [Desktop]::Close($ownerId,$third)
        Wait-PinMark 'picture-copy-cancelled'
        $remaining=Wait-ImageSet 1
        if($remaining[0] -ne $second -or [Desktop]::Alive($ownerId,$third)){throw 'copy source survived close'}
        foreach($edge in $heldEdges){if([Desktop]::Alive($ownerId,$edge)){throw 'copy source survived close'}}
        if([Native]::Inspect((Join-Path $directory 'copied.png'),$false)){throw 'copy completed after close'}
        Assert-CancelledCopy
        Write-Record 'checks.jsonl' @{test=$stage;elapsed_ms=$timer.ElapsedMilliseconds;cancelled=$true;other_pins_alive=$true}
        $script:stage="$tag/reopen"
        Enable-FreshCopy
        Invoke-PictureAction 'pin.restore' 'reopen pin'
        $pair=Wait-ImageSet 2
        if($second -notin $pair -or $third -in $pair){throw 'old picture reused'}
        $pin=@($pair|Where-Object {$_ -ne $second})[0]
        [void](Wait-Sibling $pin 400 240)
        Assert-PinEdges
        $owners+=@($pin)+@($heldEdges)
        Invoke-PinChoice @('direction','right')
        [void](Wait-Sibling $pin 240 400)
        Invoke-PinChoice @('copy')
        Assert-FixturePixels 'copied' 'rotate'
        Wait-Window 'Lexift Next' -Closed
        Write-Record 'checks.jsonl' @{test=$stage;new_window=$true;rotated=$true;late_publication=$false}
        $timer.Restart()
    }
    $script:stage="$tag/exit"
    Set-TestFocus
    try {
        $panel=Open-HotPanel 32
    }catch{
        Confirm-PictureFixture
        Write-Record 'checks.jsonl' @{test=$stage;panel_failed_ms=$timer.ElapsedMilliseconds;
            timed_out=[bool][Native]::Inspect((Join-Path $directory 'picture-copy-timeout'),$false);
            observed_cancel=[bool][Native]::Inspect((Join-Path $directory 'picture-copy-cancelled'),$false)}
        throw
    }
    $panelMs=$timer.ElapsedMilliseconds
    $timedOut=[bool][Native]::Inspect((Join-Path $directory 'picture-copy-timeout'),$false)
    if($isPreview -and ![Desktop]::Owned($ownerId,$dialog)){throw 'preview released before shutdown'}
    Write-Record 'checks.jsonl' @{test=$stage;panel_ms=$panelMs;timed_out=$timedOut;preview=$isPreview}
    Invoke-PanelCommand $panel 'quit' 'app.quit'
    Confirm-Exit
    Wait-KeyState 32 $true
    if([Native]::Inspect($directory,$true) -cne $key){throw 'changed image fixture'}
    foreach($target in $owners){if([Desktop]::Alive($ownerId,$target)){throw 'owned picture survived shutdown'}}
    $unexpected=if($isClose){@('output.png')}else{@('output.png','copied.png')}
    foreach($relative in $unexpected){
        if([Native]::Inspect((Join-Path $directory $relative),$false)){throw 'copy completed after close'}
    }
    $timedOut=$timedOut -or [bool][Native]::Inspect((Join-Path $directory 'picture-copy-timeout'),$false)
    $cancelled=[bool][Native]::Inspect((Join-Path $directory 'picture-copy-cancelled'),$false)
    Write-Record 'checks.jsonl' @{test=$stage;retired=$owners.Count;exit_ms=$timer.ElapsedMilliseconds;
        panel_ms=$panelMs;preview=$isPreview;timed_out=$timedOut;observed_cancel=$cancelled}
    if($timedOut){throw 'copy delayed desktop command'}
    if(!$isPreview -and !$cancelled){throw 'missing worker acknowledgement'}
    Assert-CopyDirectory -Published:$isClose
}

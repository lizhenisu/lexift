#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.ScrollTests

# Only for a native-tests build with the post-encode, pre-commit marker.
function Start-ScrollCopyHold([ValidateSet('hold','picture','editor')][string]$Payload='hold') {
    Confirm-PictureFixture
    if ($identity -cnotmatch '^[a-f0-9]{32}$' -or
        $directory -cne (Join-Path $root "target/m3/profiles/$identity")) {
        throw 'unexpected scroll receipt'
    }
    foreach ($mark in 'delay','ready','cancelled','stale','timeout') {
        if ([Native]::Inspect((Join-Path $directory "lexift-scroll-copy-$mark"),$false)) {
            throw 'scroll receipt was reused'
        }
    }
    $stream=[IO.File]::Open((Join-Path $directory 'lexift-scroll-copy-delay'),'CreateNew','ReadWrite','Read')
    try {
        $stream.Write([Text.Encoding]::ASCII.GetBytes($Payload))
        $stream.Flush($true)
        return [Native]::FileIdentity($stream.SafeFileHandle)
    } finally {$stream.Dispose()}
}

function Wait-ScrollReceipt([ValidateSet('ready','stale','cancelled')][string]$Mark) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $file=Join-Path $directory "lexift-scroll-copy-$Mark"
    $timeout=Join-Path $directory 'lexift-scroll-copy-timeout'
    do {
        Confirm-PictureFixture
        $token=[Native]::Inspect($file,$false)
        if ([Native]::Inspect($timeout,$false) -or $clock.ElapsedMilliseconds -gt 3000) {
            throw 'scroll receipt timeout'
        }
        if ($token) {break}
        [Threading.Thread]::Sleep(20)
    } while ($true)
    if ([IO.FileInfo]::new($file).Length -ne 0){throw 'unexpected scroll receipt'}
    return $token
}

function Save-ScrollReceipts([hashtable]$Identities,[ValidateSet('hold','picture','editor')][string]$Payload='hold') {
    Confirm-PictureFixture
    foreach ($mark in 'delay','ready','cancelled','stale','timeout') {
        $file=Join-Path $directory "lexift-scroll-copy-$mark"
        $current=[Native]::Inspect($file,$false)
        if (!$Identities.ContainsKey($mark)) {
            if ($current){throw 'unexpected scroll receipt'}
            continue
        }
        $retained=Join-Path $directory "retired-$iteration-lexift-scroll-copy-$mark"
        if (!$current -or $current -cne $Identities[$mark] -or [Native]::Inspect($retained,$false) -or
            [IO.Path]::GetDirectoryName($file) -cne $directory -or
            [IO.Path]::GetDirectoryName($retained) -cne $directory) {throw 'scroll receipt was reused'}
        if ($mark -eq 'delay' -and [IO.File]::ReadAllText($file) -cne $Payload) {throw 'unexpected scroll receipt'}
        Move-Item -LiteralPath $file -Destination $retained
        if ([Native]::Inspect($retained,$false) -cne $current){throw 'unexpected scroll receipt'}
    }
    Write-Record 'checks.jsonl' @{stage=$stage;iteration=$iteration;cancelled=$Identities.ContainsKey('cancelled');
        stale=$Identities.ContainsKey('stale');ready=$true;remaining=0;clipboard=$false}
}

function Assert-HeldScrollReady {
    $tree=Wait-Controls $bar @('capture-scroll-status','capture-scroll-copy','capture-scroll-close')
    $busy=if ($zh){'正在处理…'}else{'Working…'}
    if ($tree['capture-scroll-status'].name -cne $busy -or $tree['capture-scroll-copy'].enabled -or
        !$tree['capture-scroll-close'].enabled -or [Desktop]::GetForegroundWindow() -ne $bar) {
        throw 'held scroll lost the keyboard'
    }
}

function Stop-HeldScroll([hashtable]$Signals) {
    if ($case -like '*Focus') {
        $script:stage="$tag/sibling"
        $sibling=Move-ToOtherFixture
        $Signals.stale=Wait-ScrollReceipt 'stale'
        Wait-ScrollSize 77 -Paused
        $failed=if ($zh){'未完成，可重试或继续滚动'}else{'Could not finish. Retry or resume scrolling.'}
        Wait-AutomaticState $false $failed
        if ([Desktop]::GetForegroundWindow() -ne $sibling) {throw 'stale publication stole focus'}
        $route='source-switch'
    } else {
        $script:stage="$tag/retire-$iteration"
        switch (($iteration-1)%3) {
            0 {[Desktop]::Key($app.Id,$bar,27,0);$route='escape'}
            1 {[Desktop]::Key($app.Id,$bar,87,17);$route='ctrl-w'}
            2 {[Desktop]::Close($app.Id,$bar);$route='close'}
        }
        $Signals.cancelled=Wait-ScrollReceipt 'cancelled'
        Wait-Window $scrollTitle -Closed
    }
    $settle=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-PictureFixture
        $remaining=[IO.Directory]::GetFiles($directory,'.lexift-next-*.part').Length
        foreach ($title in $pinTitle,$editorTitle) {
            if ([Wheel]::Visible($app.Id,$title,$false)){throw 'retired handoff showed a window'}
            $remaining+=[Wheel]::Owners($app.Id,$title)
        }
        if ($case -notlike '*Focus') {
            foreach ($title in $scrollTitle,$guideTitle,$previewTitle) {
                $remaining+=[Wheel]::Owners($app.Id,$title)
            }
        }
        if (!$remaining) {break}
        if ($settle.ElapsedMilliseconds -gt 2200){throw 'old scroll result still reserved'}
        [Threading.Thread]::Sleep(20)
    } while ($true)
    Assert-ScrollNotPublished
    return $route
}

function Test-HeldScrollCopy {
    $script:stage="$tag/staging-$iteration"
    if ($case -eq 'PublishCancel' -and $iteration -gt $Cycles) {
        Test-QueuedScrollExit
        return
    }
    Assert-ScrollNotPublished
    Show-Document 317
    Wait-ScrollSize 77
    $signals=@{delay=(Start-ScrollCopyHold)}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($app.Id,$bar,67,17)
    $signals.ready=Wait-ScrollReceipt 'ready'
    $readyMs=$clock.ElapsedMilliseconds
    $staged=@(Get-ChildItem -LiteralPath $directory -File -Force -Filter '.lexift-next-*.part')
    if ($staged.Count -ne 1 -or $staged[0].Length -le 8 -or
        ($staged[0].Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        [Native]::Inspect((Join-Path $directory 'scroll-copy.png'),$false)) {
        throw 'held copy was not staged'
    }
    Assert-HeldScrollReady
    # A second attempt while waiting cannot start a new writer.
    Send-Key $bar 67 17
    $route=Stop-HeldScroll $signals
    Write-Record 'checks.jsonl' @{stage=$stage;held_ms=$readyMs;elapsed_ms=$clock.ElapsedMilliseconds;
        target=$route;staged=1;remaining=0;clipboard=$false}
    Save-ScrollReceipts $signals
    if ($case -eq 'PublishFocus') {
        # Retry on the unchanged result, even after the source has scrolled.
        Show-Document 406
        Restore-HeldScrollFocus
        Copy-Scroll 240 317
    }
}

function Restore-HeldScrollFocus {
    Confirm-PictureFixture
    Set-OcrSourceForeground $desktopSource -Dpi $scale
    Read-ResumeOwner $desktopSource.Foreground 'toolbar'
    Restore-ScrollFocus
    Wait-ScrollSize 77 -Paused
}

function Start-ScrollWindow([bool]$AsPin) {
    Confirm-PictureFixture
    if ([Desktop]::GetForegroundWindow() -ne $bar) {throw 'unexpected handoff owner'}
    if ($AsPin) {
        [Desktop]::Key($app.Id,$bar,84,17)
    } else {
        [Desktop]::Key($app.Id,$bar,69,0)
    }
}

function Wait-DeliveredPin([IntPtr]$Window) {
    Confirm-PictureFixture
    $area=[Desktop]::Client($app.Id,$Window)
    $x=[int]($area.Left+$area.Width*0.28)
    $y=[int]($area.Top+$area.Height*0.34)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $owner=[Lexift.PictureTests.Pin]::HitOwner($app.Id,$desktopSource.Pid,$Window,$x,$y)
        if ($owner -eq 'pin') {break}
        if ($owner -eq 'other' -or $clock.ElapsedMilliseconds -gt 660) {throw 'pointer target changed'}
        [Threading.Thread]::Sleep(20)
    } while ($true)
    Write-Record 'checks.jsonl' @{stage=$stage;target=$owner;hit_ms=$clock.ElapsedMilliseconds}
}

function Test-ScrollWindowResult([bool]$AsPin,[int]$Begin) {
    $script:stage="$tag/handoff-$iteration"
    Assert-ScrollNotPublished
    $end=$Begin+77
    Start-ScrollWindow $AsPin
    if ($AsPin) {
        $pin=Wait-ImagePin
        Assert-Output 'scroll-copy' $Begin $end
    } else {
        $editor=Wait-Window $editorTitle
        $dims=if($horizontal){'527 × 380 px'}else{'450 × 457 px'}
        [void](Wait-PictureReady $editor $dims)
        Assert-ScrollNotPublished
    }
    Wait-Window $scrollTitle -Closed
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-PictureFixture
        $owners=0
        foreach ($title in $scrollTitle,$guideTitle,$previewTitle){
            $owners+=[Wheel]::Owners($app.Id,$title)
        }
        if (!$owners) {break}
        if ($clock.ElapsedMilliseconds -gt 1500){throw 'live scroll survived handoff'}
        [Threading.Thread]::Sleep(20)
    } while ($true)
    if ($AsPin) {
        Wait-DeliveredPin $pin
        $popup=Open-ImageMenu
        Invoke-Control $popup 'picture-menu-copy'
        Wait-Window $popupTitle -Closed
    } else {
        Send-Key $editor 67 17
    }
    Assert-Output 'copied' $Begin $end
    Wait-Window 'Lexift Next' -Closed
    if ($AsPin) {
        $popup=Open-ImageMenu
        Send-Key $popup 35
        Send-Key $popup 13
        Wait-Window $pinTitle -Closed
    } else {
        Send-Key $editor 27
        Wait-Window $editorTitle -Closed
    }
    Write-Record 'checks.jsonl' @{stage=$stage;pin=$AsPin;released=$true;
        old_controls=$owners;first=$Begin;last=$end;clipboard=$false}
}

function Test-HeldScrollWindow {
    $script:stage="$tag/staging-$iteration"
    $asPin=$case -like 'MountPin*'
    $lostFocus=$case -like '*Focus'
    $pending=if ($asPin){$pinTitle}else{$editorTitle}
    if (!$lostFocus -and $iteration -gt $Cycles) {
        Show-Document 1282
        Wait-ScrollSize 77
        Test-ScrollWindowResult $asPin 1205
        return
    }
    Assert-ScrollNotPublished
    foreach ($title in $pinTitle,$editorTitle) {
        if ([Wheel]::Owners($app.Id,$title)){throw 'unexpected handoff owner'}
    }
    Show-Document 317
    Wait-ScrollSize 77
    # Binding a document to a retained pin changes Origin to Pin before
    # the hidden HWND is built, whether from the toolbar or the editor.
    $payload=if ($asPin){'editor'}else{'picture'}
    $signals=@{delay=(Start-ScrollCopyHold $payload)}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    Start-ScrollWindow $asPin
    $signals.ready=Wait-ScrollReceipt 'ready'
    $readyMs=$clock.ElapsedMilliseconds
    # Identity and visibility are deliberately separate observations: the
    # pending editor or pin already has a real HWND but cannot be shown yet.
    if ([Wheel]::Owners($app.Id,$pending) -ne 1){throw 'unexpected handoff owner'}
    if ([Wheel]::Visible($app.Id,$pending,$false)){throw 'window appeared before handoff'}
    Assert-HeldScrollReady
    $route=Stop-HeldScroll $signals
    Write-Record 'checks.jsonl' @{stage=$stage;pin=$asPin;target=$route;hidden=$true;
        held_ms=$readyMs;elapsed_ms=$clock.ElapsedMilliseconds;remaining=0;clipboard=$false}
    Save-ScrollReceipts $signals $payload
    if ($lostFocus) {
        Show-Document 406
        Restore-HeldScrollFocus
        Test-ScrollWindowResult $asPin 240
    }
}

function Test-EditorPinTransfer {
    $script:stage="$tag/open-editor"
    Confirm-PictureFixture
    Show-Document 317
    Wait-ScrollSize 77
    Send-Key $bar 69
    $editor=Wait-Window $editorTitle
    Wait-Window $scrollTitle -Closed
    # The editor is now independent. Retire only the synthetic fullscreen
    # source so every subsequent pointer target is our own editor or pin.
    Stop-OcrSource $desktopSource
    if ((Wait-Window $editorTitle) -ne $editor) {throw 'unexpected handoff owner'}
    $dims=if ($horizontal){'527 × 380 px'}else{'450 × 457 px'}
    [void](Wait-PictureReady $editor $dims)
    Assert-ScrollNotPublished

    $script:stage="$tag/before-reveal"
    $signals=@{delay=(Start-ScrollCopyHold 'editor')}
    Invoke-Control $editor 'picture-pin'
    $signals.ready=Wait-ScrollReceipt 'ready'
    if ([Wheel]::Owners($app.Id,$pinTitle) -ne 1) {throw 'unexpected handoff owner'}
    if ([Wheel]::Visible($app.Id,$pinTitle,$false)){throw 'window appeared before handoff'}
    if ([Desktop]::GetForegroundWindow() -ne $editor) {throw 'unexpected handoff owner'}
    $close=$case -eq 'FromEditorClose'
    $lost=$case -eq 'FromEditorFocus'
    if ($lost) {
        Set-TestFocus
        $signals.stale=Wait-ScrollReceipt 'stale'
    } else {
        if ($close){[Desktop]::Close($app.Id,$editor)}else{Send-Key $editor 27}
        $signals.cancelled=Wait-ScrollReceipt 'cancelled'
    }
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while ([Wheel]::Owners($app.Id,$pinTitle) -or ($close -and [Desktop]::Alive($app.Id,$editor))) {
        Confirm-PictureFixture
        if ([Wheel]::Visible($app.Id,$pinTitle,$false)){throw 'retired handoff showed a window'}
        if ($timer.ElapsedMilliseconds -gt 2800){throw 'old scroll result still reserved'}
        [Threading.Thread]::Sleep(20)
    }
    Assert-ScrollNotPublished
    Save-ScrollReceipts $signals 'editor'
    Write-Record 'checks.jsonl' @{stage=$stage;hidden=$true;closed=$close;lost_focus=$lost;
        published=$false;clipboard=$false}
    if ($close) {
        [Threading.Thread]::Sleep(350)
        Assert-ScrollNotPublished
        if ([Wheel]::Owners($app.Id,$editorTitle) -or [Wheel]::Owners($app.Id,$pinTitle)) {
            throw 'retired handoff showed a window'
        }
        return
    }

    $script:stage="$tag/retry-pin"
    $state=Wait-PictureReady $editor $dims
    if ($lost) {
        Wait-TestFocus
        $box=[Desktop]::Client($app.Id,$editor)
        $node=$state['picture-dimensions']
        [Desktop]::Click($app.Id,$editor,($box.Left+$node.x+$node.width/2),($box.Top+$node.y+$node.height/2))
    }
    if ((Wait-Window $editorTitle) -ne $editor -or $state['picture-undo'].enabled -or
        $state['picture-redo'].enabled) {throw 'unexpected handoff owner'}
    Assert-ScrollNotPublished
    Invoke-Control $editor 'picture-pin'
    $pin=Wait-ImagePin
    Assert-Output 'capture-copy' 240 317
    if ([Wheel]::Owners($app.Id,$pinTitle) -ne 1 -or (Wait-Window $editorTitle) -ne $editor) {
        throw 'unexpected handoff owner'
    }
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    Wait-DeliveredPin $pin
    $popup=Open-ImageMenu
    Invoke-Control $popup 'picture-menu-copy'
    Wait-Window $popupTitle -Closed
    Assert-Output 'copied' 240 317
    Wait-Window 'Lexift Next' -Closed
    $popup=Open-ImageMenu
    Send-Key $popup 35
    Send-Key $popup 13
    Wait-Window $pinTitle -Closed
    Write-Record 'checks.jsonl' @{stage=$stage;delivered=$true;copied=$true;clipboard=$false}
}

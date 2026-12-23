using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.ScrollTests

function Prepare-MarkedSelection {
    $script:stage="$tag/draw"
    Confirm-PictureFixture
    Invoke-Control $pair.main 'anno-rectangle'
    [Threading.Thread]::Sleep(160)
    [Desktop]::Drag($app.Id,$pair.main,($card.X+685),($card.Y+431),245,126)
    $before=Wait-Controls $pair.main @('anno-undo','anno-redo')
    if(!$before['anno-undo'].enabled -or $before['anno-redo'].enabled){throw 'missing fresh annotation'}
    $script:stage="$tag/keep"
    Send-Key $pair.main 76
    [void](Wait-Controls $pair.main @('capture-keep','capture-reset'))
    Invoke-Control $pair.main 'capture-keep'
    Wait-Absent $pair.main @('capture-reset')
    $retained=Wait-Controls $pair.main @('anno-undo','anno-redo','capture-size')
    if(!$retained['anno-undo'].enabled -or $retained['anno-redo'].enabled -or
       $retained['capture-size'].name -cne '450 × 380' -or [Wheel]::Visible($app.Id,$scrollTitle,$false)){
        throw 'keep action changed the document'
    }
    Write-Record 'checks.jsonl' @{stage=$stage;kept=$true;editable=$true}
}

function Test-ReturnToInk {
    Confirm-PictureFixture
    if($case -eq 'InkAbort'){
        $script:stage="$tag/drag-escape"
        $handle=$tree['capture-scroll-range']
        $client=[Desktop]::Client($app.Id,$bar)
        $x=[int]($client.Left+$handle.x+$handle.width/2)
        $y=[int]($client.Top+$handle.y+$handle.height/2)
        [Desktop]::DragWithCheck($app.Id,$bar,$x,$y,85,23,[Action]{
            [Desktop]::AbortCapturedDrag($app.Id,$bar)
            [Threading.Thread]::Sleep(90)
        })
    }else{
        $script:stage="$tag/reject-marked"
        Stop-OcrSource $desktopSource
        Send-Key $bar 76
    }
    Wait-Window $scrollTitle -Closed
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do{
        $front=[Desktop]::GetForegroundWindow()
        if($front -eq $pair.main){break}
        [Threading.Thread]::Sleep(15)
    }while($clock.ElapsedMilliseconds -lt 3700)
    if ($front -ne $pair.main -or ![Desktop]::Owned($app.Id,$front) -or
        [Wheel]::Visible($app.Id,$guideTitle,$false) -or [Wheel]::Visible($app.Id,$previewTitle,$false)){
        throw 'marked capture did not restore the same visible session'
    }
    $restored=Wait-Controls $front @('capture-size','anno-copy','anno-undo','anno-redo')
    if($restored['capture-size'].name -cne '450 × 380' -or !$restored['anno-undo'].enabled -or $restored['anno-redo'].enabled){
        throw 'first frame failure changed annotations'
    }
    if([Native]::Inspect((Join-Path $directory 'scroll-copy.png'),$false)){throw 'unexpected long image output'}
    Send-Key $front 90 17
    [Threading.Thread]::Sleep(170)
    $after=Wait-Controls $front @('anno-undo','anno-redo')
    if($after['anno-undo'].enabled -or !$after['anno-redo'].enabled){throw 'retained undo stack no longer works'}
    Write-Record 'checks.jsonl' @{stage=$stage;original_hwnd=$true;restored=$true;retained_undo=$true}
    $script:stage="$tag/recovered-source"
    Invoke-Control $front 'anno-copy'
    if($case -eq 'InkAbort'){
        Wait-RegionClosed $pair
    }else{
        # The destroyed source cannot receive restored focus. Require both
        # owners to be gone and release both frozen windows independently.
        if(!$desktopSource.Closed){throw 'probe still open'}
        $clock=[Diagnostics.Stopwatch]::StartNew()
        while ([Desktop]::Alive($app.Id,$pair.main) -or [Desktop]::Alive($app.Id,$pair.second)){
            if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 3200){throw 'overlay did not retire'}
            [Threading.Thread]::Sleep(18)
        }
    }
    Assert-Output 'capture-copy' 240 240
}

function Clear-ExpectedFault([string]$Expected){
    Confirm-PictureFixture
    $marker=Join-Path $directory 'picture-fault'
    if(![Native]::Inspect($marker,$false) -or [IO.File]::ReadAllText($marker) -cne $Expected){throw 'controlled fault marker mismatch'}
    [IO.File]::WriteAllText($marker,'clear')
}

function Test-ExclusionFailure {
    $script:stage="$tag/exclusion-denied"
    Confirm-PictureFixture
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{
        $visible=[Desktop]::Owned($app.Id,$pair.main) -and [Desktop]::GetForegroundWindow() -eq $pair.main
        if($visible){
            $tree=Read-Controls $pair.main
            if($tree.ContainsKey('capture-feedback') -and !$tree.ContainsKey('capture-reset')){break}
        }
        [Threading.Thread]::Sleep(22)
    }while($watch.ElapsedMilliseconds -lt 3500)
    $expected=if($zh){'无法开始长截图，请调整选区后重试'}else{'Could not start scrolling. Adjust the selection and retry.'}
    if(!$visible -or !$tree.ContainsKey('capture-feedback') -or $tree['capture-feedback'].name -cne $expected){throw 'exclusion failure not reported'}
    $watch.Restart()
    do{
        $left=0
        foreach($title in $scrollTitle,$previewTitle,$guideTitle){$left+=[Wheel]::Owners($app.Id,$title)}
        if(!$left){break}
        [Threading.Thread]::Sleep(20)
    }while($watch.ElapsedMilliseconds -lt 1800)
    if($left -or [Native]::Inspect((Join-Path $directory 'scroll-copy.png'),$false)){throw 'unprotected capture windows or output'}
    $tree=Wait-Controls $pair.main @('anno-undo','anno-redo','capture-size')
    if(!$tree['anno-undo'].enabled -or $tree['anno-redo'].enabled -or $tree['capture-size'].name -cne '450 × 380'){throw 'exclusion failure altered source'}
    Write-Record 'checks.jsonl' @{stage=$stage;windows_remaining=$left;feedback=$true;undo_retained=$true}
    Clear-ExpectedFault 'exclude'
    $script:stage="$tag/exclusion-retry"
    Send-Key $pair.main 76
    [void](Wait-Controls $pair.main @('capture-reset','capture-keep'))
    Invoke-Control $pair.main 'capture-reset'
}

function Test-FailedPreview {
    $script:stage="$tag/preview-denied"
    Send-Key $bar 83 17
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $expected=if($zh){'未完成，可重试或继续滚动'}else{'Could not finish. Retry or resume scrolling.'}
    do{
        $active=([Desktop]::GetForegroundWindow() -eq $bar -and [Desktop]::Owned($app.Id,$bar))
        if($active){
            $state=Read-Controls $bar
            if($state.ContainsKey('capture-scroll-status') -and $state['capture-scroll-status'].name -ceq $expected){break}
        }
        [Threading.Thread]::Sleep(25)
    }while($watch.ElapsedMilliseconds -lt 4400)
    if(!$active -or !$state.ContainsKey('capture-scroll-status') -or $state['capture-scroll-status'].name -cne $expected){throw 'failed preview did not return control'}
    if([Wheel]::Owners($app.Id,$saveTitle) -or [Native]::Inspect((Join-Path $directory 'output.png'),$false)){throw 'failed preview opened an output'}
    Wait-ScrollSize 60 -Paused
    Show-Document 450
    [Threading.Thread]::Sleep(220)
    Wait-ScrollSize 60 -Paused
    Write-Record 'checks.jsonl' @{stage=$stage;feedback=$true;retained=$true;source_changed=$true}
    Clear-ExpectedFault 'preview'
    $script:stage="$tag/preview-retry"
}

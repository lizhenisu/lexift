using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Test-LiveRefusal {
    Confirm-PictureFixture
    if($case -eq 'lostBeforeStart'){
        $script:stage="$tag/source-removed"
        Select-Block $pair 600 340 450 380
        Stop-OcrSource $desktopSource
        Send-Key $pair.main 87 18
        Assert-LiveFailure $pair.main
        Invoke-Control $pair.main 'anno-back'
        [void](Wait-Controls $pair.main @('capture-rectangle'))
        Select-Block $pair 614 368 368 302
        Send-Key $pair.main 87 17
    }else{
        $script:stage="$tag/unfinished"
        $mode=if($case -eq 'freePending'){'capture-freehand'}else{'capture-polygon'}
        Invoke-Control $pair.main $mode
        [void](Wait-Controls $pair.main @($mode) @($mode))
        if($case -eq 'polygonDraft'){
            foreach($x in 624,956){
                [Desktop]::Click($app.Id,$pair.main,($card.X+$x),($card.Y+441))
                [Threading.Thread]::Sleep(120)
            }
        }
        [Desktop]::Move(($card.X+684),($card.Y+602))
        [Threading.Thread]::Sleep(117)
        if((Read-Controls $pair.main).ContainsKey('anno-copy')){throw 'selection already confirmed'}
        Send-Key $pair.main 87 18
    }
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-PictureFixture
        $remaining=[Desktop]::Alive($app.Id,$pair.main) -or [Desktop]::Alive($app.Id,$pair.second)
        $created=@([Pin]::VisiblePins($app.Id,$pinTitle)).Count
        if($created -or !$remaining -or $clock.ElapsedMilliseconds -gt 3600){break}
        [Threading.Thread]::Sleep(20)
    }while($true)
    [Threading.Thread]::Sleep(180)
    $created=@([Pin]::VisiblePins($app.Id,$pinTitle)).Count
    $restored=!$desktopSource.Closed -and [Desktop]::GetForegroundWindow() -eq $desktopSource.Foreground
    Write-Record 'checks.jsonl' @{test=$stage;source_removed=$desktopSource.Closed;restored=$restored;remaining=$remaining;pins=$created}
    if($created){throw 'unexpected live pin'}
    if($remaining){throw 'unconfirmed capture retained'}
    if(!$desktopSource.Closed -and !$restored){throw 'original focus not restored'}
    foreach($item in 'copied.png','capture-copy.png','output.png'){
        if([Native]::Inspect((Join-Path $directory $item),$false)){throw 'unexpected output'}
    }
}

function Assert-LiveFailure([IntPtr]$Handle,[string]$Dimensions='450 × 380'){
    Confirm-PictureFixture
    $tree=Wait-Controls $Handle @('capture-size','anno-copy','capture-feedback')
    $notice=if($zh){'请选择同一窗口内的可见区域，或先关闭已有实时贴图'}else{'Select an area inside one window, or close the existing live pin.'}
    if($tree['capture-size'].name -cne $Dimensions -or !$tree['anno-copy'].enabled -or
       $tree['capture-feedback'].name -cne $notice -or [Desktop]::GetForegroundWindow() -ne $Handle){
        throw 'live source failure'
    }
    Write-Record 'checks.jsonl' @{test=$stage;feedback=$true;selection_unchanged=$true}
}

function Start-MarkedLive {
    $script:stage="$tag/keep-ink"
    Confirm-PictureFixture
    Invoke-Control $pair.main 'anno-rectangle'
    [Threading.Thread]::Sleep(154)
    [Desktop]::Drag($app.Id,$pair.main,($card.X+685),($card.Y+431),245,126)
    $tree=Wait-Controls $pair.main @('anno-undo','anno-redo')
    if(!$tree['anno-undo'].enabled -or $tree['anno-redo'].enabled){throw 'live selection altered'}
    Send-Key $pair.main 87 18
    [void](Wait-Controls $pair.main @('capture-keep','capture-reset'))
    Invoke-Control $pair.main 'capture-keep'
    Wait-Absent $pair.main @('capture-reset')
    $tree=Wait-Controls $pair.main @('anno-undo','anno-redo','capture-size')
    if(!$tree['anno-undo'].enabled -or $tree['anno-redo'].enabled -or $tree['capture-size'].name -cne '450 × 380' -or
        @([Pin]::VisiblePins($app.Id,$pinTitle)).Count){throw 'live selection altered'}
    Write-Record 'checks.jsonl' @{test=$stage;retained_undo=$true;no_pins=$true}
    $script:stage="$tag/confirmed"
    Send-Key $pair.main 87 18
    [void](Wait-Controls $pair.main @('capture-keep','capture-reset'))
    $age.Restart()
    Invoke-Control $pair.main 'capture-reset'
}

function Start-LiveFromMenu {
    $script:stage="$tag/overflow"
    Confirm-PictureFixture
    $editor=$pair.main
    Invoke-Control $editor 'anno-output-more'
    $label=if($zh){'实时贴图'}else{'Live pin'}
    $loc=Get-EditorMenuItem $label
    $age.Restart()
    [Desktop]::Click($app.Id,$editor,$loc.x,$loc.y)
}

function Test-LiveConflict {
    $script:stage="$tag/second-source"
    Confirm-PictureFixture
    $second=Open-Screen $scale
    if(![Desktop]::Alive($app.Id,$pin) -or [Desktop]::Owned($app.Id,$pin)){throw 'live identity lost'}
    Select-Block $second 540 333 450 380
    Send-Key $second.main 87 18
    Assert-LiveFailure $second.main
    if(@([Pin]::VisiblePins($app.Id,$pinTitle)).Count){throw 'multiple live pin owners'}
    Send-Key $second.main 87 17
    Wait-RegionClosed $second
    if((Wait-ImagePin 450 380) -ne $pin){throw 'live identity lost'}
    Write-Record 'checks.jsonl' @{test=$stage;duplicate_rejected=$true;original_restored=$true}
}

function Test-HiddenFreeze {
    $script:stage="$tag/last-presented"
    Confirm-PictureFixture
    [Threading.Thread]::Sleep(160)
    # Confirm the actual readback of a sample on the same physical pin.
    # The final PNG below is also independently checked at all 171000 pixels.
    Save-PictureFrame $pin 'before-hide'
    $bitmap=[Drawing.Bitmap]::new((Join-Path $evidence "$tag-before-hide.png"))
    try {
        if($bitmap.Width -ne 450 -or $bitmap.Height -ne 380){throw 'frame dimensions'}
        foreach($y in 40,90,116,152,216,300){
            $row=249+$y-24
            foreach($x in 20,76,120,217,328,392){
                $p=$bitmap.GetPixel($x,$y)
                $r=(($row*67) -bxor ($x*113)) -band 255
                if([Math]::Abs([int]$p.R-$r) -gt 3 -or [Math]::Abs([int]$p.G-($row -band 255)) -gt 3 -or
                   [Math]::Abs([int]$p.B-($row -shr 8)) -gt 3){throw 'frozen document mismatch'}
            }
        }
    } finally {$bitmap.Dispose()}
    Set-TestFocus
    Invoke-PinPointer 'drag'
    Invoke-PinPointer 'right'
    $popup=Wait-Window $popupTitle
    [void](Wait-Controls $popup @('picture-menu-zoom','picture-menu-freeze'))
    Invoke-Control $popup 'picture-menu-zoom'
    Invoke-Control $popup 'picture-menu-zoom-50'
    Wait-Window $popupTitle -Closed
    if((Wait-ImagePin 225 190) -ne $pin){throw 'live identity lost'}
    $before=[Desktop]::Client($app.Id,$pin)
    $script:stage="$tag/hide"
    Invoke-PictureAction 'pin.toggle-visibility' 'toggle pins'
    Wait-Window $pinTitle -Closed
    if(![Desktop]::Alive($app.Id,$pin)){throw 'live identity lost'}
    [void](Set-CaptureDocument $desktopSource -Axis Vertical -Dpi $scale -Offset 510)
    [Threading.Thread]::Sleep(420)
    if([Desktop]::Owned($app.Id,$pin)){throw 'hidden pin became visible'}
    Stop-OcrSource $desktopSource
    $script:stage="$tag/hidden-freeze"
    Invoke-PictureAction 'pin.manage' 'pin manager'
    $manager=Wait-Window $managerTitle
    $expected=if($zh){'图片贴图'}else{'Image pin'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $manager @('picture-manager','picture-manager-close')
        $ids=@($tree.Keys|Where-Object {$_ -match '^picture-row-[0-9]+$'})
        if($ids.Count -eq 1 -and $tree[$ids[0]].name -ceq $expected){break}
        if($clock.ElapsedMilliseconds -gt 3500){throw 'hidden freeze timeout'}
        [Threading.Thread]::Sleep(25)
    }while($true)
    if(![Desktop]::Alive($app.Id,$pin) -or [Desktop]::Owned($app.Id,$pin)){throw 'hidden pin became visible'}
    Save-PictureFrame $manager 'hidden'
    Send-Key $manager 27
    Wait-Window $managerTitle -Closed
    $script:stage="$tag/reveal"
    Invoke-PictureAction 'pin.toggle-visibility' 'toggle pins'
    if((Wait-ImagePin 225 190) -ne $pin -or ![Desktop]::Client($app.Id,$pin).Equals($before) -or
       ![Pin]::Topmost($app.Id,$pin)){throw 'live identity lost'}
    foreach($side in 'Top','Bottom','Left','Right'){
        if([Pin]::Edge($app.Id,$pin,$side,$true) -eq [IntPtr]::Zero){throw 'live pin shadow mismatch'}
    }
    Write-Record 'checks.jsonl' @{test=$stage;visible_offset=249;hidden_offset=510;observations=36;position=$true;
        zoom_percent=50;topmost=$true;edges=4}
    Save-PictureFrame $pin 'revealed'
}

function Wait-LiveSize([int]$Width){
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-PictureFixture
        if([Desktop]::GetForegroundWindow() -ne $pair.main){throw 'lost live capture focus'}
        $state=Wait-Controls $pair.main @('capture-size','anno-copy')
        $size=$state['capture-size'].name
        if($size -ceq "$Width × 380" -and $state['anno-copy'].enabled){return}
        [Threading.Thread]::Sleep(14)
    }while($clock.ElapsedMilliseconds -lt 2400)
    if($size -match '^\d+ × \d+$'){
        Write-Record 'checks.jsonl' @{test=$stage;actual=$size;expected="$Width × 380"}
    }
    throw 'incorrect live selection extent'
}

function Select-EdgeSource {
    $script:stage="$tag/client-edge"
    $left,$right=@($desktopSource.Displays|Sort-Object X)
    if($left.X+$left.Width -ne $right.X){throw 'source monitors are not adjacent'}
    if($card.X -eq $left.X){
        $crop.width=$card.Width-600
        $direction=39
    }else{
        $crop.left=0
        $crop.width=1050
        $direction=37
    }
    Select-Block $pair $crop.left $crop.top $crop.width $crop.height
    Wait-LiveSize $crop.width
    $script:stage="$tag/past-edge"
    Send-Key $pair.main $direction 17
    Wait-LiveSize ($crop.width+1)
    Send-Key $pair.main 87 18
    Assert-LiveFailure $pair.main "$($crop.width+1) × 380"
    if(@([Pin]::VisiblePins($app.Id,$pinTitle)).Count){throw 'unexpected live pin across seam'}
    $script:stage="$tag/edge-retry"
    Send-Key $pair.main $direction 16
    Wait-LiveSize $crop.width
    Write-Record 'checks.jsonl' @{test=$stage;rejected_larger=$true;clipped_pixels=1;left=$crop.left;width=$crop.width}
}

function Select-ShapedSource {
    $script:stage="$tag/outline"
    $mode=if($case -eq 'polygon'){'capture-polygon'}else{'capture-freehand'}
    Invoke-Control $pair.main $mode
    [void](Wait-Controls $pair.main @($mode) @($mode))
    if($case -eq 'polygon'){
        # Long edges on all four sides leave the physical bounding box exact
        # even when the user preference rounds each outline corner.
        foreach($point in @(@(600,340),@(890,340),@(1050,480),@(1050,720),@(600,720))){
            [Desktop]::Click($app.Id,$pair.main,($card.X+$point[0]),($card.Y+$point[1]))
            [Threading.Thread]::Sleep(135)
        }
        Send-Key $pair.main 13
    }else{
        Trace-Box $pair.main 600 340 450 380
    }
    Wait-LiveSize 450
    [void](Wait-Controls $pair.main @('capture-remove','capture-add'))
    if($case -eq 'freehand'){
        $script:stage="$tag/hole"
        Invoke-Control $pair.main 'capture-remove'
        [Threading.Thread]::Sleep(150)
        Trace-Box $pair.main 752 440 126 90
        Wait-LiveSize 450
    }
    Write-Record 'checks.jsonl' @{test=$stage;outline=$case;retained_width=450;retained_height=380}
}

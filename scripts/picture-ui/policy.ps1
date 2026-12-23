using namespace Lexift.Appearance
using namespace Lexift.PictureTests

function Invoke-PinChoice([string[]]$Choices) {
    $popup=Open-ImageMenu
    foreach($choice in $Choices){
        $id="picture-menu-$choice"
        $tree=Wait-Controls $popup @($id)
        if(!$tree[$id].enabled){throw 'requested command disabled'}
        Invoke-Control $popup $id
    }
    Wait-Window $popupTitle -Closed
    Wait-TestFocus
    [Threading.Thread]::Sleep(130)
}

function Assert-PinEdges([switch]$Off,[switch]$Hidden,[switch]$Readback) {
    Confirm-PictureFixture
    if(![Desktop]::Alive($app.Id,$pin)){throw 'pin no longer present'}
    if(!$Hidden){$image=[Desktop]::Client($app.Id,$pin)}
    $r=[int]([Desktop]::GetDpiForWindow($pin)/8)
    $edges=@()
    foreach($side in 'Top','Bottom','Left','Right'){
        $flags=[Pin]::EdgeFlags($app.Id,$pin,$side)
        if ($side -eq 'Top' -or $flags -notin 0,56,59,60,63) {
            Write-Record 'edges.jsonl' @{stage=$stage;side=$side;flags=$flags}
        }
        $edge=[Pin]::Edge($app.Id,$pin,$side,!$Hidden)
        if($Off) {
            if($edge -ne [IntPtr]::Zero){throw 'shadow after disable'}
            continue
        }
        if($edge -eq [IntPtr]::Zero){throw 'missing shadow'}
        $edges+=$edge
        if($Hidden){continue}
        $area=[Desktop]::Client($app.Id,$edge)
        if ($area.Overlaps($image)){throw 'shadow overlaps content'}
        $aligned=switch($side){
            Top {$area.Left -eq $image.Left-$r -and $area.Bottom -eq $image.Top -and $area.Width -eq $image.Width+2*$r -and $area.Height -eq $r}
            Bottom {$area.Left -eq $image.Left-$r -and $area.Top -eq $image.Bottom -and $area.Width -eq $image.Width+2*$r -and $area.Height -eq $r}
            Left {$area.Right -eq $image.Left -and $area.Top -eq $image.Top -and $area.Height -eq $image.Height -and $area.Width -eq $r}
            Right {$area.Left -eq $image.Right -and $area.Top -eq $image.Top -and $area.Height -eq $image.Height -and $area.Width -eq $r}
        }
        if(!$aligned){throw 'edge not flush with the image'}
        if($Readback -and $side -eq 'Bottom'){
            [void](Save-Client $edge "$tag-shadow")
            $bitmap=[Drawing.Bitmap]::new((Join-Path $evidence "$tag-shadow.png"))
            try {
                $near=$bitmap.GetPixel(40,0)
                $far=$bitmap.GetPixel(40,$bitmap.Height-1)
                $delta=[Math]::Abs($near.R-$far.R)+[Math]::Abs($near.G-$far.G)+[Math]::Abs($near.B-$far.B)
                Write-Record 'checks.jsonl' @{test=$stage;radius=$r;difference=$delta;edges=4}
                if($delta -lt 10){throw 'transparent strip lacks a visible falloff'}
            } finally {$bitmap.Dispose()}
        }
    }
    $script:heldEdges=$edges
}

function Assert-PinAlpha([int]$Level) {
    Confirm-PictureFixture
    [void](Save-Client $pin "$tag-$Level")
    $bitmap=[Drawing.Bitmap]::new((Join-Path $evidence "$tag-$Level.png"))
    try {
        $behind=$bitmap.GetPixel(200,120)
        $worst=0
        foreach ($block in @(@(80,59,107,216,255),@(310,31,166,136,255),@(10,255,0,255,128))) {
            $pixel=$bitmap.GetPixel($block[0],100)
            $alpha=($block[4]*$Level)/(255.0*100.0)
            $index=1
            foreach($channel in 'R','G','B'){
                $expected=$block[$index]*$alpha+$behind.$channel*(1-$alpha)
                $worst=[Math]::Max([double]$worst,[Math]::Abs($expected-$pixel.$channel))
                ++$index
            }
        }
        Write-Record 'checks.jsonl' @{test=$stage;level=$Level;max_channel_error=$worst}
        if($worst -gt 4){throw 'alpha channel attenuated incorrectly'}
    } finally {$bitmap.Dispose()}
}

function Test-PinPolicy {
    $script:stage="$tag/edges"
    $pin=Wait-ImagePin 400 240
    $front=[Desktop]::GetForegroundWindow()
    $failedFocus=$front -ne $source.Window
    Write-Record 'checks.jsonl' @{stage=$stage;startup_focus=!$failedFocus;no_foreground=$front -eq [IntPtr]::Zero;test_host=[Desktop]::Alive($PID,$front);pin_focused=$front -eq $pin;app_focused=[Desktop]::Owned($app.Id,$front)}
    if ($failedFocus){Set-TestFocus}else{Wait-TestFocus}
    [void](Wait-Controls $pin @('picture-stage'))
    if(![Pin]::Topmost($app.Id,$pin)){throw 'initial band'}
    Assert-PinEdges -Readback
    if($suite -eq 'across'){Test-PinAcross}
    if($suite -in 'policy','geometry'){ Test-PinGeometry }
    if($suite -in 'policy','alpha'){ Test-PinOpacity }
    if($suite -in 'policy','through','recoverAll'){
        $start=[Desktop]::Client($app.Id,$pin)
        Test-PinThrough
    }
    $script:stage="$tag/hide"
    Invoke-PictureAction 'pin.toggle-visibility' 'toggle pins'
    Wait-Window $pinTitle -Closed
    Assert-PinEdges -Hidden
    Invoke-PictureAction 'pin.toggle-visibility' 'toggle pins'
    [void](Wait-ImagePin 400 240)
    Wait-TestFocus
    Assert-PinEdges
    $script:stage="$tag/shutdown"
    $closed=$heldEdges
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    foreach ($edge in $closed){if([Desktop]::Alive($app.Id,$edge)){throw 'shadow survived close'}}
    if ([Desktop]::Alive($app.Id,$pin)){throw 'image pin was only hidden'}
    Write-Record 'checks.jsonl' @{test=$stage;retired=5}
    if($failedFocus){throw 'initial foreground changed'}
}

function Test-PinGeometry {
    $initial=$heldEdges
    Invoke-PinChoice @('window','shadow')
    Assert-PinEdges -Off
    foreach ($edge in $initial){if([Desktop]::Alive($app.Id,$edge)){throw 'retained edge'}}
    Invoke-PinChoice @('window','shadow')
    Assert-PinEdges
    $script:stage="$tag/position"
    Invoke-PinPointer 'drag'
    Assert-PinEdges
    $script:stage="$tag/bands"
    foreach ($expectedBand in $false,$true) {
        Invoke-PinChoice @('window','topmost')
        if([Pin]::Topmost($app.Id,$pin) -ne $expectedBand){throw 'topmost toggle'}
        Assert-PinEdges
    }
    $script:stage="$tag/zoom"
    foreach ($level in 25,50,75,150,200,100) {
        Invoke-PinChoice @('zoom',"zoom-$level")
        [void](Wait-ImagePin ($level*4) ([int]($level*2.4)))
        Assert-PinEdges
    }
    $script:stage="$tag/lock"
    Invoke-PinChoice @('window','lock')
    $start=[Desktop]::Client($app.Id,$pin)
    Invoke-PinPointer 'drag'
    Invoke-PinPointer 'wheel'
    if(![Desktop]::Client($app.Id,$pin).Equals($start)){throw 'locked pin changed geometry'}
    $popup=Open-ImageMenu
    $form=Wait-Controls $popup @('picture-menu-direction','picture-menu-zoom','picture-menu-crop')
    foreach ($item in 'direction','zoom','crop'){
        if($form["picture-menu-$item"].enabled){throw 'locked action available'}
    }
    Send-Key $popup 27
    Wait-Window $popupTitle -Closed
}

function Test-PinOpacity {
    $script:stage="$tag/opacity"
    foreach($level in 100,80,60,40,20) {
        Invoke-PinChoice @('window','opacity',"opacity-$level")
        Assert-PinAlpha $level
    }
    Invoke-PinChoice @('copy')
    Assert-FixturePixels 'copied' 'source'
    Wait-Window 'Lexift Next' -Closed
}

function Test-PinThrough {
    $script:stage="$tag/through"
    Invoke-PinChoice @('window','passthrough')
    if(![Pin]::Transparent($app.Id,$pin)){throw 'pass through style'}
    if($ExpectThroughTip){ Test-ThroughTip }
    [Pin]::VerifyInputBelow($app.Id,$pin,$source.Window,($start.Left+86),($start.Top+102))
    Set-TestFocus
    Write-Record 'checks.jsonl' @{test=$stage;button=$true;right=$true;wheel=$true;drag=$true}
    if($suite -eq 'recoverAll'){
        $script:stage="$tag/failed-all"
        Confirm-PictureFixture
        $marker=Join-Path $directory 'picture-fault'
        if([IO.Path]::Exists($marker)){throw 'existing recovery marker'}
        [IO.File]::WriteAllText($marker,'recover')
        Invoke-PictureAction 'pin.recover-input' 'click through' -ExpectRecoveryFault
        Wait-TestFocus
        if(![Pin]::Transparent($app.Id,$pin)){throw 'failed pin lost input policy'}
        if(![Lexift.Installation.Native]::Inspect($marker,$false) -or [IO.File]::ReadAllText($marker) -cne 'recover'){throw 'changed recovery marker'}
        [IO.File]::WriteAllText($marker,'clear')
        Write-Record 'checks.jsonl' @{test=$stage;successful=0;failed=1;feedback=$true}
        $script:stage="$tag/retry"
    }
    Invoke-PictureAction 'pin.recover-input' 'click through'
    Wait-TestFocus
    [Threading.Thread]::Sleep(190)
    if([Pin]::Transparent($app.Id,$pin)){throw 'input not restored'}
    Assert-PinEdges
}

function Test-PinCycles {
    $script:stage="$tag/open"
    $copyActive=$suite -eq 'copyCycles'
    $pin=Wait-ImagePin 400 240
    Wait-TestFocus
    [void](Wait-Controls $pin @('picture-stage'))
    $initial=[Desktop]::Client($app.Id,$pin)
    Write-ImageResources 'open'
    if($copyActive){Set-HeldCopy}
    for ($round=1;$round -le $Cycles;++$round){
        $script:stage="$tag/close-$round"
        $saved=$pin
        $edges=@()
        foreach($side in 'Top','Bottom','Left','Right'){
            $strip=[Pin]::Edge($app.Id,$pin,$side,$true)
            if ($strip -eq [IntPtr]::Zero){throw 'missing edge before cycle'}
            $edges+=$strip
        }
        if($copyActive){
            $startMenu=Open-ImageMenu
            Invoke-Control $startMenu 'picture-menu-copy'
            Wait-Window $popupTitle -Closed
            Wait-PinMark 'picture-copy-ready'
            $menu=Open-ActiveCopyMenu -Capture:($round -eq 1)
        }else{$menu=Open-ImageMenu}
        Send-Key $menu 35
        Send-Key $menu 13
        Wait-Window $popupTitle -Closed
        Wait-Window $pinTitle -Closed
        $clock=[Diagnostics.Stopwatch]::StartNew()
        do{
            $retired=!([Desktop]::Alive($app.Id,$saved) -or [Desktop]::Alive($app.Id,$menu))
            if($copyActive -and [Desktop]::Alive($app.Id,$startMenu)){$retired=$false}
            foreach($edge in $edges){ if([Desktop]::Alive($app.Id,$edge)){$retired=$false} }
            if ($clock.ElapsedMilliseconds -gt 2000){throw 'pin, menu or edge survived close'}
            if(!$retired){[Threading.Thread]::Sleep(12)}
        }until($retired)
        if($copyActive){
            Wait-PinMark 'picture-copy-cancelled'
            Assert-CancelledCopy 210
            Save-CopySignal 'picture-copy-ready' $round
            Save-CopySignal 'picture-copy-cancelled' $round
            Write-Record 'checks.jsonl' @{test=$stage;cancelled=$true;temporary_files=0;late_notifications=0}
        }
        Confirm-PictureFixture
        $app.Refresh()
        Write-Record 'lifetimes.jsonl' @{round=$round;retired=6+[int]$copyActive;handles=$app.HandleCount;threads=$app.Threads.Count;working=$app.WorkingSet64;private=$app.PrivateMemorySize64}
        if ($round -in 1,2,5,$Cycles -or $round%10 -eq 0){
            Write-ImageResources "after-$round"
            Write-Host "Retired pin $round / $Cycles"
        }
        if ($round -eq $Cycles){break}
        $script:stage="$tag/reopen-$round"
        Invoke-PictureAction 'pin.restore' 'reopen pin'
        $pin=Wait-ImagePin 400 240
        Wait-TestFocus
        if($pin -eq $saved -or ![Desktop]::Client($app.Id,$pin).Equals($initial)){throw 'restored pin identity or geometry'}
        # Showing the main HWND and attaching the four shadow strips are
        # separate operations on the same UI turn. Keep the initial sample,
        # then synchronize with that owner's UIA and composited frame before
        # applying the same strict policy checks as for the first window.
        $before=@(foreach($side in 'Top','Bottom','Left','Right'){[Pin]::EdgeFlags($app.Id,$pin,$side)})
        [void](Wait-Controls $pin @('picture-stage'))
        [void][Desktop]::DwmFlush()
        $after=@(foreach($side in 'Top','Bottom','Left','Right'){[Pin]::EdgeFlags($app.Id,$pin,$side)})
        Write-Record 'edges.jsonl' @{stage=$stage;on_show=$before;on_frame=$after}
        if(@($after|Where-Object {$_ -ne 63}).Count){throw 'invalid edge policy'}
        if(!$copyActive -and $round -eq $Cycles-1) {
            Save-PictureFrame $pin 'last' -Colors
            Invoke-PinChoice @('copy')
            Assert-FixturePixels 'copied' 'source'
            Wait-Window 'Lexift Next' -Closed
        }
    }
    if ($Settle) {
        [Threading.Thread]::Sleep(5700)
        Write-ImageResources 'after-5s'
        [Threading.Thread]::Sleep(56600)
        Write-ImageResources 'after-62s'
    }
    if($copyActive){Assert-CancelledCopy 400}
}

function Test-PinAcross {
    $other=@($displays|Where-Object Dpi -ne $dpiValue)
    if($other.Count -ne 1){throw 'second display unavailable'}
    foreach($screen in $other[0],$display) {
        $script:stage="$tag/move-$($screen.Dpi)"
        $box=[Desktop]::Client($app.Id,$pin)
        $x=$screen.Work.Left+[int](($screen.Work.Width-400)/2)
        $y=$screen.Work.Top+[int](($screen.Work.Height-240)/2)
        [Pin]::Across($app.Id,$pin,$source.Window,($box.Left+120),($box.Top+70),($x+120),($y+70))
        $moved=[Desktop]::Client($app.Id,$pin)
        $scale=[Desktop]::GetDpiForWindow($pin)
        Write-Record 'checks.jsonl' @{stage=$stage;dx=$moved.Left-$x;dy=$moved.Top-$y;dpi=$scale;w=$moved.Width;h=$moved.Height}
        if([Math]::Abs($moved.Left-$x) -gt 3 -or [Math]::Abs($moved.Top-$y) -gt 3 -or $moved.Width -ne 400 -or $moved.Height -ne 240 -or $scale -ne $screen.Dpi){
            throw 'cross-display physical placement'
        }
        Assert-PinEdges
        Save-PictureFrame $pin "on-$scale" -Colors
        [Desktop]::Move(($x+170),($y+112))
        [Threading.Thread]::Sleep(110)
        if(![Desktop]::Client($app.Id,$pin).Equals($moved)){throw 'drag persisted after mouse up'}
    }
}

function Test-ThroughTip {
    $tip=Wait-VisiblePin 'Lexift Next'
    Wait-TestFocus
    $state=Wait-Controls $tip @('tip-status')
    $expected=if ($zh){'已开启鼠标穿透，可在「管理贴图」中恢复'}else{'Click-through is on. Restore input in Manage pins.'}
    if($state['tip-status'].name -cne $expected){throw 'missing click-through hint'}
    Save-PictureFrame $tip 'restore-input-hint'
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    Write-Record 'checks.jsonl' @{test=$stage;hint=$true;activated=$false}
}

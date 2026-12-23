#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.ScrollTests

function Assert-TrimReady {
    Confirm-PictureFixture
    Invoke-Control $bar 'capture-scroll-crop'
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $options=Wait-Controls $bar @('capture-scroll-above','capture-scroll-below')
        if ($options['capture-scroll-above'].enabled -and $options['capture-scroll-below'].enabled) {break}
        if ($clock.ElapsedMilliseconds -gt 3100) {throw 'trim target not inside both ends'}
        [Threading.Thread]::Sleep(25)
    } while ($true)
    Send-Key $bar 27
    $tree=Wait-Controls $bar @('capture-scroll-pause','capture-scroll-crop','capture-scroll-axis')
    if ($tree['capture-scroll-axis'].enabled) {throw 'active axis unexpectedly changed'}
}

function Assert-TrimPaused {
    Confirm-PictureFixture
    Wait-ScrollSize 180 -Paused
    $text=if ($zh){'已暂停，检查屏幕和窗口后继续'}else{'Paused. Check the display and windows, then resume.'}
    $state=Wait-Controls $bar @('capture-scroll-status','capture-scroll-resume','capture-scroll-axis')
    if ($state['capture-scroll-status'].name -cne $text -or !$state['capture-scroll-resume'].enabled -or
        $state['capture-scroll-axis'].enabled -or [Desktop]::GetForegroundWindow() -ne $bar) {
        throw 'lost source changed frozen result'
    }
    if ([Native]::Inspect((Join-Path $directory 'scroll-copy.png'),$false)) {
        throw 'blocked command became an output'
    }
}

function Test-TrimDuringSourceLoss {
    $script:stage="$tag/interior"
    Show-Document 315
    Wait-ScrollSize 75
    Show-Document 420
    Wait-ScrollSize 180
    Show-Document 312
    Assert-TrimReady
    $mask=[IntPtr]::Zero
    $first=if ($horizontal){75}else{74}
    $second=if ($horizontal){74}else{75}
    $script:stage="$tag/lost"
    Confirm-PictureFixture
    $clock=[Diagnostics.Stopwatch]::StartNew()
    try {
        if ($case -eq 'LostTrim') {
            Stop-OcrSource $desktopSource
        } else {
            $area=[Lexift.Appearance.Desktop+Rect]::new()
            $area.Left=$card.X+748
            $area.Top=$card.Y+456
            $area.Right=$area.Left+100
            $area.Bottom=$area.Top+64
            if (!$area.Width -or ![Desktop]::Client($desktopSource.Pid,$desktopSource.Foreground).Contains($area)) {
                throw 'invalid cover location'
            }
            # A separate nonactivating fixture occludes the registered
            # source. The native guard must stop before reading any pixels.
            $mask=[Desktop]::Backdrop($bar,$area)
            [Desktop]::EnsureClear($PID,$mask,$area)
        }
        $lossMs=$clock.Elapsed.TotalMilliseconds
        [Desktop]::Key($app.Id,$bar,$first,0)
        $keyMs=$clock.Elapsed.TotalMilliseconds
        Assert-TrimPaused
        $pauseMs=$clock.Elapsed.TotalMilliseconds
        Send-Key $bar $second
        Assert-TrimPaused
        Invoke-Control $bar 'capture-scroll-resume'
        # Invoke-Control parks at (16,40), over this toolbar's drag handle.
        # Read the actual warning with the pointer on our own size label.
        $node=(Wait-Controls $bar @('capture-scroll-size'))['capture-scroll-size']
        $box=[Desktop]::Client($app.Id,$bar)
        $x=[int]($box.Left+$node.x+$node.width/2)
        $y=[int]($box.Top+$node.y+$node.height/2)
        if ([Wheel]::ResumeTarget($bar,$app.Id,$bar,$app.Id,$x,$y) -ne 'toolbar') {
            throw 'pointer target changed'
        }
        [Desktop]::Move($x,$y)
        [Threading.Thread]::Sleep(250)
        Assert-TrimPaused
        if ($mask -ne [IntPtr]::Zero) {[Desktop]::EnsureClear($PID,$mask,$area)}
        Write-Record 'checks.jsonl' @{stage=$stage;loss_ms=$lossMs;input_ms=$keyMs;paused_ms=$pauseMs;
            first=$first;second=$second;removed=$desktopSource.Closed;retained=180;resume_refused=$true}
        # External capture of the toolbar must stay excluded.
        [Wheel]::Excluded($bar,$app.Id)
    } finally {
        if ($mask -ne [IntPtr]::Zero) {[Desktop]::Release($mask)}
    }
    if ($case -eq 'LostTrim') {
        Copy-Scroll 240 420
        return
    }
    $script:stage="$tag/recovered"
    [void][Desktop]::DwmFlush()
    if ($case -eq 'CoveredReview') {
        Test-RecoveredPauseNotice
        $script:stage="$tag/recovered"
    }
    Invoke-Control $bar 'capture-scroll-resume'
    Wait-ScrollSize 180
    Assert-TrimReady
    # Old J/K actions must not have been queued. Both ends must be present
    # at this point, then disappear only after the following explicit keys.
    Send-Key $bar 74
    Wait-ScrollSize 108
    Send-Key $bar 75
    Wait-ScrollSize 0
    if ((Wait-Controls $bar @('capture-scroll-axis'))['capture-scroll-axis'].enabled){
        throw 'active axis unexpectedly changed'
    }
    Show-Document 404
    Wait-ScrollSize 92
    Write-Record 'checks.jsonl' @{stage=$stage;old_trim_queued=$false;first_removed=72;last_removed=108;appended=92}
    Copy-Scroll 312 404
}

function Test-ResetCycles {
    $begin=240
    for ($n=1;$n -le $Cycles;++$n) {
        Confirm-PictureFixture
        $script:stage="$tag/extend-$n"
        $distance=41+($n%51)
        Show-Document ($begin+$distance)
        Wait-ScrollSize $distance
        $size=(Wait-Controls $bar @('capture-scroll-size'))['capture-scroll-size'].name
        $script:stage="$tag/keep-$n"
        Send-Key $bar 76
        [void](Wait-Controls $bar @('capture-scroll-confirm','capture-scroll-back'))
        Send-Key $bar 67 17
        Send-Key $bar 69
        [void](Wait-Controls $bar @('capture-scroll-confirm','capture-scroll-back'))
        if ([Native]::Inspect((Join-Path $directory 'scroll-copy.png'),$false) -or
            [Wheel]::Owners($app.Id,$editorTitle)) {throw 'blocked command became an output'}
        Send-Key $bar 27
        Wait-ScrollSize $distance
        $script:stage="$tag/clear-$n"
        Send-Key $bar 76
        [void](Wait-Controls $bar @('capture-scroll-confirm','capture-scroll-back'))
        if ($n % 2) {Send-Key $bar 13} else {Invoke-Control $bar 'capture-scroll-confirm'}
        $empty=Wait-Controls $bar @('capture-scroll-start','capture-scroll-size','capture-scroll-axis','capture-scroll-copy')
        if ($empty['capture-scroll-size'].name -cne $size -or $empty['capture-scroll-copy'].enabled -or
            !$empty['capture-scroll-axis'].enabled) {throw 'stale capture survived clear'}
        Send-Key $bar 67 17
        if ([Native]::Inspect((Join-Path $directory 'scroll-copy.png'),$false)) {throw 'blocked command became an output'}
        # Start far enough from the last anchor that accidentally retaining
        # the previous stitcher cannot pass the final pixel comparison.
        $begin=240+($n%9)*419
        Show-Document $begin
        Send-Key $bar 76
        Wait-ScrollSize 0
        if (![Desktop]::Owned($app.Id,$bar) -or [Desktop]::GetForegroundWindow() -ne $bar -or
            [Wheel]::Visible($app.Id,$guideTitle,$true) -ne 2) {throw 'reset released the wrong frame'}
        Write-Record 'checks.jsonl' @{stage=$stage;iteration=$n;retained=$distance;begin=$begin;
            cancelled=$true;blocked=$true;restart=$true;keyboard=($n%2 -eq 1)}
    }
    Show-Document ($begin+53)
    Wait-ScrollSize 53
    Copy-Scroll $begin ($begin+53)
}

function Assert-ScrollNotPublished {
    Confirm-PictureFixture
    foreach ($name in 'scroll-copy.png','capture-copy.png','output.png','copied.png','scroll-text.sha256') {
        if ([Native]::Inspect((Join-Path $directory $name),$false)){throw 'pending copy outlived its controls'}
    }
    $staged=@(Get-ChildItem -LiteralPath $directory -File -Force | Where-Object {$_.Extension -in '.tmp','.part'})
    if ($staged.Count -or @(Get-ChildItem -LiteralPath $exports -File -Force).Count) {
        throw 'pending copy outlived its controls'
    }
}

function Test-QueuedScrollExit {
    $script:stage="$tag/queue-$iteration"
    Assert-ScrollNotPublished
    if ($iteration -gt $Cycles) {
        Show-Document 1282
        Wait-ScrollSize 77
        Assert-ScrollNotPublished
        Copy-Scroll 1205 1282
        $path=Join-Path $directory 'scroll-copy.png'
        $id=[Native]::Inspect($path,$false)
        $hash=[Native]::Hash($path)
        [Threading.Thread]::Sleep(410)
        if (!$id -or [Native]::Inspect($path,$false) -cne $id -or [Native]::Hash($path) -cne $hash) {
            throw 'retired capture altered the next result'
        }
        Write-Record 'checks.jsonl' @{stage=$stage;cancelled=$Cycles;fresh=$true;late_output=$false}
        return
    }
    $start=Read-WheelTicks
    $span=if ($horizontal){450}else{380}
    $step=if ($span*96/$scale -lt 300){25}else{35}
    Send-Key $bar 65
    $last=Wait-WheelTicks ($start+4*$step)
    if ($last -lt $start+4*$step -or ($last-$start)%$step) {throw 'unexpected automatic step count'}
    # Enter publication while the last automatic wheel step is settling.
    # Observe the busy state before cancelling so an undelivered initial
    # keystroke cannot masquerade as a successfully cancelled operation.
    $expected=if ($zh){'正在处理…'}else{'Working…'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($app.Id,$bar,67,17)
    do {
        if (![Desktop]::Owned($app.Id,$bar) -or $clock.ElapsedMilliseconds -gt 900) {
            throw 'copy completed before busy was observed'
        }
        $state=Read-Controls $bar
        if ($state.ContainsKey('capture-scroll-status') -and $state.ContainsKey('capture-scroll-copy') -and
            $state['capture-scroll-status'].name -ceq $expected -and !$state['capture-scroll-copy'].enabled) {break}
        [Threading.Thread]::Sleep(5)
    } while ($true)
    $seen=$clock.Elapsed.TotalMilliseconds
    if ([Desktop]::GetForegroundWindow() -ne $bar) {throw 'lost drag focus'}
    switch (($iteration-1)%3) {
        0 {[Desktop]::Key($app.Id,$bar,27,0);$via='escape'}
        1 {[Desktop]::Key($app.Id,$bar,87,17);$via='ctrl-w'}
        2 {[Desktop]::Close($app.Id,$bar);$via='close'}
    }
    $submitted=$clock.Elapsed.TotalMilliseconds
    Wait-Window $scrollTitle -Closed
    $current=Read-WheelTicks
    Assert-WheelStopped $current 340
    foreach ($title in $scrollTitle,$guideTitle,$previewTitle) {
        if ([Wheel]::Owners($app.Id,$title)){throw 'pending scroll command did not retire'}
    }
    Write-Record 'checks.jsonl' @{stage=$stage;iteration=$iteration;busy_ms=$seen;input_ms=$submitted;route=$via;
        initial_tick=$last;final_tick=$current;retired=$true;clipboard=$false}
    Assert-ScrollNotPublished
}

# Move the foreground only between registered synthetic windows. A readback
# requires fresh host-side viewport authorization after the cover is gone.
function Test-RecoveredPauseNotice {
    $script:stage="$tag/protected"
    Confirm-PictureFixture
    $sample=Join-Path $directory 'scroll-1-protected.png'
    if ([Native]::Inspect($sample,$false) -or $desktopSource.Closed) {throw 'stale pause frame'}
    $position=Read-WheelTicks
    # Leave the topmost toolbar via a checked click on the other synthetic
    # card, then switch only the probe's own HWNDs as in the focus test.
    $original=$desktopSource.Foreground
    $sibling=Move-ToOtherFixture
    if ($sibling -eq $original -or [Desktop]::GetDpiForWindow($sibling) -eq $scale){throw 'second fixture unavailable'}
    Assert-WheelStopped $position 130
    Set-OcrSourceForeground $desktopSource -Dpi $scale
    if ($desktopSource.Foreground -ne $original){throw 'lost source changed frozen result'}
    Read-ResumeOwner $desktopSource.Foreground 'toolbar'
    Wait-ScrollSize 180 -Paused
    $status=Wait-Controls $bar @('capture-scroll-status')
    $expected=if ($zh){'已暂停，检查屏幕和窗口后继续'}else{'Paused. Check the display and windows, then resume.'}
    if ($status['capture-scroll-status'].name -cne $expected -or
        [Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground) {throw 'lost source changed frozen result'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $stream=$null
    do {
        Confirm-PictureFixture
        $proof=[Native]::Inspect($sample,$false)
        if ($proof) {
            try {
                $stream=[IO.File]::Open($sample,'Open','Read','Read')
            } catch [IO.IOException] {}
        }
        if ($stream) {break}
        if ($clock.ElapsedMilliseconds -gt 2800){throw 'protected control readback unavailable'}
        [Threading.Thread]::Sleep(20)
    } while ($true)
    try {
        if ([Native]::FileIdentity($stream.SafeFileHandle) -cne $proof -or
            $stream.Length -lt 24 -or $stream.Length -gt 1048576) {throw 'stale pause frame'}
        $box=[Desktop]::Client($app.Id,$bar)
        $image=[Drawing.Bitmap]::new($stream)
        try {
            if ($image.Width -ne $box.Width -or $image.Height -ne $box.Height) {throw 'stale pause frame'}
            $node=$status['capture-scroll-status']
            $left=[Math]::Max(0,[int]$node.x)
            $top=[Math]::Max(0,[int]$node.y)
            $right=[Math]::Min($image.Width,[int]($node.x+$node.width))
            $bottom=[Math]::Min($image.Height,[int]($node.y+$node.height))
            $colors=[Collections.Generic.HashSet[int]]::new()
            for ($y=$top;$y -lt $bottom;++$y) {
                for ($x=$left;$x -lt $right;++$x) {
                    [void]$colors.Add($image.GetPixel($x,$y).ToArgb())
                }
            }
            if ($colors.Count -lt 8) {throw 'empty protected control readback'}
            Write-Record 'checks.jsonl' @{stage=$stage;validated=$true;colors=$colors.Count;
                width=$image.Width;height=$image.Height;focus_preserved=$true;wheel=$position}
        } finally {$image.Dispose()}
    } finally {$stream.Dispose()}
    if ([Native]::Inspect($sample,$false) -cne $proof -or (Read-WheelTicks) -ne $position -or
        [Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'stale pause frame'}
}

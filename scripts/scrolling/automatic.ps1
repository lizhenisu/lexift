using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.ScrollTests

function Wait-AutomaticState {
    param([bool]$Running,[string]$Message='', [int]$Limit=3200)
    $label=if($Running){
        if($zh){'停止自动滚动'}else{'Stop automatic scrolling'}
    } else {
        if($zh){'自动滚动'}else{'Scroll automatically'}
    }
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-PictureFixture
        $tree=Wait-Controls $bar @('capture-scroll-auto','capture-scroll-status')
        $button=$tree['capture-scroll-auto']
        $notice=$tree['capture-scroll-status'].name
        if($button.name -ceq $label -and (!$Message -or $notice -ceq $Message)){return}
        [Threading.Thread]::Sleep(18)
    } while($watch.ElapsedMilliseconds -lt $Limit)
    Write-Record 'checks.jsonl' @{stage=$stage;mode_matches=$button.name -ceq $label;
        notice_matches=$notice -ceq $Message;active=[Desktop]::GetForegroundWindow() -eq $bar}
    throw 'wrong automatic state'
}

function Move-ToOtherFixture {
    $other=@($desktopSource.Displays|Where-Object Dpi -ne $scale)
    if($other.Count -ne 1 -or $desktopSource.Closed -or $desktopSource.Process.HasExited){throw 'second fixture unavailable'}
    $target=[IntPtr]$other[0].Hwnd
    $box=[Desktop]::Client($desktopSource.Pid,$target)
    if($box.Width -lt 700 -or $box.Height -lt 500){throw 'second fixture is too small'}
    # The source has a child group at x=44..544, y=52..302. Aim at
    # unoccupied document space so the checked HWND is the top-level source.
    [Desktop]::Click($desktopSource.Pid,$target,($box.Left+612),($box.Top+322))
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while([Desktop]::GetForegroundWindow() -ne $target) {
        if($watch.ElapsedMilliseconds -gt 1400){throw 'could not transfer to the controlled fixture'}
        [Threading.Thread]::Sleep(15)
    }
    return $target
}

function Restore-ScrollFocus {
    Confirm-PictureFixture
    $area=[Desktop]::Client($app.Id,$bar)
    [Desktop]::Click($app.Id,$bar,($area.Left+50),($area.Bottom-14))
    [void](Wait-Window $scrollTitle)
}

function Assert-WheelStopped([int]$Counter,[int]$Delay=285) {
    Confirm-PictureFixture
    [Threading.Thread]::Sleep($Delay)
    if((Read-WheelTicks) -ne $Counter){throw 'unexpected scroll after stop'}
}

function Test-AutoOwnership {
    $script:stage="$tag/automatic"
    $start=Read-WheelTicks
    $span=if($horizontal){450}else{380}
    $step=if($span*96/$scale -lt 300){25}else{35}
    $changed=if($zh){'未找到原窗口，已停止自动滚动'}else{'Window unavailable. Automatic scrolling stopped.'}
    $outside=if($zh){'移回选区可继续自动滚动'}else{'Move back inside to continue scrolling.'}
    $waiting=if($zh){'正在确认滚动窗口…'}else{'Checking the target window…'}
    $uncertain=if($zh){'暂未对齐，请滚回已采集的内容'}else{'Scroll back to previously captured content to align.'}
    if($case -eq 'AutoTimeout'){
        $script:stage="$tag/target-timeout"
        # A direct, owned key event avoids the standard helper's additional
        # 45ms delay. Transfer to the other registered surface before the
        # very first targeting sample. A different foreground must never
        # inherit the controller's automatic wheel request.
        $clock=[Diagnostics.Stopwatch]::StartNew()
        [Desktop]::Key($app.Id,$bar,65,0)
        $other=Move-ToOtherFixture
        Wait-AutomaticState $true $waiting
        Assert-WheelStopped $start 400
        Wait-AutomaticState $false $changed 6400
        $elapsed=$clock.Elapsed.TotalMilliseconds
        if($elapsed -lt 4950 -or $elapsed -gt 6800 -or [Desktop]::GetForegroundWindow() -ne $other){throw 'incorrect target timeout'}
        Assert-WheelStopped $start
        Wait-ScrollSize 0
        Write-Record 'checks.jsonl' @{stage=$stage;wait_ms=$elapsed;received=0;foreground_preserved=$true}
        Restore-ScrollFocus
        Show-Document 294
        Wait-ScrollSize 54
        Copy-Scroll 240 294
        return
    }
    Send-Key $bar 65
    [void](Wait-WheelTicks ($start+4*$step))
    # This point is inside the same synthetic document HWND but outside
    # the scroll region, and is never used as input to another application.
    [Desktop]::Move(($card.X+309),($card.Y+185))
    Wait-AutomaticState $true $outside
    $stationary=Read-WheelTicks
    $delta=$stationary-$start
    if($delta -lt 4*$step -or $delta%$step -or $delta -gt 700){throw 'unexpected automatic step count'}
    Wait-ScrollSize $delta
    Assert-WheelStopped $stationary

    if($case -eq 'AutoReturn'){
        Test-AutomaticSourceReturn $stationary $delta
        return
    }
    if($case -eq 'AutoSwap'){
        Test-AutomaticReplacement $stationary $delta
        return
    }
    if($case -eq 'AutoFocus'){
        $script:stage="$tag/foreground"
        $other=Move-ToOtherFixture
        Wait-AutomaticState $false $changed
        [Desktop]::Move(($card.X+828),($card.Y+540))
        Assert-WheelStopped $stationary 440
        if([Desktop]::GetForegroundWindow() -ne $other){throw 'automatic scroll changed foreground'}
        Write-Record 'checks.jsonl' @{stage=$stage;before=$delta;additional=0;foreground_preserved=$true}
        Restore-ScrollFocus
        Copy-Scroll 240 (240+$delta)
        return
    }

    if($case -eq 'AutoPause'){
        $script:stage="$tag/pause"
        Invoke-Control $bar 'capture-scroll-pause'
        Wait-ScrollSize $delta -Paused
        Show-Document (240+$delta+32)
        [Threading.Thread]::Sleep(180)
        Wait-ScrollSize $delta -Paused
        Assert-WheelStopped $stationary
        Invoke-Control $bar 'capture-scroll-resume'
        $extra=32
        Wait-ScrollSize ($delta+$extra)
        Wait-AutomaticState $false
    }else{
        $script:stage="$tag/unaligned"
        $extra=0
        if($case -eq 'AutoPrior'){ Show-Document 240 }
        elseif($case -eq 'AutoMismatch'){ Show-Document 1409 }
        else { throw 'unexpected automatic branch' }
        [Threading.Thread]::Sleep(230)
        [Desktop]::Move(($card.X+818),($card.Y+550))
        $timer=[Diagnostics.Stopwatch]::StartNew()
        $message=if($case -eq 'AutoMismatch'){$uncertain}else{''}
        Wait-AutomaticState $false $message
        $duration=$timer.Elapsed.TotalMilliseconds
        Assert-WheelStopped $stationary
        Wait-ScrollSize $delta
        Send-Key $bar 65
        Assert-WheelStopped $stationary 330
        Wait-AutomaticState $false
        Write-Record 'checks.jsonl' @{stage=$stage;retained=$delta;blocked_input=$true;after_return_ms=$duration}
        Show-Document (240+$delta)
        [Threading.Thread]::Sleep(310)
        Wait-ScrollSize $delta
    }

    $script:stage="$tag/restart"
    Send-Key $bar 65
    [void](Wait-WheelTicks ($stationary+2*$step))
    Send-Key $bar 65
    Wait-AutomaticState $false
    [Threading.Thread]::Sleep(195)
    $final=Read-WheelTicks
    $distance=$final-$start+$extra
    Wait-ScrollSize $distance
    Assert-WheelStopped $final
    Write-Record 'checks.jsonl' @{stage=$stage;prior=$delta;step=$step;manual=$extra;restarted=$final-$stationary;distance=$distance}
    Copy-Scroll 240 (240+$distance)
}

function Test-AutomaticReplacement([int]$Count,[int]$Delta) {
    $script:stage="$tag/other-process"
    Confirm-PictureFixture
    $probe=[IO.Path]::GetFullPath((Join-Path $root 'target/platform-check/release/examples/desktop_probe.exe'))
    if($desktopSource.Closed -or $desktopSource.Process.HasExited -or
       $desktopSource.Process.MainModule.FileName -ine $probe -or
       ![Desktop]::Owned($desktopSource.Pid,$desktopSource.Foreground)){throw 'cover source unavailable'}
    # Windows Cargo creates two hard links to each example. Validate the
    # parent chain and reject redirection, then pin a read-only handle for
    # the whole second process lifetime, including digest verification.
    if(![Native]::Inspect([IO.Path]::GetDirectoryName($probe),$true) -or
       ([IO.File]::GetAttributes($probe) -band [IO.FileAttributes]::ReparsePoint)){throw 'cover source unavailable'}
    $lease=[IO.File]::Open($probe,'Open','Read','Read')
    $replacement=$null
    try {
        $digestBefore=(Get-FileHash -InputStream $lease -Algorithm SHA256).Hash
        $replacement=Start-CaptureSource -Dpi $scale
        if($replacement.Process.MainModule.FileName -ine $probe -or (Get-FileHash -LiteralPath $probe -Algorithm SHA256).Hash -cne $digestBefore -or
           $replacement.Pid -eq $desktopSource.Pid -or $replacement.Foreground -eq $desktopSource.Foreground -or
           ![Desktop]::Owned($replacement.Pid,$replacement.Foreground) -or
           [Desktop]::GetForegroundWindow() -ne $replacement.Foreground){throw 'cover source unavailable'}
        $same=[Desktop]::Client($desktopSource.Pid,$desktopSource.Foreground)
        if(!$same.Equals([Desktop]::Client($replacement.Pid,$replacement.Foreground))){throw 'invalid cover location'}
        # Never register this second probe as an allowed image source. The
        # native test guard must reject it before any desktop pixels are read.
        [void](Set-CaptureDocument $replacement -Axis $axis -Dpi $scale -Offset 1270)
        [Desktop]::Move(($card.X+804),($card.Y+531))
        Wait-ScrollSize $Delta -Paused
        Assert-WheelStopped $Count 490
        if([Desktop]::GetForegroundWindow() -ne $replacement.Foreground -or
           [Wheel]::Count($replacement.Foreground,$replacement.Pid,$false) -ne 0 -or
           [Wheel]::Count($replacement.Foreground,$replacement.Pid,$true) -ne 0){throw 'unexpected scroll after stop'}
        Write-Record 'checks.jsonl' @{stage=$stage;distinct_process=$true;same_client=$true;kept_foreground=$true;
            retained=$Delta;horizontal=0;vertical=0}
    } finally {
        try {if($null -ne $replacement){Stop-OcrSource $replacement}} finally {$lease.Dispose()}
    }
    $script:stage="$tag/source-restored"
    # The original probe is already visible once the second one exits.
    # Reasserting TOPMOST on that whole display would cover the toolbar.
    if($desktopSource.Closed -or $desktopSource.Process.HasExited -or
       ![Desktop]::Owned($desktopSource.Pid,$desktopSource.Foreground)){throw 'cover source unavailable'}
    [void][Desktop]::DwmFlush()
    Wait-ScrollSize $Delta -Paused
    Read-ResumeOwner $desktopSource.Foreground 'toolbar'
    Invoke-Control $bar 'capture-scroll-resume'
    [void](Wait-Window $scrollTitle)
    Wait-ScrollSize $Delta
    Assert-WheelStopped $Count
    Show-Document (240+$Delta+57)
    Wait-ScrollSize ($Delta+57)
    Copy-Scroll 240 (240+$Delta+57)
}

function Read-ResumeOwner([IntPtr]$Original,[string]$Expected,[int]$Delay=0) {
    Confirm-PictureFixture
    $position=Wait-Controls $bar @('capture-scroll-resume')
    $control=$position['capture-scroll-resume']
    $box=[Desktop]::Client($app.Id,$bar)
    $x=[int]($box.Left+$control.x+$control.width/2)
    $y=[int]($box.Top+$control.y+$control.height/2)
    $wait=[Diagnostics.Stopwatch]::StartNew()
    $firstHit=$null
    do {
        $hit=[Wheel]::ResumeTarget($bar,$app.Id,$Original,$desktopSource.Pid,$x,$y)
        if(!$firstHit){$firstHit=$hit}
        if($hit -eq $Expected -and $wait.ElapsedMilliseconds -ge $Delay){break}
        [Threading.Thread]::Sleep(22)
    }while($wait.ElapsedMilliseconds -lt 660)
    Write-Record 'checks.jsonl' @{stage=$stage;first=$firstHit;last=$hit;hit_ms=$wait.ElapsedMilliseconds;
        control_foreground=[Desktop]::GetForegroundWindow() -eq $bar;
        source_foreground=[Desktop]::GetForegroundWindow() -eq $Original}
    if($hit -ne $Expected){throw 'pointer target changed'}
}

function Test-AutomaticSourceReturn([int]$Count,[int]$Delta) {
    $script:stage="$tag/pause-source"
    Invoke-Control $bar 'capture-scroll-pause'
    Wait-ScrollSize $Delta -Paused
    $original=$desktopSource.Foreground
    $sibling=Move-ToOtherFixture
    $siblingDpi=[Desktop]::GetDpiForWindow($sibling)
    if($sibling -eq $original -or $siblingDpi -eq $scale){throw 'second fixture unavailable'}
    # Let the toolbar finish the reaction to its own loss of activation.
    # Further switches happen strictly between two windows of the probe.
    Assert-WheelStopped $Count
    foreach($n in 1..3){
        $script:stage="$tag/sibling-$n"
        Set-OcrSourceForeground $desktopSource -Dpi $siblingDpi
        Read-ResumeOwner $original 'source' 170
        if([Desktop]::GetForegroundWindow() -ne $sibling){throw 'automatic scroll changed foreground'}
        $script:stage="$tag/original-$n"
        Set-OcrSourceForeground $desktopSource -Dpi $scale
        Read-ResumeOwner $original 'toolbar'
        if([Desktop]::GetForegroundWindow() -ne $original){throw 'automatic scroll changed foreground'}
        Wait-ScrollSize $Delta -Paused
        Assert-WheelStopped $Count 130
    }
    $script:stage="$tag/manual"
    Invoke-Control $bar 'capture-scroll-resume'
    [void](Wait-Window $scrollTitle)
    Wait-ScrollSize $Delta
    Assert-WheelStopped $Count
    Show-Document (240+$Delta+67)
    Wait-ScrollSize ($Delta+67)
    Copy-Scroll 240 (240+$Delta+67)
    $script:stage="$tag/retire"
    Set-OcrSourceForeground $desktopSource -Dpi $siblingDpi
    Set-OcrSourceForeground $desktopSource -Dpi $scale
    Assert-WheelStopped $Count 200
    foreach($title in $scrollTitle,$previewTitle,$guideTitle){
        if([Wheel]::Owners($app.Id,$title)){throw 'retired scroll controls returned'}
    }
    Write-Record 'checks.jsonl' @{stage=$stage;rounds=3;foreground_retained=$true;wheel_after_pause=0;remaining=0}
}

function Test-AutoCompletion {
    $script:stage="$tag/automatic"
    $start=Read-WheelTicks
    $span=if($horizontal){450}else{380}
    $stride=if($span*96/$scale -lt 300){25}else{35}
    Send-Key $bar 65
    [void](Wait-WheelTicks ($start+4*$stride))

    if($case -eq 'AutoFinish'){
        $script:stage="$tag/pending-copy"
        # Dispatch on the first observed final tick. The host must finish
        # that movement before publishing its immutable result.
        [Desktop]::Key($app.Id,$bar,67,17)
        Wait-Window $scrollTitle -Closed
        $final=Read-WheelTicks
        Assert-WheelStopped $final 420
        $amount=$final-$start
        if($amount -lt 4*$stride -or $amount%$stride){throw 'unexpected automatic step count'}
        Write-Record 'checks.jsonl' @{stage=$stage;growth=$amount;continued=0}
        Assert-Output 'scroll-copy' 240 (240+$amount)
        return
    }
    if($case -eq 'AutoCut'){
        $script:stage="$tag/cut-during-scroll"
        [Desktop]::Key($app.Id,$bar,74,0)
        Wait-AutomaticState $false
        Wait-ScrollSize 0
        $tree=Wait-Controls $bar @('capture-scroll-axis','capture-scroll-size')
        if($tree['capture-scroll-axis'].enabled){throw 'trim unlocked the axis'}
        $final=Read-WheelTicks
        Assert-WheelStopped $final
        $base=240+$final-$start
        Write-Record 'checks.jsonl' @{stage=$stage;removed=$base-240;axis_locked=$true;retained=0}
        Show-Document ($base+63)
        Wait-ScrollSize 63
        Copy-Scroll $base ($base+63)
        return
    }
    if($case -eq 'AutoClear'){
        $script:stage="$tag/request-clear"
        [Desktop]::Key($app.Id,$bar,76,0)
        [void](Wait-Controls $bar @('capture-scroll-confirm','capture-scroll-back'))
        $stopped=Read-WheelTicks
        Send-Key $bar 67 17
        [void](Wait-Controls $bar @('capture-scroll-confirm','capture-scroll-back'))
        Assert-WheelStopped $stopped 310
        if([Native]::Inspect((Join-Path $directory 'scroll-copy.png'),$false)){throw 'copied during confirmation'}
        Send-Key $bar 27
        Wait-AutomaticState $false
        Wait-ScrollSize ($stopped-$start)
        Write-Record 'checks.jsonl' @{stage=$stage;first=$stopped-$start;copy_blocked=$true}
        $script:stage="$tag/confirmed-clear"
        Send-Key $bar 65
        [void](Wait-WheelTicks ($stopped+2*$stride))
        [Desktop]::Key($app.Id,$bar,76,0)
        [void](Wait-Controls $bar @('capture-scroll-confirm','capture-scroll-back'))
        $final=Read-WheelTicks
        Assert-WheelStopped $final 300
        $previous=(Wait-Controls $bar @('capture-scroll-size'))['capture-scroll-size'].name
        Send-Key $bar 13
        $cleared=Wait-Controls $bar @('capture-scroll-start','capture-scroll-size','capture-scroll-axis','capture-scroll-copy')
        if($cleared['capture-scroll-size'].name -cne $previous -or $cleared['capture-scroll-copy'].enabled -or
           !$cleared['capture-scroll-axis'].enabled){throw 'reset retained a ready image'}
        Assert-WheelStopped $final
        Write-Record 'checks.jsonl' @{stage=$stage;removed=$final-$start;old_size=$true;new_request=$true}
        Show-Document 802
        Send-Key $bar 76
        Wait-ScrollSize 0
        Show-Document 886
        Wait-ScrollSize 84
        Copy-Scroll 802 886
        return
    }
    $script:stage="$tag/outside"
    $outside=if($zh){'移回选区可继续自动滚动'}else{'Move back inside to continue scrolling.'}
    [Desktop]::Move(($card.X+1152),($card.Y+531))
    Wait-AutomaticState $true $outside
    $stopped=Read-WheelTicks
    $amount=$stopped-$start
    Assert-WheelStopped $stopped 175
    Wait-ScrollSize $amount
    if($case -eq 'AutoTail'){
        $script:stage="$tag/cut-off-tail"
        $removal=2*$stride
        $end=240+$amount-$removal
        Show-Document $end
        [Threading.Thread]::Sleep(220)
        [Desktop]::Key($app.Id,$bar,75,0)
        Wait-AutomaticState $false
        Wait-ScrollSize ($amount-$removal)
        Assert-WheelStopped $stopped
        Write-Record 'checks.jsonl' @{stage=$stage;removed=$removal;retained=$amount-$removal}
        Show-Document ($end+83)
        Wait-ScrollSize ($amount-$removal+83)
        Copy-Scroll 240 ($end+83)
        return
    }
    if($case -ne 'AutoStop'){throw 'unexpected automatic branch'}
    $script:stage="$tag/user-stop"
    $manual=if($horizontal){
        if($zh){'在选区内向左或向右滚动'}else{'Scroll left or right inside the area'}
    }else{
        if($zh){'在选区内向上或向下滚动'}else{'Scroll up or down inside the area'}
    }
    Send-Key $bar 65
    Wait-AutomaticState $false $manual
    [Desktop]::Move(($card.X+810),($card.Y+550))
    Assert-WheelStopped $stopped 480
    Wait-AutomaticState $false $manual
    Write-Record 'checks.jsonl' @{stage=$stage;user_stop=$true;manual_guidance=$true;retained=$amount}
    Copy-Scroll 240 (240+$amount)
}

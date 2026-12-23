using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.ScrollTests

$script:scrollLossNames=@('selection','elsewhere','unverified','read','stitch')

function Resolve-ScrollLoss([string[]]$Names) {
    if ($null -eq $Names -or $Names.Length -eq 0){return 'not-reported'}
    foreach($name in $Names){if($name -cnotin $script:scrollLossNames){return 'invalid'}}
    if ($Names.Length -ne 1){return 'multiple'}
    return $Names[0]
}

function New-ScrollLossProbe {
    if ($identity -cnotmatch '^[a-f0-9]{32}$' -or
        $directory -cne (Join-Path $root "target/m3/profiles/$identity") -or
        [Native]::Inspect($directory,$true) -cne $key){throw 'invalid scroll test root'}
    foreach($name in $script:scrollLossNames){
        if([Native]::Inspect((Join-Path $directory "scroll-loss-$name"),$false)){
            throw 'existing scroll loss marker'
        }
    }
    $probe=Join-Path $directory 'scroll-loss-probe'
    [IO.File]::Open($probe,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write).Dispose()
    $token=[Native]::Inspect($probe,$false)
    if(!$token){throw 'missing scroll loss marker'}
    return $token
}

function Read-ScrollLoss([string]$Token) {
    # A diagnostic cannot replace the original failure or authorize a read.
    # Observe only fixed, empty files in the still-authorized throwaway root.
    try {
        Confirm-PictureFixture
        $probe=Join-Path $directory 'scroll-loss-probe'
        if (!$Token -or [Native]::Inspect($probe,$false) -cne $Token -or
            [IO.FileInfo]::new($probe).Length -ne 0){return 'invalid'}
        $found=@()
        foreach($name in $script:scrollLossNames){
            $path=Join-Path $directory "scroll-loss-$name"
            $fileId=[Native]::Inspect($path,$false)
            if(!$fileId){continue}
            if([IO.FileInfo]::new($path).Length -ne 0 -or
                [Native]::Inspect($path,$false) -cne $fileId){return 'invalid'}
            $found+=$name
        }
        Confirm-PictureFixture
        if([Native]::Inspect($probe,$false) -cne $Token){return 'invalid'}
        return Resolve-ScrollLoss -Names $found
    } catch { return 'invalid' }
}

function Start-ScrollingApp {
    $script:app=New-Launch @("--$Language",'--background','--test-ocr-source',$desktopSource.Argument)
    $ready=Join-Path $directory 'ready'
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 10000){throw 'launch failure'}
        [Threading.Thread]::Sleep(25)
    }until([Native]::Inspect($ready,$false) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    Confirm-PictureFixture
    Wait-KeyState 83 $false
}

function Show-Document([int]$Offset) {
    if($case -in 'AxisLimit','BufferLimit'){
        if($desktopSource.Closed -or $desktopSource.Process.HasExited -or $Offset -lt 0 -or $Offset -gt 32768){throw 'limit fixture identity'}
        $token=if ($horizontal) {200000+$Offset}else{100000+$Offset}
        $desktopSource.Process.StandardInput.WriteLine("document $scale $token")
        $answer=Read-OcrSourceReply $desktopSource.Process
        if (!$answer.Ok){throw 'scroll offset refused'}
        return
    }
    if($case -in 'Ocr','OcrEditor'){
        if ($desktopSource.Closed -or $desktopSource.Process.HasExited -or $Offset -lt 0 -or $Offset -gt 400){throw 'text fixture identity'}
        $mode=if($horizontal){40000+$Offset}else{30000+$Offset}
        $desktopSource.Process.StandardInput.WriteLine("document $scale $mode")
        $result=Read-OcrSourceReply $desktopSource.Process
        if(!$result.Ok){throw 'cannot position text document'}
        return
    }
    [void](Set-CaptureDocument $desktopSource -Axis $axis -Dpi $scale -Offset $Offset)
}

function Wait-ScrollSize([int]$Delta,[switch]$Paused) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $width=if ($case -eq 'AxisLimit' -and !$horizontal){200}else{450}
    $height=if ($case -eq 'AxisLimit' -and $horizontal){200}else{380}
    if ($horizontal){$width+=$Delta}else{$height+=$Delta}
    $id=if ($Paused){'capture-scroll-resume'}else{'capture-scroll-pause'}
    do {
        $tree=Wait-Controls $bar @('capture-scroll-size','capture-scroll-copy',$id)
        $size=$tree['capture-scroll-size'].name
        if ($size -ceq "$width × $height" -and $tree['capture-scroll-copy'].enabled) {
            if ($Delta -gt 0 -and $tree['capture-scroll-axis'].enabled) {
                [Threading.Thread]::Sleep(35)
                continue
            }
            Write-Record 'frames.jsonl' @{stage=$stage;width=$width;height=$height;latency_ms=$clock.Elapsed.TotalMilliseconds;paused=[bool]$Paused}
            return
        }
        [Threading.Thread]::Sleep(20)
    } while ($clock.ElapsedMilliseconds -lt 3300)
    throw 'unexpected stitched dimensions'
}

function Assert-Output([string]$Role,[int]$Begin,[int]$End) {
    Confirm-PictureFixture
    if ($Role -notin 'exports','exports 2') {
        $path=Join-Path $directory "$Role.png"
        $clock=[Diagnostics.Stopwatch]::StartNew()
        while (![Native]::Inspect($path,$false)) {
            if($clock.ElapsedMilliseconds -gt 5000){throw 'missing PNG'}
            [Threading.Thread]::Sleep(24)
        }
    }
    $result=python -I -B $decoder $identity $Role $axis $Begin $End | ConvertFrom-Json
    if($LASTEXITCODE -or !$result.rgba){throw 'pixel verification failed'}
    Write-Record 'checks.jsonl' @{stage=$stage;role=$Role;axis=$axis;first=$Begin;last=$End;decoded=$result}
}

function Assert-OwnerRetired([IntPtr]$Window) {
    Confirm-PictureFixture
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while([Desktop]::Alive($app.Id,$Window)){
        if($clock.ElapsedMilliseconds -gt 1200){throw 'copy owner still alive'}
        [Threading.Thread]::Sleep(15)
    }
    if(-not [Native]::Inspect($exports,$true) -or @(Get-ChildItem -LiteralPath $exports -Filter '*.png').Count){
        throw 'deferred copy did not outlive its owner'
    }
    Write-Record 'checks.jsonl' @{stage=$stage;retired_before_write=$true;controlled_delay_ms=3500}
}

function Confirm-AutomaticCopy([int]$End) {
    Confirm-PictureFixture
    $script:stage="$tag/automatic"
    $begin=[Diagnostics.Stopwatch]::StartNew()
    do {
        if(-not [Native]::Inspect($exports,$true)){throw 'automatic folder missing'}
        $pngs=@(Get-ChildItem -LiteralPath $exports -File -Filter '*.png')
        if($pngs.Count -gt 1){throw 'repeated automatic output'}
        if($pngs.Count -eq 1 -and $pngs[0].Name -clike 'Frame*.png'){break}
        if($begin.ElapsedMilliseconds -gt 5100){throw 'automatic write did not complete'}
        [Threading.Thread]::Sleep(24)
    }while($true)
    Assert-Output 'exports' 240 $End
    Write-Record 'checks.jsonl' @{stage=$stage;automatic=$true;copies=1;png=1}
}

function Copy-Scroll([int]$Begin,[int]$End) {
    $script:stage="$tag/copy"
    Send-Key $bar 67 17
    Wait-Window $scrollTitle -Closed
    Assert-Output 'scroll-copy' $Begin $End
}

function Test-Scrolling {
    $script:stage="$tag/start-$iteration"
    Confirm-PictureFixture
    if($case -in 'Ocr','OcrEditor','AxisLimit','BufferLimit'){Show-Document 0}
    elseif($case -eq 'Periodic'){Show-UnstablePattern 'Repeat' 240}
    elseif($case -in 'CancelPending','PublishCancel','MountEditCancel','MountPinCancel' -and $iteration -gt $Cycles){Show-Document 1205}
    else{Show-Document 240}
    $pair=Open-Screen $scale
    $card=$desktopSource.Current
    $dx=if ($case -eq 'Move') {32}else{0}
    $regionWidth=if ($case -eq 'AxisLimit' -and !$horizontal){200}else{450}
    $regionHeight=if ($case -eq 'AxisLimit' -and $horizontal){200}else{380}
    if($case -like 'Shape*' -or $case -like 'Free*'){
        if($case -notin 'ShapeStart','FreeStart'){
            $script:stage="$tag/reference"
            Select-ScrollingPolygon $pair
            $maskReference=Read-ScrollingPolygon $pair -Reference
            $script:stage="$tag/outline"
            $pair=Open-Screen $scale
        }
        if($case -in 'FreeAbort','FreeReject','FreePin'){
            # Replay the exact manually drawn coverage. Drawing a new contour
            # would allow mouse sampling jitter to mask an alpha regression.
            Send-Key $pair.main 82
            $outline=Wait-Controls $pair.main @('capture-size','anno-copy','capture-remove')
            if($outline['capture-size'].name -cne '450 × 380'){throw 'wrong polygon extent'}
            if($case -eq 'FreePin'){
                Test-ScrollingPinMask
                return
            }
        }else{Select-ScrollingPolygon $pair}
    }else{Select-Block $pair (600-$dx) 340 $regionWidth $regionHeight}
    if($case -like 'Ink*'){Prepare-MarkedSelection}
    $script:stage="$tag/enter"
    $age=[Diagnostics.Stopwatch]::StartNew()
    Send-Key $pair.main 76
    if($case -like 'Ink*'){
        [void](Wait-Controls $pair.main @('capture-keep','capture-reset'))
        Invoke-Control $pair.main 'capture-reset'
        if($case -eq 'InkExclude'){ Test-ExclusionFailure }
    }
    $script:bar=Wait-Window $scrollTitle
    $tree=Wait-Controls $bar @('capture-scroll-size','capture-scroll-auto','capture-scroll-close')
    [Wheel]::Excluded($bar,$app.Id)
    if([Wheel]::Visible($app.Id,$guideTitle,$true) -ne 2){throw 'missing guides'}
    if($entry -in 'manual','start_stop_button') {
        $tree=Wait-Controls $bar @('capture-scroll-start','capture-scroll-range')
        if($tree['capture-scroll-copy'].enabled){throw 'output enabled before first frame'}
        if($horizontal){Invoke-Control $bar 'capture-scroll-axis';[Threading.Thread]::Sleep(110)}
        if($case -in 'ShapeAbort','ShapeReject','FreeAbort','FreeReject'){
            Test-ScrollingPolygonReturn
            return
        }
        if($case -in 'ShapeStart','FreeStart'){
            # The first accepted frame must not reuse the previous masked
            # surface or the document captured at offset 240.
            Show-Document 349
            [void][Desktop]::DwmFlush()
        }
        if($case -in 'InkAbort','InkReject'){
            Test-ReturnToInk
            return
        }
        if($case -eq 'Reject'){
            $script:stage="$tag/reject-first"
            Stop-OcrSource $desktopSource
            Send-Key $bar 76
            Wait-Window $scrollTitle -Closed
            $clock=[Diagnostics.Stopwatch]::StartNew()
            do{
                $restored=[Desktop]::GetForegroundWindow()
                if($restored -eq $pair.main){break}
                [Threading.Thread]::Sleep(15)
            }while($clock.ElapsedMilliseconds -lt 3700)
            if ($restored -ne $pair.main){throw 'did not restore previous selection'}
            $prior=Wait-Controls $restored @('capture-size','anno-copy')
            if($prior['capture-size'].name -cne '450 × 380'){throw 'changed original selection'}
            Send-Key $restored 87 17
            [Threading.Thread]::Sleep(370)
            if([Wheel]::Visible($app.Id,$overlayTitle,$false)){throw 'selection still shown'}
            Write-Record 'checks.jsonl' @{stage=$stage;restored=$true}
            return
        }
        if($case -eq 'Across'){
            $script:stage="$tag/cross-dpi"
            $other=$desktopSource.Displays|Where-Object Dpi -ne $scale|Select-Object -First 1
            [void](Set-CaptureDocument $desktopSource -Axis $axis -Dpi $other.Dpi -Offset 560)
            $item=$tree['capture-scroll-range']
            $client=[Desktop]::Client($app.Id,$bar)
            [Desktop]::Drag($app.Id,$bar,($client.Left+$item.x+$item.width/2),($client.Top+$item.y+$item.height/2),($other.X-$card.X),($other.Y-$card.Y))
        }
        if ($case -eq 'Move') {
            $script:stage="$tag/move-source"
            $item=$tree['capture-scroll-range']
            $client=[Desktop]::Client($app.Id,$bar)
            [Desktop]::Drag($app.Id,$bar,($client.Left+$item.x+$item.width/2),($client.Top+$item.y+$item.height/2),$dx,0)
        }
        if ($case -eq 'Keys'){
            foreach($which in 27,76,65){Send-Key $bar $which}
            Send-Key $bar 87 17
            [void](Wait-Controls $bar @('capture-scroll-start','capture-scroll-range'))
            Invoke-Control $bar 'capture-scroll-start'
        } else { Send-Key $bar 76 }
    }
    $script:stage="$tag/first"
    Wait-ScrollSize 0
    $preview=[Desktop]::Find($app.Id,$previewTitle)
    [Wheel]::Excluded($preview,$app.Id)
    $retirement=[Diagnostics.Stopwatch]::StartNew()
    while([Desktop]::Alive($app.Id,$pair.main) -or [Desktop]::Alive($app.Id,$pair.second)){
        if ($retirement.ElapsedMilliseconds -gt 3200){throw 'frozen windows retained after first frame'}
        [Threading.Thread]::Sleep(12)
    }
    $bounds=[Desktop]::Client($app.Id,$bar)
    if (!$display.Work.Contains($bounds) -or [Desktop]::GetDpiForWindow($bar) -ne $scale){throw 'toolbar bounds'}
    Write-Record 'checks.jsonl' @{stage=$stage;ms=$age.Elapsed.TotalMilliseconds;excluded=4;width=$bounds.Width;height=$bounds.Height}
    switch($case) {
        {$_ -in 'AxisLimit','BufferLimit'} { Test-CaptureLimit }
        {$_ -in 'ShapeStart','FreeStart'} {
            Show-Document 425
            Wait-ScrollSize 76
            Copy-Scroll 349 425
        }
        {$_ -in 'LostTrim','CoveredTrim','CoveredReview'} { Test-TrimDuringSourceLoss }
        'ResetCycles' { Test-ResetCycles }
        'CancelPending' { Test-QueuedScrollExit }
        {$_ -in 'PublishCancel','PublishFocus'} { Test-HeldScrollCopy }
        {$_ -like 'Mount*'} { Test-HeldScrollWindow }
        {$_ -like 'FromEditor*'} { Test-EditorPinTransfer }
        'Bidirectional' {
            $script:stage="$tag/extend"
            Show-Document 315
            Wait-ScrollSize 75
            Show-Document 430
            Wait-ScrollSize 190
            Show-Document 240
            [Threading.Thread]::Sleep(280)
            Wait-ScrollSize 190
            Show-Document 185
            Wait-ScrollSize 245
            Show-Document 123
            Wait-ScrollSize 307
            $script:stage="$tag/trim"
            Show-Document 190
            [Threading.Thread]::Sleep(270)
            Send-Key $bar 74
            Wait-ScrollSize 240
            Show-Document 365
            [Threading.Thread]::Sleep(270)
            Send-Key $bar 75
            Wait-ScrollSize 175
            Show-Document 442
            Wait-ScrollSize 252
            Copy-Scroll 190 442
        }
        'Keys' {
            Show-Document 302
            Wait-ScrollSize 62
            Send-Key $bar 67 17
            if ([Native]::Inspect((Join-Path $directory 'scroll-copy.png'),$false)){throw 'ignored shortcut published'}
            Invoke-Control $bar 'capture-scroll-copy'
            Wait-Window $scrollTitle -Closed
            Assert-Output 'scroll-copy' 240 302
        }
        {$_ -in 'Move','InkAccept','InkExclude'} {
            Show-Document 331
            Wait-ScrollSize 91
            Copy-Scroll 240 331
        }
        'Loop' {
            Show-Document 331
            Wait-ScrollSize 91
            Send-Key $bar 27
            Wait-Window $scrollTitle -Closed
            [Threading.Thread]::Sleep(240)
            if([Desktop]::Alive($app.Id,$bar) -or [Desktop]::Alive($app.Id,$preview)){
                throw 'scrolling windows not retired'
            }
            Save-RecognitionUsage "$tag-$iteration"
            if($iteration -in 1,2,5,$Cycles -or $iteration % 10 -eq 0) {
                Write-ImageResources "after-$iteration"
                Write-Host "Retired $iteration / $Cycles"
            }
        }
        {$_ -in 'Session','Remember'} {
            Show-Document 290
            Wait-ScrollSize 50
            $script:stage="$tag/clear-prompt"
            Send-Key $bar 76
            $chooser=Wait-Controls $bar @('capture-scroll-confirm','capture-scroll-back')
            $remember=if ($chooser.ContainsKey('capture-scroll-remember')){'capture-scroll-remember'}else{'capture-offer-silent'}
            [void](Wait-Controls $bar @($remember))
            Send-Key $bar 27
            Wait-ScrollSize 50
            Invoke-Control $bar 'capture-scroll-pause'
            Wait-ScrollSize 50 -Paused
            Show-Document 330
            [Threading.Thread]::Sleep(250)
            Wait-ScrollSize 50 -Paused
            Invoke-Control $bar 'capture-scroll-resume'
            Wait-ScrollSize 90
            Send-Key $bar 76
            Invoke-Control $bar $remember
            Invoke-Control $bar 'capture-scroll-confirm'
            $state=Wait-Controls $bar @('capture-scroll-start','capture-scroll-range')
            if($state['capture-scroll-size'].name -cne $(if($horizontal){'540 × 380'}else{'450 × 470'})){throw 'clear lost size readout'}
            Show-Document 530
            Send-Key $bar 76
            Wait-ScrollSize 0
            Show-Document 585
            Wait-ScrollSize 55
            Invoke-Control $bar 'capture-scroll-crop'
            Invoke-Control $bar 'capture-scroll-reverse'
            [Threading.Thread]::Sleep(180)
            Show-Document 570
            Wait-ScrollSize 40
            Copy-Scroll 530 570
            $text=[IO.File]::ReadAllText((Join-Path $directory 'capture.toml'))
            if($text -notmatch 'confirm_clear_long\s*=\s*false' -or $text -notmatch 'auto_trim\s*=\s*true'){throw 'preferences not saved'}
        }
        default { Test-ScrollBranch }
    }
    Confirm-PictureFixture
    foreach($title in $scrollTitle,$previewTitle) {Wait-Window $title -Closed}
    if([Wheel]::Visible($app.Id,$guideTitle,$false)){throw 'guide not retired'}
}

function Read-WheelTicks {
    [Wheel]::Count($desktopSource.Foreground,$desktopSource.Pid,$horizontal)
}

function Wait-WheelTicks([int]$AtLeast) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $ticks=Read-WheelTicks
        if ($ticks -ge $AtLeast){return $ticks}
        if ($clock.ElapsedMilliseconds -gt 5800){throw 'wheel did not advance'}
        [Threading.Thread]::Sleep(12)
    } while ($true)
}

function Test-ScrollBranch {
    switch ($case) {
        'InputHosted' { Test-HostedInput }
        {$_ -in 'FixedChange','Transient','Periodic'} { Test-UnstableDocument }
        {$_ -in 'AutoFocus','AutoSwap','AutoReturn','AutoPause','AutoPrior','AutoMismatch','AutoTimeout'} { Test-AutoOwnership }
        {$_ -in 'AutoCut','AutoTail','AutoClear','AutoFinish','AutoStop'} { Test-AutoCompletion }
        'Auto' {
            $script:stage="$tag/automatic"
            $before=Read-WheelTicks
            $span=if ($horizontal){450}else{380}
            $step=if ($span*96/$scale -lt 300){25}else{35}
            $timer=[Diagnostics.Stopwatch]::StartNew()
            Send-Key $bar 65
            $first=Wait-WheelTicks ($before+$step)
            $seen=$timer.Elapsed.TotalMilliseconds
            $next=Wait-WheelTicks ($first+3*$step)
            $elapsed=$timer.Elapsed.TotalMilliseconds-$seen
            if (($next-$first)%$step -or $elapsed -lt 300){throw 'wheel spacing or delta'}
            $script:stage="$tag/outside"
            [Desktop]::Move(($card.X+1160),($card.Y+540))
            [Threading.Thread]::Sleep(140)
            $frozen=Read-WheelTicks
            [Threading.Thread]::Sleep(380)
            if ((Read-WheelTicks) -ne $frozen){throw 'wheel outside capture'}
            $script:stage="$tag/back"
            [Desktop]::Move(($card.X+800),($card.Y+555))
            [void](Wait-WheelTicks ($frozen+$step*2))
            Send-Key $bar 65
            [Threading.Thread]::Sleep(270)
            $after=Read-WheelTicks
            $delta=$after-$before
            Wait-ScrollSize $delta
            if((Read-WheelTicks) -ne $after){throw 'continued scrolling'}
            Write-Record 'checks.jsonl' @{stage=$stage;step=$step;delta=$delta;between_ms=$elapsed;observations=($next-$first)/$step}
            Copy-Scroll 240 (240+$delta)
        }
        {$_ -in 'Input','InputEscape','InputRaw','InputImeRecover','InputImeSettle','InputSource','InputCovered'} {
            $script:stage="$tag/input"
            $hwnd=$desktopSource.Foreground
            Test-ScrollPointer $hwnd
            if($case -eq 'InputCovered'){
                Test-UnregisteredCover $hwnd
                return
            }
            $script:stage="$tag/unfocused-key"
            if($case -eq 'InputEscape'){
                [Desktop]::Key($desktopSource.Pid,$hwnd,27,0)
                [Threading.Thread]::Sleep(195)
                Wait-ScrollSize 40
                [Desktop]::Key($desktopSource.Pid,$hwnd,87,17)
            }else{
                $mode=if($case -eq 'InputRaw'){'raw'}else{'normal'}
                $desktopSource.Process.StandardInput.WriteLine("letter $scale $mode")
                $armed=Read-OcrSourceReply $desktopSource.Process
                if(!$armed.Ok){throw 'letter probe was not armed'}
                try{
                    [Desktop]::Key($desktopSource.Pid,$hwnd,76,0)
                    [Threading.Thread]::Sleep(195)
                }finally{
                    $desktopSource.Process.StandardInput.WriteLine("letter $scale finish")
                    $report=Read-OcrSourceReply $desktopSource.Process
                }
                if(!$report.Ok){throw 'letter probe did not return'}
                Write-Record 'checks.jsonl' @{stage=$stage;mode=$mode;received=$report.Letters;composition=$report.Composition}
                if($case -eq 'InputRaw' -and ($report.Letters -ne 1 -or $report.Composition)){throw 'uncomposed L was not received exactly once'}
            }
            [Threading.Thread]::Sleep(195)
            if([Desktop]::GetForegroundWindow() -ne $hwnd){throw 'lost input after controlled key'}
            if($case -in 'Input','InputSource' -and !$report.Composition -and $report.Letters -ne 1){
                throw 'missing source command'
            }
            if($case -in 'InputImeRecover','InputImeSettle' -or ($case -eq 'InputSource' -and $report.Composition)){
                # No inspection of the OS candidates. Only the dedicated
                # source knows whether an IME composition was started.
                if(!$report.Composition){throw 'input composition was unavailable'}
                Wait-ScrollSize 40 -Paused
                $pause=Wait-Controls $bar @('capture-scroll-resume','capture-scroll-status','capture-scroll-copy')
                $notice=if($zh){'已暂停，检查屏幕和窗口后继续'}else{'Paused. Check the display and windows, then resume.'}
                if($pause['capture-scroll-status'].name -cne $notice -or !$pause['capture-scroll-copy'].enabled -or
                    [Desktop]::GetForegroundWindow() -ne $hwnd){throw 'missing protected pause'}
                Write-Record 'checks.jsonl' @{stage=$stage;foreground_preserved=$true;composition=$true;protected_pause=$true;output_ready=$true}
                [Desktop]::Key($desktopSource.Pid,$hwnd,27,0)
                [Threading.Thread]::Sleep(250)
                $script:stage="$tag/resume"
                Invoke-Control $bar 'capture-scroll-resume'
                [void](Wait-Window $scrollTitle)
                Wait-ScrollSize 40
                if($case -eq 'InputImeSettle'){
                    # Delayed control to distinguish the resume-to-first-
                    # sample race from a permanently invalid window.
                    [Threading.Thread]::Sleep(340)
                    Wait-ScrollSize 40
                }
                Show-Document 335
                Wait-ScrollSize 95
                Copy-Scroll 240 335
                return
            }
            Wait-ScrollSize 40
            [Desktop]::Click($app.Id,$bar,($bounds.Left+50),($bounds.Bottom-14))
            [void](Wait-Window $scrollTitle)
            Copy-Scroll 240 280
        }
        'Lost' {
            $script:stage="$tag/lost"
            Show-Document 321
            Wait-ScrollSize 81
            Stop-OcrSource $desktopSource
            Wait-ScrollSize 81 -Paused
            Copy-Scroll 240 321
        }
        'Across' {
            [void](Set-CaptureDocument $desktopSource -Axis $axis -Dpi $other.Dpi -Offset 642)
            Wait-ScrollSize 82
            Copy-Scroll 560 642
        }
        'Control' {Test-ScrollToolbar}
        'ControlNarrow' {Test-ScrollToolbar -Narrow}
        'Clip' {
            $script:stage="$tag/clipped-preview"
            for($offset=380;$offset -le 2060;$offset+=140) {
                Show-Document $offset
                Wait-ScrollSize ($offset-240)
            }
            Copy-Scroll 240 2060
        }
        'Uncertain' {
            $script:stage="$tag/reject"
            Show-Document 312
            Wait-ScrollSize 72
            Show-Document 1409
            [Threading.Thread]::Sleep(430)
            Wait-ScrollSize 72
            Send-Key $bar 74
            [Threading.Thread]::Sleep(180)
            Wait-ScrollSize 72
            Show-Document 312
            [Threading.Thread]::Sleep(230)
            Show-Document 341
            Wait-ScrollSize 101
            Copy-Scroll 240 341
        }
        'FirstQuick' {
            $script:stage="$tag/first-save"
            Show-Document 350
            Wait-ScrollSize 110
            [IO.File]::WriteAllText((Join-Path $directory 'save-picker'),'cancel')
            [Desktop]::QuickSave($app.Id,$bar)
            [Threading.Thread]::Sleep(380)
            [void](Wait-Window $scrollTitle)
            Wait-ScrollSize 110 -Paused
            Show-Document 487
            [IO.File]::WriteAllText((Join-Path $directory 'save-picker'),'first')
            [Desktop]::QuickSave($app.Id,$bar)
            Wait-Window $scrollTitle -Closed
            Assert-Output 'exports' 240 350
        }
        {$_ -in 'Ocr','OcrEditor'} {
            $script:stage="$tag/text"
            foreach($offset in 100,200,300,400){
                Show-Document $offset
                Wait-ScrollSize $offset
            }
            if($case -eq 'OcrEditor'){
                Send-Key $bar 69
                $editor=Wait-Window $editorTitle
                Wait-Window $scrollTitle -Closed
                $dims=if($horizontal){'850 × 380 px'}else{'450 × 780 px'}
                [void](Wait-PictureReady $editor $dims)
                Stop-OcrSource $desktopSource
                [void](Wait-Window $editorTitle)
                Test-LongImageRecognition $editor $dims
                return
            }
            Send-Key $bar 67 16
            $timer=[Diagnostics.Stopwatch]::StartNew()
            $marker=Join-Path $directory 'scroll-text.sha256'
            do {
                if($timer.ElapsedMilliseconds -gt 13000){throw 'text result timeout'}
                [Threading.Thread]::Sleep(35)
            } until ([Native]::Inspect($marker,$false))
            $digest=[IO.File]::ReadAllText($marker)
            $expected=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes("Morning light`nEvening sky")))
            if($digest -ine $expected){throw 'two-line OCR mismatch'}
            Write-Record 'checks.jsonl' @{stage=$stage;lines=2;ms=$timer.Elapsed.TotalMilliseconds;head_and_tail=$true}
        }
        'Quick' {
            $script:stage="$tag/folder"
            Show-Document 313
            Wait-ScrollSize 73
            foreach ($choice in 'cancel','second') {
                [IO.File]::WriteAllText((Join-Path $directory 'save-picker'),$choice)
                Invoke-Control $bar 'capture-scroll-options'
                Invoke-Control $bar 'capture-scroll-directory'
                [Threading.Thread]::Sleep(400)
                [void](Wait-Window $scrollTitle)
                Wait-ScrollSize 73
            }
            Show-Document 379
            Wait-ScrollSize 139
            [Desktop]::QuickSave($app.Id,$bar)
            Wait-Window $scrollTitle -Closed
            Assert-Output 'exports 2' 240 379
        }
        {$_ -in 'Save','SaveCancel','SaveFault'} {
            $script:stage="$tag/save"
            Show-Document 300
            Wait-ScrollSize 60
            if($case -eq 'SaveFault'){Test-FailedPreview}
            Send-Key $bar 83 17
            $dialog=Wait-Window $saveTitle
            $form=Wait-Controls $dialog @('picture-save-submit','picture-save-dimensions')
            $dims=if($horizontal){'510 × 380 px'}else{'450 × 440 px'}
            if($form['picture-save-dimensions'].name -cne $dims){throw 'save preview dimensions'}
            $retirement=[Diagnostics.Stopwatch]::StartNew()
            while ([Desktop]::Alive($app.Id,$bar) -or [Desktop]::Alive($app.Id,$preview)){
                if($retirement.ElapsedMilliseconds -gt 3400){throw 'preview retained capture windows'}
                [Threading.Thread]::Sleep(13)
            }
            if ($case -eq 'SaveCancel'){
                Send-Key $dialog 27
                Wait-Window $saveTitle -Closed
                [Threading.Thread]::Sleep(270)
                if ([Native]::Inspect((Join-Path $directory 'output.png'),$false) -or [Wheel]::Visible($app.Id,$overlayTitle,$false)){throw 'unexpected result after cancelling an opened save preview'}
                Write-Record 'checks.jsonl' @{stage=$stage;cancelled=$true;retired=$true}
                return
            }
            Invoke-Control $dialog 'picture-save-submit'
            Wait-Window $saveTitle -Closed
            Wait-Window $scrollTitle -Closed
            Assert-Output 'output' 240 300
        }
        'SaveOnCopy' {
            Show-Document 350
            Wait-ScrollSize 110
            Copy-Scroll 240 350
            Assert-OwnerRetired $bar
            Confirm-AutomaticCopy 350
        }
        {$_ -in 'Editor','EditorQuick','SaveOnEditor','SaveOnEditorPin'} {
            $script:stage="$tag/edit"
            Show-Document 361
            Wait-ScrollSize 121
            Send-Key $bar 69
            $editor=Wait-Window $editorTitle
            Wait-Window $scrollTitle -Closed
            $dims=if($horizontal){'571 × 380 px'}else{'450 × 501 px'}
            [void](Wait-PictureReady $editor $dims)
            if ($case -eq 'EditorQuick'){
                [void](Wait-Controls $editor @('picture-quick-options'))
                $mark=Join-Path $directory 'save-picker'
                [IO.File]::WriteAllText($mark,'cancel')
                [Desktop]::QuickSave($app.Id,$editor)
                [Threading.Thread]::Sleep(360)
                [void](Wait-PictureReady $editor $dims)
                if (@(Get-ChildItem -LiteralPath $exports -Filter '*.png').Count){throw 'cancelled quick action created a file'}
                [IO.File]::WriteAllText($mark,'first')
                [Desktop]::QuickSave($app.Id,$editor)
                $timer=[Diagnostics.Stopwatch]::StartNew()
                while (!@(Get-ChildItem -LiteralPath $exports -Filter 'Frame*.png').Count){
                    if($timer.ElapsedMilliseconds -gt 5200){throw 'editor quick action missing'}
                    [Threading.Thread]::Sleep(28)
                }
                [void](Wait-PictureReady $editor $dims)
                Assert-Output 'exports' 240 361
            } elseif ($case -eq 'SaveOnEditorPin'){
                # The synthetic two-monitor cover is topmost. The editor is
                # now independent. Retire the owned cover before any click.
                Stop-OcrSource $desktopSource
                [void](Wait-Window $editorTitle)
                [void](Wait-PictureReady $editor $dims)
                Invoke-Control $editor 'picture-pin'
                $pin=Wait-ImagePin
                Assert-Output 'capture-copy' 240 361
                Confirm-AutomaticCopy 361
                [void](Wait-Window $editorTitle)
            } else {
                Send-Key $editor 67 17
                Assert-Output 'copied' 240 361
                if($case -eq 'SaveOnEditor'){
                    [void](Wait-PictureReady $editor $dims)
                    Send-Key $editor 27
                    Wait-Window $editorTitle -Closed
                    Assert-OwnerRetired $editor
                    Confirm-AutomaticCopy 361
                    return
                }
            }
            Wait-Window 'Lexift Next' -Closed
            Send-Key $editor 27
            Wait-Window $editorTitle -Closed
        }
        {$_ -in 'Pin','SaveOnPin'} {
            $script:stage="$tag/pin"
            Show-Document 319
            Wait-ScrollSize 79
            Send-Key $bar 84 17
            $pin=Wait-ImagePin
            Wait-Window $scrollTitle -Closed
            if($case -eq 'SaveOnPin'){
                Assert-Output 'scroll-copy' 240 319
                Confirm-AutomaticCopy 319
            }
            [Threading.Thread]::Sleep(230)
            $rect=[Desktop]::Client($app.Id,$pin)
            $hx=[int]($rect.Left+$rect.Width*0.28)
            $hy=[int]($rect.Top+$rect.Height*0.34)
            $initial=[Lexift.PictureTests.Pin]::HitOwner($app.Id,$desktopSource.Pid,$pin,$hx,$hy)
            Set-TestFocus
            $next=[Lexift.PictureTests.Pin]::HitOwner($app.Id,$desktopSource.Pid,$pin,$hx,$hy)
            Write-Record 'checks.jsonl' @{test=$stage;before=$initial;after=$next;w=$rect.Width;h=$rect.Height}
            $popup=Open-ImageMenu
            Invoke-Control $popup 'picture-menu-copy'
            Wait-Window $popupTitle -Closed
            Assert-Output 'copied' 240 319
            Wait-Window 'Lexift Next' -Closed
            if($case -eq 'SaveOnPin'){
                # Copying the new ordinary pin itself cannot enqueue a second
                # capture export just because its history kind is LongImage.
                Confirm-AutomaticCopy 319
            }
            $popup=Open-ImageMenu
            Send-Key $popup 35
            Send-Key $popup 13
            Wait-Window $pinTitle -Closed
        }
        default { throw 'unknown scenario' }
    }
}

function Test-RestartedPreferences {
    $script:stage="$tag/relaunch"
    $old=$app.Id
    Quit-FromPanel
    if ([Native]::Hash($executable) -cne $digest -or [Native]::Inspect($directory,$true) -ne $key){throw 'profile changed'}
    Start-ScrollingApp
    if ($app.Id -eq $old){throw 'did not start a fresh process'}
    Show-Document 105
    $pair=Open-Screen $scale
    Select-Block $pair 600 340 450 380
    Send-Key $pair.main 76
    $script:bar=Wait-Window $scrollTitle
    [void](Wait-Controls $bar @('capture-scroll-start','capture-scroll-range'))
    if ($horizontal){Invoke-Control $bar 'capture-scroll-axis';[Threading.Thread]::Sleep(110)}
    Send-Key $bar 76
    Wait-ScrollSize 0
    Show-Document 211
    Wait-ScrollSize 106
    Show-Document 184
    Wait-ScrollSize 79
    Send-Key $bar 76
    [void](Wait-Controls $bar @('capture-scroll-start','capture-scroll-range'))
    Show-Document 130
    Send-Key $bar 76
    Wait-ScrollSize 0
    Show-Document 210
    Wait-ScrollSize 80
    Copy-Scroll 130 210
    Write-Record 'checks.jsonl' @{stage="$tag/relaunch";new_process=$true;skip_confirmation=$true;auto_trim=$true}
}

function Test-UnregisteredCover([IntPtr]$Window) {
    $script:stage="$tag/covered"
    Confirm-PictureFixture
    if(![Desktop]::Owned($app.Id,$bar) -or ![Desktop]::Owned($desktopSource.Pid,$Window) -or
        [Desktop]::GetForegroundWindow() -ne $Window){throw 'cover source unavailable'}
    $area=[Lexift.Appearance.Desktop+Rect]::new()
    $area.Left=$card.X+748
    $area.Top=$card.Y+456
    $area.Right=$area.Left+100
    $area.Bottom=$area.Top+64
    if(![Desktop]::Client($desktopSource.Pid,$Window).Contains($area)){throw 'invalid cover location'}
    # The script's own nonactivating layer is a third process relative to
    # the synthetic source and the host. No pixels inside it are requested.
    $mask=[Desktop]::Backdrop($bar,$area)
    try {
        [Desktop]::EnsureClear($PID,$mask,$area)
        Wait-ScrollSize 40 -Paused
        $expected=if($zh){'已暂停，检查屏幕和窗口后继续'}else{'Paused. Check the display and windows, then resume.'}
        $state=Wait-Controls $bar @('capture-scroll-status','capture-scroll-resume')
        if($state['capture-scroll-status'].name -cne $expected -or [Desktop]::GetForegroundWindow() -ne $Window){
            throw 'missing protected pause'
        }
        Show-Document 310
        Invoke-Control $bar 'capture-scroll-resume'
        [void](Wait-Window $scrollTitle)
        [Threading.Thread]::Sleep(300)
        Wait-ScrollSize 40 -Paused
        [Desktop]::EnsureClear($PID,$mask,$area)
        Write-Record 'checks.jsonl' @{stage=$stage;covered=$true;foreground_preserved=$true;refused=$true;retained=40}
        Show-Document 280
    } finally {[Desktop]::Release($mask)}
    $script:stage="$tag/clear"
    [void][Desktop]::DwmFlush()
    Invoke-Control $bar 'capture-scroll-resume'
    Wait-ScrollSize 40
    Show-Document 335
    Wait-ScrollSize 95
    Copy-Scroll 240 335
}

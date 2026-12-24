using namespace Lexift.Appearance
using namespace System.Drawing

# OCR evidence is always a digest of the generated card in this test profile.
function Get-ScreenReceipt([ValidateSet('capture-text.sha256','ocr-copy.sha256')][string]$Leaf) {
    Assert-OcrProfile
    $path=Join-Path $directory $Leaf
    $id=[Lexift.Installation.Native]::Inspect($path,$false)
    $receipt=@{leaf=$Leaf;id=$id;ticks=0;digest=''}
    if (!$id){return $receipt}
    $stream=[IO.File]::Open($path,'Open','Read','Read')
    try {
        if ($stream.Length -ne 64 -or [Lexift.Installation.Native]::FileIdentity($stream.SafeFileHandle) -cne $id){
            throw 'unverified recognition receipt'
        }
        $bytes=[byte[]]::new(64)
        $stream.ReadExactly($bytes,0,64)
        $receipt.digest=[Text.Encoding]::ASCII.GetString($bytes)
        $receipt.ticks=[IO.File]::GetLastWriteTimeUtc($path).Ticks
        if ($receipt.digest -notmatch '^[a-f0-9]{64}$'){throw 'malformed recognition receipt'}
    } finally {$stream.Dispose()}
    return $receipt
}

function Get-ScreenReceipts {
    return @{direct=Get-ScreenReceipt 'capture-text.sha256';result=Get-ScreenReceipt 'ocr-copy.sha256'}
}

function Assert-ScreenUnchanged($Before) {
    $now=Get-ScreenReceipt $Before.leaf
    if ($now.id -cne $Before.id -or $now.ticks -ne $Before.ticks -or $now.digest -cne $Before.digest){
        throw 'unrequested recognition copy'
    }
}

function Wait-ScreenText($Before,[string]$Expected) {
    $want=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($Expected)))
    $path=Join-Path $directory $Before.leaf
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited){throw 'recognition host retired'}
        # Each proof is published with a temporary file and rename. Two cards
        # carry identical text, so matching bytes in the previous file cannot pass.
        Assert-OcrProfile
        $id=[Lexift.Installation.Native]::Inspect($path,$false)
        if ($id -and $id -cne $Before.id){
            $receipt=Get-ScreenReceipt $Before.leaf
            if($receipt.id -cne $id -or $receipt.digest -ine $want){throw 'unexpected recognition digest'}
            Write-Record 'ocr.jsonl' @{stage=$stage;copied_to_fixture=$true;fresh=$true;digest_match=$true;system_clipboard=$false}
            return
        }
        [Threading.Thread]::Sleep(30)
    } while($timer.ElapsedMilliseconds -lt 9000)
    throw 'missing OCR copy'
}

function Wait-ScreenFeedback([IntPtr]$Window,[string]$Message) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $Window @('ocr-feedback','ocr-copy-selection')
        if ($tree['ocr-feedback'].name -ceq $Message -and $tree['ocr-copy-selection'].enabled){return}
        [Threading.Thread]::Sleep(30)
    } while ($timer.ElapsedMilliseconds -lt 3500)
    throw 'unexpected copy status or lost selection'
}

function Test-BlockedScreenCopy([IntPtr]$Window,$Before) {
    Assert-OcrProfile
    $block=Join-Path $directory 'ocr-copy.tmp'
    if ([Lexift.Installation.Native]::Inspect($block,$false)){throw 'copy already pending'}
    # Only the new file held by this test is removed when the handle closes.
    $lease=[IO.FileStream]::new($block,'CreateNew','Write','None',4096,[IO.FileOptions]::DeleteOnClose)
    try {
        Send-Key $Window 67 17
        $message=if ($Language -eq 'en'){"Couldn’t copy. Try again."}else{'无法复制，请重试。'}
        Wait-ScreenFeedback $Window $message
        Assert-ScreenUnchanged $Before.result
        Assert-ScreenUnchanged $Before.direct
    } finally {$lease.Dispose()}
    Assert-OcrProfile
    if ([Lexift.Installation.Native]::Inspect($block,$false)){throw 'copy blocker still active'}
}

function Test-ScreenResult([IntPtr]$Owner,[int]$Scale,$Initial,[switch]$CheckFailure,[IntPtr]$ClosePin=[IntPtr]::Zero){
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do{
        $win=[Desktop]::Find($app.Id,$resultsTitle)
        if($win -ne [IntPtr]::Zero){break}
        if($timer.ElapsedMilliseconds -gt 8500 -or $app.HasExited){throw 'OCR view unavailable'}
        [Threading.Thread]::Sleep(25)
    }while($true)
    [void](Wait-Controls $win @('ocr-title','ocr-copy-all','ocr-text','ocr-close'))
    if ([Desktop]::GetForegroundWindow() -ne $Owner -or [Desktop]::GetDpiForWindow($win) -ne $Scale){throw 'passive result placement or focus'}
    Assert-ScreenUnchanged $Initial.direct
    Assert-ScreenUnchanged $Initial.result
    if ($ClosePin -ne [IntPtr]::Zero){
        if ($desktopSource.Process.HasExited -or $Owner -ne $desktopSource.Foreground -or
            ![Desktop]::Owned($desktopSource.Pid,$Owner) -or [Desktop]::Find($app.Id,$pinTitle) -ne $ClosePin){
            throw 'pin or synthetic result owner changed'
        }
        [Desktop]::Close($app.Id,$ClosePin)
        Wait-Window $pinTitle -Closed
        if ([Desktop]::Find($app.Id,$resultsTitle) -ne $win -or [Desktop]::GetForegroundWindow() -ne $Owner){
            throw 'closing pin lost result or passive focus'
        }
    }
    Save-Client $win "$stage-view"|Out-Null
    Invoke-Control $win 'ocr-text'
    if((Wait-Window $resultsTitle) -ne $win){throw 'result replaced'}
    Send-Key $win 65 17
    Assert-ScreenUnchanged $Initial.direct
    Assert-ScreenUnchanged $Initial.result
    Send-Key $win 67 17
    Wait-ScreenText $Initial.result $desktopSource.Text
    $before=Get-ScreenReceipts
    Send-Key $win 36 17
    for($i=1;$i -le 7;$i++){Send-Key $win 39 16}
    [void](Wait-Controls $win @('ocr-copy-selection'))
    Assert-ScreenUnchanged $before.result
    if ($CheckFailure){Test-BlockedScreenCopy $win $before}
    Send-Key $win 67 17
    Wait-ScreenText $before.result $desktopSource.Text.Substring(0,7)
    if ($CheckFailure){
        $message=if ($Language -eq 'en'){'Copied'}else{'已复制'}
        Wait-ScreenFeedback $win $message
        Write-Record 'ocr.jsonl' @{stage=$stage;copy_blocked=$true;retry_without_reselect=$true}
    }
    $before=Get-ScreenReceipt 'ocr-copy.sha256'
    Send-Key $win 9
    $tree=Wait-Controls $win @('ocr-copy-all')
    if(!$tree['ocr-copy-all'].focused){throw 'copy all is not reachable from selection'}
    Assert-ScreenUnchanged $before
    Send-Key $win 13
    Wait-ScreenText $before $desktopSource.Text
    $last=Get-ScreenReceipt 'ocr-copy.sha256'
    Send-Key $win 27
    Wait-Window $resultsTitle -Closed
    $timer.Restart()
    while([Desktop]::GetForegroundWindow() -ne $Owner){
        if ($timer.ElapsedMilliseconds -gt 1600){throw 'result did not give back focus'}
        [Threading.Thread]::Sleep(32)
    }
    Assert-ScreenUnchanged $Initial.direct
    Assert-ScreenUnchanged $last
    Write-Record 'ocr.jsonl' @{stage=$stage;passive_no_copy=$true;focus_restored=$true;pin_closed=($ClosePin -ne [IntPtr]::Zero)}
}

function Draw-OcrBoundary([IntPtr]$Window,[string]$Shape,[int]$Left,[int]$Top,[int]$Width,[int]$Height,[switch]$Bevel){
    $card=$desktopSource.Current
    $x=$card.X+$Left
    $y=$card.Y+$Top
    switch ($Shape) {
        'polygon' {
            $first=$x
            if ($Bevel) {
                # Force an oblique edge with non-integral coverage.
                [Desktop]::Click($app.Id,$Window,$x,($y+31))
                [Threading.Thread]::Sleep(130)
                $first+=47
            }
            foreach($corner in @(@($first,$y),@(($x+$Width),$y),@(($x+$Width),($y+$Height)),@($x,($y+$Height)))){
                [Desktop]::Click($app.Id,$Window,$corner[0],$corner[1])
                [Threading.Thread]::Sleep(130)
            }
            Send-Key $Window 13
        }
        'freehand' {
            if ($MaskAudit) {Trace-ScrollingBox $Window $Left $Top $Width $Height}
            else {Trace-Box $Window $Left $Top $Width $Height}
        }
        'windows' {[Desktop]::Drag($app.Id,$Window,$x,$y,($Width-1),($Height-1))}
    }
    [void](Get-SelectionExtent $Window)
}

function Test-OcrMask([int]$Scale) {
    foreach($shape in 'polygon','freehand','windows'){
        $script:stage="$Scale-ocr-$shape"
        $pair=Open-Screen $Scale
        $w=$pair.main
        $card=$desktopSource.Current
        $line=$card.TextRect
        $x=$line.X-$card.X
        $y=$line.Y-$card.Y
        Invoke-Control $w "capture-$shape"
        [void](Wait-Controls $w @("capture-$shape") @("capture-$shape"))
        if($shape -eq 'windows'){
            [Desktop]::Click($app.Id,$w,($card.X+740),($card.Y+273))
            [void](Get-SelectionExtent $w)
            Wait-Target $w "$($card.Width) × $($card.Height)"
        }else{
            Draw-OcrBoundary $w $shape ($x-56) ($y-66) ($line.Width+112) ($line.Height+132) -Bevel:$MaskAudit
        }
        $initial=Get-SelectionExtent $w
        $script:stage="$Scale-ocr-$shape-hole"
        Invoke-Control $w 'capture-remove'
        Wait-Absent $w @('anno-copy')
        if ($MaskAudit) {
            Draw-OcrBoundary $w $shape ($x-28) ($y-28) ($line.Width+56) ($line.Height+56)
            Start-MaskObservation $Scale $shape 'hole'
        } else {
            Draw-OcrBoundary $w $shape ($x-12) ($y-12) ($line.Width+24) ($line.Height+24)
        }
        $before=Get-ScreenReceipts
        Send-Key $w 67 16
        $expected=if($Language -eq 'en'){'No text found'}else{'未识别到文字'}
        $timer=[Diagnostics.Stopwatch]::StartNew()
        do {
            $tree=Read-Controls $w
            if($tree.ContainsKey('capture-feedback') -and $tree['capture-feedback'].name -ceq $expected){break}
            if($timer.ElapsedMilliseconds -gt 9000){
                throw 'recognition included a hidden area or missed its empty-state message'
            }
            [Threading.Thread]::Sleep(40)
        } while($true)
        Save-Client $w "$stage-empty"|Out-Null
        Assert-ScreenUnchanged $before.direct
        Assert-ScreenUnchanged $before.result
        if ($MaskAudit) {Complete-MaskObservation $pair $initial 'hole'}
        $script:stage="$Scale-ocr-$shape-restore"
        Invoke-Control $w 'capture-add'
        Wait-Absent $w @('anno-copy')
        Draw-OcrBoundary $w $shape ($x-15) ($y-15) ($line.Width+30) ($line.Height+30)
        if ($MaskAudit) {Test-MaskDirect $pair $initial $Scale $shape 'bare'}
        Invoke-Control $w 'anno-rectangle'
        Invoke-Control $w 'anno-prop-fill'
        [Desktop]::Drag($app.Id,$w,($line.X+40),($line.Y+8),($line.Width-80),($line.Height-16))
        [Threading.Thread]::Sleep(150)
        $tree=Wait-Controls $w @('anno-undo','anno-ocr')
        if(!$tree['anno-undo'].enabled){throw 'missing drawing over original text'}
        if ($MaskAudit) {
            Test-MaskCancellation $pair $initial $Scale $shape 'cancel'
            Test-MaskBlocked $pair $initial $Scale $shape
            $before=Get-ScreenReceipts
            Start-MaskObservation $Scale $shape 'copy'
        }
        $script:stage="$Scale-ocr-$shape-copy"
        Assert-ScreenUnchanged $before.direct
        Send-Key $w 67 16
        Wait-ScreenText $before.direct $desktopSource.Text
        Assert-ScreenUnchanged $before.result
        if([Desktop]::GetForegroundWindow() -ne $w){throw 'masked direct OCR dismissed its editor'}
        if ($MaskAudit) {
            Complete-MaskObservation $pair $initial 'copy'
            Start-MaskObservation $Scale $shape 'view'
        }
        $script:stage="$Scale-ocr-$shape-result"
        $initialReceipts=Get-ScreenReceipts
        Invoke-Control $w 'anno-ocr'
        Test-ScreenResult $w $Scale $initialReceipts
        if ($MaskAudit) {Complete-MaskObservation $pair $initial 'view'}
        $now=Get-SelectionExtent $w
        if($now[0] -ne $initial[0] -or $now[1] -ne $initial[1]){throw 'result changed mask bounds'}
        $tree=Wait-Controls $w @('anno-undo')
        if(!$tree['anno-undo'].enabled){throw 'result lost document'}
        Invoke-Control $w 'anno-undo'
        [Threading.Thread]::Sleep(150)
        $tree=Wait-Controls $w @('anno-redo')
        if(!$tree['anno-redo'].enabled){throw 'lost document history'}
        if ($MaskAudit) {Test-MaskDirect $pair $initial $Scale $shape 'undo'}
        Send-Key $w 87 17
        Wait-RegionClosed $pair
        Write-Record 'ocr.jsonl' @{stage=$stage;mask=$shape;hole_rejected=$true;preserved=$true}
    }
}

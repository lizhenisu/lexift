using namespace Lexift.Appearance
using namespace System.Drawing

# OCR evidence is always a digest of the generated card in this test profile.
function Wait-ScreenText([string]$Path,[datetime]$After,[string]$Expected) {
    $want=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($Expected)))
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited){throw 'recognition host retired'}
        if ([IO.File]::Exists($Path) -and [IO.File]::GetLastWriteTimeUtc($Path) -gt $After){
            Assert-OcrProfile
            Assert-OcrPath $Path $directory
            try {$hash=[IO.File]::ReadAllText($Path)} catch [IO.IOException] {$hash=''}
            if($hash){
                if($hash -ine $want){throw 'unexpected recognition digest'}
                Write-Record 'ocr.jsonl' @{stage=$stage;copied_to_fixture=$true;digest_match=$true;system_clipboard=$false}
                return
            }
        }
        [Threading.Thread]::Sleep(30)
    } while($timer.ElapsedMilliseconds -lt 9000)
    throw 'missing OCR copy'
}

function Test-ScreenResult([IntPtr]$Owner,[int]$Scale){
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do{
        $win=[Desktop]::Find($app.Id,$resultsTitle)
        if($win -ne [IntPtr]::Zero){break}
        if($timer.ElapsedMilliseconds -gt 8500 -or $app.HasExited){throw 'OCR view unavailable'}
        [Threading.Thread]::Sleep(25)
    }while($true)
    [void](Wait-Controls $win @('ocr-title','ocr-copy-all','ocr-text','ocr-close'))
    if ([Desktop]::GetForegroundWindow() -ne $Owner -or [Desktop]::GetDpiForWindow($win) -ne $Scale){throw 'passive result placement or focus'}
    Save-Client $win "$stage-view"|Out-Null
    Invoke-Control $win 'ocr-text'
    if((Wait-Window $resultsTitle) -ne $win){throw 'result replaced'}
    $proof=Join-Path $directory 'ocr-copy.sha256'
    $before=[IO.File]::GetLastWriteTimeUtc($proof)
    Send-Key $win 65 17
    Send-Key $win 67 17
    Wait-ScreenText $proof $before $desktopSource.Text
    Send-Key $win 36 17
    for($i=1;$i -le 7;$i++){Send-Key $win 39 16}
    [void](Wait-Controls $win @('ocr-copy-selection'))
    $before=[IO.File]::GetLastWriteTimeUtc($proof)
    Send-Key $win 67 17
    Wait-ScreenText $proof $before $desktopSource.Text.Substring(0,7)
    Send-Key $win 9
    $tree=Wait-Controls $win @('ocr-copy-all')
    if(!$tree['ocr-copy-all'].focused){throw 'copy all is not reachable from selection'}
    $before=[IO.File]::GetLastWriteTimeUtc($proof)
    Send-Key $win 13
    Wait-ScreenText $proof $before $desktopSource.Text
    Send-Key $win 27
    Wait-Window $resultsTitle -Closed
    $timer.Restart()
    while([Desktop]::GetForegroundWindow() -ne $Owner){
        if ($timer.ElapsedMilliseconds -gt 1600){throw 'result did not give back focus'}
        [Threading.Thread]::Sleep(32)
    }
}

function Draw-OcrBoundary([IntPtr]$Window,[string]$Shape,[int]$Left,[int]$Top,[int]$Width,[int]$Height){
    $card=$desktopSource.Current
    $x=$card.X+$Left
    $y=$card.Y+$Top
    switch ($Shape) {
        'polygon' {
            foreach($corner in @(@($x,$y),@(($x+$Width),$y),@(($x+$Width),($y+$Height)),@($x,($y+$Height)))){
                [Desktop]::Click($app.Id,$Window,$corner[0],$corner[1])
                [Threading.Thread]::Sleep(130)
            }
            Send-Key $Window 13
        }
        'freehand' {Trace-Box $Window $Left $Top $Width $Height}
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
            Draw-OcrBoundary $w $shape ($x-56) ($y-66) ($line.Width+112) ($line.Height+132)
        }
        $initial=Get-SelectionExtent $w
        $script:stage="$Scale-ocr-$shape-hole"
        Invoke-Control $w 'capture-remove'
        Wait-Absent $w @('anno-copy')
        Draw-OcrBoundary $w $shape ($x-12) ($y-12) ($line.Width+24) ($line.Height+24)
        $proof=Join-Path $directory 'capture-text.sha256'
        $before=[IO.File]::GetLastWriteTimeUtc($proof)
        Send-Key $w 67 16
        $expected=if($Language -eq 'en'){'No text found'}else{'未识别到文字'}
        $timer=[Diagnostics.Stopwatch]::StartNew()
        do {
            $tree=Read-Controls $w
            if($tree.ContainsKey('capture-feedback') -and $tree['capture-feedback'].name -ceq $expected){break}
            if([IO.File]::GetLastWriteTimeUtc($proof) -ne $before -or $timer.ElapsedMilliseconds -gt 9000){
                throw 'recognition included a hidden area or missed its empty-state message'
            }
            [Threading.Thread]::Sleep(40)
        } while($true)
        Save-Client $w "$stage-empty"|Out-Null
        if([IO.File]::GetLastWriteTimeUtc($proof) -ne $before){throw 'copy on empty OCR'}
        $script:stage="$Scale-ocr-$shape-restore"
        Invoke-Control $w 'capture-add'
        Wait-Absent $w @('anno-copy')
        Draw-OcrBoundary $w $shape ($x-15) ($y-15) ($line.Width+30) ($line.Height+30)
        Invoke-Control $w 'anno-rectangle'
        Invoke-Control $w 'anno-prop-fill'
        [Desktop]::Drag($app.Id,$w,($line.X+40),($line.Y+8),($line.Width-80),($line.Height-16))
        [Threading.Thread]::Sleep(150)
        $tree=Wait-Controls $w @('anno-undo','anno-ocr')
        if(!$tree['anno-undo'].enabled){throw 'missing drawing over original text'}
        $script:stage="$Scale-ocr-$shape-copy"
        Send-Key $w 67 16
        Wait-ScreenText $proof $before $desktopSource.Text
        if([Desktop]::GetForegroundWindow() -ne $w){throw 'masked direct OCR dismissed its editor'}
        $script:stage="$Scale-ocr-$shape-result"
        Invoke-Control $w 'anno-ocr'
        Test-ScreenResult $w $Scale
        $now=Get-SelectionExtent $w
        if($now[0] -ne $initial[0] -or $now[1] -ne $initial[1]){throw 'result changed mask bounds'}
        $tree=Wait-Controls $w @('anno-undo')
        if(!$tree['anno-undo'].enabled){throw 'result lost document'}
        Invoke-Control $w 'anno-undo'
        [Threading.Thread]::Sleep(150)
        $tree=Wait-Controls $w @('anno-redo')
        if(!$tree['anno-redo'].enabled){throw 'lost document history'}
        Send-Key $w 87 17
        Wait-RegionClosed $pair
        Write-Record 'ocr.jsonl' @{stage=$stage;mask=$shape;hole_rejected=$true;preserved=$true}
    }
}

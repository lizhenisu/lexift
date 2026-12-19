using namespace Lexift.Appearance
using namespace System.Drawing

function Test-Rectangle([int]$Scale){
    $script:stage="$Scale-first"
    $pair=Open-Screen $Scale
    Save-Client $pair.main "$stage-overlay"|Out-Null
    Send-Key $pair.main 27
    Wait-RegionClosed $pair
    $script:stage="$Scale-select"
    $pair=Open-Screen $Scale
    Select-Block $pair 338 232 360 184
    Save-Client $pair.main "$stage-toolbar"|Out-Null
    $script:stage="$Scale-rect"
    Invoke-Control $pair.main 'anno-copy'
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 360 184
    try {Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
    $script:stage="$Scale-reuse"
    $pair=Open-Screen $Scale
    Send-Key $pair.main 82
    $result=Wait-Controls $pair.main @('capture-size','anno-save')
    if ($result['capture-size'].name -cne '360 × 184') {throw 'selection history mismatch'}
    Send-Key $pair.main 83 17
    $title=if ($Language -eq 'zh') {'Lexift Next · 保存图片'} else {'Lexift Next · Save image'}
    $preview=Wait-Window $title
    Wait-Controls $preview @('picture-save-dimensions','picture-save-submit','picture-save-png') | Out-Null
    Save-Client $preview "$stage-save"|Out-Null
    $previousOutput=Test-Path -LiteralPath (Join-Path $directory 'output.png')
    Invoke-Control $preview picture-save-submit
    if ($previousOutput) {
        $timer=[Diagnostics.Stopwatch]::StartNew()
        do {
            $state=Read-Controls $preview
            if ($timer.ElapsedMilliseconds -gt 4500){throw 'missing overwrite prompt'}
            [Threading.Thread]::Sleep(35)
        } until ($state['picture-save-submit'].enabled -and $state['picture-save-submit'].name -in '替换文件','Replace file')
        Invoke-Control $preview picture-save-submit
    }
    Wait-Window $title -Closed
    Wait-RegionClosed $pair
    $image=Read-Frame 'output.png' 360 184
    try {Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
}

function Test-Ink([int]$Scale){
    $script:stage="$Scale-ink"
    $pair=Open-Screen $Scale
    $c=$desktopSource.Current
    Select-Block $pair 80 240 605 335
    Invoke-Control $pair.main 'anno-rectangle'
    [Threading.Thread]::Sleep(180)
    [Desktop]::Drag($app.Id,$pair.main,($c.X+160),($c.Y+315),245,126)
    $result=Wait-Controls $pair.main @('anno-undo','anno-redo')
    if (-not $result['anno-undo'].enabled) {throw 'ink not reversible'}
    Save-Client $pair.main "$stage-frame"|Out-Null
    Send-Key $pair.main 90 17
    [Threading.Thread]::Sleep(120)
    $result=Wait-Controls $pair.main @('anno-undo','anno-redo')
    if (-not $result['anno-redo'].enabled -or $result['anno-undo'].enabled) {throw 'undo did not change both stacks'}
    Invoke-Control $pair.main 'anno-redo'
    [Threading.Thread]::Sleep(120)
    Invoke-Control $pair.main 'anno-back'
    Invoke-Control $pair.main 'capture-keep'
    Invoke-Control $pair.main 'anno-copy'
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 605 335
    try {
        Assert-Frame $image $c.Color -Ink
        $background=[ColorTranslator]::FromHtml($c.Color).ToArgb()
        $right=0
        $left=0
        for($x=76;$x -le 84;++$x){
            for($y=88;$y -lt 188;++$y){
                if ($image.GetPixel($x,$y).ToArgb() -ne $background){++$left}
                if ($image.GetPixel(($x+245),$y).ToArgb() -ne $background){++$right}
            }
        }
        if ($left -lt 70 -or $right -lt 70){throw 'rendered geometry wrong'}
    } finally {$image.Dispose()}
}

function Test-Seam([int]$Scale){
    $script:stage="$Scale-seam"
    $pair=Open-Screen $Scale
    $card=$desktopSource.Current
    $monitors=@($desktopSource.Displays|Sort-Object X)
    $left,$right=$monitors
    $x=$right.X
    $top=[Math]::Max([int]$left.Y,[int]$right.Y)+320
    if ($card.X -eq $left.X) {
        [Desktop]::Drag($app.Id,$pair.main,($x-180),$top,379,109)
    } else{
        [Desktop]::Drag($app.Id,$pair.main,($x+199),($top+109),-379,-109)
    }
    $tree=Wait-Controls $pair.second @('anno-copy','capture-size')
    if ($tree['capture-size'].name -cne '380 × 110'){throw 'mixed DPI label mismatch'}
    if ([Desktop]::GetForegroundWindow() -ne $pair.second){throw 'wrong mouse release display'}
    Save-Client $pair.second "$stage-tools"|Out-Null
    Send-Key $pair.second 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 380 110
    try{
        $a=[ColorTranslator]::FromHtml($left.Color).ToArgb()
        $b=[ColorTranslator]::FromHtml($right.Color).ToArgb()
        for ($row=0;$row -lt 110;++$row){
            for ($col=0;$col -lt 380;++$col){
                $expected=if($col -lt 180){$a}else{$b}
                if ($expected -ne $image.GetPixel($col,$row).ToArgb()){throw 'incorrect seam pixels'}
            }
        }
        Write-Record 'outputs.jsonl' @{stage=$stage; exact=41800; left=180; right=200}
    } finally{$image.Dispose()}
}

function Test-Shape([int]$Scale) {
    $script:stage="$Scale-triangle"
    $pair=Open-Screen $Scale
    $c=$desktopSource.Current
    Invoke-Control $pair.main 'capture-polygon'
    [Threading.Thread]::Sleep(165)
    foreach ($point in @(@(350,280),@(750,280),@(350,540))){
        [Desktop]::Click($app.Id,$pair.main,($c.X+$point[0]),($c.Y+$point[1]))
        [Threading.Thread]::Sleep(150)
    }
    Send-Key $pair.main 13
    $tree=Wait-Controls $pair.main @('anno-copy','capture-add','capture-remove','capture-size')
    $label=$tree['capture-size'].name
    if ($label -notmatch '^(\d+) × (\d+)$'){throw 'missing shape size'}
    $w,$h=[int]$Matches[1],[int]$Matches[2]
    if ([Math]::Abs($w-400) -gt 10 -or [Math]::Abs($h-260) -gt 10){throw 'incorrect shape size'}
    Save-Client $pair.main "$stage-render"|Out-Null
    Invoke-Control $pair.main 'anno-copy'
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' $w $h
    try {
        Assert-Frame $image $c.Color -Triangle
        if ($image.GetPixel(40,40).A -ne 255 -or $image.GetPixel(($w-40),($h-40)).A -ne 0){throw 'incorrect triangle coverage'}
    } finally {$image.Dispose()}
}

function Test-Text([int]$Scale) {
    $script:stage="$Scale-recognize"
    $pair=Open-Screen $Scale
    $c=$desktopSource.Current
    $line=$c.TextRect
    Select-Block $pair ($line.X-$c.X) ($line.Y-$c.Y) $line.Width $line.Height
    Send-Key $pair.main 67 16
    Wait-RegionClosed $pair
    $marker=Join-Path $directory 'capture-text.sha256'
    Assert-OcrPath $marker $directory
    $expected=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($desktopSource.Text)))
    if ([IO.File]::ReadAllText($marker) -ine $expected){throw 'OCR mismatch'}
    $script:stage="$Scale-result"
    $pair=Open-Screen $Scale
    Select-Block $pair ($line.X-$c.X) ($line.Y-$c.Y) $line.Width $line.Height
    Invoke-Control $pair.main 'anno-ocr'
    Wait-RegionClosed $pair
    Test-ScreenResult $desktopSource.Foreground $Scale
    Write-Record 'outputs.jsonl' @{stage=$stage; ocr=$true; passive=$true}
}

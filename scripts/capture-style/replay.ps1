using namespace Lexift.Appearance
using namespace System.Drawing

function Invoke-ReplayKey([int]$Code,[string]$Size,[switch]$Shift) {
    Assert-OcrProfile
    if ([Desktop]::GetForegroundWindow() -ne $pair.main){throw 'frame owner lost activation'}
    Send-Key $pair.main $Code $(if($Shift){16}else{0})
    Wait-Switch $pair $Size
}

function Assert-ReplayBoundary([int]$Code,[string]$Size,[switch]$Shift) {
    Assert-OcrProfile
    $expected=switch($Code) {
        82 {if($Language -eq 'zh'){'没有更多选区'}else{'No more recent selections'}}
        116 {if($Language -eq 'zh'){'请先按句号键回到本次画面'}else{'Press . to return to the current screen'}}
        default {if($Language -eq 'zh'){'没有更多可用画面'}else{'No more frames for this display layout'}}
    }
    Send-Key $pair.main $Code $(if($Shift){16}else{0})
    $tree=Wait-Controls $pair.main @('capture-feedback')
    if ($tree['capture-feedback'].name -cne $expected){throw 'wrong timeline notification'}
    Send-Key $pair.main 27
    Wait-Switch $pair $Size
    Write-Record 'checks.jsonl' @{test=$stage;key=$Code;shift=$Shift.IsPresent;boundary=$true;unchanged=$true}
}

function Assert-ReplayMask([string]$Color,[switch]$Seed) {
    $image=Read-Frame 'capture-copy.png' $width $height
    try {
        $full=[ColorTranslator]::FromHtml($Color).ToArgb()
        $opaque=0
        $partial=0
        $cursor=0
        for($y=0;$y -lt $height;++$y){
            for($x=0;$x -lt $width;++$x){
                $p=$image.GetPixel($x,$y)
                if ($Seed){$mask[$cursor]=$p.A}
                elseif ($mask[$cursor] -ne $p.A){throw 'selection alpha changed'}
                if ($p.A -eq 255){
                    if ($p.ToArgb() -ne $full){throw 'geometry used the wrong frame'}
                    ++$opaque
                }elseif($p.A){++$partial}
                ++$cursor
            }
        }
        if ($image.GetPixel(30,30).A -ne 255 -or $image.GetPixel(64,66).A -ne 0 -or
            $image.GetPixel(($width-35),($height-35)).A -ne 0 -or
            $partial -lt 15 -or $opaque -lt $width*$height*0.4){throw 'mask does not contain the intended contour'}
        Write-Record 'checks.jsonl' @{test=$stage;pixels=$cursor;opaque=$opaque;partial=$partial;
            hole=$true;alpha_preserved=$true;source_checked=$true}
    } finally {$image.Dispose()}
}

function Test-ReplayHistory {
    Assert-OcrProfile
    $a='360 × 184'
    $c='278 × 163'
    $script:stage="$scale-frame-oldest"
    Set-SourcePalette 1
    $liveColor=$desktopSource.Current.Color
    $pair=Open-Screen $scale
    Select-Block $pair 338 232 360 184
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 360 184
    try {Assert-Frame $image $liveColor} finally {$image.Dispose()}

    $script:stage="$scale-frame-mask"
    $pair=Open-Screen $scale
    $hw=$pair.main
    Invoke-Control $hw 'capture-polygon'
    [Threading.Thread]::Sleep(165)
    Add-StyleContour @(@(350,280),@(750,280),@(350,540))
    Invoke-Control $hw 'capture-remove'
    [Threading.Thread]::Sleep(165)
    Add-StyleContour @(@(395,330),@(475,330),@(395,405))
    $b=(Wait-Style 'capture-size').name
    if ($b -notmatch '^(\d+) × (\d+)$'){throw 'unknown mask extent'}
    $width,$height=[int]$Matches[1],[int]$Matches[2]
    if ([Math]::Abs($width-400) -gt 10 -or [Math]::Abs($height-260) -gt 10){throw 'unexpected mask extent'}
    $mask=[byte[]]::new($width*$height)
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    Assert-ReplayMask $liveColor -Seed

    $script:stage="$scale-frame-newest"
    Set-SourcePalette 0
    $historicColor=$desktopSource.Current.Color
    if ($historicColor -ceq $liveColor){throw 'unchanged synthetic palette'}
    $pair=Open-Screen $scale
    Select-Block $pair 342 252 278 163
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 278 163
    try {Assert-Frame $image $historicColor} finally {$image.Dispose()}
    $path=Join-Path $directory 'capture-copy.png'
    $prior=[Lexift.Installation.Native]::Hash($path)
    $script:stage="$scale-frame-cancel"
    Set-SourcePalette 1
    $pair=Open-Screen $scale
    $origin=$desktopSource.Current
    [Desktop]::DragWithCheck($app.Id,$pair.main,($origin.X+300),($origin.Y+260),314,182,[Action]{
        [Lexift.HistoryTests.RegionKeys]::Region($app.Id,$pair.main,$false,$true)
        [Threading.Thread]::Sleep(145)
    })
    Wait-Switch $pair '315 × 183'
    Send-Key $pair.main 27
    Wait-RegionClosed $pair
    if ([Lexift.Installation.Native]::Hash($path) -cne $prior){throw 'cancel replaced output'}

    $script:stage="$scale-regions"
    $pair=Open-Screen $scale
    Invoke-ReplayKey 82 $c
    [Lexift.HistoryTests.RegionKeys]::Region($app.Id,$pair.main,$true,$false)
    [Threading.Thread]::Sleep(170)
    Wait-Switch $pair $c
    [Lexift.HistoryTests.RegionKeys]::Region($app.Id,$pair.main,$false,$false)
    Wait-Switch $pair $b
    Write-Record 'checks.jsonl' @{test=$stage;directed_keys=$true;repeat_ignored=$true;drag_ignored=$true;normal_advanced=$true}
    Invoke-ReplayKey 82 $a
    Assert-ReplayBoundary 82 $a
    Invoke-ReplayKey 82 $b -Shift
    Invoke-ReplayKey 82 $c -Shift
    Assert-ReplayBoundary 82 $c -Shift
    Send-Key $pair.main 27
    Wait-RegionClosed $pair

    $script:stage="$scale-frames"
    $pair=Open-Screen $scale
    foreach($size in $c,$b,$a){Invoke-ReplayKey 188 $size}
    Assert-ReplayBoundary 188 $a
    foreach($size in $b,$c,''){Invoke-ReplayKey 190 $size}
    Assert-ReplayBoundary 190 ''
    Invoke-ReplayKey 188 $c
    Assert-ReplayBoundary 116 $c
    Invoke-ReplayKey 82 $c
    Invoke-ReplayKey 82 $b
    [void](Save-Client $pair.main "$scale-frames-masked")
    $script:stage="$scale-frame-mixed"
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    Assert-ReplayMask $historicColor

    $script:stage="$scale-frame-fresh"
    $pair=Open-Screen $scale
    Invoke-ReplayKey 82 $b
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    Assert-ReplayMask $liveColor
    $final=[Lexift.Installation.Native]::Hash($path)
    Stop-Style
    Start-Style
    $script:stage="$scale-history-empty-restart"
    $pair=Open-Screen $scale
    Assert-ReplayBoundary 82 ''
    Assert-ReplayBoundary 188 ''
    Send-Key $pair.main 27
    Wait-RegionClosed $pair
    if ([Lexift.Installation.Native]::Hash($path) -cne $final){throw 'empty history changed output'}
    Write-Record 'checks.jsonl' @{test=$stage;empty_after_restart=$true;cancel_excluded=$true;distinct_sources=$true}
}

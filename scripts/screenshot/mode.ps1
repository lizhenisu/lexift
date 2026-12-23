using namespace Lexift.Appearance
using namespace System.Drawing

function Select-TestPolygon([int]$Scale) {
    $pair=Open-Screen $Scale
    $c=$desktopSource.Current
    Invoke-Control $pair.main 'capture-polygon'
    [Threading.Thread]::Sleep(115)
    foreach($p in @(@(350,280),@(750,280),@(350,540))){
        [Desktop]::Click($app.Id,$pair.main,($c.X+$p[0]),($c.Y+$p[1]))
        [Threading.Thread]::Sleep(150)
    }
    Send-Key $pair.main 13
    [void](Wait-Controls $pair.main @('anno-save','anno-copy','capture-size','capture-add'))
    return $pair
}

function Assert-ModeCloseInk([Pixels]$Frame, $Button, [int]$Scale) {
    # An accessible and clickable node can still have its SVG clipped.
    # Require foreground pixels along all four arms in the actual client.
    $foreground=if($Language -eq 'zh'){'161620'}else{'F0F0F8'}
    $centerX=[int][Math]::Round($Button.x+$Button.width/2)
    $centerY=[int][Math]::Round($Button.y+$Button.height/2)
    $reach=[int][Math]::Ceiling(6*$Scale/96)
    foreach ($dx in (-$reach),1) {
        foreach ($dy in (-$reach),1) {
            $n=$Frame.CountRegion($foreground,98,($centerX+$dx),($centerY+$dy),($reach-1),($reach-1))
            if($n -lt 2){throw 'mode close icon was clipped or invisible'}
        }
    }
}

function Test-ModeOffer([int]$Scale) {
    $saveTitle=if($Language -eq 'zh'){'Lexift Next · 保存图片'}else{'Lexift Next · Save image'}
    $modeTitle=if($Language -eq 'zh'){'Lexift Next · 截图模式'}else{'Lexift Next · Screenshot mode'}
    $prefs=Join-Path $directory 'capture.toml'
    foreach($close in 'Escape','Window','Button') {
        $script:stage="$Scale-mode-$close"
        $before=(Get-FileHash -LiteralPath $prefs).Hash
        $pair=Select-TestPolygon $Scale
        Send-Key $pair.main 83 17
        $preview=Wait-Window $saveTitle
        [void](Wait-Controls $preview @('capture-offer-keep','capture-offer-reset','capture-offer-close','capture-offer-silent'))
        [Threading.Thread]::Sleep(210)
        $image=Save-Client $preview $stage
        if ($close -eq 'Window'){[Desktop]::Close($app.Id,$preview)}
        elseif ($close -eq 'Button'){
            $tree=Read-Controls $preview
            $cross=$tree['capture-offer-close']
            $check=$tree['capture-offer-silent']
            $label=if($Language -eq 'zh'){'关闭'}else{'Close'}
            if ($cross.name -cne $label -or $cross.offscreen -or !$cross.enabled -or !$cross.focusable -or
                $cross.width -lt 18*$Scale/96 -or $cross.height -lt 18*$Scale/96 -or
                ($cross.y + $cross.height/2) -ge $check.y -or $cross.x -le $check.x){
                throw 'mode close is not an accessible title-row button'
            }
            Assert-ModeCloseInk $image $cross $Scale
            Invoke-Control $preview 'capture-offer-silent'
            [Threading.Thread]::Sleep(110)
            if (!(Read-Controls $preview)['capture-offer-silent'].selected){throw 'mode checkbox did not change'}
            Invoke-Control $preview 'capture-offer-close'
        }
        else {Send-Key $preview 27}
        [Threading.Thread]::Sleep(270)
        if((Wait-Window $saveTitle) -ne $preview){throw 'mode close replaced preview'}
        $tree=Wait-Controls $preview @('picture-save-submit')
        if($tree.ContainsKey('capture-offer-keep') -or (Get-FileHash -LiteralPath $prefs).Hash -ne $before){throw 'mode dismissal changed settings'}
        Send-Key $preview 27
        Wait-Window $saveTitle -Closed
        Wait-RegionClosed $pair
    }
    if($Scale -eq 120) {
        $script:stage="$Scale-mode-preview-choice"
        $pair=Open-Screen $Scale
        Invoke-Control $pair.main 'capture-freehand'
        [Threading.Thread]::Sleep(130)
        Trace-Box $pair.main 240 236 290 205
        [void](Get-SelectionExtent $pair.main)
        Send-Key $pair.main 83 17
        $preview=Wait-Window $saveTitle
        [void](Wait-Controls $preview @('capture-offer-keep','capture-offer-reset'))
        [Threading.Thread]::Sleep(210)
        Save-Client $preview "$stage-before"|Out-Null
        Invoke-Control $preview 'capture-offer-keep'
        [Threading.Thread]::Sleep(280)
        $tree=Wait-Controls $preview @('picture-save-submit')
        Save-Client $preview "$stage-after"|Out-Null
        if($tree.ContainsKey('capture-offer-keep')){throw 'dialog did not close'}
        $poll=[Diagnostics.Stopwatch]::StartNew()
        while([IO.File]::ReadAllText($prefs) -notmatch 'mode\s*=\s*"freehand"'){
            if($poll.ElapsedMilliseconds -gt 2300){throw 'preview choice missing'}
            [Threading.Thread]::Sleep(30)
        }
        Send-Key $preview 27
        Wait-Window $saveTitle -Closed
        Wait-RegionClosed $pair
    }
    $script:stage="$Scale-mode-after-copy"
    $pair=Select-TestPolygon $Scale
    $size=(Read-Controls $pair.main)['capture-size'].name
    if ($size -notmatch '^(\d+) × (\d+)$'){throw 'shape missing'}
    $width,$height=[int]$Matches[1],[int]$Matches[2]
    Send-Key $pair.main 13
    $dialog=Wait-Window $modeTitle
    [void](Wait-Controls $dialog @('capture-offer-keep','capture-offer-reset'))
    Save-Client $dialog "$stage-choice"|Out-Null
    $bitmap=Read-Frame 'capture-copy.png' $width $height
    try {Assert-Frame $bitmap $desktopSource.Current.Color -Triangle}finally{$bitmap.Dispose()}
    if($Scale -eq 120){
        Invoke-Control $dialog 'capture-offer-reset'
        $wanted='rectangle'
    }else{
        Invoke-Control $dialog 'capture-offer-silent'
        Invoke-Control $dialog 'capture-offer-keep'
        $wanted='polygon'
    }
    Wait-Window $modeTitle -Closed
    Wait-RegionClosed $pair
    $script:stage="$Scale-mode-reopen"
    $pair=Open-Screen $Scale
    $config=[IO.File]::ReadAllText($prefs)
    if ($config -notmatch ('mode\s*=\s*"' + $wanted + '"')){throw 'incorrect mode'}
    if ($Scale -eq 96 -and $config -notmatch 'ask_mode\s*=\s*false'){throw 'mode prompt not suppressed'}
    Save-Client $pair.main $stage|Out-Null
    Send-Key $pair.main 87 17
    Wait-RegionClosed $pair
}

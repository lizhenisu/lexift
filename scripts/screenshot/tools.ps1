using namespace Lexift.Appearance
using namespace System.Drawing
function Test-InkBindings([int]$Scale) {
    $script:stage="$Scale-key-tools"
    $pair=Open-Screen $Scale
    $win=$pair.main
    # The OCR fixture centers a white label on each display. Keep all 758 x 374
    # pixels in the solid field, including on the narrower secondary monitor.
    $card=$desktopSource.Current
    $label=$card.TextRect
    $top=235
    if ($label.X -lt $card.X+83+758 -and $label.Y -lt $card.Y+$top+374) {
        $top=[Math]::Max($top, [int]($label.Y-$card.Y+$label.Height+12))
    }
    if ($top+374 -gt $card.Height -or $card.Width -lt 841){throw 'no solid field for tool bindings'}
    Select-Block $pair 83 $top 758 374
    $targets=[ordered]@{
        'rectangle'=49; 'polyline'=50; 'arrow'=51; 'number'=52;
        'pencil'=53; 'highlight-line'=54; 'mosaic-area'=55; 'text'=56;
        'eraser'=57; 'spot-ellipse'=48; 'lens'=187; 'watermark'=189
    }
    foreach ($t in $targets.Keys) {
        $script:stage="$Scale-key-$t"
        $id="anno-$t"
        Send-Key $win $targets[$t] 16
        $tree=Wait-Controls $win @($id,'anno-copy') @($id)
        if([string]::IsNullOrWhiteSpace($tree[$id].name) -or !$tree[$id].enabled){throw 'no accessible selected tool'}
        if($t -in 'number','polyline','highlight-line','spot-ellipse','lens','watermark'){
            if($t -eq 'watermark'){[void](Wait-Controls $win @('anno-value'))}
            Save-Client $win $stage|Out-Null
        }
        if($t -eq 'watermark'){
            Send-Key $win 27
            Wait-Absent $win @('anno-value')
        }else{
            Send-Key $win $targets[$t] 16
            [void](Wait-Controls $win @($id) @($id))
        }
        Write-Record 'bindings.jsonl' @{key=$targets[$t];stage=$stage;active=$true}
    }
    $script:stage="$Scale-key-toggle"
    Invoke-Control $win 'anno-rectangle'
    [void](Wait-Controls $win @('anno-rectangle') @('anno-rectangle'))
    Invoke-Control $win 'anno-rectangle'
    $script:stage="$Scale-key-complete"
    $tree=Wait-Controls $win @('anno-pointer') @('anno-pointer')
    Write-Record 'tool-focus.jsonl' @{stage=$stage;phase='before';focus=@($tree.Keys|Where-Object {$tree[$_].focused})}
    Send-Key $win 13
    [Threading.Thread]::Sleep(360)
    if([Desktop]::Owned($app.Id,$win)){
        $tree=Read-Controls $win
        Write-Record 'tool-focus.jsonl' @{stage=$stage;phase='after';focus=@($tree.Keys|Where-Object {$tree[$_].focused});active=@($tree.Keys|Where-Object {$tree[$_].selected})}
        Save-Client $win "$stage-return"|Out-Null
    }
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 758 374
    try {Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
}

function Test-InkFocus([int]$Scale){
    foreach($case in 'buttons','mark','numeric','picker','mark-buttons'){
        $script:stage="$Scale-focus-$case"
        $pair=Open-Screen $Scale
        $win=$pair.main
        Select-Block $pair 80 240 605 335
        if($case -like 'mark*'){
            Send-Key $win 189 16
            [void](Wait-Controls $win @('anno-value') @('anno-watermark'))
            Send-Key $win 27
            Wait-Absent $win @('anno-value')
        }
        if($case -like '*buttons'){
            Invoke-Control $win 'anno-rectangle'
            [void](Wait-Controls $win @('anno-rectangle') @('anno-rectangle'))
            Invoke-Control $win 'anno-rectangle'
            [void](Wait-Controls $win @('anno-pointer') @('anno-pointer'))
        }
        if($case -in 'numeric','picker'){
            Invoke-Control $win 'anno-rectangle'
            Invoke-Control $win 'anno-prop-width'
            [void](Wait-Controls $win @('anno-value'))
            if($case -eq 'numeric'){Send-Key $win 27}
            else{Invoke-Control $win 'anno-cancel'}
            Wait-Absent $win @('anno-value')
        }
        Send-Key $win 13
        [Threading.Thread]::Sleep(320)
        $stuck=[Desktop]::Owned($app.Id,$win)
        if($stuck){
            $tree=Read-Controls $win
            Write-Record 'tool-focus.jsonl' @{stage=$stage;phase='after';focus=@($tree.Keys|Where-Object {$tree[$_].focused});active=@($tree.Keys|Where-Object {$tree[$_].selected})}
        }
        Wait-RegionClosed $pair
        $image=Read-Frame 'capture-copy.png' 605 335
        try{Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
    }
}

function Set-InkField([IntPtr]$Window, [string]$Value){
    Invoke-Control $Window 'anno-value'
    Send-Key $Window 65 17
    if(!(Wait-Controls $Window @('anno-value'))['anno-value'].focused){throw 'input focus not retained'}
    [Desktop]::Unicode($app.Id,$Window,$Value)
    [Threading.Thread]::Sleep(100)
    Send-Key $Window 13
}
function Test-InkFields([int]$Scale) {
    $script:stage="$Scale-field-rectangle"
    $pair=Open-Screen $Scale
    $win=$pair.main
    $c=$desktopSource.Current
    Select-Block $pair 80 240 605 335
    Invoke-Control $win 'anno-rectangle'
    [void](Wait-Controls $win @('anno-prop-color','anno-prop-width','anno-prop-fill','anno-variant-ellipse') @('anno-rectangle'))
    [Desktop]::Drag($app.Id,$win,($c.X+160),($c.Y+315),245,126)
    $tree=Wait-Controls $win @('anno-undo','anno-clear')
    if(!$tree['anno-undo'].enabled){throw 'missing annotation'}
    $script:stage="$Scale-field-width"
    Invoke-Control $win 'anno-prop-width'
    [void](Wait-Controls $win @('anno-apply','anno-cancel','anno-value','anno-plus','anno-minus'))
    Save-Client $win $stage|Out-Null
    Set-InkField $win '101'
    [void](Wait-Controls $win @('anno-value','anno-apply','anno-input-error'))
    Set-InkField $win '14'
    Wait-Absent $win @('anno-value')
    $script:stage="$Scale-field-swatch"
    Invoke-Control $win 'anno-prop-color'
    [void](Wait-Controls $win @('anno-value','anno-channel-0','anno-channel-1','anno-channel-2'))
    foreach($channel in 2,1,0){
        $id="anno-channel-$channel"
        Invoke-Control $win $id
        [void](Wait-Controls $win @($id,'anno-value') @($id))
    }
    Set-InkField $win 'ZZ9876'
    [void](Wait-Controls $win @('anno-value','anno-apply','anno-input-error'))
    Save-Client $win "$stage-invalid"|Out-Null
    Set-InkField $win '#18B463'
    Wait-Absent $win @('anno-value')
    Invoke-Control $win 'anno-undo'
    [Threading.Thread]::Sleep(140)
    Invoke-Control $win 'anno-redo'
    [Threading.Thread]::Sleep(140)
    Save-Client $win "$stage-finished"|Out-Null
    Invoke-Control $win 'anno-copy'
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 605 335
    try{
        $color=[ColorTranslator]::FromHtml('#18B463').ToArgb()
        $src=[ColorTranslator]::FromHtml($c.Color).ToArgb()
        $counts=@()
        foreach ($y in 107,125,150) {
            $count=0
            for($x=53;$x -le 110;$x++){
                if($image.GetPixel($x,$y).ToArgb() -eq $color){$count++}
            }
            $counts+=$count
        }
        Write-Record 'outputs.jsonl' @{stage=$stage;solidWidths=$counts}
        foreach($count in $counts){
            if($count -lt [Math]::Floor(14*$Scale/96)-2 -or $count -gt [Math]::Ceiling(14*$Scale/96)+1){throw 'wrong color or physical stroke width'}
        }
        if($image.GetPixel(209,137).ToArgb() -ne $src -or $image.GetPixel(449,152).ToArgb() -ne $src){throw 'incorrect fill or outside'}
    }finally{$image.Dispose()}
}

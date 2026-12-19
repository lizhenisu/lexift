using namespace Lexift.Appearance
using namespace System.Drawing

# Work in physical pixels on New-InkSheet's uniform 605 x 335 region. Check
# only our decoded export and the isolated host's owned automation controls.
function Find-InkProperty([IntPtr]$Window,[string]$Name) {
    $id="anno-prop-$Name"
    $back=$true
    for($page=0;$page -lt 24;$page++) {
        $tree=Wait-Controls $Window @('anno-copy')
        if($tree.ContainsKey($id) -and $tree[$id].enabled){return}
        if($back -and $tree.ContainsKey('anno-prop-previous') -and $tree['anno-prop-previous'].enabled){
            Invoke-Control $Window 'anno-prop-previous'
        }elseif($tree.ContainsKey('anno-prop-next') -and $tree['anno-prop-next'].enabled){
            $back=$false
            Invoke-Control $Window 'anno-prop-next'
        }elseif($page -gt 3){break}
        [Threading.Thread]::Sleep(120)
    }
    throw 'property unavailable on all pages'
}

function Invoke-InkHistoryStep([IntPtr]$Window,[string]$Direction) {
    $opposite=if($Direction -eq 'undo'){'redo'}else{'undo'}
    $button="anno-$Direction"
    $other="anno-$opposite"
    $tree=Wait-Controls $Window @($button,$other)
    if(!$tree[$button].enabled){throw 'history step unavailable'}
    Invoke-Control $Window $button
    [Threading.Thread]::Sleep(145)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $Window @($button,$other)
        if ($tree[$other].enabled){
            Write-Record 'undo.jsonl' @{stage=$stage;action=$Direction;undo=$tree['anno-undo'].enabled;redo=$tree['anno-redo'].enabled}
            return
        }
        [Threading.Thread]::Sleep(32)
    } while($timer.ElapsedMilliseconds -le 950)
    Write-Record 'undo.jsonl' @{stage=$stage;action=$Direction;undo=$tree['anno-undo'].enabled;redo=$tree['anno-redo'].enabled;timeout=$true}
    throw 'expected opposite history action after the click'
}

function Set-InkSwatch([IntPtr]$Window,[string]$Color) {
    Find-InkProperty $Window 'color'
    Invoke-Control $Window 'anno-prop-color'
    Invoke-Control $Window "anno-color-$Color"
    Invoke-Control $Window 'anno-apply'
    Wait-Absent $Window @('anno-value')
}

function Click-InkPoint([IntPtr]$Window,[int]$X,[int]$Y) {
    $card=$desktopSource.Current
    [Desktop]::Click($app.Id,$Window,($card.X+80+$X),($card.Y+240+$Y))
    [Threading.Thread]::Sleep(115)
}

function Move-InkPoint([IntPtr]$Window,[int]$X,[int]$Y) {
    $card=$desktopSource.Current
    if (![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window){throw 'lost fixture before motion'}
    [Desktop]::Move(($card.X+80+$X),($card.Y+240+$Y))
    [Threading.Thread]::Sleep(130)
}

function Measure-InkTip([Bitmap]$Image,[int]$X,[int]$Y,[int]$Direction,[int]$Background) {
    $points=[Collections.Generic.List[byte]]::new()
    $area=$height=$reach=0
    for($dy=-16;$dy -le 16;$dy++){
        for($dx=-16;$dx -le 26;$dx++){
            $p=$Image.GetPixel(($X+$dx*$Direction),($Y+$dy))
            if ($p.A -ne 255){throw 'unexpected transparency at a tip'}
            $diff=$p.ToArgb() -ne $Background
            $points.Add([byte]$diff)
            if ($diff){
                $area++
                $height=[Math]::Max($height,[Math]::Abs($dy))
                $reach=[Math]::Max($reach,(-$dx))
            }
        }
    }
    $digest=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($points.ToArray()))
    return @{area=$area; height=$height; reach=$reach; signature=$digest}
}

function Test-InkTips([int]$Scale) {
    $script:stage="$Scale-arrow-tips"
    $p=New-InkSheet $Scale
    $w=$p.main
    Invoke-Control $w 'anno-arrow'
    [void](Wait-Controls $w @('anno-arrow','anno-prop-width') @('anno-arrow'))
    Set-InkSwatch $w '256FE3'
    Set-InkNumber $w 'width' 4
    for($i=0;$i -lt 9;$i++){
        $script:stage="$Scale-tip-$i"
        Draw-Ink $p 85 (25+35*$i) 425 0
        Find-InkProperty $w 'head'
        [void](Wait-Controls $w @('anno-prop-head') @('anno-prop-head'))
        Find-InkProperty $w 'start'
        Set-InkChoice $w 'start' $i
        Find-InkProperty $w 'end'
        Set-InkChoice $w 'end' $i
    }
    $script:stage="$Scale-arrow-tips"
    Save-Client $w "$stage-surface"|Out-Null
    $image=Complete-Ink $p
    try {
        $base=[ColorTranslator]::FromHtml($desktopSource.Current.Color).ToArgb()
        $blue=[ColorTranslator]::FromHtml('#256FE3').ToArgb()
        $starts=[Collections.Generic.HashSet[string]]::new()
        $ends=[Collections.Generic.HashSet[string]]::new()
        $failures=@()
        for($i=0;$i -lt 9;$i++){
            $y=25+35*$i
            $first=Measure-InkTip $image 85 $y 1 $base
            $last=Measure-InkTip $image 510 $y -1 $base
            $continuity=0
            for($x=140;$x -lt 450;$x++){if($image.GetPixel($x,$y).ToArgb() -eq $blue){$continuity++}}
            Write-Record 'endpoints.jsonl' @{stage=$stage;index=$i;start=$first;end=$last;solid=$continuity}
            if(!$starts.Add($first.signature) -or !$ends.Add($last.signature)){$failures+="duplicate-$i"}
            if($continuity -ne 310){$failures+="stroke-$i"}
            if($i -in 2,5,7) {
                $offset=if($i -eq 2){[int][Math]::Round(8*$Scale/96)}else{0}
                foreach($x in (85+$offset),(509-$offset)){
                    if($image.GetPixel($x,$y).ToArgb() -ne $base){$failures+="filled-hole-$i"}
                }
            }elseif($i -eq 3){
                foreach($x in 83,511){
                    if($image.GetPixel($x,$y).ToArgb() -ne $base){$failures+='tip-overhang'}
                }
            }elseif($i -in 4,6){
                foreach($x in 85,509){
                    if($image.GetPixel($x,$y).ToArgb() -ne $blue){$failures+="missing-fill-$i"}
                }
            }
            if($i -eq 0){
                $plainStart=$first.area
                $plainEnd=$last.area
                if($first.height -gt 4 -or $last.height -gt 4){$failures+='plain'}
            } elseif ($first.area -le $plainStart -or $last.area -le $plainEnd){
                $failures+="empty-$i"
            }
        }
        if ($failures.Count){
            Write-Record 'effects.jsonl' @{stage=$stage;failed=$failures}
            throw 'endpoint signatures or stroke continuity'
        }
    } finally { $image.Dispose() }
}

function Test-InkArrow([int]$Scale) {
    $script:stage="$Scale-arrow-preview"
    $pair=New-InkSheet $Scale
    $card=$desktopSource.Current
    $w=$pair.main
    Invoke-Control $w 'anno-arrow'
    [void](Wait-Controls $w @('anno-arrow','anno-prop-width') @('anno-arrow'))
    Set-InkNumber $w width 6
    Set-InkSwatch $w '256FE3'
    # A sub-threshold release only starts a preview. Moving right after
    # that release must not introduce an extra object or an undo record.
    [Desktop]::Drag($app.Id,$w,($card.X+80+85),($card.Y+240+55),1,1)
    Move-InkPoint $w 300 145
    Save-Client $w "$stage-ghost"|Out-Null
    Click-InkPoint $w 505 55
    $tree=Wait-Controls $w @('anno-undo')
    if(!$tree['anno-undo'].enabled){throw 'two-click arrow did not finish'}
    $script:stage="$Scale-arrow-wheel"
    # Let the initial creation checkpoint expire, then send three real detents.
    [Threading.Thread]::Sleep(1140)
    foreach($tick in 1..3){
        [Desktop]::Wheel($app.Id,$w,($card.X+80+210),($card.Y+240+55),1)
        [Threading.Thread]::Sleep(86)
    }
    Invoke-InkHistoryStep $w 'undo'
    $tree=Wait-Controls $w @('anno-undo','anno-redo')
    if(!$tree['anno-undo'].enabled -or !$tree['anno-redo'].enabled){throw 'width undo also removed the arrow'}
    Invoke-InkHistoryStep $w 'undo'
    if ((Wait-Controls $w @('anno-undo'))['anno-undo'].enabled){throw 'width ticks became multiple changes'}
    Invoke-InkHistoryStep $w 'redo'
    Invoke-InkHistoryStep $w 'redo'
    # Drag a second arrow, then move its start, end and visible midpoint.
    $script:stage="$Scale-arrow-curve"
    Draw-Ink $pair 95 260 390 0
    Draw-Ink $pair 95 260 -20 -20
    Draw-Ink $pair 485 260 30 -20
    Draw-Ink $pair 295 240 0 -100
    Find-InkProperty $w 'curve'
    [void](Wait-Controls $w @('anno-prop-curve') @('anno-prop-curve'))
    Invoke-InkHistoryStep $w 'undo'
    Invoke-InkHistoryStep $w 'redo'
    Save-Client $w "$stage-preview"|Out-Null
    $image=Complete-Ink $pair
    try {
        $blue=[ColorTranslator]::FromHtml('#256FE3').ToArgb()
        $base=[ColorTranslator]::FromHtml($card.Color).ToArgb()
        $probes=@()
        foreach($xy in @(@(116,55),@(295,55),@(295,140),@(185,165),@(405,165),@(75,240),@(513,239))){
            $hits=0
            for($y=$xy[1]-2;$y -le $xy[1]+2;$y++){
                for($x=$xy[0]-2;$x -le $xy[0]+2;$x++){
                    if($image.GetPixel($x,$y).ToArgb() -eq $blue){$hits++}
                }
            }
            $probes+=$hits
        }
        $thick=$normal=0
        for($i=-14;$i -le 14;$i++){
            if($image.GetPixel(220,(55+$i)).ToArgb() -ne $base){$thick++}
            if($image.GetPixel(295,(140+$i)).ToArgb() -ne $base){$normal++}
        }
        Write-Record 'curves.jsonl' @{stage=$stage;blue=$probes;adjusted=$thick;normal=$normal}
        if($probes -contains 0 -or $thick -le $normal -or $normal -lt 5){throw 'arrow shape or wheel adjustment mismatch'}
        foreach($xy in @(@(295,240),@(95,260),@(485,260),@(220,115),@(54,81))){
            if($image.GetPixel($xy[0],$xy[1]).ToArgb() -ne $base){throw 'preview or original handle position leaked'}
        }
    } finally { $image.Dispose() }
}

function Test-InkPolyline([int]$Scale) {
    foreach($kind in 'escape','edit','enter','preview'){
        $script:stage="$Scale-poly-$kind"
        $p=New-InkSheet $Scale
        $w=$p.main
        Invoke-Control $w 'anno-polyline'
        [void](Wait-Controls $w @('anno-prop-width','anno-prop-head') @('anno-polyline'))
        Set-InkSwatch $w '256FE3'
        Set-InkNumber $w width 6
        Click-InkPoint $w 65 70
        Move-InkPoint $w 310 82
        Send-Key $w 27
        $tree=Wait-Controls $w @('anno-undo','anno-copy')
        if($tree['anno-undo'].enabled){throw 'unconfirmed polyline added to history'}
        Click-InkPoint $w 75 60
        Click-InkPoint $w 515 260
        Click-InkPoint $w 300 48
        Send-Key $w 8
        Click-InkPoint $w 515 60
        Click-InkPoint $w 75 260
        Move-InkPoint $w 295 285
        Save-Client $w "$stage-preview"|Out-Null
        if($kind -in 'preview','enter'){
            # The tentative segment follows the pointer but must be absent
            # from the decoded output, even without explicit confirmation.
            if($kind -eq 'enter'){Send-Key $w 13}else{Send-Key $w 67 17}
            Wait-RegionClosed $p
            $image=Read-Frame 'capture-copy.png' 605 335
        }else{
            Send-Key $w 27
            $tree=Wait-Controls $w @('anno-copy','anno-undo')
            if(!$tree['anno-undo'].enabled){throw 'polyline was not committed'}
            Invoke-InkHistoryStep $w 'undo'
            $tree=Wait-Controls $w @('anno-undo','anno-redo')
            if($tree['anno-undo'].enabled -or !$tree['anno-redo'].enabled){throw 'polyline split across checkpoints'}
            Invoke-InkHistoryStep $w 'redo'
            if($kind -eq 'edit'){
                Draw-Ink $p 515 60 -95 0
                Find-InkProperty $w 'curve'
                Invoke-Control $w 'anno-prop-curve'
                [void](Wait-Controls $w @('anno-prop-curve') @('anno-prop-curve'))
                Invoke-Control $w 'anno-prop-head'
                Find-InkProperty $w 'start'
                Set-InkChoice $w 'start' 5
                Find-InkProperty $w 'end'
                Set-InkChoice $w 'end' 8
                Save-Client $w "$stage-edit"|Out-Null
            }
            $image=Complete-Ink $p
        }
        try{
            $base=[ColorTranslator]::FromHtml($desktopSource.Current.Color).ToArgb()
            $blue=[ColorTranslator]::FromHtml('#256FE3').ToArgb()
            $edited=$kind -eq 'edit'
            $node=if($edited){420}else{515}
            $probes=@()
            foreach($xy in @(@(75,60),@(515,260),@($node,60),@(75,260),@(295,160),@(515,162),@(515,60),@(250,280),@(300,48))){
                $hits=0
                for($x=$xy[0]-3;$x -le $xy[0]+3;$x++){
                    for($y=$xy[1]-3;$y -le $xy[1]+3;$y++){
                        if($image.GetPixel($x,$y).ToArgb() -eq $blue){$hits++}
                    }
                }
                $probes+=$hits
            }
            Write-Record 'paths.jsonl' @{stage=$stage;vertices=$probes;edited=$edited}
            if($edited){
                # The first node now has a hollow circle. Its center must be
                # the original pixel and its upper outline must be present.
                $radius=[int][Math]::Round(6*($Scale/96)*3*0.42)
                if($image.GetPixel(75,60).ToArgb() -ne $base -or $image.GetPixel(75,(60-$radius)).ToArgb() -ne $blue){
                    throw 'expected a hollow first node with a blue ring'
                }
            }elseif(!$probes[0]){throw 'missing start vertex'}
            if($probes[1..3] -contains 0 -or $probes[7] -ne 0 -or $probes[8] -ne 0){
                throw 'invalid path vertices or leaked hover segment'
            }
            if($edited){
                if($probes[6] -ne 0){throw 'old node remains in edited curve'}
            }elseif($probes[4..6] -contains 0){throw 'crossing or vertical segment missing'}
            foreach($xy in @(@(62,16),@(44,308),@(375,302),@(535,31))){
                if($image.GetPixel($xy[0],$xy[1]).ToArgb() -ne $base){throw 'unrelated source pixel changed'}
            }
        }finally{$image.Dispose()}
    }
}

function Test-InkLens([int]$Scale){
    foreach($connector in 0,1,2,3){
        $script:stage="$Scale-lens-$connector"
        $pair=New-InkSheet $Scale
        $w=$pair.main
        Invoke-Control $w 'anno-rectangle'
        Invoke-Control $w 'anno-prop-fill'
        Set-InkSwatch $w '256FE3'
        Draw-Ink $pair 130 150 40 30
        Invoke-Control $w 'anno-lens'
        [void](Wait-Controls $w @('anno-lens','anno-prop-zoom') @('anno-lens'))
        Set-InkNumber $w zoom 200
        Set-InkNumber $w width 4
        Set-InkSwatch $w 'D9472B'
        Find-InkProperty $w connector
        Set-InkChoice $w connector $connector
        if($connector -in 1,3){
            Find-InkProperty $w lensshape
            Set-InkChoice $w lensshape 1
        }
        if($connector -eq 3){
            Find-InkProperty $w include
            Invoke-Control $w 'anno-prop-include'
            if((Wait-Controls $w @('anno-prop-include'))['anno-prop-include'].selected){throw 'lens include toggle remained active'}
        }
        if($connector -eq 2){
            foreach($prop in 'antialias','shadow'){
                Find-InkProperty $w $prop
                Invoke-Control $w "anno-prop-$prop"
            }
        }
        Draw-Ink $pair 100 130 100 70
        # This press is in the output but outside the source and all handles.
        Draw-Ink $pair 222 160 260 0
        Find-InkProperty $w zoom
        # A reversible trip through the two limits must preserve the center.
        if($connector -eq 0){
            foreach($zoom in 100,800,201,200){Set-InkNumber $w zoom $zoom}
        }
        Invoke-InkHistoryStep $w 'undo'
        Invoke-InkHistoryStep $w 'redo'
        Save-Client $w "$stage-surface"|Out-Null
        $image=Complete-Ink $pair
        try{
            $base=[ColorTranslator]::FromHtml($desktopSource.Current.Color).ToArgb()
            $blue=[ColorTranslator]::FromHtml('#256FE3').ToArgb()
            $red=[ColorTranslator]::FromHtml('#D9472B').ToArgb()
            $source=$image.GetPixel(147,174).ToArgb()
            $center=$image.GetPixel(410,165).ToArgb()
            $middle=$image.GetPixel(250,165).ToArgb()
            $edge=$image.GetPixel(510,165).ToArgb()
            $dot=$image.GetPixel(150,169).ToArgb()
            $border=$image.GetPixel(100,165).ToArgb()
            $corner=$image.GetPixel(310,97).ToArgb()
            $blueSpan=0
            for($x=340;$x -le 480;$x++){
                if($image.GetPixel($x,165).ToArgb() -eq $blue){$blueSpan++}
            }
            Write-Record 'lens.jsonl' @{stage=$stage;source=$source;center=$center;connector=$middle;output=$edge;dot=$dot;source_border=$border;corner=$corner;ink_width=$blueSpan}
            if($source -ne $blue -or $edge -ne $red){throw 'source moved or output was not centered'}
            if($connector -eq 3){
                if($middle -ne $base -or $center -ne $base -or $blueSpan -ne 0){throw 'lens revealed excluded ink or connector'}
            }elseif($center -ne $blue -or $middle -ne $red -or $blueSpan -notin (76..82)){
                throw 'lens sampling or connector mismatch'
            }
            if(($connector -eq 1) -ne ($dot -eq $red)){throw 'lens dot mismatch'}
            if(($connector -eq 2) -ne ($border -eq $red)){throw 'lens source frame mismatch'}
            if(($connector -in 0,2) -ne ($corner -eq $red)){throw 'lens contour shape mismatch'}
        }finally{$image.Dispose()}
    }
}

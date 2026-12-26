using namespace Lexift.Appearance
using namespace System.Drawing

# All coordinates below are local to an independently decoded, flat-color ROI.
function New-InkSheet([int]$Scale) {
    $p=Open-Screen $Scale
    Select-Block $p 80 240 605 335
    return $p
}

function Draw-Ink($Pair,[int]$X,[int]$Y,[int]$Dx,[int]$Dy) {
    $card=$desktopSource.Current
    [Desktop]::Drag($app.Id,$Pair.main,($card.X+80+$X),($card.Y+240+$Y),$Dx,$Dy)
    [Threading.Thread]::Sleep(145)
    if(!(Wait-Controls $Pair.main @('anno-undo'))['anno-undo'].enabled){throw 'missing ink after drawing'}
}

function Set-InkNumber([IntPtr]$Window,[string]$Property,[int]$Number) {
    Invoke-Control $Window "anno-prop-$Property"
    [void](Wait-Controls $Window @('anno-apply','anno-value'))
    Set-InkField $Window ([string]$Number)
    Wait-Absent $Window @('anno-value')
}

function Set-InkChoice([IntPtr]$Window,[string]$Property,[int]$Index) {
    Invoke-Control $Window "anno-prop-$Property"
    $choice="anno-option-$Index"
    for($i=0;$i -lt 16;$i++){
        $tree=Wait-Controls $Window @('anno-field-next')
        if ($tree.ContainsKey($choice)){break}
        if (!$tree['anno-field-next'].enabled){throw 'property choice not present'}
        Invoke-Control $Window 'anno-field-next'
        [Threading.Thread]::Sleep(120)
    }
    Invoke-Control $Window $choice
    Wait-Absent $Window @($choice)
}

function Complete-Ink($Pair,[switch]$Original) {
    if ($Original) {
        Assert-OcrProfile
        Assert-ExternalBindings $bindings
        $path=Join-Path $directory 'capture-copy.png'
        $before=[Lexift.Installation.Native]::Inspect($path,$false)
        if ($stage -cnotmatch '^(96|120)-(caption-move|typed-dismiss|cursor-output|cadence-output|ime-output|unicode-output|repair-output|direct-output)$') {
            throw 'unexpected drawing export'
        }
    }
    Invoke-Control $Pair.main 'anno-copy'
    Wait-RegionClosed $Pair
    if ($Original) {
        Assert-OcrProfile
        Assert-OcrPath $evidence (Join-Path $root 'target/m10/screen') -Directory
        $key=[Lexift.Installation.Native]::Inspect($path,$false)
        if (!$key -or $key -ceq $before -or [IO.FileInfo]::new($path).Length -gt 2MB) {throw 'old drawing export'}
        $digest=[Lexift.Installation.Native]::Hash($path)
        $copy=Join-Path $evidence "$stage-raw.png"
        [IO.File]::Copy($path,$copy,$false)
        if ([Lexift.Installation.Native]::Hash($copy) -cne $digest -or
            [Lexift.Installation.Native]::Inspect($path,$false) -cne $key) {throw 'drawing changed'}
        Write-Record 'ink-images.jsonl' @{stage=$stage;sha=$digest;fresh=$true}
    }
    return Read-Frame 'capture-copy.png' 605 335
}

function Test-InkSpot([int]$Scale) {
    foreach($alpha in 100,0,54) {
        $script:stage="$Scale-spot-$alpha"
        $p=New-InkSheet $Scale
        $w=$p.main
        Invoke-Control $w 'anno-spot-ellipse'
        Invoke-Control $w 'anno-variant-spot-rect'
        Draw-Ink $p 64 70 238 180
        [void](Wait-Controls $w @('anno-prop-border','anno-prop-radius','anno-prop-width') @('anno-prop-border'))
        Set-InkNumber $w radius 43
        Set-InkNumber $w strength $alpha
        Invoke-Control $w 'anno-prop-border'
        Wait-Absent $w @('anno-prop-color','anno-prop-width')
        Invoke-Control $w 'anno-undo'
        [void](Wait-Controls $w @('anno-prop-width') @('anno-prop-border'))
        Invoke-Control $w 'anno-redo'
        Wait-Absent $w @('anno-prop-width')
        Invoke-Control $w 'anno-variant-spot-ellipse'
        Draw-Ink $p 508 252 -252 -178
        [void](Wait-Controls $w @('anno-prop-width') @('anno-prop-border'))
        if($alpha -ne 54){
            Invoke-Control $w 'anno-prop-border'
            Wait-Absent $w @('anno-prop-width')
        }else{
            Set-InkNumber $w width 8
            Invoke-Control $w 'anno-prop-color'
            Invoke-Control $w 'anno-color-256FE3'
            Invoke-Control $w 'anno-apply'
            Wait-Absent $w @('anno-value')
        }
        Save-Client $w "$stage-surface"|Out-Null
        $image=Complete-Ink $p
        try {
            $base=[ColorTranslator]::FromHtml($desktopSource.Current.Color)
            $outside=$image.GetPixel(21,32)
            $offset=$image.GetPixel(67,73)
            $overlap=$image.GetPixel(276,162)
            $rectangle=$image.GetPixel(180,158)
            $oval=$image.GetPixel(380,160)
            $edge=$image.GetPixel(508,163)
            $blue=[ColorTranslator]::FromHtml('#256FE3')
            Write-Record 'effects.jsonl' @{stage=$stage;outside=$outside.ToArgb();rounding=$offset.ToArgb();overlap=$overlap.ToArgb();border=$edge.ToArgb()}
            if($alpha -eq 0){ Assert-Frame $image $desktopSource.Current.Color }
            foreach($channel in 'R','G','B'){
                $expected=$base.$channel*(100-$alpha)/100
                if([Math]::Abs($outside.$channel-$expected) -gt 1.5){throw 'incorrect shade outside holes'}
            }
            if($outside.A -ne 255 -or $offset.ToArgb() -ne $outside.ToArgb()){throw 'rectangle radius or shade mismatch'}
            foreach($pixel in $rectangle,$oval,$overlap){
                if ($pixel.ToArgb() -ne $base.ToArgb()){throw 'hole tint or overlapping spotlights'}
            }
            if($alpha -eq 54 -and $edge.ToArgb() -ne $blue.ToArgb()){throw 'missing custom edge'}
            if($alpha -eq 100 -and $image.GetPixel(64,156).ToArgb() -ne $base.ToArgb()){throw 'unexpected border'}
        } finally {$image.Dispose()}
    }
}

function Test-InkPaint([int]$Scale) {
    $script:stage="$Scale-highlight"
    $pair=New-InkSheet $Scale
    $win=$pair.main
    Invoke-Control $win 'anno-highlight-line'
    Draw-Ink $pair 60 96 420 0
    Invoke-Control $win 'anno-variant-highlight-box'
    Draw-Ink $pair 210 56 185 142
    Save-Client $win "$stage-view"|Out-Null
    $image=Complete-Ink $pair
    try {
        $base=[ColorTranslator]::FromHtml($desktopSource.Current.Color)
        $mark=[Color]::FromArgb(255,221,39)
        $line=$image.GetPixel(126,96)
        $area=$image.GetPixel(270,147)
        $cross=$image.GetPixel(285,96)
        Write-Record 'effects.jsonl' @{stage=$stage;line=$line.ToArgb();region=$area.ToArgb();overlap=$cross.ToArgb()}
        foreach($k in 'R','G','B'){
            $once=($base.$k*178+$mark.$k*77)/255
            $twice=($once*178+$mark.$k*77)/255
            if([Math]::Abs($line.$k-$once) -gt 1.5 -or [Math]::Abs($area.$k-$once) -gt 1.5 -or
                [Math]::Abs($cross.$k-$twice) -gt 2.0){throw 'highlight coverage does not match 77/255 per object'}
        }
        for($x=68;$x -le 470;$x++){
            $sample=$image.GetPixel($x,96)
            if($sample.A -ne 255 -or $sample.ToArgb() -eq $base.ToArgb()){throw 'gap in marker stroke'}
        }
        if($image.GetPixel(86,123).ToArgb() -ne $base.ToArgb()){throw 'stroke outside intended area'}
    } finally {$image.Dispose()}

    $script:stage="$Scale-pencil"
    $pair=New-InkSheet $Scale
    $win=$pair.main
    Invoke-Control $win 'anno-pencil'
    Set-InkNumber $win width 6
    foreach($i in 0..4) {
        Set-InkChoice $win dash $i
        Draw-Ink $pair 60 (52+$i*54) 486 0
    }
    # Later changes apply to the next stroke only.
    Invoke-Control $win 'anno-prop-color'
    Invoke-Control $win 'anno-color-256FE3'
    Invoke-Control $win 'anno-apply'
    Wait-Absent $win @('anno-value')
    Save-Client $win "$stage-view"|Out-Null
    $image=Complete-Ink $pair
    try{
        $runs=@()
        $signatures=[Collections.Generic.HashSet[string]]::new()
        foreach($i in 0..4){
            $count=0
            $bits=[Text.StringBuilder]::new()
            for($x=68;$x -lt 538;$x++){
                $pixel=$image.GetPixel($x,(52+$i*54))
                $painted=$pixel.R -gt 180 -and $pixel.B -lt 90
                if($painted){$count++}
                [void]$bits.Append([int]$painted)
            }
            $runs+=$count
            [void]$signatures.Add($bits.ToString())
        }
        Write-Record 'effects.jsonl' @{stage=$stage;unique=$signatures.Count;painted=$runs}
        if($runs[0] -ne 470 -or $signatures.Count -ne 5){throw 'stroke gap or duplicate line styles'}
        foreach($count in $runs[1..4]){if($count -lt 30 -or $count -gt 457){throw 'bad brush coverage'}}
    }finally{$image.Dispose()}
}

function Test-InkErase([int]$Scale) {
    $script:stage="$Scale-brush-cancel"
    $pair=New-InkSheet $Scale
    $w=$pair.main
    $card=$desktopSource.Current
    $base=[ColorTranslator]::FromHtml($card.Color).ToArgb()
    Invoke-Control $w 'anno-rectangle'
    Invoke-Control $w 'anno-prop-fill'
    Wait-Absent $w @('anno-prop-width','anno-prop-dash')
    Draw-Ink $pair 54 58 478 212
    Invoke-Control $w 'anno-eraser'
    Set-InkNumber $w diameter 34
    [Desktop]::DragWithCheck($app.Id,$w,($card.X+239),($card.Y+348),0,98,{
        [Desktop]::AbortCapturedDrag($app.Id,$w)
        [Threading.Thread]::Sleep(120)
    })
    $script:stage="$Scale-brush-finish"
    Draw-Ink $pair 229 103 0 123
    Invoke-Control $w 'anno-variant-eraser-box'
    $script:stage="$Scale-eraser-box"
    Draw-Ink $pair 313 90 146 134
    Save-Client $w "$stage-edit"|Out-Null
    Draw-Ink $pair 380 143 36 13
    Invoke-Control $w 'anno-undo'
    [void](Wait-Controls $w @('anno-redo'))
    Invoke-Control $w 'anno-redo'
    [Threading.Thread]::Sleep(135)
    Invoke-Control $w 'anno-pencil'
    Invoke-Control $w 'anno-prop-color'
    Invoke-Control $w 'anno-color-256FE3'
    Invoke-Control $w 'anno-apply'
    Wait-Absent $w @('anno-value')
    Draw-Ink $pair 128 148 364 0
    Save-Client $w "$stage-fresh"|Out-Null
    $image=Complete-Ink $pair
    try {
        $red=[ColorTranslator]::FromHtml('#D9472B').ToArgb()
        $blue=[ColorTranslator]::FromHtml('#256FE3').ToArgb()
        $script:stage="$Scale-eraser-pixels"
        $expected=[ordered]@{cancel=@(159,130,$red);erased=@(229,120,$base);
            moved=@(325,118,$red);aperture=@(369,124,$base);far=@(480,203,$base);
            inner=@(220,148,$blue);line=@(395,148,$blue);outer=@(110,132,$red);margin=@(44,140,$base)}
        $wrong=@()
        foreach($key in $expected.Keys){
            $x,$y,$color=$expected[$key]
            if($image.GetPixel($x,$y).ToArgb() -ne $color){$wrong+=$key}
        }
        Write-Record 'effects.jsonl' @{stage=$stage;failed=$wrong}
        if($wrong.Count){throw 'cancel, erase, edit or new drawing order changed'}
    } finally {$image.Dispose()}
}

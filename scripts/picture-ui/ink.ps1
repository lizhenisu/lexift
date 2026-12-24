using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Test-RedSample($Pixel) {
    return $Pixel.A -gt 205 -and $Pixel.R -gt 184 -and $Pixel.G -lt 115 -and $Pixel.B -lt 110
}

function Assert-InkResult([string]$Base) {
    Confirm-PictureFixture
    $path=Join-Path $directory 'output.png'
    $plain=Join-Path $directory "$Base.png"
    foreach($file in $path,$plain){
        if(-not [Native]::Inspect($file,$false) -or [IO.FileInfo]::new($file).Length -gt 2000000){throw 'unexpected stroke evidence'}
    }
    $result=[Drawing.Bitmap]::new($path)
    try {
        $reference=[Drawing.Bitmap]::new($plain)
        try {
            foreach($sample in $result,$reference){
                if($sample.Width -ne $w -or $sample.Height -ne $h){throw 'wrong stroke output extent'}
            }
            $changed=0
            $red=0
            $thickness=@()
            $midX=[int]($w/2)
            $midY=[int]($h/2)-7
            for($x=0;$x -lt $w;++$x){
                $stroke=0
                for($y=0;$y -lt $h;++$y){
                    $pixel=$result.GetPixel($x,$y)
                    if($pixel.ToArgb() -eq $reference.GetPixel($x,$y).ToArgb()){continue}
                    ++$changed
                    if([Math]::Abs($x-$midX) -gt 80 -or [Math]::Abs($y-$midY) -gt 8){throw 'stroke outside drawn path'}
                    if(Test-RedSample $pixel){++$red;++$stroke}
                }
                if([Math]::Abs($x-$midX) -le 60){$thickness+=$stroke}
            }
            $sorted=@($thickness|Sort-Object)
            $median=$sorted[60]
            Write-Record 'checks.jsonl' @{test=$stage;verified_pixels=$w*$h;width=$w;height=$h;changed=$changed;red=$red;stroke_median=$median;stroke_min=$sorted[0];stroke_max=$sorted[-1]}
            # The 42 center columns are transparent before drawing. Integrate
            # alpha across the complete stroke, including antialiased edges.
            $wanted=if($suite -eq 'inkCustom'){9}else{12}
            $alpha=@(foreach($x in ($midX-21)..($midX+20)){
                $sum=0
                foreach($y in ($midY-12)..($midY+12)){
                    if($reference.GetPixel($x,$y).A){throw 'non-empty reference channel'}
                    $sum+=$result.GetPixel($x,$y).A
                }
                $sum/255.0
            })|Sort-Object
            Write-Record 'checks.jsonl' @{test=$stage;expected_width=$wanted;alpha_min=$alpha[0];alpha_max=$alpha[-1];columns=$alpha.Count}
            if ($alpha.Count -ne 42 -or $alpha[0] -lt $wanted-0.45 -or $alpha[-1] -gt $wanted+0.45){
                throw 'integrated width differs from preset'
            }
            if($suite -eq 'inkCustom'){
                if($median -lt 8 -or $median -gt 10 -or $red -lt 925 -or $sorted[0] -lt 7){throw 'custom width changed after resize'}
            }elseif($median -lt 10 -or $median -gt 13 -or $red -lt 1220 -or $sorted[0] -lt 8){throw 'stroke discontinuity'}
        }finally{$reference.Dispose()}
    }finally{$result.Dispose()}
}

function Assert-InkOnScreen([string]$Name,[switch]$Hidden) {
    Confirm-PictureFixture
    [void](Save-Client $pin "$tag-$Name")
    $read=[Drawing.Bitmap]::new((Join-Path $evidence "$tag-$Name.png"))
    try {
        $red=0
        foreach($dy in -12..0){
            foreach($dx in -60..60){
                if(Test-RedSample ($read.GetPixel([int]($w/2)+$dx,[int]($h/2)+$dy))){++$red}
            }
        }
        Write-Record 'checks.jsonl' @{test=$stage;capture=$Name;hidden=[bool]$Hidden;red=$red}
        if(($Hidden -and $red) -or (!$Hidden -and $red -lt 180)){throw 'screen stroke mismatch'}
    } finally {$read.Dispose()}
}

function Set-InkWidth([IntPtr]$Window, [int]$Width, [ValidateSet('anno-rectangle','anno-pencil')][string]$Tool='anno-rectangle') {
    # The pencil and rectangle both expose width but not at the same position.
    # Wait for the new tool's complete property strip before taking a hit point.
    $required=@($Tool,'anno-prop-width')
    if ($Tool -eq 'anno-rectangle'){$required+=@('anno-prop-fill','anno-variant-ellipse')}
    [void](Wait-Controls $Window $required @($Tool))
    Invoke-Control $Window 'anno-prop-width'
    [void](Wait-Controls $Window @('anno-value','anno-apply','anno-plus','anno-minus'))
    Invoke-Control $Window 'anno-value'
    Send-Key $Window 65 17
    [Desktop]::Unicode($app.Id,$Window,[string]$Width)
    [Threading.Thread]::Sleep(100)
    Send-Key $Window 13
    Wait-Absent $Window @('anno-value')
}

function Test-PinInk {
    $script:stage="$tag/edit"
    $pin=Wait-ImagePin 400 240
    Wait-TestFocus
    Open-PinEditor
    [void](Wait-PictureReady $pin '400 × 240 px')
    $w=400
    $h=240
    $baseline='fixture'
    if($suite -eq 'inkCustom'){
        $script:stage="$tag/width"
        Set-InkWidth $pin 9 'anno-pencil'
    }
    if($suite -in 'inkScale','inkCustom') {
        $script:stage="$tag/scale"
        $w=274
        $h=164
        Invoke-Control $pin 'picture-resize'
        [void](Wait-Controls $pin @('picture-width','picture-height','picture-size-apply'))
        Send-Key $pin 65 17
        [Desktop]::Unicode($app.Id,$pin,'274')
        [Threading.Thread]::Sleep(160)
        Invoke-Control $pin 'picture-size-apply'
        [void](Wait-PictureReady $pin "$w × $h px")
        Send-Key $pin 67 17
        $baseline='copied'
        Assert-FixturePixels 'copied' 'shrink'
        Wait-Window 'Lexift Next' -Closed
    }
    $script:stage="$tag/draw"
    $tree=Wait-Controls $pin @('anno-pencil','picture-stage')
    if($tree['anno-pencil'].selected -eq $false){Invoke-Control $pin 'anno-pencil'}
    $box=[Desktop]::Client($app.Id,$pin)
    $area=$tree['picture-stage']
    $x=[int]($box.Left+$area.x+$area.width/2)
    $y=[int]($box.Top+$area.y+$area.height/2)
    [Desktop]::Drag($app.Id,$pin,($x-72),($y-7),144,0)
    Save-PictureFrame $pin 'active'
    $script:stage="$tag/save"
    Send-Key $pin 83 17
    $dialog=Wait-Window $saveTitle
    [void](Wait-Controls $dialog @('picture-save-submit'))
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    [void](Wait-Window $pinTitle)
    [void](Wait-PictureReady $pin "$w × $h px")
    Assert-InkResult $baseline
    if([Pin]::Passive($app.Id,$pin)){throw 'save ended editing'}
    Invoke-Control $pin 'picture-done'
    if((Wait-ImagePin $w $h) -ne $pin){throw 'pin replaced during drawing'}
    $script:stage="$tag/hide"
    Assert-InkOnScreen 'visible'
    Invoke-PinChoice @('hide-marks')
    Assert-InkOnScreen 'hidden' -Hidden
    if($suite -eq 'inkPin'){
        Invoke-PinChoice @('copy')
        Assert-FixturePixels 'copied' 'source'
        Wait-Window 'Lexift Next' -Closed
    }
    Invoke-PinChoice @('show-marks')
    Assert-InkOnScreen 'shown'
    $script:stage="$tag/restore"
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    $old=$pin
    Invoke-PictureAction 'pin.restore' 'reopen pin'
    $pin=Wait-ImagePin $w $h
    if($old -eq $pin -or [Desktop]::Alive($app.Id,$old)){throw 'retained closed pin'}
    Wait-TestFocus
    [Threading.Thread]::Sleep(180)
    Assert-InkOnScreen 'restored'
    Open-PinEditor
    $state=Wait-PictureReady $pin "$w × $h px"
    if($state['picture-undo'].enabled -or $state['picture-redo'].enabled){throw 'reopened history not reset'}
    Invoke-Control $pin 'picture-done'
    [void](Wait-ImagePin $w $h)
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
}

function Test-RetainedInk {
    $script:stage="$tag/open"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    Invoke-Control $editor 'picture-annotate'
    $controls=Wait-Controls $editor @('picture-stage','anno-rectangle')
    if($controls['anno-rectangle'].selected -ne $true){Invoke-Control $editor 'anno-rectangle'}
    Set-InkWidth $editor 12
    $script:stage="$tag/rectangle"
    $box=[Desktop]::Client($app.Id,$editor)
    $canvas=(Wait-Controls $editor @('picture-stage'))['picture-stage']
    $x=[int]($box.Left+$canvas.x+$canvas.width/2)
    $y=[int]($box.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Drag($app.Id,$editor,($x-100),($y-65),200,130)
    Save-PictureFrame $editor 'source-rectangle'
    $script:stage="$tag/scale"
    Invoke-Control $editor 'picture-resize'
    [void](Wait-Controls $editor @('picture-size-apply','picture-width','picture-height'))
    Send-Key $editor 65 17
    [Desktop]::Unicode($app.Id,$editor,'274')
    [Threading.Thread]::Sleep(170)
    Invoke-Control $editor 'picture-size-apply'
    [void](Wait-PictureReady $editor '274 × 164 px')
    $script:stage="$tag/first"
    $image=Save-SyntheticOutput $editor 'ink'
    try {
        if($image.Width -ne 274 -or $image.Height -ne 164){throw 'retained image dimensions changed'}
        $lengths=@()
        foreach ($u in 107..167){
            $n=0
            foreach ($v in 21..54){if(Test-RedSample ($image.GetPixel($u,$v))){++$n}}
            $lengths+=$n
        }
        $sorted=@($lengths|Sort-Object)
        Write-Record 'checks.jsonl' @{test=$stage;stroke_min=$sorted[0];stroke_median=$sorted[30];stroke_max=$sorted[-1]}
        if($sorted[0] -lt 7 -or $sorted[-1] -gt 9){throw 'existing stroke did not scale with the picture'}
    } finally {$image.Dispose()}
    $script:stage="$tag/select"
    $controls=Wait-PictureReady $editor '274 × 164 px'
    if(!$controls.ContainsKey('anno-rectangle')){Invoke-Control $editor 'picture-annotate'}
    $controls=Wait-Controls $editor @('picture-stage','anno-rectangle')
    if($controls['anno-rectangle'].selected -ne $true){Invoke-Control $editor 'anno-rectangle'}
    $area=(Wait-Controls $editor @('picture-stage','anno-delete'))['picture-stage']
    $x=[int]($box.Left+$area.x+$area.width/2)
    $y=[int]($box.Top+$area.y+$area.height/2)
    [Desktop]::Click($app.Id,$editor,($x-26),($y-44))
    [Threading.Thread]::Sleep(170)
    $controls=Wait-Controls $editor @('anno-delete','anno-prop-width')
    if(!$controls['anno-delete'].enabled){throw 'rectangle no longer selectable after resizing'}
    Invoke-Control $editor 'anno-prop-width'
    $controls=Wait-Controls $editor @('anno-value','anno-apply')
    if(!$controls['anno-value'].focused){throw 'existing width is not focused'}
    Save-PictureFrame $editor 'fraction'
    $script:stage="$tag/confirm"
    Send-Key $editor 13
    Wait-Absent $editor @('anno-value')
    [Threading.Thread]::Sleep(160)
    $after=Save-SyntheticOutput $editor 'crop'
    try {
        $before=[Drawing.Bitmap]::new((Join-Path $directory 'ink.png'))
        try {
            $changed=0
            if($after.Width -ne 274 -or $after.Height -ne 164){throw 'confirmation changed dimensions'}
            for ($i=0;$i -lt 274;++$i){
                for ($j=0;$j -lt 164;++$j){
                    if ($after.GetPixel($i,$j).ToArgb() -ne $before.GetPixel($i,$j).ToArgb()){++$changed}
                }
            }
            Write-Record 'checks.jsonl' @{test=$stage;pixels=274*164;changed=$changed;rgba_equal=($changed -eq 0)}
        }finally{$before.Dispose()}
    }finally{$after.Dispose()}
    $script:stage="$tag/undo"
    Send-Key $editor 90 17
    [void](Wait-PictureReady $editor '400 × 240 px')
    if($changed){throw 'integer field confirmation changed a fractional stroke'}
    Send-Key $editor 89 17
    [void](Wait-PictureReady $editor '274 × 164 px')
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
}

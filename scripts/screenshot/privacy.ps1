using namespace Lexift.Appearance
using namespace System.Drawing

# The source is an unchanging white synthetic label on a flat field. A clean
# capture in the same process is our reference for boundaries and contrast.
function Test-InkMosaic([int]$Scale){
    $baseline=$null
    try{
        foreach($variant in 'original','pixel-area','blur-area','pixel-brush','blur-brush'){
            $script:stage="$Scale-privacy-$variant"
            $p=Open-Screen $Scale
            $w=$p.main
            $card=$desktopSource.Current
            $r=$card.TextRect
            $width=$r.Width+160
            $height=$r.Height+120
            $x=$r.X-80
            $y=$r.Y-60
            Select-Block $p ($x-$card.X) ($y-$card.Y) $width $height
            $cx=[int]($width/2)
            $cy=[int]($height/2)
            if($variant -ne 'original'){
                $brush=$variant.EndsWith('brush')
                $blur=$variant.StartsWith('blur')
                Invoke-Control $w 'anno-mosaic-area'
                if($brush){
                    Invoke-Control $w 'anno-variant-mosaic-brush'
                    Set-InkNumber $w diameter 96
                }
                Set-InkChoice $w effect ([int]$blur)
                Set-InkNumber $w strength 90
                if ($brush){
                    [Desktop]::Drag($app.Id,$w,($x+100),($y+$cy),($width-200),0)
                }else{
                    [Desktop]::Drag($app.Id,$w,($x+99),($y+75),($width-198),($height-150))
                }
                [Threading.Thread]::Sleep(165)
                $tree=Wait-Controls $w @('anno-undo')
                if(!$tree['anno-undo'].enabled){throw 'redaction did not commit'}
                Invoke-InkHistoryStep $w 'undo'
                Invoke-InkHistoryStep $w 'redo'
                Save-Client $w "$stage-view"|Out-Null
            }
            Invoke-Control $w 'anno-copy'
            try {
                Wait-RegionClosed $p
            }catch {
                if([Desktop]::Owned($app.Id,$w) -and [Desktop]::GetForegroundWindow() -eq $w){
                    $live=Read-Controls $w
                    Write-Record 'retirement.jsonl' @{stage=$stage;feedback=$live.ContainsKey('capture-feedback');can_copy=($live.ContainsKey('anno-copy') -and $live['anno-copy'].enabled)}
                    Save-Client $w "$stage-failure"|Out-Null
                }
                throw
            }
            $image=Read-Frame 'capture-copy.png' $width $height
            if ($variant -eq 'original'){
                # GDI+ retains a file handle for the Bitmap(path) lifetime.
                # Hold only an in-memory copy while the next export replaces it.
                try {$baseline=[Bitmap]::new($image)} finally {$image.Dispose()}
                continue
            }
            try{
                $black=$remaining=$different=$outsiders=$gradient=0
                $levels=[Collections.Generic.HashSet[int]]::new()
                for($row=$cy-22;$row -le $cy+22;$row++){
                    $last=$null
                    for($col=$cx-150;$col -le $cx+150;$col++){
                        $original=$baseline.GetPixel($col,$row)
                        $pixel=$image.GetPixel($col,$row)
                        if($pixel.A -ne 255){throw 'unexpected alpha'}
                        if($original.R -lt 65){$black++}
                        if($pixel.R -lt 65){$remaining++}
                        if($original.ToArgb() -ne $pixel.ToArgb()){$different++}
                        [void]$levels.Add([int]$pixel.R)
                        if($null -ne $last -and $last -ne $pixel.R){$gradient++}
                        $last=$pixel.R
                    }
                }
                foreach($row in 5,12,($height-8)){
                    for ($col=0;$col -lt $width;$col++) {
                        if($image.GetPixel($col,$row).ToArgb() -ne $baseline.GetPixel($col,$row).ToArgb()){$outsiders++}
                    }
                }
                Write-Record 'redaction.jsonl' @{stage=$stage;original_dark=$black;dark=$remaining;changed=$different;outside=$outsiders;levels=$levels.Count;transitions=$gradient}
                if($black -lt 200 -or $remaining -gt 0 -or $different -lt 2500 -or $outsiders -ne 0){throw 'sensitive pixels or outside coverage'}
                if($blur){
                    if($levels.Count -lt 20 -or $gradient -lt 560){throw 'blur has too few gradients'}
                }elseif($levels.Count -gt 36 -or $gradient -gt 340){throw 'pixel blocks do not cover the label'}
            }finally{$image.Dispose()}
        }
    }finally{if($null -ne $baseline){$baseline.Dispose()}}
}

function Test-InkTexture([int]$Scale) {
    $repeat=$null
    foreach($variant in 'glass','repeat','frost','brush'){
        $script:stage="$Scale-texture-$variant"
        $p=New-InkSheet $Scale
        $w=$p.main
        Invoke-Control $w 'anno-texture-area'
        if($variant -eq 'brush'){
            Invoke-Control $w 'anno-variant-texture-brush'
            Set-InkNumber $w diameter 72
        }else{
            Set-InkNumber $w radius 28
        }
        Set-InkChoice $w texture ([int]($variant -eq 'frost'))
        Set-InkNumber $w texturesize 16
        Set-InkNumber $w strength 100
        if($variant -eq 'brush'){
            Draw-Ink $p 100 165 375 0
        }else{
            Draw-Ink $p 70 45 425 210
            # Translate the object, not its seed. Undo and reapply the move.
            Draw-Ink $p 255 145 20 15
        }
        Invoke-InkHistoryStep $w 'undo'
        Invoke-InkHistoryStep $w 'redo'
        Save-Client $w "$stage-view"|Out-Null
        $image=Complete-Ink $p
        try{
            $base=[ColorTranslator]::FromHtml($desktopSource.Current.Color).ToArgb()
            $colors=[Collections.Generic.HashSet[int]]::new()
            $gray=[Collections.Generic.List[byte]]::new()
            $transitions=0
            foreach($y in 149..180){
                $last=$null
                foreach($x in 132..457){
                    $pixel=$image.GetPixel($x,$y)
                    if($pixel.A -ne 255 -or $pixel.R -ne $pixel.G -or $pixel.B -ne $pixel.G){throw 'source mixed into opaque texture'}
                    if($null -ne $last -and $last -ne $pixel.R){$transitions++}
                    $last=$pixel.R
                    [void]$colors.Add([int]$pixel.R)
                    $gray.Add($pixel.R)
                }
            }
            $hash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($gray.ToArray()))
            $min=($colors|Measure-Object -Minimum).Minimum
            $max=($colors|Measure-Object -Maximum).Maximum
            Write-Record 'textures.jsonl' @{stage=$stage;digest=$hash;colors=$colors.Count;min=$min;max=$max;transitions=$transitions}
            if($variant -eq 'glass'){$repeat=$hash}
            if($variant -eq 'repeat' -and $hash -cne $repeat){throw 'texture is not deterministic'}
            if($variant -eq 'frost'){
                if($min -lt 201 -or $max -gt 240 -or $transitions -lt 3500){throw 'invalid frosted texture'}
            }elseif($min -lt 145 -or $max -gt 229 -or $transitions -notin (400..740)){throw 'wrong tile spacing or shade'}
            if($image.GetPixel(25,170).ToArgb() -ne $base -or $image.GetPixel(125,42).ToArgb() -ne $base){throw 'texture overflow'}
            if($variant -eq 'brush'){
                if($image.GetPixel(255,96).ToArgb() -ne $base -or $image.GetPixel(84,165).ToArgb() -eq $base){throw 'brush end cap or diameter'}
            }elseif($image.GetPixel(92,62).ToArgb() -ne $base -or $image.GetPixel(252,63).ToArgb() -eq $base -or $image.GetPixel(75,140).ToArgb() -ne $base){
                throw 'moved or rounded texture mask invalid'
            }
        }finally{$image.Dispose()}
    }
}

using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Test-PinGesture {
    $script:stage="$tag/wheel"
    $pin=Wait-ImagePin 400 240
    Wait-TestFocus
    [void](Wait-Controls $pin @('picture-stage'))
    $initial=[Desktop]::Client($app.Id,$pin)
    $x=$initial.Left+112
    $y=$initial.Top+82
    [Pin]::Pointer($app.Id,$pin,$source.Window,$x,$y,'wheel')
    $scaled=[Desktop]::Client($app.Id,$pin)
    $dx=$scaled.Left-($x-112*1.1)
    $dy=$scaled.Top-($y-82*1.1)
    Write-Record 'checks.jsonl' @{test=$stage;w=$scaled.Width;h=$scaled.Height;anchor_dx=$dx;anchor_dy=$dy}
    if($scaled.Width -ne 440 -or $scaled.Height -ne 264 -or [Math]::Abs($dx) -gt 1 -or [Math]::Abs($dy) -gt 1){
        throw 'wheel zoom or anchor'
    }
    Assert-PinEdges
    Save-PictureFrame $pin 'wheel' -Colors
    $script:stage="$tag/fractional"
    foreach($i in 1..4){
        [Pin]::Pointer($app.Id,$pin,$source.Window,$x,$y,'wheel-quarter-back')
        $bounds=[Desktop]::Client($app.Id,$pin)
        $target=if($i -lt 4){$scaled}else{$initial}
        Write-Record 'checks.jsonl' @{test=$stage;step=$i;w=$bounds.Width;h=$bounds.Height;matched=$target.Equals($bounds)}
        if(!$target.Equals($bounds)){throw 'incorrect fractional wheel accumulation'}
    }
    Assert-PinEdges
    $script:stage="$tag/saved-state"
    Invoke-PinPointer 'drag'
    Invoke-PinChoice @('zoom','zoom-150')
    [void](Wait-ImagePin 600 360)
    Invoke-PinChoice @('window','shadow')
    Assert-PinEdges -Off
    Invoke-PinChoice @('window','lock')
    $prior=[Desktop]::Client($app.Id,$pin)
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    if([Desktop]::Alive($app.Id,$pin)){throw 'old window still alive'}
    $script:stage="$tag/other-display"
    $other=@($displays|Where-Object Dpi -ne $dpiValue)
    if($other.Count -ne 1){throw 'second display unavailable'}
    [Desktop]::Move(($other[0].Work.Left+185),($other[0].Work.Top+140))
    Invoke-PictureAction 'pin.restore' 'reopen pin'
    $next=Wait-ImagePin 600 360
    Wait-TestFocus
    $here=[Desktop]::GetDpiForWindow($next)
    $bounds=[Desktop]::Client($app.Id,$next)
    Write-Record 'checks.jsonl' @{test=$stage;dpi=$here;from=$other[0].Dpi;same_area=$bounds.Equals($prior);new_handle=$next -ne $pin}
    if($here -ne $dpiValue -or !$bounds.Equals($prior) -or $pin -eq $next){throw 'cross-display pin restore placement'}
    $pin=$next
    Assert-PinEdges -Off
    Invoke-PinPointer 'drag'
    if(![Desktop]::Client($app.Id,$pin).Equals($prior)){throw 'restored pin lost lock'}
    Save-PictureFrame $pin 'other-display' -Colors
    Invoke-PinChoice @('copy')
    Assert-FixturePixels 'copied' 'source'
    Wait-Window 'Lexift Next' -Closed
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
}

function Open-PinEditor {
    param([string]$Action='edit')
    $menu=Open-ImageMenu
    Invoke-Control $menu "picture-menu-$Action"
    Wait-Window $popupTitle -Closed
    if((Wait-Window $pinTitle) -ne $pin -or [Pin]::Passive($app.Id,$pin)){throw 'wrong pin edit target'}
    [void](Wait-Controls $pin @('picture-stage','picture-done'))
}

function Assert-MenuOrigin([IntPtr]$Popup,[int]$X,[int]$Y) {
    $popupRect=[Desktop]::Client($app.Id,$Popup)
    $gap=$display.Scale(4)
    $left=if($X+$gap+$popupRect.Width -le $display.Work.Right){$X+$gap}else{$X-$gap-$popupRect.Width}
    $top=if($Y+$gap+$popupRect.Height -le $display.Work.Bottom){$Y+$gap}else{$Y-$gap-$popupRect.Height}
    $left=[Math]::Clamp([int]$left,$display.Work.Left,($display.Work.Right-$popupRect.Width))
    $top=[Math]::Clamp([int]$top,$display.Work.Top,($display.Work.Bottom-$popupRect.Height))
    Write-Record 'checks.jsonl' @{test=$stage;menu_dx=$popupRect.Left-$left;menu_dy=$popupRect.Top-$top;dpi=$dpiValue}
    if([Math]::Abs($popupRect.Left-$left) -gt 2 -or [Math]::Abs($popupRect.Top-$top) -gt 2 -or
        !$display.Work.Contains($popupRect)){throw 'menu bounds'}
}

function Test-PinEditorMenu {
    $script:stage="$tag/keyboard-menu"
    $canvas=(Wait-Controls $pin @('picture-stage'))['picture-stage']
    $bounds=[Desktop]::Client($app.Id,$pin)
    $x=[int]($bounds.Left+$canvas.x+$canvas.width/2)
    $y=[int]($bounds.Top+$canvas.y+$canvas.height/2)
    Send-Key $pin 121 16
    $menu=Wait-Window $popupTitle
    $tree=Wait-Controls $menu @('picture-menu-done','picture-menu-zoom','picture-menu-color')
    if($tree['picture-menu-zoom'].enabled){throw 'editing pin exposes passive zoom'}
    Assert-MenuOrigin $menu $x $y
    Save-PictureFrame $menu 'keyboard-menu'
    Invoke-Control $menu 'picture-menu-color'
    [void](Wait-Controls $menu @('picture-menu-invert'))
    Send-Key $menu 37
    [void](Wait-Controls $menu @('picture-menu-color'))
    Send-Key $menu 39
    [void](Wait-Controls $menu @('picture-menu-invert'))
    Send-Key $menu 27
    [void](Wait-Controls $menu @('picture-menu-color'))
    Send-Key $menu 27
    Wait-Window $popupTitle -Closed
    [void](Wait-Window $pinTitle)
    $script:stage="$tag/mouse-menu"
    $x=$bounds.Left+$canvas.x+$display.Scale(52)
    $y=$bounds.Top+$canvas.y+$display.Scale(61)
    [Desktop]::RightClick($app.Id,$pin,$x,$y)
    $menu=Wait-Window $popupTitle
    [void](Wait-Controls $menu @('picture-menu-done','picture-menu-color'))
    Assert-MenuOrigin $menu $x $y
    Send-Key $menu 27
    Wait-Window $popupTitle -Closed
    [void](Wait-Window $pinTitle)
}

function Test-PinCrop {
    $script:stage="$tag/edit"
    $pin=Wait-ImagePin 400 240
    Wait-TestFocus
    $initial=[Desktop]::Client($app.Id,$pin)
    Open-PinEditor
    [void](Wait-PictureReady $pin '400 × 240 px')
    Test-PinEditorMenu
    $script:stage="$tag/crop-edge"
    Invoke-Control $pin 'picture-crop'
    $canvas=(Wait-Controls $pin @('picture-stage','picture-crop-apply'))['picture-stage']
    $bounds=[Desktop]::Client($app.Id,$pin)
    $x=[int]($bounds.Left+$canvas.x+$canvas.width/2)-200
    $y=[int]($bounds.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Drag($app.Id,$pin,$x,$y,80,0)
    Save-PictureFrame $pin 'crop-edge'
    Invoke-Control $pin 'picture-crop-apply'
    Wait-Absent $pin @('picture-crop-apply')
    $dims=(Wait-Controls $pin @('picture-dimensions'))['picture-dimensions'].name
    if($dims -notmatch '^(\d+) × 240 px$'){throw 'invalid cropped height'}
    $width=[int]$Matches[1]
    if([Math]::Abs($width-320) -gt 2){throw 'invalid cropped width'}
    $script:stage="$tag/crop-output"
    Send-Key $pin 83 17
    $dialog=Wait-Window $saveTitle
    [void](Wait-Controls $dialog @('picture-save-submit'))
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    [void](Wait-Window $pinTitle)
    $path=Join-Path $directory 'output.png'
    if(-not [Native]::Inspect($path,$false) -or [IO.FileInfo]::new($path).Length -gt 2000000){throw 'missing pin output'}
    Assert-CropResult ([Drawing.Bitmap]::new($path)) $width
    if([Pin]::Passive($app.Id,$pin)){throw 'save prematurely left edit mode'}
    $script:stage="$tag/crop-placement"
    Invoke-Control $pin 'picture-done'
    if((Wait-ImagePin $width 240) -ne $pin){throw 'crop recreated a pin'}
    $cropped=[Desktop]::Client($app.Id,$pin)
    Write-Record 'checks.jsonl' @{test=$stage;dx=$cropped.Left-$initial.Left;dy=$cropped.Top-$initial.Top}
    if($cropped.Left -ne $initial.Left -or $cropped.Top -ne $initial.Top){throw 'crop moved original top left'}
    $script:stage="$tag/expand"
    Open-PinEditor 'crop'
    [void](Wait-Controls $pin @('picture-crop-apply','picture-crop-reset'))
    Save-PictureFrame $pin 'reopen-crop'
    Invoke-Control $pin 'picture-crop-reset'
    Invoke-Control $pin 'picture-crop-apply'
    [void](Wait-PictureReady $pin '400 × 240 px')
    Send-Key $pin 90 17
    [void](Wait-PictureReady $pin $dims)
    Send-Key $pin 89 17
    [void](Wait-PictureReady $pin '400 × 240 px')
    Invoke-Control $pin 'picture-done'
    [void](Wait-ImagePin 400 240)
    if(![Desktop]::Client($app.Id,$pin).Equals($initial)){throw 'expanded position'}
    Save-PictureFrame $pin 'expanded' -Colors
    Invoke-PinChoice @('copy')
    Assert-FixturePixels 'copied' 'source'
    Wait-Window 'Lexift Next' -Closed
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
}

function Assert-ViewportCenter([string]$Name,[int]$Dx,[int]$Dy) {
    Confirm-PictureFixture
    [Threading.Thread]::Sleep(160)
    [void](Save-Client $pin "$tag-$Name")
    $bitmap=[Drawing.Bitmap]::new((Join-Path $evidence "$tag-$Name.png"))
    try {
        $colors='3B6BD8','1FA688','F4B245','D64967'
        foreach($x in -28,28){
            foreach($y in -24,24) {
                $index=[int]($x -gt 0)+2*[int]($y -gt 0)
                $color=[Drawing.ColorTranslator]::FromHtml("#"+$colors[$index])
                $actual=$bitmap.GetPixel($centerX+$Dx+$x,$centerY+$Dy+$y)
                if($actual.ToArgb() -ne $color.ToArgb()){
                    Write-Record 'checks.jsonl' @{test=$stage;quadrant=$index;name=$Name}
                    throw 'viewport center drift'
                }
            }
        }
        Write-Record 'checks.jsonl' @{test=$stage;operation=$Name;quadrants=4;dx=$Dx;dy=$Dy}
    } finally {$bitmap.Dispose()}
}

function Test-PinViewport {
    $script:stage="$tag/budget"
    $pin=Wait-ImagePin
    Wait-TestFocus
    [void](Wait-Controls $pin @('picture-stage'))
    $fit=[Desktop]::Client($app.Id,$pin)
    if(!$display.Work.Contains($fit) -or $fit.Width -ge $wide){throw 'initial fit'}
    $popup=Open-ImageMenu
    Invoke-Control $popup 'picture-menu-zoom'
    $menu=Wait-Controls $popup @('picture-menu-zoom-100','picture-menu-zoom-150','picture-menu-zoom-200')
    Save-PictureFrame $popup 'budget'
    $limited=if($zh){'200% · 超出限制'}else{'200% · Too large'}
    if(!$menu['picture-menu-zoom-150'].enabled -or $menu['picture-menu-zoom-200'].enabled -or
        $menu['picture-menu-zoom-200'].name -cne $limited){throw 'budget did not guard preset'}
    Invoke-Control $popup 'picture-menu-zoom-25'
    Wait-Window $popupTitle -Closed
    [void](Wait-ImagePin 750 400)
    $initial=[Desktop]::Client($app.Id,$pin)
    $script:stage="$tag/high-zoom"
    Open-PinEditor
    $controls=Wait-PictureReady $pin '3000 × 1600 px'
    $bounds=[Desktop]::Client($app.Id,$pin)
    if(!$display.Work.Contains($bounds)){throw 'unbounded pin editor'}
    $canvas=$controls['picture-stage']
    $centerX=[int]($canvas.x+$canvas.width/2)
    $centerY=[int]($canvas.y+$canvas.height/2)
    $x=$bounds.Left+$centerX
    $y=$bounds.Top+$centerY
    Invoke-Control $pin 'picture-zoom-reset'
    [Threading.Thread]::Sleep(130)
    foreach($i in 1..4) {
        [Desktop]::Wheel($app.Id,$pin,$x,$y,7)
        [Threading.Thread]::Sleep(115)
    }
    $status=(Wait-Controls $pin @('picture-zoom-reset'))['picture-zoom-reset'].name
    if($status -notmatch '^([0-9]+)%$'){throw 'unreadable zoom'}
    $zoom=[int]$Matches[1]
    Write-Record 'checks.jsonl' @{test=$stage;zoom_percent=$zoom;bounded=[Desktop]::Client($app.Id,$pin).Equals($bounds)}
    if($zoom -lt 1000 -or ![Desktop]::Client($app.Id,$pin).Equals($bounds)){throw 'pin zoom not viewport-bounded'}
    # Fit rounds its initial top-left to the physical pixel grid. Compute
    # that subpixel residual independently before multiplying it by ~14x.
    $fitScale=[Math]::Min(($canvas.width-$display.Scale(48))/3000.,($canvas.height-$display.Scale(48))/1600.)
    $originX=($canvas.width-3000*$fitScale)/2.
    $originY=($canvas.height-1600*$fitScale)/2.
    $shiftX=[int](([Math]::Round($originX,[MidpointRounding]::AwayFromZero)-$originX)*$zoom/100./$fitScale)
    $shiftY=[int](([Math]::Round($originY,[MidpointRounding]::AwayFromZero)-$originY)*$zoom/100./$fitScale)
    Write-Record 'checks.jsonl' @{test=$stage;projected_dx=$shiftX;projected_dy=$shiftY}
    Assert-ViewportCenter 'zoomed' $shiftX $shiftY
    Write-ImageResources 'zoomed'
    $script:stage="$tag/pan"
    Send-Key $pin 32
    [Desktop]::Drag($app.Id,$pin,$x,$y,88,55)
    Assert-ViewportCenter 'panned' (88+$shiftX) (55+$shiftY)
    $script:stage="$tag/cancel-crop"
    Invoke-Control $pin 'picture-crop'
    [void](Wait-Controls $pin @('picture-crop-apply'))
    Save-PictureFrame $pin 'overview'
    Send-Key $pin 27
    Wait-Absent $pin @('picture-crop-apply')
    $status=(Wait-Controls $pin @('picture-zoom-reset'))['picture-zoom-reset'].name
    if($status -cne "$zoom%"){throw 'zoom changed on cancel'}
    Assert-ViewportCenter 'pan-retained' (88+$shiftX) (55+$shiftY)
    Assert-LargeCopy $pin
    [void](Wait-Window $pinTitle)
    $script:stage="$tag/fit"
    Send-Key $pin 48 17
    Assert-ViewportCenter 'refit' 0 0
    Invoke-Control $pin 'picture-done'
    [void](Wait-ImagePin 750 400)
    if(![Desktop]::Client($app.Id,$pin).Equals($initial)){throw 'passive placement lost'}
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
}

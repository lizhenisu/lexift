using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests
using namespace Lexift.ScrollTests

function Trace-ScrollingBox([IntPtr]$Window,[int]$Left,[int]$Top,[int]$Width,[int]$Height) {
    # Slow down near each corner. Sparse, uniform samples around a long
    # edge otherwise prescribe a rounded path rather than a square corner.
    $x=$desktopSource.Current.X+$Left
    $y=$desktopSource.Current.Y+$Top
    $r=$x+$Width
    $b=$y+$Height
    [Desktop]::DragWithCheck($app.Id,$Window,$x,$y,($Width-14),0,[Action]{
        foreach($corner in @(@($r,$y,1,0),@($r,$b,0,1),@($x,$b,-1,0),@($x,$y,0,-1))) {
            foreach ($n in 14,12,10,8,6,4,2,0) {
                if (![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window) {
                    throw 'lost drag focus'
                }
                [Desktop]::Move(($corner[0]-$corner[2]*$n),($corner[1]-$corner[3]*$n))
                [Threading.Thread]::Sleep(32)
            }
        }
    })
}

function Select-ScrollingPolygon($Pair) {
    $card=$desktopSource.Current
    Confirm-PictureFixture
    if ($case -like 'Free*') {
        Invoke-Control $Pair.main 'capture-freehand'
        [void](Wait-Controls $Pair.main @('capture-freehand') @('capture-freehand'))
        Trace-ScrollingBox $Pair.main 600 340 450 380
        [void](Wait-Controls $Pair.main @('capture-size','capture-remove','anno-copy'))
        Invoke-Control $Pair.main 'capture-remove'
        [Threading.Thread]::Sleep(165)
        Trace-ScrollingBox $Pair.main 752 440 126 90
        $control=Wait-Controls $Pair.main @('capture-size','capture-remove','anno-copy')
        if($control['capture-size'].name -cne '450 × 380'){throw 'wrong polygon extent'}
        [void](Save-Client $Pair.main "$tag-outline")
        return
    }
    Invoke-Control $Pair.main 'capture-polygon'
    [void](Wait-Controls $Pair.main @('capture-polygon') @('capture-polygon'))
    foreach($point in @(@(600,340),@(890,340),@(1050,480),@(1050,720),@(600,720))){
        [Desktop]::Click($app.Id,$Pair.main,($card.X+$point[0]),($card.Y+$point[1]))
        [Threading.Thread]::Sleep(125)
    }
    Send-Key $Pair.main 13
    $control=Wait-Controls $Pair.main @('capture-size','capture-remove','anno-copy')
    if($control['capture-size'].name -cne '450 × 380'){throw 'wrong polygon extent'}
}

function Read-ScrollingPolygon($Pair,[switch]$Reference,[switch]$PinCopy) {
    Confirm-PictureFixture
    $file=Join-Path $directory $(if($PinCopy){'copied.png'}else{'capture-copy.png'})
    if([Native]::Inspect($file,$false)){throw 'stale polygon output'}
    if ($PinCopy) {
        $menu=Open-ImageMenu
        Invoke-Control $menu 'picture-menu-copy'
        Wait-Window $popupTitle -Closed
    } else {
        Invoke-Control $Pair.main 'anno-copy'
        if(!$desktopSource.Closed){Wait-RegionClosed $Pair}
    }
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-PictureFixture
        if($timer.ElapsedMilliseconds -gt 3300){throw 'missing polygon output'}
        $fileId=[Native]::Inspect($file,$false)
        if($fileId -and ![Desktop]::Alive($app.Id,$Pair.main) -and ![Desktop]::Alive($app.Id,$Pair.second)){break}
        [Threading.Thread]::Sleep(20)
    }while($true)
    if([IO.FileInfo]::new($file).Length -gt 2000000){throw 'unexpected polygon size'}
    $image=[Drawing.Bitmap]::new($file)
    try{
        if($image.Width -ne 450 -or $image.Height -ne 380){throw 'wrong polygon extent'}
        $area=[Drawing.Rectangle]::new(0,0,450,380)
        $locked=$image.LockBits($area,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
        try {
            $rgba=[Pin]::RgbaHash($locked.Scan0,$locked.Stride,450,380)
            $coverage=if ($case -like 'Free*') {
                [Wheel]::Cutout($locked.Scan0,$locked.Stride,450,380,$horizontal)
            } else {
                [Wheel]::Polygon($locked.Scan0,$locked.Stride,450,380,$horizontal)
            }
        }finally{$image.UnlockBits($locked)}
    }finally{$image.Dispose()}
    Confirm-PictureFixture
    $label=if($Reference){'reference'}elseif($PinCopy){'pinned'}else{'restored'}
    $archive=Join-Path $evidence "$tag-$label.png"
    if([Native]::Inspect($file,$false) -cne $fileId -or [Native]::Inspect($archive,$false) -or
       [IO.Path]::GetDirectoryName($file) -cne $directory -or [IO.Path]::GetDirectoryName($archive) -cne $evidence){
        throw 'polygon ownership changed'
    }
    Move-Item -LiteralPath $file -Destination $archive
    if([Native]::Inspect($archive,$false) -cne $fileId){throw 'polygon ownership changed'}
    Wait-Window 'Lexift Next' -Closed
    Write-Record 'checks.jsonl' @{stage=$stage;image=$label;rgba=$rgba;opaque=$coverage[0];transparent=$coverage[1];partial=$coverage[2]}
    return $rgba
}

function Test-ScrollingPolygonReturn {
    $script:stage="$tag/waiting"
    if($case -in 'ShapeReject','FreeReject'){
        Stop-OcrSource $desktopSource
        Send-Key $bar 76
    }else{
        Send-Key $bar 27
    }
    Wait-Window $scrollTitle -Closed
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while([Desktop]::GetForegroundWindow() -ne $pair.main -or ![Desktop]::Owned($app.Id,$pair.main)){
        if($clock.ElapsedMilliseconds -gt 3300){throw 'polygon selection not restored'}
        [Threading.Thread]::Sleep(22)
    }
    $script:stage="$tag/compare"
    $tree=Wait-Controls $pair.main @('capture-size','capture-add','capture-remove','anno-copy')
    if($tree['capture-size'].name -cne '450 × 380' -or !$tree['anno-copy'].enabled -or
       [Native]::Inspect((Join-Path $directory 'scroll-copy.png'),$false) -or
       [Wheel]::Visible($app.Id,$guideTitle,$false) -or [Wheel]::Visible($app.Id,$previewTitle,$false)){
        throw 'polygon selection not restored'
    }
    $observed=Read-ScrollingPolygon $pair
    if($observed -cne $maskReference){throw 'polygon result mismatch'}
    Write-Record 'checks.jsonl' @{stage=$stage;original_session=$true;all_rgba=171000;source_removed=$desktopSource.Closed}
}

function Test-ScrollingPinMask {
    $script:stage="$tag/pin"
    Confirm-PictureFixture
    Send-Key $pair.main 84 17
    $pin=Wait-ImagePin 450 380
    Wait-RegionClosed $pair
    [void](Wait-Controls $pin @('picture-stage'))
    [void](Save-Client $pin "$tag-visible")
    if ([Native]::Inspect((Join-Path $directory 'capture-copy.png'),$false)) {throw 'stale polygon output'}
    Set-TestFocus
    $restored=Read-ScrollingPolygon $pair -PinCopy
    if ($restored -cne $maskReference) {throw 'pin shape was not preserved'}
    $menu=Open-ImageMenu
    Send-Key $menu 35
    Send-Key $menu 13
    Wait-Window $pinTitle -Closed
    Wait-Window $popupTitle -Closed
    Wait-TestFocus
    Write-Record 'checks.jsonl' @{stage=$stage;pin=$true;all_rgba=171000;passive=$true;source_alive=!$desktopSource.Closed}
}

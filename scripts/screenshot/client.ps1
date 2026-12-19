using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Drawing
using namespace System.Windows.Automation

function Open-Screen([int]$Scale) {
    Set-OcrSourceForeground $desktopSource -Dpi $Scale
    $card=$desktopSource.Current
    [Desktop]::Move(($card.X+152),($card.Y+178))
    [void][Desktop]::DwmFlush()
    $p=[Desktop]::Cursor()
    if ($p.X -ne $card.X+152 -or $p.Y -ne $card.Y+178) {throw 'pointer not on fixture'}
    if ($app.HasExited -or [Lexift.Background.Source]::Free(1,83)){throw 'missing binding'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($desktopSource.Pid,$desktopSource.Foreground,83,18)
    $pair=Wait-Region $Scale $clock
    [void](Wait-Controls $pair.main @('capture-rectangle','capture-polygon','capture-freehand'))
    Write-Record 'interactive.jsonl' @{stage=$stage; dpi=$Scale; uia_ms=$clock.Elapsed.TotalMilliseconds}
    return $pair
}
function Read-Frame([string]$Name,[int]$Width,[int]$Height) {
    Assert-OcrProfile
    $path=Join-Path $directory $Name
    Assert-OcrPath $path $directory
    $image=[Bitmap]::new($path)
    if ($image.Width -ne $Width -or $image.Height -ne $Height){
        Write-Record 'dimensions.json' @{stage=$stage; width=$image.Width; height=$image.Height}
        $image.Dispose()
        throw 'decoded physical extent mismatch'
    }
    $image.Save((Join-Path $evidence "$stage.png"),[Imaging.ImageFormat]::Png)
    $script:checks++
    return $image
}

function Assert-Frame([Bitmap]$Image,[string]$Hex,[switch]$Ink,[switch]$Triangle){
    $color=[ColorTranslator]::FromHtml($Hex).ToArgb()
    $blank=0
    $match=0
    $other=0
    for($y=0;$y -lt $Image.Height;++$y){
        for($x=0;$x -lt $Image.Width;++$x){
            $pixel=$Image.GetPixel($x,$y)
            if ($pixel.A -eq 0) {++$blank}
            elseif ($pixel.ToArgb() -eq $color){++$match}
            else {++$other}
        }
    }
    Write-Record 'outputs.jsonl' @{stage=$stage; transparent=$blank; source=$match; changed=$other; width=$Image.Width; height=$Image.Height}
    $area=$Image.Width*$Image.Height
    if ($Triangle){
        if ($blank -lt 0.45*$area -or $blank -gt 0.55*$area -or $match -lt 0.42*$area){throw 'mask area incorrect'}
    }elseif ($Ink) {
        if ($other -lt 2100 -or $other -gt 4800 -or $match -lt 0.96*$area -or $blank -ne 0){throw 'ink missing or excessive'}
    }elseif ($match -ne $area){throw 'source pixel mismatch'}
}

function Select-Block($Pair,[int]$X,[int]$Y,[int]$Width,[int]$Height) {
    $card=$desktopSource.Current
    [Desktop]::Drag($app.Id,$Pair.main,($card.X+$X),($card.Y+$Y),($Width-1),($Height-1))
    $tree=Wait-Controls $Pair.main @('anno-copy','anno-save','anno-ocr','capture-size')
    if ($tree['capture-size'].name -cne "$Width × $Height") {
        if ($tree['capture-size'].name -match '^\d+ × \d+$'){Write-Record 'wrong.json' @{label=$tree['capture-size'].name}}
        throw 'wrong dimensions'
    }
}

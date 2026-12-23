#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.ScrollTests

function Test-CaptureLimit {
    $script:stage="$tag/limit-grow"
    $thickness=if($horizontal){$regionHeight}else{$regionWidth}
    $initial=if($horizontal){$regionWidth}else{$regionHeight}
    # Independent preflight. Count the retained pictures, working copies
    # and the current viewport. The first limit reached must pause capture.
    $pixelLimit=[int][math]::Floor(32000000/$thickness)
    $workingLimit=[int][math]::Floor((512MB-16*$regionWidth*$regionHeight)/(48*$thickness))
    $limit=[math]::Min(32768,[math]::Min($pixelLimit,$workingLimit))
    if (($case -eq 'AxisLimit') -ne ($limit -eq 32768)){throw 'unexpected requested limit'}
    $stop=$limit-$initial
    $position=0
    $samples=0
    while ($position -lt $stop){
        $position=[math]::Min($stop,$position+140)
        Show-Document $position
        Wait-ScrollSize $position
        ++$samples
        if($samples%50 -eq 0){Write-Host "Stitched $position of $stop px"}
    }
    $script:stage="$tag/beyond"
    Show-Document ($stop+1)
    Wait-ScrollSize $stop -Paused
    $tree=Wait-Controls $bar @('capture-scroll-resume','capture-scroll-status','capture-scroll-copy')
    if ($tree['capture-scroll-resume'].enabled -or !$tree['capture-scroll-copy'].enabled -or
        $tree['capture-scroll-status'].name -cnotin '已达上限，可导出已采集的部分','Limit reached. Export the captured portion.'){
        throw 'limit did not preserve a publishable result'
    }
    Write-ImageResources 'limit'
    $script:stage="$tag/limit-copy"
    Send-Key $bar 67 17
    Wait-Window $scrollTitle -Closed
    Confirm-PictureFixture
    $out=Join-Path $directory 'scroll-copy.png'
    if(![Native]::Inspect($out,$false) -or [IO.FileInfo]::new($out).Length -gt 130MB){throw 'missing long PNG'}
    $w=if($horizontal){$limit}else{$thickness}
    $h=if($horizontal){$thickness}else{$limit}
    Add-Type -AssemblyName PresentationCore
    $stream=[IO.File]::OpenRead($out)
    try {
        $png=[Windows.Media.Imaging.PngBitmapDecoder]::new($stream,[Windows.Media.Imaging.BitmapCreateOptions]::IgnoreColorProfile,[Windows.Media.Imaging.BitmapCacheOption]::OnDemand)
        if($png.Frames.Count -ne 1 -or $png.Frames[0].PixelWidth -ne $w -or $png.Frames[0].PixelHeight -ne $h){throw 'long image size mismatch'}
        $bitmap=[Windows.Media.Imaging.FormatConvertedBitmap]::new($png.Frames[0],[Windows.Media.PixelFormats]::Bgra32,$null,0.0)
        $bytes=[byte[]]::new($w*$h*4)
        $bitmap.CopyPixels($bytes,$w*4,0)
        $count=[Wheel]::VerifyRgba($bytes,$w,$h,$horizontal)
    } finally {$stream.Dispose()}
    Write-Record 'checks.jsonl' @{stage=$stage;width=$w;height=$h;compared=$count;accepted_frames=$samples;axis_limit=32768;buffer_limit=$workingLimit;pixel_limit=$pixelLimit;one_over=$true;decoder='WIC'}
}

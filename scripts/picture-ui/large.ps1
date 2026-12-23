#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Write-ImageResources([string]$Point) {
    Confirm-PictureFixture
    $app.Refresh()
    $readout=@{test=$stage;point=$Point;private=$app.PrivateMemorySize64;working=$app.WorkingSet64;peak=$app.PeakWorkingSet64;handles=$app.HandleCount;threads=$app.Threads.Count}
    $readout.gdi=[Pin]::GetGuiResources($app.Handle,0)
    $readout.user=[Pin]::GetGuiResources($app.Handle,1)
    try {
        $items=@(Get-CimInstance -ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory -Filter "Name LIKE 'pid_$($app.Id)_%'" -OperationTimeoutSec 3 -ErrorAction Stop | Where-Object {$_.Name.StartsWith("pid_$($app.Id)_",[StringComparison]::Ordinal)})
        if (!$items.Count) { $readout.gpu='no-instance' } else {
            $readout.dedicated=($items|Measure-Object -Property DedicatedUsage -Sum).Sum
            $readout.shared=($items|Measure-Object -Property SharedUsage -Sum).Sum
        }
    } catch {
        $readout.gpu='unavailable'
    }
    Write-Record 'resources.jsonl' $readout
}

function Test-LargeImage {
    $script:stage="$tag/visible"
    $editor=Wait-Window $editorTitle
    if (![Pin]::Editor($app.Id,$editor)){throw 'large image editor role'}
    $dimensions="$wide × $tall px"
    $initial=Wait-PictureReady $editor $dimensions
    $opened=$timer.Elapsed.TotalMilliseconds
    # Windows scales the entire newly opened top-level window during the
    # entrance animation. Record the first client read, then require two
    # identical composited areas before comparing physical dimensions.
    $tones='3B6BD8','1FA688','F4B245','D64967'
    $early=Save-Client $editor "$tag-opening"
    $opening=@(foreach($tone in $tones){$early.Count($tone,3)})
    if(@($opening | Where-Object {$_ -lt 240}).Count){throw 'missing fitted quadrant'}
    $before=$opening
    for($attempt=1;$attempt -le 5;$attempt++){
        $sample=Save-Client $editor "$tag-fit-$attempt"
        $now=@(foreach($tone in $tones){$sample.Count($tone,3)})
        if(($before -join ',') -ceq ($now -join ',')){break}
        $before=$now
    }
    Write-Record 'checks.jsonl' @{test=$stage;first_read=$opening;settled_read=$now;
        samples=$attempt+1;settled_ms=$timer.Elapsed.TotalMilliseconds}
    if($attempt -gt 5){throw 'fitted image did not settle'}
    Assert-FittedImage $initial $sample
    foreach($tone in '3B6BD8','1FA688','F4B245','D64967'){
        if ($sample.Count($tone,3) -lt 240){throw 'missing fitted quadrant'}
    }
    Write-Record 'checks.jsonl' @{test=$stage;opened_ms=$opened;width=$wide;height=$tall;source_sha=$seed.sha}
    Write-ImageResources 'open'
    $script:stage="$tag/viewport"
    $timer.Restart()
    Invoke-Control $editor 'picture-zoom-reset'
    [Threading.Thread]::Sleep(170)
    $sample=Save-Client $editor "$tag-actual"
    foreach($tone in '3B6BD8','1FA688','F4B245','D64967'){
        if ($sample.Count($tone,3) -lt 8000){throw 'missing center block'}
    }
    $measured=$timer.Elapsed.TotalMilliseconds
    if ($Timing){Test-RenderPressure $editor $initial['picture-zoom-reset'].name}
    Send-Key $editor 48 17
    [void](Wait-PictureReady $editor $dimensions)
    Write-Record 'checks.jsonl' @{test=$stage;zoom_and_readback_ms=$measured}
    Assert-LargeCopy $editor
    if($Deep){Test-HalfImage $editor $dimensions}
    $script:stage="$tag/close"
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    [Threading.Thread]::Sleep(420)
    Write-ImageResources 'closed'
    if ($Timing){Read-RenderingTimes}
    if ([Native]::Hash((Join-Path $directory 'fixture.png')) -ine $seed.sha){throw 'source changed'}
}

function Test-HalfOutput {
    $script:stage="$tag/half-output"
    $editor=Wait-Window $editorTitle
    if (![Pin]::Editor($app.Id,$editor)){throw 'large image editor role'}
    $dimensions="$wide × $tall px"
    [void](Wait-PictureReady $editor $dimensions)
    Test-HalfImage $editor $dimensions -Publish
    $script:stage="$tag/close"
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    if ([Native]::Hash((Join-Path $directory 'fixture.png')) -ine $seed.sha){throw 'source changed'}
}

function Test-HalfImage([IntPtr]$Owner,[string]$Size,[switch]$Publish) {
    $script:stage="$tag/half"
    $span=[int]($wide/2)
    $height=[int]($tall/2)
    [void](Wait-PictureReady $Owner $Size)
    Invoke-Control $Owner 'picture-resize'
    [void](Wait-Controls $Owner @('picture-width','picture-height','picture-size-apply'))
    Send-Key $Owner 65 17
    [Desktop]::Unicode($app.Id,$Owner,[string]$span)
    [Threading.Thread]::Sleep(150)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $form=Wait-Controls $Owner @('picture-size-apply')
    if ($wide -eq 8000 -and $tall -eq 5000) {
        if($form['picture-size-apply'].enabled){throw 'over-budget resize allowed'}
        Send-Key $Owner 27
        [void](Wait-PictureReady $Owner $Size)
        Write-Record 'checks.jsonl' @{test=$stage;rejected_by_budget=$true;original_preserved=$true}
        if($Publish){Assert-LargeCopy $Owner}
        return
    }
    Invoke-Control $Owner 'picture-size-apply'
    [void](Wait-PictureReady $Owner "$span × $height px")
    $reply=$timer.Elapsed.TotalMilliseconds
    $sample=Save-Client $Owner "$tag-half"
    foreach($tone in '3B6BD8','1FA688','F4B245','D64967'){
        if ($sample.Count($tone,3) -lt 230){throw 'missing half image block'}
    }
    Write-Record 'checks.jsonl' @{test=$stage;acknowledged_ms=$reply;through_readback_ms=$timer.Elapsed.TotalMilliseconds;width=$span;height=$height}
    Write-ImageResources 'half'
    if($Publish){
        $expectedHalf=python -I -B $generator --half-hash $wide $tall
        if($LASTEXITCODE -ne 0 -or $expectedHalf -cnotmatch '^[0-9a-f]{64}$'){throw 'invalid independent half-size sample'}
        Assert-LargeCopy $Owner $span $height $expectedHalf
    }
    Send-Key $Owner 90 17
    [void](Wait-PictureReady $Owner $Size)
}

function Read-LongPng([string]$Path) {
    Add-Type -AssemblyName PresentationCore
    $stream=[IO.File]::OpenRead($Path)
    try {
        $png=[Windows.Media.Imaging.PngBitmapDecoder]::new($stream,[Windows.Media.Imaging.BitmapCreateOptions]::IgnoreColorProfile,[Windows.Media.Imaging.BitmapCacheOption]::OnDemand)
        if ($png.Frames.Count -ne 1 -or $png.Frames[0].PixelWidth -ne $wide -or $png.Frames[0].PixelHeight -ne $tall){throw 'long PNG dimensions'}
        $bitmap=[Windows.Media.Imaging.FormatConvertedBitmap]::new($png.Frames[0],[Windows.Media.PixelFormats]::Bgra32,$null,0.0)
        $bytes=[byte[]]::new($wide*$tall*4)
        $bitmap.CopyPixels($bytes,$wide*4,0)
        $colors='3B6BD8','1FA688','F4B245','D64967'
        foreach ($x in 0,([int]($wide/2)-1),([int]($wide/2)),($wide-1)) {
            foreach ($y in 0,([int]($tall/2)-1),([int]($tall/2)),($tall-1)) {
                $index=[int]($x -ge $wide/2)+2*[int]($y -ge $tall/2)
                $rgb=[Drawing.ColorTranslator]::FromHtml("#"+$colors[$index])
                $i=4*($wide*$y+$x)
                if($bytes[$i] -ne $rgb.B -or $bytes[$i+1] -ne $rgb.G -or $bytes[$i+2] -ne $rgb.R -or $bytes[$i+3] -ne 255){throw 'long source pixel mismatch'}
            }
        }
        $locked=[Runtime.InteropServices.GCHandle]::Alloc($bytes,[Runtime.InteropServices.GCHandleType]::Pinned)
        try {
            return [Pin]::RgbaHash($locked.AddrOfPinnedObject(),($wide*4),$wide,$tall)
        } finally {$locked.Free()}
    } finally {$stream.Dispose()}
}

function Assert-LargeCopy {
    param([IntPtr]$Editor,[int]$ExpectedWidth=$wide,[int]$ExpectedHeight=$tall,[string]$ExpectedRgba=$seed.rgba)
    $wide=$ExpectedWidth
    $tall=$ExpectedHeight
    $script:stage="$tag/output"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Send-Key $editor 67 17
    $out=Join-Path $directory 'copied.png'
    while (![Native]::Inspect($out,$false)){
        if($timer.ElapsedMilliseconds -gt 20000){throw 'long output wait'}
        [Threading.Thread]::Sleep(24)
    }
    $elapsed=$timer.Elapsed.TotalMilliseconds
    if ($tall -gt 32767) {
        # Use Windows Imaging Component for the tallest fixture. Check every
        # decoded byte against the same RGBA oracle as the GDI+ samples.
        $decoderName='WIC'
        $rgba=Read-LongPng $out
        if ($rgba -ine $ExpectedRgba){throw 'full long RGBA hash mismatch'}
    } else {
        $decoderName='GDI+'
        $bitmap=[Drawing.Bitmap]::new($out)
        try {
            if ($bitmap.Width -ne $wide -or $bitmap.Height -ne $tall){throw 'physical export extent'}
            $rect=[Drawing.Rectangle]::new(0,0,$wide,$tall)
            $buf=$bitmap.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
            try {
                $rgba=[Pin]::RgbaHash($buf.Scan0,$buf.Stride,$wide,$tall)
                if ($rgba -ine $ExpectedRgba){throw 'full decoded RGBA hash mismatch'}
            } finally { $bitmap.UnlockBits($buf) }
            $colors='3B6BD8','1FA688','F4B245','D64967'
            foreach ($x in 0,([int]($wide/2)-1),([int]($wide/2)),($wide-1)) {
                foreach ($y in 0,([int]($tall/2)-1),([int]($tall/2)),($tall-1)) {
                    $index=[int]($x -ge $wide/2)+2*[int]($y -ge $tall/2)
                    $rgb=[Drawing.ColorTranslator]::FromHtml("#"+$colors[$index])
                    if($bitmap.GetPixel($x,$y).ToArgb() -ne $rgb.ToArgb()){throw 'decoded source pixel mismatch'}
                }
            }
        } finally { $bitmap.Dispose() }
    }
    Write-Record 'checks.jsonl' @{test=$stage;published_ms=$elapsed;sampled=16;decoder=$decoderName;
        output_width=$wide;output_height=$tall;full_rgba=$rgba}
    Wait-Window 'Lexift Next' -Closed
    Write-ImageResources 'published'
}

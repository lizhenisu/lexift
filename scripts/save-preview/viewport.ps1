using namespace Lexift.Appearance
using namespace System.Drawing
using namespace System.Drawing.Imaging
using namespace System.Security.Cryptography

function Get-CanvasDigest([Bitmap]$Image,[int]$X,[int]$Y,[int]$Width,[int]$Height) {
    if ($X -lt 0 -or $Y -lt 0 -or $Width -lt 1 -or $Height -lt 1 -or
        $X+$Width -gt $Image.Width -or $Y+$Height -gt $Image.Height){
        throw 'canvas outside verified image'
    }
    $sha=[IncrementalHash]::CreateHash([HashAlgorithmName]::SHA256)
    try {
        $region=[Rectangle]::new($X,$Y,$Width,$Height)
        $data=$Image.LockBits($region,[ImageLockMode]::ReadOnly,[PixelFormat]::Format32bppArgb)
        try {
            if ([Math]::Abs($data.Stride) -lt $Width*4){throw 'invalid screen stride'}
            $row=[byte[]]::new($Width*4)
            for($index=0;$index -lt $Height;++$index) {
                [Runtime.InteropServices.Marshal]::Copy([IntPtr]::Add($data.Scan0,($index*$data.Stride)),$row,0,$row.Length)
                $sha.AppendData($row)
            }
            return [Convert]::ToHexString($sha.GetHashAndReset())
        } finally {$Image.UnlockBits($data)}
    } finally {$sha.Dispose()}
}

function Test-CanvasDigest {
    $image=[Bitmap]::new(17,13,[PixelFormat]::Format32bppArgb)
    try {
        $image.SetPixel(6,8,[Color]::FromArgb(255,129,67,36))
        $image.SetPixel(3,5,[Color]::Red)
        $bytes=[byte[]]::new(7*5*4)
        [Array]::Copy([byte[]](36,67,129,255),0,$bytes,(3*7+2)*4,4)
        $reference=[Convert]::ToHexString([SHA256]::HashData($bytes))
        if ((Get-CanvasDigest $image 4 5 7 5) -cne $reference -or
            (Get-CanvasDigest $image 3 5 7 5) -ceq $reference){throw 'canvas stride control failed'}
    } finally {$image.Dispose()}
}

function Read-PreviewViewport([string]$Label){
    $script:stage="$tag/$scenario/$Label"
    Confirm-OutputProfile
    if ((Wait-Window $editorTitle) -ne $editor -or [Desktop]::GetDpiForWindow($editor) -ne $dpiValue){
        throw 'editor owner or display changed'
    }
    $rect=[Desktop]::Client($app.Id,$editor)
    [Desktop]::Move(($rect.Left+40),($rect.Top+18))
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $view=Wait-Controls $editor @('picture-stage','picture-zoom-reset','picture-undo','picture-redo','picture-dimensions')
        if (!$view.ContainsKey('picture-feedback') -and !$view.ContainsKey('picture-output-cancel')){break}
        if ($clock.ElapsedMilliseconds -gt 4800){throw 'temporary feedback did not retire'}
        [Threading.Thread]::Sleep(50)
    }while ($true)
    $scale=$view['picture-zoom-reset'].name
    if ($scale -cnotmatch '^\d{3,4}(?:[.,]\d{1,2})?%$' -or
        $view['picture-dimensions'].name -cne '400 × 240 px' -or
        $view['picture-undo'].enabled -or $view['picture-redo'].enabled){throw 'unexpected editor document'}
    $zoom=[double]::Parse($scale.TrimEnd('%').Replace(',','.'),[Globalization.CultureInfo]::InvariantCulture)
    $canvas=$view['picture-stage']
    $x=[int]$canvas.x+12
    $y=[int]$canvas.y+12
    $width=[int]$canvas.width-24
    $height=[int]$canvas.height-24
    if ($x -lt 0 -or $y -lt 0 -or $width -lt 200 -or $height -lt 100 -or
        $x+$width -gt $rect.Width -or $y+$height -gt $rect.Height -or
        $zoom*4 -le $canvas.width -or $zoom*2.4 -le $canvas.height){throw 'image does not overfill both axes'}
    [Threading.Thread]::Sleep(180)
    $stem="$tag-viewport-$Label"
    $frame=Save-Client $editor $stem
    $blue=$frame.CountRegion('3B6BD8',6,$x,$y,$width,$height)
    $green=$frame.CountRegion('1FA688',6,$x,$y,$width,$height)
    if ($blue -lt 1500 -or $green -lt 1500){throw 'wrong viewport colors'}
    $file=Join-Path $evidence "$stem.png"
    if (![Lexift.Installation.Native]::Inspect($file,$false)){throw 'screen readback missing'}
    $image=[Bitmap]::new($file)
    try { $hash=Get-CanvasDigest $image $x $y $width $height }
    finally { $image.Dispose() }
    Write-Record 'checks.jsonl' @{test=$stage;zoom=$zoom;screen_bgra=$hash;pixels=$width*$height;
        region=@($x,$y,$width,$height);blue=$blue;green=$green}
    return @{layout="$x,$y,$width,$height,$scale";hash=$hash;blue=$blue;green=$green}
}

function Test-PreviewViewport {
    $scenario='viewport'
    $script:stage="$tag/$scenario/zoom"
    Confirm-OutputProfile
    [Desktop]::Place($app.Id,$editor,$display,856,622)
    [Threading.Thread]::Sleep(160)
    $canvas=(Wait-PictureReady $editor '400 × 240 px')['picture-stage']
    $box=[Desktop]::Client($app.Id,$editor)
    $x=[int]($box.Left+$canvas.x+$canvas.width/2)
    $y=[int]($box.Top+$canvas.y+$canvas.height/2)
    foreach($n in 8,2){[Desktop]::Wheel($app.Id,$editor,$x,$y,$n)}
    [Threading.Thread]::Sleep(290)
    $centered=Read-PreviewViewport 'center'
    [Desktop]::Drag($app.Id,$editor,($x-120),($y-55),96,52)
    $panned=Read-PreviewViewport 'panned'
    if ($panned.layout -cne $centered.layout -or $panned.hash -ceq $centered.hash -or
        [Math]::Abs($panned.blue-$centered.blue)+[Math]::Abs($panned.green-$centered.green) -lt 3000){
        throw 'pan negative control did not move the source'
    }
    $output=Join-Path $directory 'output.png'
    foreach($op in 'cancel','close','retry'){
        Open-Preview
        Set-PreviewInput 'picture-save-width' '200'
        [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
        switch ($op) {
            cancel {Send-Key $dialog 27}
            close {[Desktop]::Close($app.Id,$dialog)}
            retry {
                Set-OutputMarker 'save-fault' 'publish'
                Invoke-Preview 'picture-save-submit'
                [void](Wait-Preview 'picture-save-status' -Name $(if($zh){'无法保存图片'}else{"Couldn’t save the image"}))
                if ([IO.Path]::Exists($output)){throw 'failed publication left output'}
                [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
                Set-OutputMarker 'save-fault' 'normal'
                Invoke-Preview 'picture-save-submit'
            }
        }
        Wait-Editor
        if ($op -eq 'retry'){
            Assert-OutputPng 'half'
        }elseif([IO.Path]::Exists($output)){throw 'cancelled preview left output'}
        $after=Read-PreviewViewport $op
        if ($after.layout -cne $panned.layout -or $after.hash -cne $panned.hash){
            throw 'preview changed the editor viewport'
        }
    }
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";pan_negative=$true;restored=3;output_width=200;original_width=400}
}

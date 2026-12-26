using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Save-SyntheticOutput {
    param([IntPtr]$Editor,[ValidateSet('crop','ink')][string]$Name,[switch]$PinWindow)
    Confirm-PictureFixture
    if ($PinWindow){
        if ((Wait-Window $pinTitle) -ne $Editor -or [Pin]::Passive($app.Id,$Editor) -or
            [Desktop]::GetForegroundWindow() -ne $Editor){throw 'lost edit role'}
        # After the first save, Ctrl+S preserves the previous destination.
        # Use the active pin's Save As chord to keep both original outputs.
        if ($Name -eq 'ink'){Send-Key $Editor 83 17}else{[Pin]::SavePinAs($app.Id,$Editor)}
    }else{
        [Pin]::SaveAs($app.Id,$Editor)
    }
    $dialog=Wait-Window $saveTitle
    if ([Native]::Inspect((Join-Path $directory "$Name.png"),$false)){throw 'owned image already exists'}
    [void](Wait-Controls $dialog @('picture-save-name','picture-save-submit'))
    Invoke-Control $dialog 'picture-save-name'
    Send-Key $dialog 65 17
    [Desktop]::Unicode($app.Id,$dialog,"$Name.png")
    [Threading.Thread]::Sleep(150)
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    $returnTitle=if ($PinWindow){$pinTitle}else{$editorTitle}
    if ((Wait-Window $returnTitle) -ne $Editor){throw 'wrong save owner'}
    $path=Join-Path $directory "$Name.png"
    if (-not [Native]::Inspect($path,$false) -or [IO.FileInfo]::new($path).Length -gt 2000000){throw 'missing controlled image'}
    return [Drawing.Bitmap]::new($path)
}
function Test-CropOutput {
    param([IntPtr]$Editor)
    $script:stage="$tag/crop-resize-edge"
    $canvas=(Wait-Controls $Editor @('picture-stage','picture-crop-apply'))['picture-stage']
    $bounds=[Desktop]::Client($app.Id,$Editor)
    $x=[int]($bounds.Left+$canvas.x+$canvas.width/2)-200
    $y=[int]($bounds.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Drag($app.Id,$Editor,$x,$y,80,0)
    Save-PictureFrame $Editor 'crop-adjusted'
    Invoke-Control $Editor 'picture-crop-apply'
    Wait-Absent $Editor @('picture-crop-apply')
    $dims=(Wait-Controls $Editor @('picture-dimensions'))['picture-dimensions'].name
    if ($dims -notmatch '^(\d+) × 240 px$'){throw 'cropped height'}
    $w=[int]$Matches[1]
    if ([Math]::Abs($w-320) -gt 2){throw 'cropped width'}
    $script:stage="$tag/crop-verify"
    $crop=Save-SyntheticOutput $Editor 'crop'
    Assert-CropResult $crop $w
    Send-Key $Editor 90 17
    [void](Wait-PictureReady $Editor '400 × 240 px')
    Invoke-Control $Editor 'picture-crop'
    [void](Wait-Controls $Editor @('picture-crop-apply'))
}
function Test-AnnotationOutput {
    param([IntPtr]$Editor)
    $script:stage="$tag/annotation-verify"
    $image=Save-SyntheticOutput $Editor 'ink'
    $plain=[Drawing.Bitmap]::new((Join-Path $directory 'output.png'))
    $changed=0
    $onStroke=0
    try {
        if ($image.Width -ne 200 -or $image.Height -ne 120){throw 'annotation dimensions'}
        for ($y=0;$y -lt 120;++$y){
            for ($x=0;$x -lt 200;++$x) {
                $pixel=$image.GetPixel($x,$y)
                if ($pixel.ToArgb() -eq $plain.GetPixel($x,$y).ToArgb()){continue}
                ++$changed
                if ($x -lt 35 -or $x -gt 157 -or [Math]::Abs($y-36-($x-44)*50/104) -gt 8){throw 'annotation outside stroke footprint'}
                if ($pixel.A -eq 255 -and $pixel.R -gt 190 -and $pixel.B -lt 95 -and $pixel.G -lt 110){++$onStroke}
            }
        }
    } finally {$image.Dispose();$plain.Dispose()}
    if ($changed -lt 360 -or $onStroke -lt 280){throw 'annotation pixels missing'}
    Write-Record 'checks.jsonl' @{test=$stage;decoder='GDI+';verified_pixels=24000;changed=$changed;opaque_red=$onStroke}
    Send-Key $Editor 90 17
    [Threading.Thread]::Sleep(120)
}

function Assert-CropResult([Drawing.Bitmap]$Crop,[int]$W) {
    $source=[Drawing.Bitmap]::new((Join-Path $directory 'fixture.png'))
    try {
        if ($crop.Width -ne $w -or $crop.Height -ne 240){throw 'crop output size'}
        for ($y=0;$y -lt 240;++$y){
            for ($x=0;$x -lt $w;++$x) {
                if ($crop.GetPixel($x,$y).ToArgb() -ne $source.GetPixel($x+400-$w,$y).ToArgb()){throw 'full crop mismatch'}
            }
        }
    } finally {$source.Dispose();$crop.Dispose()}
    Write-Record 'checks.jsonl' @{test=$stage;decoder='GDI+';width=$w;height=240;verified_pixels=($w*240)}
}

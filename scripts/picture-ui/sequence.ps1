#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Read-FirstStroke([string]$Path) {
    $image=[Drawing.Bitmap]::new($Path)
    try {
        if ($image.Width -ne 400 -or $image.Height -ne 240){throw 'sequence ink dimensions'}
        $all=[Drawing.Rectangle]::new(0,0,400,240)
        $locked=$image.LockBits($all,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
        try {
            if ($locked.Stride -ne 1600){throw 'sequence ink dimensions'}
            $bytes=[byte[]]::new(384000)
            [Runtime.InteropServices.Marshal]::Copy($locked.Scan0,$bytes,0,$bytes.Length)
        } finally {$image.UnlockBits($locked)}
    } finally {$image.Dispose()}
    $out=Join-Path $directory 'sequence-stroke.bgra'
    $stream=[IO.File]::Open($out,'CreateNew','ReadWrite','Read')
    try {
        $stream.Write($bytes,0,$bytes.Length)
        $stream.Flush($true)
        $proof=[Native]::FileIdentity($stream.SafeFileHandle)
    } finally {$stream.Dispose()}
    if (!$proof -or [Native]::Inspect($out,$false) -cne $proof){throw 'sequence fixture changed'}
}

function Save-EditStep([int]$Index,[int]$Level) {
    $script:stage="$tag/frame-$Index"
    Confirm-PictureFixture
    if ($identity -cnotmatch '^p(en|zh)(96|120)-[a-f0-9]{32}$' -or
        $directory -cne (Join-Path $root "target/m3/profiles/$identity") -or
        $Index -notin (0..15) -or $Level -notin (0..5)){throw 'sequence fixture changed'}
    $size=switch ($Level) {
        0 {'400 × 240 px'}
        1 {'400 × 240 px'}
        2 {"$cut × 240 px"}
        5 {"120 × $([int][Math]::Ceiling($cut/2)) px"}
        default {"240 × $cut px"}
    }
    $wantUndo=$Level -gt 0
    $wantRedo=$Index -ge 5 -and $Index -lt 14
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        $view=Wait-PictureReady $editor $size
        if ($view['picture-undo'].enabled -eq $wantUndo -and $view['picture-redo'].enabled -eq $wantRedo) {break}
        if ($watch.ElapsedMilliseconds -gt 2200){throw 'sequence undo state'}
        [Threading.Thread]::Sleep(28)
    } while ($true)
    $path=Join-Path $directory 'copied.png'
    $kept=Join-Path $directory "sequence-$Index.png"
    if ([Native]::Inspect($path,$false) -or [Native]::Inspect($kept,$false)){throw 'sequence fixture changed'}
    Send-Key $editor 67 17
    $watch.Restart()
    do {
        $token=[Native]::Inspect($path,$false)
        if ($token){break}
        if ($watch.ElapsedMilliseconds -gt 3000){throw 'sequence output missing'}
        [Threading.Thread]::Sleep(20)
    } while ($true)
    Confirm-PictureFixture
    if ([Native]::Inspect($path,$false) -cne $token -or [IO.FileInfo]::new($path).Length -gt 2000000) {
        throw 'sequence fixture changed'
    }
    Move-Item -LiteralPath $path -Destination $kept
    if ([Native]::Inspect($kept,$false) -cne $token){throw 'sequence fixture changed'}
    if ($Index -eq 0){Read-FirstStroke $kept}
    [Threading.Thread]::Sleep(110)
    $again=Wait-PictureReady $editor $size
    if ($again['picture-undo'].enabled -ne $wantUndo -or $again['picture-redo'].enabled -ne $wantRedo) {
        throw 'sequence copy changed history'
    }
    Write-Record 'checks.jsonl' @{test=$stage;frame=$Index;state=$Level;undo=$wantUndo;redo=$wantRedo}
}

function Test-EditSequence {
    $script:stage="$tag/ink"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    [Desktop]::Place($app.Id,$editor,$display,952,644)
    [Threading.Thread]::Sleep(175)
    Invoke-Control $editor 'picture-annotate'
    $tree=Wait-Controls $editor @('picture-stage','anno-rectangle')
    if ($tree['anno-rectangle'].selected -ne $true){Invoke-Control $editor 'anno-rectangle'}
    Set-InkWidth $editor 12
    $box=[Desktop]::Client($app.Id,$editor)
    $canvas=(Wait-Controls $editor @('picture-stage'))['picture-stage']
    $x=[int]($box.Left+$canvas.x+$canvas.width/2)
    $y=[int]($box.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Drag($app.Id,$editor,($x-100),($y-65),200,130)
    [Threading.Thread]::Sleep(170)
    $cut=0
    Save-EditStep 0 1

    $script:stage="$tag/crop"
    Invoke-Control $editor 'picture-crop'
    $canvas=(Wait-Controls $editor @('picture-stage','picture-crop-apply'))['picture-stage']
    $x=[int]($box.Left+$canvas.x+$canvas.width/2)-200
    $y=[int]($box.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Drag($app.Id,$editor,$x,$y,80,0)
    Invoke-Control $editor 'picture-crop-apply'
    Wait-Absent $editor @('picture-crop-apply')
    [Threading.Thread]::Sleep(175)
    $size=(Wait-Controls $editor @('picture-dimensions'))['picture-dimensions'].name
    if ($size -notmatch '^(\d+) × 240 px$'){throw 'sequence crop changed height'}
    $cut=[int]$Matches[1]
    if ($cut -notin (318..322)){throw 'sequence crop missed the edge'}
    Save-EditStep 1 2
    Invoke-Control $editor 'picture-rotate-right'
    Save-EditStep 2 3

    $script:stage="$tag/invert"
    $adjust=if ($zh){'调整颜色'}else{'Adjust colors'}
    $invert=if ($zh){'反色'}else{'Invert colors'}
    Send-Key $editor 121 16
    $row=Get-EditorMenuItem $adjust
    [Desktop]::Move($row.x,$row.y)
    $item=Get-EditorMenuItem $invert
    [Desktop]::Click($app.Id,$editor,$item.x,$item.y)
    Get-EditorMenuItem $adjust -Absent
    [Threading.Thread]::Sleep(175)
    Save-EditStep 3 4

    $script:stage="$tag/scale"
    Invoke-Control $editor 'picture-resize'
    [void](Wait-Controls $editor @('picture-size-apply','picture-width','picture-height'))
    Send-Key $editor 65 17
    [Desktop]::Unicode($app.Id,$editor,'120')
    [Threading.Thread]::Sleep(150)
    Invoke-Control $editor 'picture-size-apply'
    Save-EditStep 4 5
    foreach ($step in 1..5) {
        Send-Key $editor 90 17
        Save-EditStep ($step+4) (5-$step)
    }
    foreach ($step in 1..5) {
        Send-Key $editor 89 17
        Save-EditStep ($step+9) $step
    }

    $script:stage="$tag/hit"
    Send-Key $editor 48 17
    $view=Wait-EditorScale '100%'
    if (!$view.ContainsKey('anno-rectangle')){Invoke-Control $editor 'picture-annotate'}
    $tree=Wait-Controls $editor @('picture-stage','anno-rectangle')
    if ($tree['anno-rectangle'].selected -ne $true){Invoke-Control $editor 'anno-rectangle'}
    [Threading.Thread]::Sleep(160)
    $canvas=(Wait-Controls $editor @('picture-stage'))['picture-stage']
    # The original top edge, y=55, is now on the right at (240-55)/2.
    $x=[int]($box.Left+$canvas.x+$canvas.width/2+32)
    $y=[int]($box.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Click($app.Id,$editor,$x,$y)
    [Threading.Thread]::Sleep(170)
    if (!(Wait-Controls $editor @('anno-delete'))['anno-delete'].enabled){throw 'sequence transformed hit failed'}
    Wait-Window 'Lexift Next' -Closed
    Save-PictureFrame $editor 'selection'
    Save-EditStep 15 5
    $script:stage="$tag/pixels"
    $result=python -I -B $oracle $identity $cut | ConvertFrom-Json
    if ($LASTEXITCODE -or $result.frames -ne 16){throw 'sequence pixels changed'}
    Write-Record 'checks.jsonl' @{test=$stage;cut=$cut;frames=$result.frames;compared=$result.pixels;
        ink=$result.changed;rgba=$result.rgba;clipboard=$false}
    [Desktop]::Close($app.Id,$editor)
    $tree=Wait-Controls $editor @('picture-modal','picture-save-close')
    $discard=if ($tree.ContainsKey('picture-discard')){'picture-discard'}else{'dialog-ok'}
    Invoke-Control $editor $discard
    Wait-Window $editorTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
}

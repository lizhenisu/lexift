using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Test-Editor {
    $script:stage="$tag/initial"
    $editor=Wait-Window $editorTitle
    if (-not [Pin]::Editor($app.Id,$editor)){throw 'editor role'}
    $controls=Wait-PictureReady $editor '400 × 240 px'
    if ([Desktop]::GetDpiForWindow($editor) -ne $dpiValue -or !$display.Work.Contains([Desktop]::Client($app.Id,$editor))) {
        throw 'initial monitor'
    }
    Write-Record 'checks.jsonl' @{test=$stage;opened_ms=$timer.ElapsedMilliseconds;taskbar=$true;dpi=$dpiValue}
    if ($controls['picture-undo'].enabled -or $controls['picture-redo'].enabled){throw 'new document history'}
    Save-PictureFrame $editor 'initial' -Colors
    [Desktop]::MinimizeAndRestore($app.Id,$editor)
    [void](Wait-Window $editorTitle)
    $script:stage="$tag/narrow"
    [Desktop]::Place($app.Id,$editor,$display,494,392)
    [Threading.Thread]::Sleep(145)
    $tree=Wait-Controls $editor @('picture-more','picture-crop','picture-annotate','picture-save')
    if ($tree['picture-save'].name -cne $(if($zh){'保存'}else{'Save'})){throw 'localized save'}
    foreach ($id in 'picture-crop','picture-annotate','picture-more','picture-save') {
        $button=$tree[$id]
        if ($button.width -lt $display.Scale(23) -or $button.x -lt 0 -or
            ($button.x+$button.width) -gt [Desktop]::Client($app.Id,$editor).Width){throw 'narrow header'}
    }
    Save-PictureFrame $editor 'compact'
    [Desktop]::Place($app.Id,$editor,$display,952,644)
    [Threading.Thread]::Sleep(165)
    $script:stage="$tag/zoom"
    Invoke-Control $editor 'picture-zoom-in'
    Send-Key $editor 48 17
    [void](Wait-PictureReady $editor '400 × 240 px')
    $script:stage="$tag/turn"
    $trigger=(Wait-Controls $editor @('picture-rotate-right'))['picture-rotate-right']
    $box=[Desktop]::Client($app.Id,$editor)
    [Desktop]::Move(($box.Left+$trigger.x+$trigger.width/2),($box.Top+$trigger.y+$trigger.height/2))
    [Threading.Thread]::Sleep(65)
    $hit=[Pin]::Hit($app.Id,$editor,($box.Left+$trigger.x+$trigger.width/2),($box.Top+$trigger.y+$trigger.height/2))
    Write-Record 'checks.jsonl' @{test=$stage;hit=$hit;x=$trigger.x;y=$trigger.y}
    Invoke-Control $editor 'picture-rotate-right'
    [void](Wait-PictureReady $editor '240 × 400 px')
    Save-PictureFrame $editor 'rotation' -Colors -Turned
    Send-Key $editor 90 17
    [void](Wait-PictureReady $editor '400 × 240 px')
    Send-Key $editor 89 17
    [void](Wait-PictureReady $editor '240 × 400 px')
    $script:stage="$tag/copy"
    Send-Key $editor 67 17
    Assert-FixturePixels 'copied' 'rotate'
    Wait-Window 'Lexift Next' -Closed
    [void](Wait-Window $editorTitle)
    Send-Key $editor 90 17
    [void](Wait-PictureReady $editor '400 × 240 px')
    $script:stage="$tag/crop-draft"
    Invoke-Control $editor 'picture-crop'
    [void](Wait-Controls $editor @('picture-crop-reset','picture-crop-apply','picture-crop-size'))
    Save-PictureFrame $editor 'crop'
    if ($Deep){Test-CropOutput $editor}
    Send-Key $editor 27
    Wait-Absent $editor @('picture-crop-apply')
    $script:stage="$tag/resize"
    Invoke-Control $editor 'picture-resize'
    [void](Wait-Controls $editor @('picture-width','picture-height','picture-size-apply'))
    Send-Key $editor 65 17
    [Desktop]::Unicode($app.Id,$editor,'200')
    [Threading.Thread]::Sleep(120)
    Save-PictureFrame $editor 'resize'
    Invoke-Control $editor 'picture-size-apply'
    [void](Wait-PictureReady $editor '200 × 120 px')
    $script:stage="$tag/save-preview"
    [Pin]::SaveAs($app.Id,$editor)
    $dialog=Wait-Window $saveTitle
    $form=Wait-Controls $dialog @('picture-save-dimensions','picture-save-png','picture-save-jpeg','picture-save-submit')
    if ($form['picture-save-dimensions'].name -cne '200 × 120 px'){throw 'save preview dimensions'}
    Save-PictureFrame $dialog 'save-png'
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    Assert-FixturePixels 'output' 'resize'
    Assert-FixturePixels 'fixture' 'source'
    $script:stage="$tag/replace-cancel"
    [void](Wait-Window $editorTitle)
    Send-Key $editor 83 17
    $dialog=Wait-Window $saveTitle
    $form=Wait-Controls $dialog @('picture-save-status','picture-save-submit')
    if ($form['picture-save-submit'].name -cne $(if($zh){'替换文件'}else{'Replace file'})){throw 'replacement not confirmed'}
    Save-PictureFrame $dialog 'replace'
    Send-Key $dialog 27
    [Threading.Thread]::Sleep(100)
    if ([Desktop]::Find($app.Id,$saveTitle) -eq [IntPtr]::Zero){throw 'replace should return to preview'}
    Send-Key $dialog 27
    Wait-Window $saveTitle -Closed
    Assert-FixturePixels 'output' 'resize'
    $script:stage="$tag/jpeg"
    [void](Wait-Window $editorTitle)
    [Pin]::SaveAs($app.Id,$editor)
    $dialog=Wait-Window $saveTitle
    Invoke-Control $dialog 'picture-save-jpeg'
    Save-PictureFrame $dialog 'save-jpg'
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    Assert-Jpeg
    [void](Wait-Window $editorTitle)
    $script:stage="$tag/drawn-annotation"
    $ack=[Diagnostics.Stopwatch]::StartNew()
    do {
        $actions=Wait-Controls $editor @('picture-annotate','picture-dimensions')
        if ($actions['picture-annotate'].enabled -and $actions['picture-dimensions'].name -ceq '200 × 120 px'){break}
        if ($ack.ElapsedMilliseconds -gt 3100){throw 'save completion still pending'}
        [Threading.Thread]::Sleep(18)
    }while($true)
    Invoke-Control $editor 'picture-annotate'
    $controls=Wait-Controls $editor @('picture-stage','anno-pencil')
    if ($controls['anno-pencil'].selected -eq $false){Invoke-Control $editor 'anno-pencil'}
    $bounds=[Desktop]::Client($app.Id,$editor)
    $canvas=$controls['picture-stage']
    $x=[int]($bounds.Left+$canvas.x+$canvas.width/2)
    $y=[int]($bounds.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Drag($app.Id,$editor,($x-56),($y-24),104,50)
    Save-PictureFrame $editor 'annotated'
    if ($Deep){Test-AnnotationOutput $editor}
    $script:stage="$tag/close"
    [Desktop]::Close($app.Id,$editor)
    [void](Wait-Controls $editor @('picture-modal','picture-save-close'))
    Save-PictureFrame $editor 'unsaved'
    Send-Key $editor 27
    Wait-Absent $editor @('picture-modal')
    [Desktop]::Close($app.Id,$editor)
    $tree=Wait-Controls $editor @('picture-modal','picture-save-close')
    $discard=if ($tree.ContainsKey('picture-discard')){'picture-discard'}else{'dialog-ok'}
    Invoke-Control $editor $discard
    Wait-Window $editorTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
}

function Assert-Jpeg {
    Confirm-PictureFixture
    $path=Join-Path $directory 'output.jpg'
    if (-not [Native]::Inspect($path,$false) -or [IO.FileInfo]::new($path).Length -gt 2000000){throw 'missing JPEG'}
    $bitmap=[Drawing.Bitmap]::new($path)
    try {
        if ($bitmap.RawFormat.Guid -ne [Drawing.Imaging.ImageFormat]::Jpeg.Guid -or
            $bitmap.Width -ne 200 -or $bitmap.Height -ne 120){throw 'JPEG type or dimensions'}
        foreach ($sample in @(@(30,40,59,107,216),@(100,60,255,255,255),@(169,54,31,166,136),@(161,10,244,178,69),@(4,50,255,127,255))) {
            $pixel=$bitmap.GetPixel($sample[0],$sample[1])
            if ($pixel.A -ne 255 -or [Math]::Abs($pixel.R-$sample[2]) -gt 9 -or
                [Math]::Abs($pixel.G-$sample[3]) -gt 9 -or [Math]::Abs($pixel.B-$sample[4]) -gt 9){throw 'JPEG white alpha composition'}
        }
    } finally { $bitmap.Dispose() }
    Write-Record 'checks.jsonl' @{test=$stage;format='JPEG';independent='GDI+';samples=5;width=200;height=120}
}

function Test-PictureAppearance {
    $script:stage="$tag/appearance"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    if([Desktop]::GetDpiForWindow($editor) -ne $dpiValue -or ![Pin]::Editor($app.Id,$editor)){throw 'editor role or display'}
    $tree=Wait-Controls $editor @('picture-save','picture-quick-options')
    if ($tree['picture-save'].name -cne $(if($zh){'保存'}else{'Save'})){throw 'save language'}
    $colors=@{
        lavender=@('7154bf','bca6ff');lake=@('1668ac','82c3ff');teal=@('00796b','59d4be')
        amber=@('ae5612','ffb26c');rose=@('b53b6b','ff96ba');graphite=@('555965','bfc3d0')
    }
    # Wait past the compositor's opening animation, which scales and blends
    # the entire client. Retain the exact color tolerance and button bounds.
    [Threading.Thread]::Sleep(265)
    [void][Desktop]::DwmFlush()
    $tree=Wait-Controls $editor @('picture-save')
    $sample=Save-Client $editor $tag
    $area=$tree['picture-save']
    $count=@()
    foreach($rgb in $colors[$accent]){
        $count+=$sample.CountRegion($rgb,5,$area.x,$area.y,$area.width,$area.height)
    }
    Write-Record 'checks.jsonl' @{test=$stage;theme=$theme;accent=$accent;pixels=$count}
    if(($theme -ne 'dark' -and $count[0] -lt 130 -and ($theme -ne 'system' -or $count[1] -lt 130)) -or
        ($theme -eq 'dark' -and $count[1] -lt 130)){throw 'missing accent on save action'}
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
}

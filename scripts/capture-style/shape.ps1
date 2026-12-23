using namespace Lexift.Appearance
using namespace System.Drawing

function Add-StyleContour([int[][]]$Points) {
    $c=$desktopSource.Current
    foreach ($p in $Points){
        [Lexift.Appearance.Desktop]::Click($app.Id,$hw,($c.X+$p[0]),($c.Y+$p[1]))
        [Threading.Thread]::Sleep(145)
    }
    Send-Key $hw 13
    [void](Wait-Controls $hw @('anno-copy','anno-save','capture-size','capture-remove'))
}

function Test-ShapedSave {
    $scenario='shaped'
    $script:stage="$scale-shaped-edit"
    $script:pair=Open-Screen $scale
    $script:hw=$pair.main
    Invoke-Control $hw 'capture-polygon'
    [Threading.Thread]::Sleep(165)
    Add-StyleContour @(@(350,280),@(750,280),@(350,540))
    Invoke-Control $hw 'capture-remove'
    [Threading.Thread]::Sleep(165)
    Add-StyleContour @(@(395,330),@(475,330),@(395,405))
    [void](Wait-Style 'style-toggle' -Gone)
    $size=(Wait-Style 'capture-size').name
    if ($size -notmatch '^(\d+) × (\d+)$'){throw 'missing shape dimensions'}
    $w,$h=[int]$Matches[1],[int]$Matches[2]
    if ([Math]::Abs($w-400) -gt 10 -or [Math]::Abs($h-260) -gt 10){throw 'wrong bounds'}
    Save-Client $hw "$scale-shaped-edit"|Out-Null
    Send-Key $hw 67 17
    Wait-RegionClosed $pair
    $script:stage="$scale-shaped-copy"
    $image=Read-Frame 'capture-copy.png' $w $h
    try {
        Assert-Frame $image $desktopSource.Current.Color -Triangle
        if ($image.GetPixel(30,30).A -ne 255 -or $image.GetPixel(64,66).A -ne 0 -or
            $image.GetPixel(($w-35),($h-35)).A -ne 0){throw 'shape selection lost the subtracted hole'}
        $out=Join-Path $directory 'output.png'
        foreach ($action in 'cancel','save'){
            $script:stage="$scale-shaped-recall-$action"
            $script:pair=Open-Screen $scale
            $script:hw=$pair.main
            Send-Key $hw 82
            [void](Wait-Controls $hw @('anno-save','capture-remove','capture-size'))
            if ((Wait-Style 'capture-size').name -cne $size){throw 'history restored different geometry'}
            [void](Wait-Style 'style-toggle' -Gone)
            Send-Key $hw 83 17
            $dialog=Wait-Window $saveTitle
            $tree=Wait-Controls $dialog @('picture-save-dimensions','picture-save-png','picture-save-submit')
            if ($tree.ContainsKey('picture-save-jpeg') -or $tree['picture-save-dimensions'].name -cne "$size px"){
                throw 'shape preview exposed JPEG or wrong dimensions'
            }
            if ([Lexift.Appearance.Desktop]::Owned($app.Id,$pair.main) -or [Lexift.Appearance.Desktop]::Owned($app.Id,$pair.second)){
                throw 'frozen canvas still visible'
            }
            Save-Client $dialog "$scale-shaped-preview-$action"|Out-Null
            if ([IO.File]::Exists($out)){throw 'premature output'}
            if ($action -eq 'cancel'){Send-Key $dialog 27}else{Invoke-Control $dialog 'picture-save-submit'}
            Wait-Window $saveTitle -Closed
            Wait-RegionClosed $pair
            if ($action -eq 'cancel' -and [IO.File]::Exists($out)){throw 'cancelled output'}
        }
        $script:stage="$scale-shaped-png"
        $saved=Read-Frame 'output.png' $w $h
        try{
            if ($saved.RawFormat.Guid -ne [Imaging.ImageFormat]::Png.Guid){throw 'not PNG'}
            $partial=0
            for ($row=0;$row -lt $h;++$row){
                for ($col=0;$col -lt $w;++$col){
                    $p=$saved.GetPixel($col,$row)
                    if ($p.ToArgb() -ne $image.GetPixel($col,$row).ToArgb()){throw 'shape differs after recall'}
                    if ($p.A -gt 0 -and $p.A -lt 255){++$partial}
                }
            }
            if ($partial -lt 15){throw 'antialiasing lost'}
            Write-Record 'pixels.jsonl' @{test=$stage;count=$w*$h;channels=4;partial=$partial;hole=$true;png_only=$true;cancelled_before_retry=$true}
            Test-ShapeHistory $saved
        }finally{$saved.Dispose()}
    }finally{$image.Dispose()}
}

# No history fixture marker. Only successful operations from this capture
# process may supply rows. The cancelled preview must not produce a third one.
function Test-ShapeHistory([Bitmap]$Saved){
    $script:stage="$scale-shaped-history"
    Assert-OcrProfile
    if ([IO.Path]::Exists((Join-Path $directory 'history-fixture'))){throw 'unexpected seeded history'}
    $historyTitle=if ($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $editorTitle=if ($Language -eq 'zh'){'Lexift Next · 图片编辑器'}else{'Lexift Next · Image editor'}
    # The synthetic full-screen source is topmost. Retire it before opening
    # a normal history window so the visibility guard can verify each pixel.
    Stop-OcrSource $desktopSource
    Set-TestFocus
    [Lexift.Appearance.Desktop]::Move(($desktopSource.Current.X+240),($desktopSource.Current.Y+160))
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $script:hw=Wait-Window $historyTitle
    $history=$hw
    [void](Wait-Style 'images-edit')
    if (@($lastTree.Keys|Where-Object {$_ -match '^images-row-\d+$'}).Count -ne 2){throw 'wrong successful output count'}
    Save-Client $history "$scale-history-initial"|Out-Null
    $script:stage="$scale-history-mask-preview"
    Invoke-Style 'images-save'
    $dialog=Wait-Window $saveTitle
    $controls=Wait-Controls $dialog @('picture-save-name','picture-save-png','picture-save-submit','picture-save-dimensions')
    if ($controls.ContainsKey('picture-save-jpeg') -or
        $controls['picture-save-dimensions'].name -cne "$($Saved.Width) × $($Saved.Height) px"){
        throw 'direct save lost the masked image encoding policy'
    }
    Save-Client $dialog "$scale-history-mask-preview"|Out-Null
    Send-Key $dialog 27
    Wait-Window $saveTitle -Closed
    if ((Wait-Window $historyTitle) -ne $history){throw 'masked preview lost its owner'}
    [void](Wait-Style 'images-edit')
    Send-Key $history 13
    $script:stage="$scale-history-editor"
    $editor=Wait-Window $editorTitle
    $controls=Wait-Controls $editor @('picture-dimensions','picture-stage','picture-undo','picture-redo')
    if ($controls['picture-undo'].enabled -or $controls['picture-redo'].enabled -or
        $controls['picture-dimensions'].name -cne "$($Saved.Width) × $($Saved.Height) px"){throw 'restored state differs'}
    Save-Client $editor "$scale-history-editor"|Out-Null
    Send-Key $editor 83 17
    $dialog=Wait-Window $saveTitle
    $controls=Wait-Controls $dialog @('picture-save-name','picture-save-png','picture-save-submit')
    if ($controls.ContainsKey('picture-save-jpeg')){throw 'reopened shape exposed JPEG'}
    if ([Lexift.Appearance.Desktop]::Alive($app.Id,$history)){
        throw 'external image output did not retire the browser'
    }
    Invoke-Control $dialog 'picture-save-name'
    Send-Key $dialog 65 17
    [Lexift.Appearance.Desktop]::Unicode($app.Id,$dialog,'history.png')
    [Threading.Thread]::Sleep(100)
    Send-Key $dialog 13
    Wait-Window $saveTitle -Closed
    if ((Wait-Window $editorTitle) -ne $editor){throw 'editor replaced'}
    $script:stage="$scale-history-reopened"
    $copy=Read-Frame 'history.png' $Saved.Width $Saved.Height
    try{
        for($y=0;$y -lt $Saved.Height;++$y){
            for($x=0;$x -lt $Saved.Width;++$x){
                if ($copy.GetPixel($x,$y).ToArgb() -ne $Saved.GetPixel($x,$y).ToArgb()){throw 'edited mask changed'}
            }
        }
    }finally{$copy.Dispose()}
    [Lexift.Appearance.Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    if ([Lexift.Appearance.Desktop]::Find($app.Id,$historyTitle) -ne [IntPtr]::Zero){throw 'unexpected automatic reactivation'}
    Set-TestFocus
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $script:hw=Wait-Window $historyTitle
    $history=$hw
    [void](Wait-Style 'images-edit')
    if (@($lastTree.Keys|Where-Object {$_ -match '^images-row-\d+$'}).Count -ne 2){throw 'existing origin duplicated'}
    Send-Key $history 27
    Wait-Window $historyTitle -Closed
    Write-Record 'pixels.jsonl' @{test=$stage;count=$Saved.Width*$Saved.Height;channels=4;retained_origins=2;reopened=$true}
}

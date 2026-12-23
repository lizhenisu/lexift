using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Confirm-CropFile([string]$File,[int]$Width) {
    Confirm-OutputProfile
    $keyOut=[Native]::Inspect($File,$false)
    $original=Join-Path $directory 'fixture.png'
    $keyIn=[Native]::Inspect($original,$false)
    if (!$keyOut -or !$keyIn -or $keyIn -ceq $keyOut){throw 'invalid crop paths'}
    $inputStream=$stream=$sourceImage=$saved=$snapshot=$null
    try {
        $stream=[IO.File]::Open($File,'Open','Read','Read')
        $inputStream=[IO.File]::Open($original,'Open','Read','Read')
        if ([Native]::FileIdentity($stream.SafeFileHandle) -cne $keyOut -or
            [Native]::FileIdentity($inputStream.SafeFileHandle) -cne $keyIn -or
            $stream.Length -gt 2000000 -or $inputStream.Length -gt 2000000){throw 'crop file changed'}
        $sourceImage=[Drawing.Bitmap]::new($inputStream)
        $saved=[Drawing.Bitmap]::new($stream)
        if ($saved.RawFormat.Guid -ne [Drawing.Imaging.ImageFormat]::Png.Guid -or
            $saved.Width -ne $Width -or $saved.Height -ne 240 -or
            $sourceImage.Width -ne 400 -or $sourceImage.Height -ne 240){throw 'crop dimensions'}
        $partial=0
        $clear=0
        for ($y=0;$y -lt 240;++$y){
            for ($x=0;$x -lt $Width;++$x){
                $actual=$saved.GetPixel($x,$y)
                if ($actual.ToArgb() -ne $sourceImage.GetPixel(($x+400-$Width),$y).ToArgb()){
                    throw 'crop pixel mismatch'
                }
                if (!$actual.A){++$clear}elseif ($actual.A -lt 255){++$partial}
            }
        }
        if ($clear -ne 6400 -or $partial -ne $(if ($Width -eq 400){4800}else{0})){
            throw 'original alpha strip was not restored'
        }
        $saved.Dispose()
        $saved=$null
        $stream.Position=0
        $leaf=[IO.Path]::GetFileName($File)
        $snapshot=[IO.File]::Open((Join-Path $evidence "$tag-$leaf"),'CreateNew','Write','None')
        $stream.CopyTo($snapshot)
        Write-Record 'checks.jsonl' @{test=$stage;decoder='GDI+';width=$Width;height=240
            offset=(400-$Width);verified_pixels=($Width*240);transparent=$clear;partial=$partial}
    } finally {
        foreach ($resource in $snapshot,$saved,$sourceImage,$inputStream,$stream) {
            if ($null -ne $resource){$resource.Dispose()}
        }
    }
}

function Save-HistoryCrop([ValidateSet('cropped','reopened','expanded','redone')][string]$Phase,[int]$Width){
    $script:stage="$tag/$scenario/$Phase"
    $file=Join-Path $directory "$Phase.png"
    if ([IO.Path]::Exists($file)){throw 'crop output collision'}
    Confirm-OutputProfile
    $readout="$Width × 240 px"
    [void](Wait-PictureReady $editor $readout)
    [Pin]::SaveAs($app.Id,$editor)
    $script:dialog=Wait-Window $saveTitle
    [void](Wait-Preview 'picture-save-dimensions' -Name $readout)
    Set-PreviewInput 'picture-save-name' "$Phase.png"
    Send-Key $dialog 13
    Wait-Window $saveTitle -Closed
    if ((Wait-Window $editorTitle) -ne $editor){throw 'crop editor replaced'}
    [void](Wait-PictureReady $editor $readout)
    # Set-PreviewInput reports its own diagnostic stage. The receipt must
    # instead identify which of the four independently decoded files this is.
    $script:stage="$tag/$scenario/$Phase"
    Confirm-CropFile $file $Width
    $receipts[$file]=[Native]::Hash($file)
}

function Test-HistoryCrop {
    $scenario='crop-history'
    $historyTitle=if($zh){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $receipts=@{}
    $script:stage="$tag/$scenario/original"
    if ([IO.Path]::Exists((Join-Path $directory 'history-fixture'))){throw 'unexpected history fixture'}
    Assert-FixturePixels 'fixture' 'source'
    [Desktop]::Place($app.Id,$editor,$display,952,644)
    Send-Key $editor 48 17
    Invoke-Control $editor 'picture-crop'
    [void](Wait-Preview 'picture-crop-size' $editor -Name '400 × 240')
    $canvas=(Wait-Controls $editor @('picture-stage','picture-crop-apply'))['picture-stage']
    $client=[Desktop]::Client($app.Id,$editor)
    $x=[int]($client.Left+$canvas.x+$canvas.width/2)-200
    $y=[int]($client.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Drag($app.Id,$editor,$x,$y,80,0)
    [Threading.Thread]::Sleep(155)
    $selection=(Wait-Preview 'picture-crop-size' $editor)['picture-crop-size'].name
    if ($selection -cnotmatch '^(\d+) × 240$' -or [Math]::Abs([int]$Matches[1]-320) -gt 2){
        throw 'unexpected crop gesture'
    }
    $width=[int]$Matches[1]
    $script:stage="$tag/$scenario/draft"
    Save-PictureFrame $editor 'crop-draft'
    Invoke-Preview 'picture-crop-apply' $editor
    [void](Wait-Preview 'picture-crop-size' $editor -Gone)
    Save-HistoryCrop 'cropped' $width
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    Set-TestFocus
    $script:stage="$tag/$scenario/reopen"
    $history=Open-ImportedHistory $source.Window
    Assert-ImportedRows $history 1 $selection
    Send-Key $history 13
    $script:editor=Wait-Window $editorTitle
    $state=Wait-PictureReady $editor "$selection px"
    if ($state['picture-undo'].enabled -or $state['picture-redo'].enabled){throw 'stale crop history'}
    [Desktop]::Place($app.Id,$editor,$display,952,644)
    foreach ($action in 'cancel','apply') {
        $script:stage="$tag/$scenario/$action"
        Invoke-Preview 'picture-crop' $editor
        [void](Wait-Preview 'picture-crop-size' $editor -Name $selection)
        Invoke-Preview 'picture-crop-reset' $editor
        [void](Wait-Preview 'picture-crop-size' $editor -Name '400 × 240')
        $script:stage="$tag/$scenario/reset-$action"
        Save-PictureFrame $editor "crop-reset-$action"
        Invoke-Preview "picture-crop-$action" $editor
        [void](Wait-Preview 'picture-crop-size' $editor -Gone)
        if ($action -eq 'cancel'){
            $state=Wait-PictureReady $editor "$selection px"
            if ($state['picture-undo'].enabled -or $state['picture-redo'].enabled){throw 'cancel altered crop history'}
            Save-HistoryCrop 'reopened' $width
            if ([Desktop]::Alive($app.Id,$history)){throw 'external output retained old browser'}
        }
    }
    Save-HistoryCrop 'expanded' 400
    Invoke-Preview 'picture-undo' $editor
    $state=Wait-PictureReady $editor "$selection px"
    if ($state['picture-undo'].enabled -or !$state['picture-redo'].enabled){throw 'incorrect crop undo'}
    Invoke-Preview 'picture-redo' $editor
    [void](Wait-PictureReady $editor '400 × 240 px')
    Save-HistoryCrop 'redone' 400
    $history=Open-ImportedHistory
    Assert-ImportedRows $history 1 '400 × 240'
    Send-Key $history 27
    Wait-Window $historyTitle -Closed
    if ((Wait-Window $editorTitle) -ne $editor -or $receipts.Count -ne 4){throw 'output session changed'}
    foreach ($name in $receipts.Keys){
        if ([Native]::Hash($name) -cne $receipts[$name]){throw 'earlier crop modified'}
    }
    $script:stage="$tag/$scenario/source-after"
    Assert-FixturePixels 'fixture' 'source'
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";one_origin=$true;reset_cancelled=$true
        discarded_undo=$true;undo_redo=$true;original_intact=$true;outputs=$receipts.Count}
}

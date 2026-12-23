using namespace Lexift.Appearance
using namespace Lexift.Installation

# No image rows are seeded. Reduce only the history browser's admission
# budget, retaining the production charge function and actual image bytes.
function Test-HistoryBudget {
    $scenario='budget'
    $historyTitle=if($zh){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $script:stage="$tag/$scenario/limit"
    Confirm-OutputProfile
    $marker=Join-Path $directory 'history-fixture'
    $stream=[IO.File]::Open($marker,'CreateNew','Write','None')
    try {
        $stream.Write([Text.Encoding]::ASCII.GetBytes('image-budget'))
        $markers['history-fixture']=[Lexift.Installation.Native]::FileIdentity($stream.SafeFileHandle)
    }finally{$stream.Dispose()}
    Confirm-OutputProfile
    Open-Preview
    Send-Key $dialog 13
    Wait-Editor
    Assert-OutputPng 'history_original'
    $initial=[Lexift.Installation.Native]::Hash((Join-Path $directory 'output.png'))
    [Lexift.Appearance.Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    Set-TestFocus
    $history=Open-ImportedHistory $source.Window
    [void](Wait-Preview 'images-save' $history -Enabled)
    Assert-ImportedRows $history 1
    foreach ($width in 560,200) {
        $script:stage="$tag/$scenario/export-$width"
        Invoke-Preview 'images-save' $history
        $script:dialog=Wait-Window $saveTitle
        [void](Wait-Preview 'picture-save-dimensions' -Name '400 × 240 px')
        $name=if($width -eq 560){'resized.png'}else{'history-half.png'}
        Set-PreviewInput 'picture-save-name' $name
        Set-PreviewInput 'picture-save-width' "$width"
        [void](Wait-Preview 'picture-save-dimensions' -Name "$width × $([int]($width*3/5)) px")
        Invoke-Preview 'picture-save-submit'
        $script:stage="$tag/$scenario/publish-$width"
        Wait-Window $saveTitle -Closed
        if ((Wait-Window $historyTitle) -ne $history){throw 'history owner changed'}
        [void](Wait-Preview 'images-save' $history -Enabled)
        if ($width -eq 560) {
            $copy=if($zh){'图片已保存。历史容量不足，已保留原记录。'}else{'Image saved. History is full, so the previous entry was kept.'}
            [void](Wait-Preview 'images-error' $history -Name $copy)
            Assert-ImportedRows $history 1
            Save-PictureFrame $history 'budget-warning'
            Assert-FixturePixels 'resized' 'enlarge'
            $expanded=[Lexift.Installation.Native]::Hash((Join-Path $directory 'resized.png'))
        }else{
            [void](Wait-Preview 'images-error' $history -Gone)
            Assert-ImportedRows $history 1 '200 × 120'
            Assert-OutputPng 'history_half'
            Save-PictureFrame $history 'budget-recovery'
        }
    }
    Send-Key $history 13
    $script:editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    [Lexift.Appearance.Desktop]::Close($app.Id,$history)
    Wait-Window $historyTitle -Closed
    Confirm-OutputProfile
    if ([Lexift.Installation.Native]::Hash((Join-Path $directory 'output.png')) -cne $initial -or
        [Lexift.Installation.Native]::Hash((Join-Path $directory 'resized.png')) -cne $expanded){
        throw 'another export overwrote a previously verified file'
    }
    Write-Record 'checks.jsonl' @{
        test="$tag/$scenario";injected_limit_bytes=2097152;original_preserved=$true
        oversize_file_pixels=188160;retry_admitted_pixels=24000;editable_pixels=96000
    }
}

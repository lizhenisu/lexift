using namespace Lexift.Appearance
using namespace Lexift.Installation

function Open-LongHistoryRow([string]$Size,[string]$Prior) {
    Assert-OcrProfile
    if ($app.Id -ne $session -or $app.HasExited -or !$desktopSource.Closed -or
        [IO.Path]::Exists((Join-Path $directory 'history-fixture'))){throw 'unexpected long history source'}
    Set-TestFocus
    [Desktop]::Move(($display.Work.Left+230),($display.Work.Top+160))
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $script:hw=Wait-Window $historyTitle
    [void](Wait-Style 'images-edit')
    $tree=Wait-Controls $hw @('images-title','images-edit')
    $ids=@($tree.Keys|Where-Object {$_ -cmatch '^images-row-\d+$'}|Sort-Object {$tree[$_].y})
    $prefix=if($Language -eq 'zh'){'长截图'}else{'Scrolling capture'}
    if ($ids.Count -ne 4 -or !$tree[$ids[0]].selected -or $tree[$ids[0]].offscreen -or
        !$tree[$ids[0]].name.StartsWith("$prefix · $Size · ",[StringComparison]::Ordinal) -or
        ($Prior -and $Prior -cne $ids[0])){throw 'cropped history origin changed'}
    return $ids[0]
}

function Wait-LongCropSize([string]$Id,[string]$Size){
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-OcrProfile
        if ($app.HasExited -or [Desktop]::GetForegroundWindow() -ne $editor -or
            $timer.ElapsedMilliseconds -gt 4500){throw 'long crop state not reached'}
        $info=Wait-Controls $editor @($Id)
        if ($info[$Id].name -ceq $Size -and !$info.ContainsKey('picture-output-cancel')){return}
        [Threading.Thread]::Sleep(35)
    }while($true)
}

function Save-LongCrop([ValidateSet('cut','restored')][string]$Phase,[int]$W,[int]$H) {
    $script:stage="$scale-long-$Phase"
    $leaf="long-$Phase.png"
    if ([IO.Path]::Exists((Join-Path $directory $leaf))){throw 'long crop name collision'}
    Wait-LongCropSize 'picture-dimensions' "$W × $H px"
    # The history editor has no destination. Ctrl+S opens a new preview,
    # separate from the quick saves in the two verified folders.
    Send-Key $editor 83 17
    $dialog=Wait-Window $saveTitle
    $fields=Wait-Controls $dialog @('picture-save-name','picture-save-dimensions','picture-save-submit')
    if ($fields['picture-save-dimensions'].name -cne "$W × $H px" -or
        [Desktop]::Alive($app.Id,$hw)){throw 'long crop owner or original readout changed'}
    Invoke-Control $dialog 'picture-save-name'
    Send-Key $dialog 65 17
    [Desktop]::Unicode($app.Id,$dialog,$leaf)
    [Threading.Thread]::Sleep(110)
    Send-Key $dialog 13
    Wait-Window $saveTitle -Closed
    if ((Wait-Window $editorTitle) -ne $editor){throw 'long crop editor replaced'}
    Wait-LongCropSize 'picture-dimensions' "$W × $H px"
    $result=Read-Frame $leaf $W $H
    $dx=$fullWidth-$W
    $dy=$fullHeight-$H
    try {
        for($y=0;$y -lt $H;++$y){
            for($x=0;$x -lt $W;++$x){
                if ($result.GetPixel($x,$y).ToArgb() -ne $original.GetPixel(($x+$dx),($y+$dy)).ToArgb()){
                    throw 'long crop output changed a source pixel'
                }
            }
        }
    } finally {$result.Dispose()}
    Write-Record 'checks.jsonl' @{test=$stage;offset=@($dx,$dy);extent=@($W,$H);pixels=($W*$H);decoder='GDI+'}
}

function Test-LongHistoryCrop {
    $historyTitle=if($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $fullWidth,$fullHeight=if($horizontal){571,380}else{450,501}
    $w,$h=$fullWidth,$fullHeight
    $id=''
    Assert-OcrProfile
    if (!$published.ContainsKey($longOriginal) -or [Native]::Hash($longOriginal) -cne $published[$longOriginal]){
        throw 'missing verified long crop reference'
    }
    $original=[Drawing.Bitmap]::new($longOriginal)
    try {
        if ($original.Width -ne $fullWidth -or $original.Height -ne $fullHeight){throw 'long capture dimensions changed'}
        foreach ($phase in 'cut','restored'){
            $script:stage="$scale-long-open-$phase"
            $id=Open-LongHistoryRow "$w × $h" $id
            Send-Key $hw 13
            $editor=Wait-Window $editorTitle
            $state=Wait-Controls $editor @('picture-stage','picture-undo','picture-redo','picture-dimensions')
            if ($state['picture-undo'].enabled -or $state['picture-redo'].enabled -or
                $state['picture-dimensions'].name -cne "$w × $h px"){throw 'long crop undo baseline'}
            [Desktop]::Place($app.Id,$editor,$display,960,720)
            Send-Key $editor 48 17
            Invoke-Control $editor 'picture-crop'
            Wait-LongCropSize 'picture-crop-size' "$w × $h"
            if ($phase -eq 'cut'){
                $canvas=(Wait-Controls $editor @('picture-stage','picture-crop-apply'))['picture-stage']
                $client=[Desktop]::Client($app.Id,$editor)
                $x=[int]($client.Left+$canvas.x+$canvas.width/2)
                $y=[int]($client.Top+$canvas.y+$canvas.height/2)
                if ($horizontal){[Desktop]::Drag($app.Id,$editor,($x-[int]($w/2)),$y,80,0)}
                else{[Desktop]::Drag($app.Id,$editor,$x,($y-[int]($h/2)),0,80)}
                [Threading.Thread]::Sleep(140)
                $label=(Wait-Controls $editor @('picture-crop-size'))['picture-crop-size'].name
                if ($label -cnotmatch '^(\d+) × (\d+)$'){throw 'invalid cropped dimensions'}
                $w,$h=[int]$Matches[1],[int]$Matches[2]
                $amount=if ($horizontal){$fullWidth-$w}else{$fullHeight-$h}
                if ([Math]::Abs($amount-80) -gt 2 -or ($horizontal -and $h -ne $fullHeight) -or
                    (!$horizontal -and $w -ne $fullWidth)){throw 'crop did not remove the leading edge'}
            }else{
                Invoke-Control $editor 'picture-crop-reset'
                $w,$h=$fullWidth,$fullHeight
                Wait-LongCropSize 'picture-crop-size' "$w × $h"
            }
            [void](Save-Client $editor "$scale-long-draft-$phase")
            Invoke-Control $editor 'picture-crop-apply'
            Save-LongCrop $phase $w $h
            [Desktop]::Close($app.Id,$editor)
            Wait-Window $editorTitle -Closed
        }
    } finally {$original.Dispose()}
    [void](Open-LongHistoryRow "$fullWidth × $fullHeight" $id)
    Send-Key $hw 27
    Wait-Window $historyTitle -Closed
    Write-Record 'checks.jsonl' @{test="$scale-long-roundtrip";origins=4;reopened=2;clean=$true;stable_id=$true}
}

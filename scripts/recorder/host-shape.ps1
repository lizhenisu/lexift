using namespace Lexift.Appearance
using namespace Lexift.Installation

# Two independent selections in one disposable process. The first exercises
# rollback and PNG alpha. The second uses the actual overflow action to record.
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')
$script:shapePass=0

function Select-RecordingShape([IntPtr]$Overlay) {
    $script:shapePass++
    $script:stage="shape-$shapePass-select"
    Confirm-DisposableHost
    $card=$desktopSource.Current
    if ($shapePass -gt 2 -or $cards.HasExited -or ![Desktop]::Owned($cards.Id,$card.Hwnd) -or
        [IO.File]::ReadAllText((Join-Path $directory 'context')) -cne 'empty'){
        throw 'shape fixture identity changed'
    }
    $tree=Wait-Controls $Overlay @('capture-polygon')
    if (!$tree['capture-polygon'].selected){Invoke-Control $Overlay 'capture-polygon'}
    [void](Wait-Controls $Overlay @('capture-polygon') @('capture-polygon'))
    foreach($part in 'outline','hole') {
        $script:stage="shape-$shapePass-$part"
        if ($part -eq 'outline'){
            $points=@(@(8,4),@(648,4),@(8,364))
        }else{
            Invoke-Control $Overlay 'capture-remove'
            [Threading.Thread]::Sleep(160)
            $points=@(@(188,88),@(252,88),@(188,144))
        }
        foreach($point in $points){
            [Desktop]::Click($app.Id,$Overlay,($card.X+$point[0]),($card.Y+$point[1]))
            [Threading.Thread]::Sleep(150)
        }
        Send-Key $Overlay 13
        $state=Wait-Controls $Overlay @('capture-size','capture-remove','anno-pencil')
        if ($state['capture-size'].name -cne '640 × 360'){throw 'unexpected shaped bounds'}
    }
    $script:stage="shape-$shapePass-source-ink"
    Invoke-Control $Overlay 'anno-pencil'
    [Threading.Thread]::Sleep(210)
    # Local x=38..132 and y=253 in the uniform blue portion of the card.
    [Desktop]::Drag($app.Id,$Overlay,($card.X+46),($card.Y+257),94,0)
    $state=Wait-Controls $Overlay @('anno-undo','anno-redo','anno-output-more')
    if (!$state['anno-undo'].enabled -or $state['anno-redo'].enabled){throw 'missing original stroke'}
    Write-Record 'review.jsonl' @{step='shape-selected';pass=$shapePass;width=640;height=360;hole=$true
        stroke=$true;entry=$(if ($shapePass -eq 1){'G'}else{'menu'})}
}

function Save-RecordingShape {
    $script:stage='shape-restore'
    Confirm-DisposableHost
    $file=Join-Path $directory 'output.png'
    $archive=Join-Path $evidence 'restored.png'
    if ($shapePass -ne 1 -or [Native]::Inspect($file,$false) -or [Native]::Inspect($archive,$false) -or
        [IO.Directory]::GetFileSystemEntries($exports).Count){throw 'unexpected prior recording output'}
    $state=Wait-Controls $pair.main @('anno-undo','anno-redo','capture-size','capture-remove')
    if (!$state['anno-undo'].enabled -or $state['anno-redo'].enabled -or
        $state['capture-size'].name -cne '640 × 360'){throw 'shape undo state changed'}
    Send-Key $pair.main 83 17
    $title=if ($Language -eq 'zh'){'Lexift Next · 保存图片'}else{'Lexift Next · Save image'}
    $dialog=Wait-Window $title
    $choices=Wait-Controls $dialog @('picture-save-submit','picture-save-png','picture-save-dimensions')
    if ($choices.ContainsKey('picture-save-jpeg') -or
        $choices['picture-save-dimensions'].name -cne '640 × 360 px'){throw 'shape did not require a PNG'}
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $title -Closed
    Wait-RegionClosed $pair
    Confirm-DisposableHost
    $original=[Native]::Inspect($file,$false)
    if (!$original -or [IO.FileInfo]::new($file).Length -gt 2MB -or
        [IO.File]::Exists((Join-Path $directory 'capture-copy.png')) -or
        [IO.Directory]::GetFileSystemEntries($exports).Count){throw 'unexpected shape file or clipboard activity'}
    $digest=[Native]::Hash($file)
    [IO.File]::Copy($file,$archive,$false)
    if ([Native]::Inspect($file,$false) -cne $original -or [Native]::Hash($archive) -cne $digest){
        throw 'restored PNG changed'
    }
    Wait-Window 'Lexift Next' -Closed
    Write-Record 'review.jsonl' @{step='shape-restored';width=640;height=360;sha256=$digest
        original_undo=$true;redo=$false;clipboard=$false;recording_retired=$true}
}

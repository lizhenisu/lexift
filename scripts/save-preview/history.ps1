using namespace Lexift.Appearance
using namespace Lexift.Installation

function Open-ImportedHistory([IntPtr]$Owner=$editor) {
    Confirm-OutputProfile
    $panel=Open-HotPanel 32 $Owner
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $history=Wait-Window $historyTitle
    [void](Wait-Preview 'images-close' $history)
    [Threading.Thread]::Sleep(160)
    return $history
}

function Assert-ImportedRows([IntPtr]$Window,[int]$Expected,[string]$Size='400 × 240'){
    $tree=Get-PreviewControls $Window
    $rows=@($tree.Keys|Where-Object{$_ -cmatch '^images-row-[0-9]+$'})
    if ($rows.Count -ne $Expected){throw 'unexpected seeded or duplicate image history'}
    $label=if($zh){'导入图片'}else{'Imported image'}
    if ($Expected -and !$tree[$rows[0]].name.StartsWith("$label · $Size",[StringComparison]::Ordinal)){
        throw 'missing source attribution or wrong history dimensions'
    }
}

function Test-HistoryExport([IntPtr]$History){
    foreach($operation in 'cancel','jpeg','original','half'){
        Invoke-Preview 'images-save' $History
        $script:dialog=Wait-Window $saveTitle
        Assert-PreviewFields
        [void](Wait-Preview 'picture-save-dimensions' -Name '400 × 240 px')
        Assert-FormatSelection $false $false
        if ($operation -eq 'cancel'){
            Send-Key $dialog 27
        }elseif ($operation -eq 'jpeg'){
            Set-PreviewInput 'picture-save-name' 'from-history.png'
            Invoke-Preview 'picture-save-jpeg'
            Set-OutputMarker 'save-picker' 'first'
            Invoke-Preview 'picture-save-folder'
            [void](Wait-Preview 'picture-save-name' -Focused)
            Assert-FormatSelection $true $false
            Save-PictureFrame $dialog 'history-jpeg'
            Send-Key $dialog 13
        }elseif($operation -eq 'original'){
            # A second manual export must again default to PNG and preserve
            # the original transparency, even after two actual JPEG outputs.
            Send-Key $dialog 13
        }else{
            Set-PreviewInput 'picture-save-name' 'history-half.png'
            Set-PreviewInput 'picture-save-width' '200'
            [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
            Set-OutputMarker 'save-fault' 'publish'
            Invoke-Preview 'picture-save-submit'
            [void](Wait-Preview 'picture-save-status' -Name $(if($zh){'无法保存图片'}else{"Couldn’t save the image"}))
            [void](Wait-Preview 'picture-save-name' -Focused)
            if ([IO.Path]::Exists((Join-Path $directory 'history-half.png'))){throw 'failed save was published'}
            Save-PictureFrame $dialog 'history-resize-failure'
            Set-OutputMarker 'save-fault' 'normal'
            Send-Key $dialog 13
        }
        $script:stage="$tag/history/returned-$operation"
        Wait-Window $saveTitle -Closed
        if ((Wait-Window $historyTitle) -ne $History){throw 'history not restored'}
        [void](Wait-Preview 'images-copy' $History -Enabled)
        Assert-ImportedRows $History 1 $(if($operation -eq 'half'){'200 × 120'}else{'400 × 240'})
        switch ($operation){
            'cancel'{if ([IO.Path]::Exists((Join-Path $directory 'output.png'))){throw 'cancelled draft was written'}}
            'jpeg'{Assert-OutputJpeg 'from-history.jpg'}
            'original'{Assert-OutputPng 'history_original'}
            'half'{Assert-OutputPng 'history_half'}
        }
    }
}

function Test-RetiredHistory([IntPtr]$History){
    Invoke-Preview 'images-save' $History
    $script:dialog=Wait-Window $saveTitle
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    Set-PreviewInput 'picture-save-name' 'retired.png'
    Set-OutputMarker 'save-fault' 'hold'
    Invoke-Preview 'picture-save-submit'
    $script:stage="$tag/history/retired"
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do{
        Confirm-OutputProfile
        if ($clock.ElapsedMilliseconds -gt 1200){throw 'did not observe staged output'}
        $parts=[IO.Directory]::GetFiles($directory,'.lexift-next-*.part')
        if ($parts.Length -eq 1 -and [Lexift.Installation.Native]::Inspect($parts[0],$false) -and
            [IO.FileInfo]::new($parts[0]).Length -gt 0){break}
        [Threading.Thread]::Sleep(15)
    }while($true)
    [Lexift.Appearance.Desktop]::Close($app.Id,$History)
    Wait-Window $historyTitle -Closed
    Wait-Window $saveTitle -Closed
    while ($clock.ElapsedMilliseconds -lt 1750){[Threading.Thread]::Sleep(24)}
    Confirm-OutputProfile
    Set-OutputMarker 'save-fault' 'normal'
    if ([IO.Path]::Exists((Join-Path $directory 'retired.png')) -or
        [IO.Directory]::GetFiles($directory,'.lexift-next-*.part').Length){throw 'stale save was not cancelled'}
    Set-TestFocus
    $restored=Open-ImportedHistory $source.Window
    [void](Wait-Preview 'images-copy' $restored -Enabled)
    Assert-ImportedRows $restored 1 '200 × 120'
    Write-Record 'checks.jsonl' @{test=$stage;owner_closed=$true;stale_aborted=$true;retained=1}
    return $restored
}

function Test-ImportedHistory {
    $scenario='history'
    $historyTitle=if($zh){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $marker=Join-Path $directory 'history-fixture'
    $output=Join-Path $directory 'history-copy.png'
    if ([IO.Path]::Exists($marker) -or [IO.Path]::Exists($output)){throw 'nonempty test profile'}
    Open-Preview
    Send-Key $dialog 27
    Wait-Editor
    $script:stage="$tag/$scenario/cancelled"
    $history=Open-ImportedHistory
    Assert-ImportedRows $history 0
    Send-Key $history 27
    Wait-Window $historyTitle -Closed
    Open-Preview
    Set-PreviewInput 'picture-save-name' 'history.png'
    Invoke-Preview 'picture-save-jpeg'
    Set-OutputMarker 'save-picker' 'first'
    Invoke-Preview 'picture-save-folder'
    [void](Wait-Preview 'picture-save-name' -Focused)
    Send-Key $dialog 13
    Wait-Editor
    Assert-OutputJpeg 'history.jpg'
    $path=Join-Path $directory 'exports/history.jpg'
    $jpeg=[Lexift.Installation.Native]::Hash($path)
    $script:stage="$tag/$scenario/editing"
    $history=Open-ImportedHistory
    [void](Wait-Preview 'images-copy' $history -Disabled)
    [void](Wait-Preview 'images-edit' $history -Disabled)
    [void](Wait-Preview 'images-delete' $history -Enabled)
    Assert-ImportedRows $history 1
    Save-PictureFrame $history 'imported-busy'
    [Lexift.Appearance.Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    [void](Wait-Preview 'images-copy' $history -Enabled)
    # The empty history and the genuine import were both observed before
    # installing the in-memory copy target, so no seeded records can enter.
    Invoke-Preview 'images-copy' $history
    [void](Wait-Preview 'images-error' $history)
    if ([IO.Path]::Exists($output)){throw 'failed copy changed destination'}
    Assert-ImportedRows $history 1
    Save-PictureFrame $history 'imported-failure'
    Assert-AlphaSurface 'history' $history
    Confirm-OutputProfile
    $stream=[IO.File]::Open($marker,'CreateNew','Write','None')
    try {
        $stream.Write([Text.Encoding]::ASCII.GetBytes('images'))
        $markerKey=[Lexift.Installation.Native]::FileIdentity($stream.SafeFileHandle)
    }finally{$stream.Dispose()}
    if (!$markerKey -or [Lexift.Installation.Native]::Inspect($marker,$false) -cne $markerKey){throw 'copy target changed'}
    Invoke-Preview 'images-copy' $history
    [void](Wait-Preview 'images-error' $history -Gone)
    [void](Wait-Preview 'images-copy' $history -Enabled)
    Assert-OutputPng 'history'
    Assert-ImportedRows $history 1
    Test-HistoryExport $history
    $history=Test-RetiredHistory $history
    $script:stage="$tag/$scenario/restored"
    Send-Key $history 13
    $script:editor=Wait-Window $editorTitle
    $controls=Wait-PictureReady $editor '400 × 240 px'
    if ($controls['picture-undo'].enabled -or $controls['picture-redo'].enabled){throw 'stale undo on reopened image'}
    [Lexift.Appearance.Desktop]::Close($app.Id,$history)
    Wait-Window $historyTitle -Closed
    # Retire only the exact marker created above before the restart. The
    # next process must show an empty history without injecting any rows.
    Confirm-OutputProfile
    if ([Lexift.Installation.Native]::Inspect($marker,$false) -cne $markerKey){throw 'marker substitution'}
    $stream=[IO.File]::Open($marker,'Open','Write','None')
    try{
        if ([Lexift.Installation.Native]::FileIdentity($stream.SafeFileHandle) -cne $markerKey){throw 'changed marker'}
        $stream.SetLength(0)
        $stream.Write([Text.Encoding]::ASCII.GetBytes('retired'))
    }finally{$stream.Dispose()}
    Restart-OutputProfile
    $script:stage="$tag/$scenario/restart"
    $history=Open-ImportedHistory
    Assert-ImportedRows $history 0
    Send-Key $history 27
    Wait-Window $historyTitle -Closed
    if ([Lexift.Installation.Native]::Hash($path) -cne $jpeg){throw 'history altered saved JPEG'}
    Assert-OutputPng 'history'
    Assert-OutputPng 'history_original'
    Assert-OutputPng 'history_half'
    Assert-OutputJpeg 'from-history.jpg'
    Write-Record 'checks.jsonl' @{
        test="$tag/$scenario";before_output=0;after_output=1;after_retry=1;after_restart=0
        editor_busy=$true;retry=$true;precompression_pixels=96000;original_saved=$true;resized_pixels=24000
    }
}

using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests
using namespace System.Windows.Automation

function Select-DocumentCommand([ValidateSet('invert','hide','show')][string]$Action){
    Confirm-OutputProfile
    $script:stage="$tag/$scenario/$Action"
    $label=switch ($Action) {
        'invert'{if($zh){'反色'}else{'Invert colors'}}
        'hide'{if($zh){'隐藏标注'}else{'Hide annotations'}}
        'show'{if($zh){'显示标注'}else{'Show annotations'}}
    }
    if ($Action -eq 'invert'){
        Invoke-Control $editor 'picture-colors'
    }else{
        $frame=[Lexift.Appearance.Desktop]::Client($app.Id,$editor)
        $stageRect=(Wait-Controls $editor @('picture-stage'))['picture-stage']
        $x=[int]($frame.Left+$stageRect.x+$stageRect.width/2-60)
        $y=[int]($frame.Top+$stageRect.y+$stageRect.height/2-118)
        [Lexift.Appearance.Desktop]::RightClick($app.Id,$editor,$x,$y)
    }
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ([Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $editor -or
            ![Lexift.Appearance.Desktop]::Owned($app.Id,$editor)){throw 'context menu changed owner'}
        $view=[AutomationElement]::FromHandle($editor)
        if ($view.Current.ProcessId -ne $app.Id){throw 'menu process changed'}
        $active=$uiaCache.Activate()
        try{$nodes=$view.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition)}finally{$active.Dispose()}
        $targets=@($nodes|Where-Object{
            $_.Cached.Name -ceq $label -and $_.Cached.IsEnabled -and !$_.Cached.IsOffscreen -and
                $_.Cached.ControlType -in [ControlType]::MenuItem,[ControlType]::Button
        })
        if ($targets.Count -gt 1){throw 'ambiguous menu target'}
        if ($targets.Count -eq 1){
            $r=$targets[0].Cached.BoundingRectangle
            $client=[Lexift.Appearance.Desktop]::Client($app.Id,$editor)
            if ($r.IsEmpty -or $r.Left -lt $client.Left -or $r.Right -gt $client.Right+1 -or
                $r.Top -lt $client.Top -or $r.Bottom -gt $client.Bottom+1){throw 'clipped menu target'}
            [Lexift.Appearance.Desktop]::Click($app.Id,$editor,($r.Left+$r.Width/2),($r.Top+$r.Height/2))
            [Threading.Thread]::Sleep(180)
            return
        }
        [Threading.Thread]::Sleep(45)
    }while($clock.ElapsedMilliseconds -lt 2500)
    Save-PictureFrame $editor "missing-$Action"
    throw 'menu choice unavailable'
}

function Save-EditedDocument([ValidateSet('palette','visible','hidden','restored-hidden','restored-ink','removed','undo','redo','retained','unchanged')][string]$Name) {
    $script:stage="$tag/$scenario/save-$Name"
    Confirm-OutputProfile
    [void](Wait-PictureReady $editor '240 × 400 px')
    [Lexift.PictureTests.Pin]::SaveAs($app.Id,$editor)
    $script:dialog=Wait-Window $saveTitle
    [void](Wait-Preview 'picture-save-dimensions' -Name '240 × 400 px')
    Set-PreviewInput 'picture-save-name' "$Name.png"
    Send-Key $dialog 13
    Wait-Window $saveTitle -Closed
    if ((Wait-Window $editorTitle) -ne $editor){throw 'unexpected editor replacement'}
    [void](Wait-PictureReady $editor '240 × 400 px')
    Confirm-OutputProfile
    if (![Lexift.Installation.Native]::Inspect((Join-Path $directory "$Name.png"),$false)){throw 'no output'}
}

function Assert-EditedStroke([switch]$Reopened) {
    $script:stage="$tag/$scenario/stroke"
    Confirm-OutputProfile
    $plain=[Drawing.Bitmap]::new((Join-Path $directory 'palette.png'))
    try{
        $first=[Drawing.Bitmap]::new((Join-Path $directory 'visible.png'))
        $second=$null
        try{
            if ($Reopened){$second=[Drawing.Bitmap]::new((Join-Path $directory 'restored-ink.png'))}
            if ($first.Width -ne 240 -or $first.Height -ne 400 -or
                ($Reopened -and ($second.Width -ne 240 -or $second.Height -ne 400))){throw 'annotation geometry changed'}
            $changed=0
            for($y=0;$y -lt 400;++$y){
                for($x=0;$x -lt 240;++$x){
                    $argb=$first.GetPixel($x,$y).ToArgb()
                    if($Reopened -and $argb -ne $second.GetPixel($x,$y).ToArgb()){throw 'editable stroke did not round trip'}
                    if($argb -eq $plain.GetPixel($x,$y).ToArgb()){continue}
                    if ($x -lt 62 -or $x -gt 178 -or $y -lt 160 -or $y -gt 240){
                        throw 'annotation escaped expected stroke'
                    }
                    ++$changed
                }
            }
            if ($changed -lt 250){throw 'missing visible stroke'}
            Write-Record 'checks.jsonl' @{test=$stage;reopened=[bool]$Reopened;checked=96000;changed=$changed}
        }finally{
            if($null -ne $second){$second.Dispose()}
            $first.Dispose()
        }
    }finally{$plain.Dispose()}
}

function Edit-HistoryStroke([switch]$Remove){
    Invoke-Control $editor 'picture-annotate'
    # Pointer pans the source. Pencil strokes are intentionally not
    # selectable. Pick an editable shape using its matching tool.
    $tool='anno-rectangle'
    $controls=Wait-Controls $editor @('picture-stage',$tool)
    if ($controls[$tool].selected -ne $true){Invoke-Control $editor $tool}
    $box=[Lexift.Appearance.Desktop]::Client($app.Id,$editor)
    $stageRect=$controls['picture-stage']
    $x=[int]($box.Left+$stageRect.x+$stageRect.width/2)
    $y=[int]($box.Top+$stageRect.y+$stageRect.height/2)
    if ($Remove){
        $script:stage="$tag/$scenario/select-stroke"
        [Lexift.Appearance.Desktop]::Click($app.Id,$editor,$x,($y-26))
        # The delete action exists in both states. Observe the change in
        # eligibility after this single click, without replaying the action.
        try{[void](Wait-Preview 'anno-delete' $editor -Enabled)}
        catch{Save-PictureFrame $editor 'history-selection-failure'; throw}
        Save-PictureFrame $editor 'history-selected'
        Invoke-Control $editor 'anno-delete'
    }else{
        [Lexift.Appearance.Desktop]::Drag($app.Id,$editor,($x-44),($y-26),88,52)
        Save-PictureFrame $editor 'history-ink'
    }
    Invoke-Control $editor 'picture-annotate'
    [Threading.Thread]::Sleep(110)
}

function Test-EditedHistory {
    $scenario='edited'
    $historyTitle=if($zh){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    if ([IO.Path]::Exists((Join-Path $directory 'history-fixture'))){throw 'unexpected seeded history'}
    [Lexift.Appearance.Desktop]::Place($app.Id,$editor,$display,952,644)
    Send-Key $editor 48 17
    Invoke-Control $editor 'picture-rotate-right'
    [void](Wait-PictureReady $editor '240 × 400 px')
    Select-DocumentCommand 'invert'
    Save-EditedDocument 'palette'
    Assert-OutputPng 'rotated_inverse'
    Edit-HistoryStroke
    Save-EditedDocument 'visible'
    Assert-EditedStroke
    Select-DocumentCommand 'hide'
    Save-EditedDocument 'hidden'
    Assert-OutputPng 'hidden'
    [Lexift.Appearance.Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    $script:stage="$tag/$scenario/open-history"
    Set-TestFocus
    $history=Open-ImportedHistory $source.Window
    Assert-ImportedRows $history 1 '240 × 400'
    Send-Key $history 13
    $script:editor=Wait-Window $editorTitle
    $state=Wait-PictureReady $editor '240 × 400 px'
    if($state['picture-undo'].enabled -or $state['picture-redo'].enabled){throw 'reopened document retained an undo stack'}
    [Lexift.Appearance.Desktop]::Place($app.Id,$editor,$display,952,644)
    Send-Key $editor 48 17
    Save-EditedDocument 'restored-hidden'
    # Starting a separate editor export retires the old browser. Successful
    # output must not reopen it or activate it on top of the editor.
    if ([Lexift.Appearance.Desktop]::Alive($app.Id,$history) -or
        [Lexift.Appearance.Desktop]::Find($app.Id,$historyTitle) -ne [IntPtr]::Zero){
        throw 'image history remained visible during external publication'
    }
    Assert-OutputPng 'restored_hidden'
    Select-DocumentCommand 'show'
    Save-EditedDocument 'restored-ink'
    Assert-EditedStroke -Reopened
    Edit-HistoryStroke -Remove
    Save-EditedDocument 'removed'
    Assert-OutputPng 'removed'
    foreach($action in 'undo','redo'){
        $original=if($action -eq 'undo'){'visible'}else{'removed'}
        [void](Wait-Preview "picture-$action" $editor -Enabled)
        Invoke-Control $editor "picture-$action"
        [void](Wait-Preview $(if($action -eq 'undo'){'picture-redo'}else{'picture-undo'}) $editor -Enabled)
        Save-EditedDocument $action
        if ([Lexift.Installation.Native]::Hash((Join-Path $directory "$action.png")) -cne
            [Lexift.Installation.Native]::Hash((Join-Path $directory "$original.png"))){
            throw 'edit history did not restore the verified frame'
        }
    }
    Assert-FixturePixels 'fixture' 'source'
    $script:stage="$tag/$scenario/browse"
    $history=Open-ImportedHistory
    Assert-ImportedRows $history 1 '240 × 400'
    foreach($id in 'images-copy','images-edit','images-pin','images-save'){
        [void](Wait-Preview $id $history -Disabled)
    }
    [void](Wait-Preview 'images-delete' $history -Enabled)
    Invoke-Preview 'images-delete' $history
    [void](Wait-Preview 'images-copy' $history -Gone)
    Assert-ImportedRows $history 0
    Send-Key $history 27
    Wait-Window $historyTitle -Closed
    if ((Wait-Window $editorTitle) -ne $editor){throw 'deletion retired the editor'}
    [void](Wait-PictureReady $editor '240 × 400 px')
    Test-RetainedEditor
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";rotated=$true;inverted=$true;object_retained=$true;hidden_retained=$true;removed=$true;undo=$true;redo=$true;browsing=$true;retired_during_export=$true;editor_survives=$true;unsaved_ignored=$true}
}

function Test-RetainedEditor {
    # The surviving editor must still own its original pixels, annotations
    # and undo state after the image browser releases the last reference.
    $script:stage="$tag/$scenario/after-delete"
    $visible=[Native]::Hash((Join-Path $directory 'visible.png'))
    [void](Wait-Preview 'picture-undo' $editor -Enabled)
    Invoke-Control $editor 'picture-undo'
    [void](Wait-Preview 'picture-redo' $editor -Enabled)
    Save-EditedDocument 'retained'
    if ([Native]::Hash((Join-Path $directory 'retained.png')) -cne $visible){
        throw 'removing history damaged the active document'
    }
    # Only the successful export may restore a row. Hide the object without
    # exporting, close, reopen and compare against the last committed image.
    $committed=Get-EditedViewport 'before'
    Select-DocumentCommand 'hide'
    if ((Get-EditedViewport 'unsaved') -ceq $committed){throw 'the object was not hidden'}
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    Set-TestFocus
    $script:stage="$tag/$scenario/unsaved"
    $history=Open-ImportedHistory $source.Window
    Assert-ImportedRows $history 1 '240 × 400'
    Send-Key $history 13
    $script:editor=Wait-Window $editorTitle
    $state=Wait-PictureReady $editor '240 × 400 px'
    if ($state['picture-undo'].enabled -or $state['picture-redo'].enabled){throw 'unsaved timeline restored'}
    [Desktop]::Place($app.Id,$editor,$display,952,644)
    Send-Key $editor 48 17
    if ((Get-EditedViewport 'reopened') -cne $committed){throw 'the recorded object was not restored'}
    Save-EditedDocument 'unchanged'
    foreach($name in 'visible','retained','unchanged'){
        $file=Join-Path $directory "$name.png"
        if ([Native]::Hash($file) -cne $visible){
            throw 'an unsaved edit changed the recorded document'
        }
        $target=Join-Path $evidence "$tag-edited-$name.png"
        [IO.File]::Copy($file,$target,$false)
        if ([Native]::Hash($target) -cne $visible){throw 'retained export changed'}
    }
    Write-Record 'checks.jsonl' @{test="$tag/$scenario/retained";same_output=$true;reopened=$true;new_origin_count=1;unchanged_on_close=$true;sha256=$visible}
}

function Get-EditedViewport([ValidateSet('before','unsaved','reopened')][string]$Step) {
    $script:stage="$tag/$scenario/object-$Step"
    Confirm-OutputProfile
    $canvas=(Wait-Controls $editor @('picture-stage'))['picture-stage']
    $x=[int]($canvas.x+$canvas.width/2)-64
    $y=[int]($canvas.y+$canvas.height/2)-54
    $stem="$tag-edited-$Step"
    [Desktop]::Move(($display.Work.Left+96),($display.Work.Top+92))
    [Threading.Thread]::Sleep(195)
    [void](Save-Client $editor $stem)
    $path=Join-Path $evidence "$stem.png"
    if (![Native]::Inspect($path,$false)){throw 'no controlled readback'}
    $bitmap=[Drawing.Bitmap]::new($path)
    try { $hash=Get-CanvasDigest $bitmap $x $y 128 108 }
    finally { $bitmap.Dispose() }
    Write-Record 'checks.jsonl' @{test=$stage;screen_bgra=$hash;region=@($x,$y,128,108)}
    return $hash
}

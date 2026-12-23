using namespace Lexift.Appearance
using namespace Lexift.Installation

function Test-HistoryPixels {
    param([ValidateSet('copy','save')][string]$Verb)
    $script:stage="$tag/decode-$Verb"
    $file=if ($Verb -eq 'copy') {Join-Path $directory 'history-copy.png'} else {Join-Path $directory 'output.png'}
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while (-not [IO.File]::Exists($file)) {
        if ($timer.ElapsedMilliseconds -gt 5200) {throw 'missing rendered artifact'}
        [Threading.Thread]::Sleep(30)
    }
    Assert-HistoryRoot
    if (-not [Lexift.Installation.Native]::Inspect($file,$false)) {throw 'artifact identity'}
    $result=python -I -B $decoder $identity $Verb |ConvertFrom-Json
    if ($LASTEXITCODE -or $result.rgba_sha256 -cne $digest -or $result.pixels -ne 137280) {throw 'PNG mismatch'}
    Write-Record 'checks.jsonl' @{test=$stage; pixels=$result.pixels; rgba_sha256=$digest}
}

function Test-ImageHistoryPlacement {
    $script:stage="$tag/image-drag"
    Assert-HistoryRoot
    $target=(Wait-HistoryTree @('images-title','images-row-3'))['images-title'].bounds
    $before=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
    $x=[int]($target.Left+$target.Width/2)
    $y=[int]($target.Top+$target.Height/2)
    $dx=if ($before.Right+42 -le $display.Work.Right){42}else{-42}
    $dy=if ($before.Bottom+32 -le $display.Work.Bottom){32}else{-32}
    if ($before.Left+$dx -lt $display.Work.Left -or $before.Top+$dy -lt $display.Work.Top){
        throw 'insufficient drag area'
    }
    [Lexift.Appearance.Desktop]::Drag($app.Id,$window,$x,$y,$dx,$dy)
    $moved=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
    Write-Record 'checks.jsonl' @{test=$stage;dx=$moved.Left-$before.Left;dy=$moved.Top-$before.Top}
    if ([Math]::Abs($moved.Left-$before.Left-$dx) -gt 3 -or [Math]::Abs($moved.Top-$before.Top-$dy) -gt 3 -or
        $before.Width -ne $moved.Width -or $before.Height -ne $moved.Height){throw 'image history did not track title drag'}
    $script:stage="$tag/image-reattach"
    Send-Key $window 40
    $tree=Wait-HistoryTree @('images-row-2')
    if (!$tree['images-row-2'].selected){throw 'initial selection changed'}
    $panel=Open-HotPanel 32 $window
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    if ((Wait-Window $title) -ne $window){throw 'duplicated history window'}
    $current=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
    $tree=Wait-HistoryTree @('images-row-2')
    if (!$tree['images-row-2'].selected -or $current.Left -ne $moved.Left -or $current.Top -ne $moved.Top){
        throw 'reactivation reset the selection or position'
    }
    Write-Record 'checks.jsonl' @{test=$stage;reused=$true;selection_preserved=$true}
}

function Open-HistoryRowTwice([string]$Id){
    $script:stage="$tag/double-click"
    Assert-HistoryRoot
    $b=(Wait-HistoryTree @($Id) -Enabled @($Id))[$Id].bounds
    $x=[int]($b.Left+$b.Width/2)
    $y=[int]($b.Top+$b.Height/2)
    $limit=[Lexift.HistoryTests.Passive]::GetDoubleClickTime()
    [Lexift.Appearance.Desktop]::Click($app.Id,$window,$x,$y)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $again=(Wait-HistoryTree @($Id) -Enabled @($Id))[$Id].bounds
    if (!$again.Contains($x,$y) -or $timer.ElapsedMilliseconds+60 -ge $limit){
        throw 'double click would leave the verified image row'
    }
    [Lexift.Appearance.Desktop]::Click($app.Id,$window,$x,$y)
    if ($timer.ElapsedMilliseconds -ge $limit){throw 'double click exceeded the system interval'}
    Write-Record 'checks.jsonl' @{test=$stage;interval_ms=$timer.ElapsedMilliseconds;system_limit_ms=$limit}
}

function Test-HistoryReopen {
    $editorTitle=if ($locale -eq 'zh'){'Lexift Next · 图片编辑器'}else{'Lexift Next · Image editor'}
    $pinTitle=if ($locale -eq 'zh'){'Lexift Next · 图片贴图'}else{'Lexift Next · Image pin'}
    $rows=@{1='360 × 320 px';2='250 × 730 px';3='480 × 286 px'}
    Test-ImageHistoryPlacement
    foreach ($i in 1..3){
        if ($i -eq 1){
            Open-HistoryRowTwice "images-row-$i"
        } else {
            Click-History "images-row-$i"
            if ($i -eq 2){Click-History 'images-edit'}else{Send-Key $window 13}
        }
        $script:stage="$tag/reopen-$i"
        $editor=Wait-Window $editorTitle
        Assert-HistoryRoot
        $state=Wait-Controls $editor @('picture-stage','picture-dimensions','picture-undo','picture-redo')
        if ($state['picture-dimensions'].name -cne $rows[$i] -or $state['picture-undo'].enabled -or $state['picture-redo'].enabled){throw 'document state'}
        [Threading.Thread]::Sleep(165)
        $sample=Save-Client $editor "$tag-reopen-$i"
        if ($sample.Count('6545BB',5) -lt 6500 -or $sample.Count('E1D5FF',5) -lt 6500){throw 'editor lost image'}
        [Lexift.Appearance.Desktop]::Close($app.Id,$editor)
        Wait-Window $editorTitle -Closed
        if ((Wait-Window $title) -ne $window) {throw 'history lost on reopen'}
        $tree=Wait-HistoryTree @('images-row-1','images-row-2','images-row-3') -Enabled @('images-pin','images-edit')
        if (!$tree["images-row-$i"].selected){throw 'selection replaced'}
        Write-Record 'checks.jsonl' @{test="$tag/reopen-$i";origin=$i;clean=$true;selection_preserved=$true}
    }
    Click-History 'images-pin'
    $script:stage="$tag/history-pin"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 4900){throw 'pin unavailable'}
        [Threading.Thread]::Sleep(30)
        $pin=[Lexift.Appearance.Desktop]::Find($app.Id,$pinTitle)
    }while($pin -eq [IntPtr]::Zero)
    $client=[Lexift.Appearance.Desktop]::Client($app.Id,$pin)
    if ($client.Width -ne 480 -or $client.Height -ne 286){throw 'pin size'}
    $other=$displays|Where-Object Dpi -ne $requestedDpi|Select-Object -First 1
    [Lexift.Appearance.Desktop]::Place($app.Id,$window,$other,800,600)
    Click-History 'images-clear'
    Click-History 'images-clear-confirm'
    [void](Wait-HistoryTree @('images-close') @('images-row-1','images-row-2','images-row-3'))
    Send-Key $window 27
    Wait-Window $title -Closed
    Assert-HistoryRoot
    if (![Lexift.Appearance.Desktop]::Owned($app.Id,$pin)){throw 'clear closed pin'}
    [Threading.Thread]::Sleep(180)
    $sample=Save-Client $pin "$tag-retained-pin"
    if ($sample.Count('6545BB',5) -lt 58000 -or $sample.Count('E1D5FF',5) -lt 58000){throw 'clear lost pin data'}
    [Lexift.Appearance.Desktop]::Close($app.Id,$pin)
    Wait-Window $pinTitle -Closed
    Stop-HistorySession
    Write-Record 'checks.jsonl' @{test="$tag/history-pin";cleared_across_displays=$true;retained=$true;width=480;height=286}
}

function Test-ImageHistory {
    if ($ReopenOnly){
        Start-HistoryWindow 'images'
        Test-HistoryReopen
        return
    }
    $out=Join-Path $directory 'output.png'
    $saveTitle=if($locale -eq 'zh'){'Lexift Next · 保存图片'}else{'Lexift Next · Save image'}
    if ([IO.Path]::Exists($out)){throw 'unexpected existing image'}
    Start-HistoryWindow 'images'
    Wait-HistoryTree @('images-row-1','images-row-2','images-row-3','images-edit','images-preview','images-save','images-clear') | Out-Null
    Save-HistoryView 'initial' 480 286
    Send-Key $window 40
    $tree=Wait-HistoryTree @('images-row-2')
    if ($tree['images-row-2'].selected -ne $true) { throw 'keyboard selection' }
    Save-HistoryView 'tall' 250 730
    [Lexift.Appearance.Desktop]::Place($app.Id,$window,$display,448,332)
    Save-HistoryView 'compact' 250 730
    Click-History 'images-row-3'
    Click-History 'images-copy'
    Test-HistoryPixels 'copy'
    foreach ($action in 'cancel','save'){
        Click-History 'images-save'
        $script:stage="$tag/preview-$action"
        $dialog=Wait-Window $saveTitle
        $tree=Wait-Controls $dialog @('picture-save-submit','picture-save-name','picture-save-png','picture-save-jpeg','picture-save-dimensions')
        if (!$tree['picture-save-name'].focused -or $tree['picture-save-dimensions'].name -cne '480 × 286 px' -or
            $tree['picture-save-png'].selected -ne $true -or $tree['picture-save-jpeg'].selected -ne $false){
            throw 'history preview lost focus, dimensions or default PNG policy'
        }
        Assert-HistoryRoot
        if ([IO.Path]::Exists($out)){throw 'premature history publication'}
        Save-Client $dialog "$tag-preview-$action"|Out-Null
        if ($action -eq 'cancel'){Send-Key $dialog 27}else{Send-Key $dialog 13}
        Wait-Window $saveTitle -Closed
        if ((Wait-Window $title) -ne $window){throw 'history owner changed'}
        $after=Wait-HistoryTree @('images-row-3') -Enabled @('images-save')
        if (!$after['images-row-3'].selected){throw 'selection lost across save'}
        if ($action -eq 'cancel' -and [IO.Path]::Exists($out)){throw 'cancel retained file'}
    }
    Test-HistoryPixels 'save'
    $saved=[Lexift.Installation.Native]::Hash($out)
    [Lexift.Appearance.Desktop]::Place($app.Id,$window,$display,800,600)
    Click-History 'images-delete'
    Wait-HistoryTree @('images-row-1','images-row-2') @('images-row-3')|Out-Null
    Click-History 'images-clear'
    Wait-HistoryTree @('images-clear-cancel','images-clear-confirm')|Out-Null
    Send-Key $window 13
    Wait-HistoryTree @('images-row-1') @('images-clear-confirm')|Out-Null
    Click-History 'images-clear'
    Save-HistoryView 'confirmation'
    Click-History 'images-clear-confirm'
    Wait-HistoryTree @('images-close') @('images-row-1','images-row-2','images-clear')|Out-Null
    Save-HistoryView 'empty'
    if ([Lexift.Installation.Native]::Hash($out) -cne $saved) {throw 'clear removed or changed an output'}
    Send-Key $window 27
    Wait-Window $title -Closed
    Stop-HistorySession
    Write-Record 'checks.jsonl' @{test="$tag/retired"; preserved_saved_image=$true; cancelled_clear=$true; delete=$true}
}

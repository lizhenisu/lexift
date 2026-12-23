#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation

function Start-HistoryInk {
    $script:stage="$scale-ink-origin"
    Assert-OcrProfile
    $path=Join-Path $directory 'capture-copy.png'
    Assert-OcrPath $path $directory
    $color=$desktopSource.Current.Color
    $first=Read-Frame 'capture-copy.png' 360 184
    try {Assert-Frame $first $color} finally {$first.Dispose()}
    $proof=@{hash=[Native]::Hash($path);path=$path;color=$color;owner=$app.Id}
    # The editor is a normal taskbar window. Lower only our two synthetic
    # cards. Do not activate, hide or resize any application view.
    $other=@($desktopSource.Displays|Where-Object Dpi -ne $scale)
    if ($other.Count -ne 1){throw 'expected one companion card'}
    $binary=[IO.Path]::GetFullPath((Join-Path $root 'target/platform-check/release/examples/freeze.exe'))
    $windows=[IntPtr[]]@($other[0].Hwnd,$desktopSource.Foreground)
    [StyleTestSource]::Lower($desktopSource.Process,$binary,$desktopSource.Foreground,$windows)
    Add-DesktopInk $ink
    return $proof
}

function Confirm-InkOwner($Receipt) {
    Assert-OcrProfile
    if ($app.HasExited -or $app.Id -ne $Receipt.owner -or $desktopSource.Process.HasExited -or
        $desktopSource.Current.Color -cne $Receipt.color -or [Native]::Hash($Receipt.path) -cne $Receipt.hash -or
        [IO.Path]::Exists((Join-Path $directory 'history-fixture'))){
        throw 'capture profile or history changed'
    }
}

function Get-InkWindows {
    $visible=0
    foreach ($surface in $ink.bar,$ink.main,$ink.second){
        if (![Desktop]::Alive($app.Id,$surface)){throw 'original annotation window retired'}
        if ([Desktop]::Owned($app.Id,$surface)){++$visible}
    }
    return $visible
}

function Confirm-HistoryPaused([IntPtr]$Editor,[string]$Step) {
    $script:stage="$scale-ink-paused-$Step"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or [Desktop]::GetForegroundWindow() -ne $Editor -or ![Desktop]::Owned($app.Id,$Editor)){
            throw 'history editor lost foreground'
        }
        $visible=Get-InkWindows
        if (!$visible){break}
        [Threading.Thread]::Sleep(35)
    }while($timer.ElapsedMilliseconds -lt 1100)
    Write-Record 'checks.jsonl' @{test=$stage;retained=3;visible=$visible;toolbar=[Desktop]::Owned($app.Id,$ink.bar)
        primary=[Desktop]::Owned($app.Id,$ink.main);other=[Desktop]::Owned($app.Id,$ink.second)}
    if ($visible){throw 'annotation overlay covers history editing'}
}

function Test-HistoryInkEditor($Receipt,[string]$Origin) {
    $script:stage="$scale-ink-edit"
    Confirm-InkOwner $Receipt
    if ((Get-InkWindows) -ne 3){throw 'desktop already paused before selecting editor'}
    $title=if($Language -eq 'zh'){'Lexift Next · 图片编辑器'}else{'Lexift Next · Image editor'}
    $tree=Wait-Controls $hw @('images-edit','images-preview',$Origin)
    if (!$tree[$Origin].selected -or !$tree['images-edit'].enabled){throw 'selected version unavailable'}
    $label=$tree[$Origin].name
    Send-Key $hw 13
    $editor=Wait-Window $title
    $view=Wait-Controls $editor @('picture-undo','picture-redo','picture-dimensions','picture-stage')
    if($view['picture-dimensions'].name -cne '360 × 184 px' -or $view['picture-undo'].enabled -or
        $view['picture-redo'].enabled){throw 'editor inherited the wrong image or undo stack'}
    Confirm-HistoryPaused $editor 'initial'
    $other=@($displays|Where-Object Dpi -ne $scale)
    if ($other.Count -ne 1 -or [Desktop]::GetDpiForWindow($editor) -ne $scale){throw 'editor monitor mismatch'}
    [Desktop]::Place($app.Id,$editor,$other[0],952,660)
    [Threading.Thread]::Sleep(180)
    Send-Key $editor 48 17
    $state=Wait-Controls $editor @('picture-stage','picture-dimensions','picture-zoom-reset')
    Confirm-HistoryPaused $editor 'moved'
    if ([Desktop]::GetDpiForWindow($editor) -ne $other[0].Dpi -or
        $state['picture-dimensions'].name -cne '360 × 184 px'){
        throw 'editor moved to wrong display'
    }
    $stageBounds=$state['picture-stage']
    $x=[int]($stageBounds.x+$stageBounds.width/2)-78
    $y=[int]($stageBounds.y+$stageBounds.height/2)-46
    $frame=Save-Client $editor "$scale-ink-reopened"
    $match=$frame.CountRegion($Receipt.color.TrimStart('#'),3,$x,$y,156,92)
    if ($match -ne 156*92){throw 'unrelated marks visible inside historical image'}
    Confirm-InkOwner $Receipt
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $title -Closed
    $script:stage="$scale-ink-return"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $visible=Get-InkWindows
        $front=[Desktop]::GetForegroundWindow()
        if ($visible -eq 3 -and $front -eq $hw -and ![Desktop]::Alive($app.Id,$editor)){break}
        [Threading.Thread]::Sleep(40)
    }while($timer.ElapsedMilliseconds -lt 1760)
    Write-Record 'checks.jsonl' @{test=$stage;visible=$visible;retired=![Desktop]::Alive($app.Id,$editor)
        browser=($front -eq $hw);source=($front -eq $desktopSource.Foreground);client=[Desktop]::Owned($app.Id,$front)
        card=[Desktop]::Owned($desktopSource.Pid,$front);preview=@($x,$y,156,92);pixels=$match;other_dpi=$other[0].Dpi}
    if ($visible -ne 3 -or $front -ne $hw -or [Desktop]::Alive($app.Id,$editor)){
        throw 'did not return to original image browser'
    }
    [void](Wait-Style 'images-edit')
    $tree=Wait-Controls $hw @('images-edit','images-preview',$Origin)
    $rows=@($tree.Keys|Where-Object {$_ -cmatch '^images-row-\d+$'})
    if ($rows.Count -ne 1 -or !$tree[$Origin].selected -or $tree[$Origin].name -cne $label){
        throw 'browsing changed history without any output'
    }
    [void](Wait-Controls $ink.bar @('anno-pointer','anno-undo') @('anno-pointer'))
    Confirm-InkOwner $Receipt
}

function Wait-ResumedUndo([bool]$Applied) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $ink.bar @('anno-undo','anno-redo','anno-pointer') @('anno-pointer')
        if ($tree['anno-undo'].enabled -eq $Applied -and $tree['anno-redo'].enabled -ne $Applied){return}
        [Threading.Thread]::Sleep(26)
    }while($timer.ElapsedMilliseconds -lt 2800)
    throw 'annotation timeline mismatch'
}

function Test-ResumedInk($Receipt) {
    $script:stage="$scale-ink-recovered"
    Confirm-InkOwner $Receipt
    if ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground -or (Get-InkWindows) -ne 3){
        throw 'source did not regain foreground'
    }
    Wait-ResumedUndo $true
    Test-ThroughInk $ink
    Invoke-Control $ink.bar 'anno-undo'
    Wait-ResumedUndo $false
    Invoke-Control $ink.bar 'anno-redo'
    Wait-ResumedUndo $true
    Confirm-InkOwner $Receipt
    $capture=Open-Screen $scale
    Select-Block $capture 80 240 605 335
    Send-Key $capture.main 13
    Wait-RegionClosed $capture
    $frame=Read-Frame 'capture-copy.png' 605 335
    try {Assert-Frame $frame $Receipt.color -Ink} finally {$frame.Dispose()}
    if ((Wait-InkWindow $ink.title) -ne $ink.bar -or (Get-InkWindows) -ne 3){
        throw 'capturing retired or replaced the annotation session'
    }
    Wait-ResumedUndo $true
    Write-Record 'checks.jsonl' @{test=$stage;restored=3;undo=$true;redo=$true;passthrough=$true
        source_active=$true;unmodified=$true;clipboard=$false;origins=1}
}

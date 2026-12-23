#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation

function Confirm-HistoryOrigin {
    Assert-OcrProfile
    if ($app.HasExited -or $app.Id -ne $session -or $desktopSource.Process.HasExited -or
        [IO.Path]::Exists((Join-Path $directory 'history-fixture')) -or
        [Native]::Hash($originPath) -cne $digest){throw 'original history output changed'}
}

function Invoke-ImageHistoryViaPanel([IntPtr]$Owner,[IntPtr]$Companion) {
    $script:stage="$scale-$scenario-panel"
    Confirm-HistoryOrigin
    $panel=Open-HotPanel 32 $Owner
    [Threading.Thread]::Sleep(180)
    Write-Record 'checks.jsonl' @{test=$stage;owner=[Desktop]::Owned($app.Id,$Owner)
        companion=[Desktop]::Owned($app.Id,$Companion);panel=([Desktop]::GetForegroundWindow() -eq $panel)}
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $script:stage="$scale-$scenario-after"
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $opened=$false
    do {
        Confirm-HistoryOrigin
        $browser=[Desktop]::Find($app.Id,$historyTitle)
        $opened=$opened -or $browser -ne [IntPtr]::Zero
        $foreground=[Desktop]::GetForegroundWindow()
        if ($opened -and $foreground -eq $browser){break}
        if ($Case -eq 'history-ink-output' -and ![Desktop]::Alive($app.Id,$panel) -and
            $foreground -eq $Owner -and $clock.ElapsedMilliseconds -gt 950){break}
        [Threading.Thread]::Sleep(28)
    }while($clock.ElapsedMilliseconds -lt 3600)
    Write-Record 'checks.jsonl' @{test=$stage;opened=$opened;panel_retired=![Desktop]::Alive($app.Id,$panel)
        owner=[Desktop]::Owned($app.Id,$Owner);companion=[Desktop]::Owned($app.Id,$Companion)
        history_active=($opened -and $browser -eq $foreground);owner_active=($Owner -eq $foreground)}
    if ([Desktop]::Alive($app.Id,$panel)){throw 'history command left panel open'}
    if ($Case -eq 'history-ink-output'){
        if($opened -or $foreground -ne $Owner){throw 'image history over an external output'}
    } else {
        if (!$opened -or $foreground -ne $browser){throw 'could not browse during editing'}
        $tree=Wait-Controls $browser @('images-edit','images-save','images-pin','images-copy','images-preview')
        $disabled=@('images-edit','images-save','images-pin','images-copy'|Where-Object {!$tree[$_].enabled})
        Write-Record 'checks.jsonl' @{test="$scale-$scenario-actions";disabled=$disabled.Count}
        if ($disabled.Count -ne 4){throw 'history allowed output during editing'}
    }
    if (![Desktop]::Owned($app.Id,$Owner) -or ![Desktop]::Owned($app.Id,$Companion)){throw 'existing workflow retired'}
    return $browser
}

function Test-InkOutputGuard {
    $SceneProof=$false
    $ink=Open-DesktopInk $scale $bindings.annotation
    $script:stage="$scale-$scenario-ink"
    Add-DesktopInk $ink
    Invoke-Control $ink.bar 'anno-save'
    $dialog=Wait-Window $saveTitle
    [void](Wait-Controls $dialog @('picture-save-submit','picture-save-name'))
    [void](Invoke-ImageHistoryViaPanel $dialog $ink.bar)
    Confirm-HistoryOrigin
    . (Join-Path $PSScriptRoot '../picture-ui/import-guard.ps1')
    foreach ($action in 'image.open','pin.image') {
        $script:stage="$scale-$scenario-busy-$action"
        Wait-Window 'Lexift Next' -Closed
        Confirm-HistoryOrigin
        Invoke-ImportConflictPanel $dialog ($Language -eq 'zh') $action
        if ((Wait-Window $saveTitle) -ne $dialog -or ![Desktop]::Owned($app.Id,$ink.bar) -or
            !(Wait-Controls $dialog @('picture-save-submit'))['picture-save-submit'].enabled) {
            throw 'import interrupted desktop ink output'
        }
    }
    Wait-Window 'Lexift Next' -Closed
    Send-Key $dialog 27
    Wait-Window $saveTitle -Closed
    if ((Wait-InkWindow $ink.title) -ne $ink.bar -or !(Wait-Controls $ink.bar @('anno-undo'))['anno-undo'].enabled){
        throw 'preview changed original desktop ink'
    }
    $script:stage="$scale-$scenario-retry"
    [Threading.Thread]::Sleep(170)
    Invoke-Control $ink.bar 'anno-capture-options'
    [void](Wait-Controls $ink.bar @('anno-history'))
    Assert-AnnotationOwner $ink
    Invoke-Control $ink.bar 'anno-history'
    $script:hw=Wait-Window $historyTitle
    [void](Wait-Style 'images-edit')
    $rows=@($lastTree.Keys|Where-Object {$_ -cmatch '^images-row-\d+$'})
    if ($rows.Count -ne 1 -or !$lastTree[$rows[0]].name.Contains('360 × 184')){throw 'missing prior image'}
    Send-Key $hw 27
    Wait-Window $historyTitle -Closed
    Confirm-HistoryOrigin
    Close-DesktopInk $ink
    if ([IO.Path]::Exists((Join-Path $directory 'output.png'))){throw 'preview cancellation wrote on disk'}
    Write-Record 'checks.jsonl' @{test="$scale-$scenario-done";retry=$true;records=1;cancelled=$true;clipboard=$false}
}

function Test-CaptureBrowser {
    $script:stage="$scale-$scenario-confirm"
    $capture=Open-Screen $scale
    Select-Block $capture 80 240 605 335
    $c=$desktopSource.Current
    Send-Key $capture.main 49 16
    [void](Wait-Controls $capture.main @('anno-rectangle') @('anno-rectangle'))
    [Desktop]::Drag($app.Id,$capture.main,($c.X+160),($c.Y+315),245,126)
    [Threading.Thread]::Sleep(150)
    if (!(Wait-Controls $capture.main @('anno-undo'))['anno-undo'].enabled){throw 'missing stroke'}
    $script:hw=Invoke-ImageHistoryViaPanel $capture.main $capture.second
    $script:stage="$scale-$scenario-controls"
    foreach ($action in 'edit','save','pin','copy'){[void](Wait-Style "images-$action" -Disabled)}
    [void](Wait-Style 'images-clear')
    [void](Wait-Style 'images-delete')
    $rows=@($lastTree.Keys|Where-Object {$_ -cmatch '^images-row-\d+$'})
    if ($rows.Count -ne 1 -or !$lastTree[$rows[0]].name.Contains('360 × 184')){throw 'missing prior image'}
    [void](Save-Client $hw $stage)
    Invoke-Style 'images-delete'
    [void](Wait-Style 'images-preview' -Gone)
    Send-Key $hw 27
    Wait-Window $historyTitle -Closed
    $script:stage="$scale-$scenario-resumed"
    $again=Wait-Region $scale ([Diagnostics.Stopwatch]::StartNew())
    if ($again.main -ne $capture.main -or $again.second -ne $capture.second){throw 'capture replaced'}
    $select=Wait-Controls $capture.main @('capture-size','anno-undo')
    if (!$select['anno-undo'].enabled -or $select['capture-size'].name -cne '605 × 335'){throw 'capture history lost'}
    Confirm-HistoryOrigin
    Send-Key $capture.main 67 17
    Wait-RegionClosed $capture
    $image=Read-Frame 'capture-copy.png' 605 335
    try {Assert-Frame $image $c.Color -Ink} finally {$image.Dispose()}
    Write-Record 'checks.jsonl' @{test="$scale-$scenario-done";restored=$true;deleted=$true;clipboard=$false}
}

function Test-HistoryAvailability {
    $session=$app.Id
    $scenario=$Case
    $historyTitle=if ($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    Open-Style
    Copy-Style 'plain'
    Wait-Window 'Lexift Next' -Closed
    $script:stage="$scale-$scenario-origin"
    $originPath=Join-Path $directory 'capture-copy.png'
    $digest=[Native]::Hash($originPath)
    $first=Read-Frame 'capture-copy.png' 360 184
    try {Assert-Frame $first $desktopSource.Current.Color} finally {$first.Dispose()}
    if ($Case -eq 'history-browse'){Test-CaptureBrowser}
    else{Test-InkOutputGuard}
}

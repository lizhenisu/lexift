#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation

function Show-ReusedView([int]$Dpi) {
    Assert-OcrProfile
    Set-OcrSourceForeground $desktopSource -Dpi $Dpi
    $card=$desktopSource.Current
    $owner=$desktopSource.Foreground
    $process=$desktopSource.Pid
    if ($app.HasExited -or $desktopSource.Process.HasExited -or $desktopSource.Process.Id -ne $process -or
        $owner -ne [IntPtr]$card.Hwnd -or ![Desktop]::Owned($process,$owner) -or
        [Lexift.Background.Source]::Free(1,32)){throw 'foreign keyboard source'}
    [Desktop]::Move(($card.X+122),($card.Y+190))
    [Desktop]::Key($process,$owner,32,18)
    $panel=Wait-Window 'Lexift Next'
    $tree=Wait-Controls $panel @('panel-search')
    if (!$tree['panel-search'].focused){throw 'panel focus not ready'}
    if ($manager) {
        Invoke-PanelCommand $panel 'pin manager' 'pin.manage'
        $view=Wait-Window $title
        [void](Wait-Controls $view @('picture-manager','picture-manager-close'))
    } else {
        Invoke-PanelCommand $panel 'tpls' 'history.images'
        $view=Wait-Window $title
        $list=Wait-Controls $view @('images-edit','images-preview')
        $rows=@($list.Keys|Where-Object {$_ -cmatch '^images-row-\d+$'})
        if ($rows.Count -ne 1 -or !$list[$rows[0]].selected -or !$list[$rows[0]].name.Contains('360 × 184')){
            throw 'unexpected list on reactivation'
        }
    }
    Wait-Window 'Lexift Next' -Closed
    if ($app.HasExited -or [Desktop]::GetForegroundWindow() -ne $view -or ![Desktop]::Owned($app.Id,$view)){
        throw 'auxiliary not activated'
    }
    return $view
}

function Test-ReusedOrigin {
    $manager=$Case -eq 'manager-reuse'
    $scenario=$Case
    $title=if ($manager){
        if($Language -eq 'zh'){'Lexift Next · 管理贴图'}else{'Lexift Next · Manage pins'}
    } elseif ($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    if ([IO.Path]::Exists((Join-Path $directory 'history-fixture'))){throw 'unexpected seeded profile'}
    Open-Style
    if ($manager) {
        Send-Key $hw 84 17
        Wait-RegionClosed $pair
        $pin=Assert-StylePin
        Assert-StyleOutput 'plain'
    } else {
        Copy-Style 'plain'
    }
    Wait-Window 'Lexift Next' -Closed
    $script:stage="$scale-$Case-seed"
    $path=Join-Path $directory 'capture-copy.png'
    $hash=[Native]::Hash($path)
    $image=Read-Frame 'capture-copy.png' 360 184
    try {Assert-Frame $image $desktopSource.Current.Color} finally {$image.Dispose()}
    $initial=if ($SameSource){$scale}else{216-$scale}
    $script:stage="$scale-$Case-open"
    $first=Show-ReusedView $initial
    $prior=$desktopSource.Foreground
    $script:stage="$scale-$Case-reactivate"
    $again=Show-ReusedView $scale
    $target=$desktopSource.Foreground
    if ($first -ne $again -or (($prior -eq $target) -ne $SameSource.IsPresent) -or
        ![Desktop]::Owned($desktopSource.Pid,$prior) -or ![Desktop]::Owned($desktopSource.Pid,$target)){
        throw 'target not reused'
    }
    $script:stage="$scale-$Case-transfer"
    $card=$desktopSource.Current
    [Desktop]::Move(($card.X+122),($card.Y+190))
    if ([Lexift.Background.Source]::Free(1,83)){throw 'no capture key'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($app.Id,$again,83,18)
    # No focus adjustment from here. Abort on any unapproved owner.
    $seenInitial=$false
    $seenTarget=$false
    $previous=''
    $changes=0
    do {
        $front=[Desktop]::GetForegroundWindow()
        $actor=if ($front -eq [IntPtr]::Zero){'none'}
            elseif ($front -eq $target){$seenTarget=$true;'current'}
            elseif ($front -eq $prior){$seenInitial=$true;'previous'}
            elseif ($front -eq $again){'view'}
            elseif ([Desktop]::Owned($app.Id,$front)){'host'}
            else{'foreign'}
        if ($actor -ne $previous -and ++$changes -le 32) {
            Write-Record 'handoff.jsonl' @{test=$stage;role=$actor;elapsed_ms=$clock.ElapsedMilliseconds}
            $previous=$actor
        }
        if ($actor -eq 'foreign' -or $app.HasExited -or $clock.ElapsedMilliseconds -gt 6400){
            throw 'invalid reactivation handoff'
        }
        if ($actor -eq 'host' -and [Desktop]::FindAtDpi($app.Id,$overlayTitle,$scale,[IntPtr]::Zero) -eq $front){break}
        [Threading.Thread]::Sleep(10)
    }while($true)
    $current=Wait-Region $scale $clock
    [void](Wait-Controls $current.main @('capture-rectangle','capture-freehand'))
    if ([Desktop]::Alive($app.Id,$first)){throw 'auxiliary still alive during selection'}
    $script:stage="$scale-$Case-return"
    Send-Key $current.main 27
    try {Wait-RegionClosed $current}
    finally {
        $back=[Desktop]::GetForegroundWindow()
        Write-Record 'checks.jsonl' @{test=$stage;manager=$manager;reused=$true;started=$initial;requested=$scale
            same=$SameSource.IsPresent;previous_seen=$seenInitial;target_seen=$seenTarget
            current=($back -eq $target);previous=($back -eq $prior);card=[Desktop]::Owned($desktopSource.Pid,$back)
            retired=(![Desktop]::Alive($app.Id,$current.main) -and ![Desktop]::Alive($app.Id,$current.second))}
    }
    if ($seenInitial -or [Native]::Hash($path) -cne $hash){throw 'redirected to an older source or published on cancel'}
    if ($manager) {
        if (![Desktop]::Owned($app.Id,$pin)){throw 'retained pin lost'}
        Close-StylePin $pin
    }
    Write-Record 'checks.jsonl' @{test="$scale-$Case-end";unchanged=$true;clipboard=$false;cancelled=$true}
}

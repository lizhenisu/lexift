#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function New-MixedPicture([int]$DisplayDpi,[int]$Index) {
    Confirm-PictureFixture
    $before=@([Pin]::VisiblePins($app.Id,$pinTitle))
    $pair=Open-Screen $DisplayDpi
    if (@([Pin]::VisiblePins($app.Id,$pinTitle)).Count -or
        [Desktop]::Owned($app.Id,$textWindow)){throw 'mixed rows no longer visible'}
    foreach ($owner in $before) {
        if (![Desktop]::Alive($app.Id,$owner)){throw 'mixed owner did not survive capture'}
    }
    if ($Index -gt 1 -and (![Desktop]::Alive($app.Id,$hidden) -or [Desktop]::Owned($app.Id,$hidden))) {
        throw 'hidden pin became visible'
    }
    $w=316+17*$Index
    $h=180+11*$Index
    Select-Block $pair 668 426 $w $h
    Send-Key $pair.main 84 17
    Wait-RegionClosed $pair
    $group=Wait-ImageSet ($before.Count+1)
    $extra=@($group | Where-Object {$_ -notin $before})
    if ($extra.Count -ne 1 -or ![Desktop]::Owned($app.Id,$textWindow)) {
        throw 'mixed owner did not survive capture'
    }
    if ($Index -gt 1 -and (![Desktop]::Alive($app.Id,$hidden) -or [Desktop]::Owned($app.Id,$hidden))) {
        throw 'hidden pin became visible'
    }
    $held=$extra[0]
    $area=Wait-Sibling $held $w $h
    if ([Desktop]::GetDpiForWindow($held) -ne $DisplayDpi -or !$display.Work.Contains($area)) {
        throw 'mixed pin geometry changed'
    }
    [void](Wait-Controls $held @('picture-stage'))
    [void][Desktop]::DwmFlush()
    Write-Record 'checks.jsonl' @{test=$stage;added=$Index;dpi=$DisplayDpi;existing=$before.Count;
        preserved=$true;user_hidden=($Index -gt 1);width=$w;height=$h}
    return $held
}

function Assert-MixedPictureOwners {
    Confirm-PictureFixture
    $found=Wait-ImageSet 4
    foreach ($window in $stream,$through,$ordinary,$active) {
        if ($window -notin $found){throw 'mixed rows no longer visible'}
    }
    if (![Desktop]::Owned($app.Id,$textWindow) -or ![Desktop]::Alive($app.Id,$hidden) -or
        [Desktop]::Owned($app.Id,$hidden) -or ![Pin]::Transparent($app.Id,$through) -or
        [Pin]::Transparent($app.Id,$ordinary) -or ![Pin]::Passive($app.Id,$ordinary) -or
        ![Pin]::Passive($app.Id,$stream)) {throw 'mixed pin policy changed'}
    if ($editing) {
        $editor=Wait-Controls $active @('picture-done','picture-stage')
        if ([Pin]::Passive($app.Id,$active) -or $editor['picture-stage'].offscreen) {
            throw 'mixed edit request disappeared'
        }
    }
}

function Test-MixedPictureShutdown {
    $script:stage="$tag/text"
    Confirm-PictureFixture
    $ownerId=$app.Id
    $stream=$pin
    $display=@($displays|Where-Object Dpi -ne $scale)
    if ($display.Count -ne 1){throw 'wrong mixed pin screen'}
    $display=$display[0]
    Invoke-PictureAction 'clipboard-pin.text' 'wztt'
    $textWindow=Wait-VisiblePin $textTitle
    Wait-TestFocus
    $script:stage="$tag/create"
    $hidden=$pin=New-MixedPicture $display.Dpi 1
    Invoke-PinChoice @('hide')
    [void](Wait-ImageSet 1)
    $through=$pin=New-MixedPicture $display.Dpi 2
    Invoke-PinChoice @('window','passthrough')
    Wait-Window 'Lexift Next' -Closed
    $ordinary=New-MixedPicture $display.Dpi 3
    $active=New-MixedPicture $display.Dpi 4
    $editing=$false
    Assert-MixedPictureOwners
    # Keep the identities of all four edges of each of five image surfaces,
    # including the currently hidden one. A transition into editing may
    # retire some edges earlier, so report their actual pre-exit count.
    $targets=@($textWindow)
    foreach ($pin in $stream,$hidden,$through,$ordinary,$active) {
        Assert-PinEdges -Hidden:($pin -eq $hidden)
        $targets+=@($pin)+@($heldEdges)
    }
    if ($targets.Count -ne 26 -or @($targets | Sort-Object -Unique).Count -ne 26) {
        throw 'mixed picture group count'
    }
    $pin=$active
    $copy=$case -notin 'mixedPreview','mixedTrayPreview'
    if ($case -in $retirementCases) {Write-MixedActive 'group' $proof.first}
    if ($copy) {Set-HeldCopy}
    $script:stage="$tag/hold"
    if ($case -eq 'mixedCopy') {
        Invoke-PinChoice @('copy')
    } else {
        $menu=Open-ImageMenu
        Invoke-Control $menu 'picture-menu-edit'
        Wait-Window $popupTitle -Closed
        [void](Wait-PictureReady $active '384 × 224 px')
        [void](Wait-Controls $active @('picture-done','anno-pencil'))
        if ([Desktop]::GetForegroundWindow() -ne $active -or [Pin]::Passive($app.Id,$active)) {
            throw 'mixed editor could not acquire focus'
        }
        $editing=$true
        Save-PictureFrame $active 'editing'
        if ($copy) {Send-Key $active 67 17} else {Send-Key $active 83 17}
    }
    if ($copy) {
        Wait-PinMark 'picture-copy-ready'
    } else {
        $dialog=Wait-Window $saveTitle
        $form=Wait-Controls $dialog @('picture-save-name','picture-save-submit','picture-save-dimensions')
        if ($form['picture-save-dimensions'].name -cne '384 × 224 px'){throw 'mixed preview lost its owner'}
        [void](Save-Client $dialog "$tag-pending")
        $targets+=@($dialog)
    }
    Assert-MixedPictureOwners
    $script:stage="$tag/exit"
    if ($case -in $retirementCases) {
        Invoke-MixedRetirement
        return
    }
    $watch=[Diagnostics.Stopwatch]::StartNew()
    Set-TestFocus
    $panel=Open-HotPanel 32
    $readyMs=$watch.ElapsedMilliseconds
    Assert-MixedPictureOwners
    if (!$copy -and ![Desktop]::Owned($ownerId,$dialog)){throw 'mixed preview lost its owner'}
    $alive=@($targets | Where-Object {[Desktop]::Alive($ownerId,$_)}).Count
    $required=if ($editing){$targets.Count-4}else{$targets.Count}
    if ($alive -lt $required){throw 'mixed pending owner released'}
    Write-Record 'checks.jsonl' @{test=$stage;activity=$case;panel_ms=$readyMs;image_pins=5;text_pins=1;
        owners=$targets.Count;alive_at_exit=$alive;source_dpi=$scale;still_dpi=$display.Dpi;
        through=$true;hidden=$true;editing=$editing;copy=$copy;preview=!$copy}
    Invoke-PanelCommand $panel 'quit' 'app.quit'
    Confirm-Exit
    $elapsed=$watch.ElapsedMilliseconds
    Wait-KeyState 32 $true
    Wait-KeyState 83 $true
    if ([Native]::Inspect($directory,$true) -cne $key){throw 'changed image fixture'}
    foreach ($target in $targets+@($panel)) {
        if ([Desktop]::Alive($ownerId,$target)){throw 'owned window survived controlled shutdown'}
    }
    $cancelled=[bool][Native]::Inspect((Join-Path $directory 'picture-copy-cancelled'),$false)
    $timedOut=[bool][Native]::Inspect((Join-Path $directory 'picture-copy-timeout'),$false)
    $artifacts=@(Get-ChildItem -LiteralPath $directory -File -Force | Where-Object {
        $_.Extension -in '.tmp','.part','.png','.jpg','.jpeg'
    })
    [void](Set-CaptureDocument $desktopSource -Axis Vertical -Dpi $scale -Offset 289)
    Write-Record 'checks.jsonl' @{test=$stage;retired=$targets.Count;exit_ms=$elapsed;code=0;
        retained_source=$true;released_keys=2;cancelled=$cancelled;timed_out=$timedOut;
        artifacts=$artifacts.Count;clipboard=$false}
    if ($timedOut -or $copy -ne $cancelled){throw 'mixed output was not cancelled'}
    if ($artifacts.Count){throw 'mixed process left a staged picture'}
}

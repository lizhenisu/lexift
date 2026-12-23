using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function New-SaveFocusSignal {
    param([ValidateSet('delay','release')][string]$Step)
    Confirm-PictureFixture
    $path=Join-Path $directory "save-focus-$Step"
    if ([IO.Path]::GetDirectoryName($path) -cne $directory -or [Native]::Inspect($path,$false)) {
        throw 'unexpected save signal'
    }
    $value=if ($Step -eq 'delay') {'hold'} else {'resume'}
    $bytes=[Text.Encoding]::ASCII.GetBytes($value)
    $stream=[IO.File]::Open($path,'CreateNew','ReadWrite','Read')
    try {
        $stream.Write($bytes,0,$bytes.Length)
        $stream.Flush($true)
        $created=[Native]::FileIdentity($stream.SafeFileHandle)
    } finally {$stream.Dispose()}
    if ([Native]::Inspect($path,$false) -cne $created) {throw 'unexpected save signal'}
}

function Invoke-GuardedPictureSave([switch]$Retry) {
    Confirm-PictureFixture
    if ($passive -or ($editingPin -and !$Retry)) {
        if ($passive) {
            $menu=Open-ImageMenu
        } else {
            Send-Key $pin 121 16
            $menu=Wait-Window $popupTitle
            [void](Wait-Controls $menu @('picture-menu-done','picture-menu-save'))
        }
        Invoke-Control $menu 'picture-menu-save'
        Wait-Window $popupTitle -Closed
    } elseif (($suite -eq 'saveFocusCancel' -and !$Retry) -or
              ($suite -eq 'saveFocusEditor' -and $Retry)) {
        [Pin]::SaveAs($app.Id,$ownerWindow)
    } else {
        Send-Key $ownerWindow 83 17
    }
}

function Confirm-SaveFocusHandoff {
    # Create and activate only a verified controller HWND on the other display.
    # No key is sent to it. An unrelated foreground change stops the run.
    $other=$displays | Where-Object {$_.Dpi -in 96,120 -and $_.Dpi -ne $dpiValue} | Select-Object -First 1
    if ($null -eq $other) {throw 'second save display unavailable'}
    [Desktop]::Move(($other.Work.Left+128),($other.Work.Top+96))
    $handoff=[Desktop]::PrepareLaunch()
    try {
        if ($handoff -eq $source.Window -or ![Desktop]::Owned($PID,$handoff) -or
            [Desktop]::GetForegroundWindow() -ne $handoff -or
            [Desktop]::GetDpiForWindow($handoff) -ne $other.Dpi) {throw 'save focus fixture changed'}
        New-SaveFocusSignal release
        $watch=[Diagnostics.Stopwatch]::StartNew()
        $released=$false
        do {
            if ($app.HasExited -or ![Desktop]::Owned($app.Id,$ownerWindow)) {throw 'save owner changed'}
            if ([Desktop]::GetForegroundWindow() -ne $handoff -or
                [Desktop]::Find($app.Id,$saveTitle) -ne [IntPtr]::Zero) {throw 'save preview took focus'}
            if (!$released -and [Native]::Inspect((Join-Path $directory 'save-focus-released'),$false)) {
                $released=$true
                $watch.Restart()
            }
            if (!$released -and $watch.ElapsedMilliseconds -gt 2200) {throw 'save preview outlived release'}
            [Threading.Thread]::Sleep(12)
        } until ($released -and $watch.ElapsedMilliseconds -ge 700)
        Wait-PinMark 'save-focus-released'
        Assert-CopyDirectory
        if ([Desktop]::GetForegroundWindow() -ne $handoff) {throw 'save preview took focus'}
        Write-Record 'checks.jsonl' @{test=$stage;handoff_dpi=$other.Dpi;owner_dpi=$dpiValue;
            retained_focus=$true;preview=$false;published=$false;after_release_ms=$watch.ElapsedMilliseconds}
    } finally {[Desktop]::Release($handoff)}
}

function Test-SaveFocus {
    $script:stage="$tag/prepare-save"
    $passive=$suite -eq 'saveFocusPin'
    $editingPin=$suite -eq 'saveFocusEdit'
    $isPin=$passive -or $editingPin
    if ($isPin) {
        $pin=Wait-ImagePin 400 240
        Wait-TestFocus
        Invoke-PinChoice @('direction','right')
        if ((Wait-ImagePin 240 400) -ne $pin) {throw 'save owner changed'}
        if ($editingPin) {Open-PinEditor}
        $ownerWindow=$pin
        $title=$pinTitle
    } else {
        $ownerWindow=Wait-Window $editorTitle
        $title=$editorTitle
        [void](Wait-PictureReady $ownerWindow '400 × 240 px')
        Invoke-Control $ownerWindow 'picture-rotate-right'
    }
    if (!$passive) {[void](Wait-PictureReady $ownerWindow '240 × 400 px')}
    if ([Desktop]::GetDpiForWindow($ownerWindow) -ne $dpiValue) {throw 'initial monitor'}
    New-SaveFocusSignal delay
    $script:stage="$tag/held-preview"
    Invoke-GuardedPictureSave
    Wait-PinMark 'save-focus-ready'
    $initial=if ($passive) {$source.Window} else {$ownerWindow}
    if ([Desktop]::GetForegroundWindow() -ne $initial -or
        [Desktop]::Find($app.Id,$saveTitle) -ne [IntPtr]::Zero) {throw 'save owner changed'}
    if ($suite -eq 'saveFocusCancel') {
        $script:stage="$tag/cancel-before-preview"
        Send-Key $ownerWindow 27
        Wait-PinMark 'save-focus-cancelled'
        New-SaveFocusSignal release
        if ([Desktop]::GetForegroundWindow() -ne $initial) {throw 'save owner changed'}
    } else {
        $script:stage="$tag/switch-before-preview"
        Confirm-SaveFocusHandoff
    }
    Confirm-PictureFixture
    if ([Native]::Inspect((Join-Path $directory 'save-focus-timeout'),$false) -or
        [Desktop]::Find($app.Id,$saveTitle) -ne [IntPtr]::Zero) {throw 'save preview outlived release'}
    Assert-CopyDirectory
    $script:stage="$tag/unpublished"
    # Imported files have no history until success. A clipboard pin has its
    # original dimensions until a successful save of the rotated document.
    $history=if ($isPin) {Open-OriginHistory 1 '400 × 240'} else {Open-OriginHistory 0 ''}
    Close-OriginHistory $history
    $script:stage="$tag/save-retry"
    if ($passive) {
        if ((Wait-ImagePin 240 400) -ne $ownerWindow) {throw 'save owner changed'}
        Set-TestFocus
    } else {
        if (![Desktop]::Owned($app.Id,$ownerWindow)) {throw 'save owner changed'}
        $tree=Wait-PictureReady $ownerWindow '240 × 400 px'
        if (!$tree['picture-undo'].enabled -or $tree.ContainsKey('picture-feedback')) {
            throw 'save retry changed state'
        }
        # A verified status readout is a neutral click target inside the owner.
        Invoke-Control $ownerWindow 'picture-dimensions'
        if ((Wait-Window $title) -ne $ownerWindow) {throw 'save owner changed'}
    }
    Assert-FixturePixels 'fixture' 'source'
    Invoke-GuardedPictureSave -Retry
    $dialog=Wait-Window $saveTitle
    Wait-SavedDimensions $dialog '240 × 400 px'
    $replace=$suite -eq 'saveFocusCancel'
    $form=Wait-Controls $dialog @('picture-save-submit')
    $caption=if ($zh) {'替换文件'} else {'Replace file'}
    if (($form['picture-save-submit'].name -ceq $caption) -ne $replace) {
        throw 'replacement not confirmed'
    }
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    if ($replace) {
        # Ctrl+S on the original imported editor addresses only the isolated
        # fixture. The cancelled Ctrl+Shift+S must not have left an export.
        Assert-FixturePixels 'fixture' 'rotate'
        if ([Native]::Inspect((Join-Path $directory 'output.png'),$false)) {throw 'unexpected image output'}
    } else {
        Assert-FixturePixels 'output' 'rotate'
        Assert-FixturePixels 'fixture' 'source'
    }
    if ($editingPin) {
        if ((Wait-Window $pinTitle) -ne $pin -or [Pin]::Passive($app.Id,$pin)) {throw 'save owner changed'}
        [void](Wait-Controls $pin @('picture-done','picture-stage'))
        Invoke-Control $pin 'picture-done'
    }
    if ($isPin) {
        if ((Wait-ImagePin 240 400) -ne $pin) {throw 'save owner changed'}
        Wait-TestFocus
        Invoke-PinChoice @('close')
        Wait-Window $pinTitle -Closed
    } else {
        if ((Wait-Window $editorTitle) -ne $ownerWindow) {throw 'save owner changed'}
        Send-Key $ownerWindow 27
        Wait-Window $editorTitle -Closed
    }
    $script:stage="$tag/verified-retry"
    $updated=Open-OriginHistory 1 '240 × 400'
    if ($isPin -and $updated.rows[0] -cne $history.rows[0]) {throw 'clipboard image origin lost'}
    Close-OriginHistory $updated
    Write-Record 'checks.jsonl' @{test=$stage;owner_retained=$true;history_unchanged_before_retry=$true;
        save_retry=$true;replace=$replace;pixels=96000;clipboard=$false;editing_pin=$editingPin;passive=$passive}
}

#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Confirm-RetainedOwners([hashtable]$Owners,[switch]$Hidden) {
    Confirm-PictureFixture
    $visible=@([Pin]::VisiblePins($app.Id,$pinTitle))
    $expected=if ($Hidden){0}else{$Owners.Count}
    if ($visible.Count -ne $expected) {throw 'retained pin count changed'}
    foreach ($handle in $Owners.Keys) {
        if (![Desktop]::Alive($app.Id,$handle) -or (!$Hidden -and $handle -notin $visible) -or
            ![Pin]::Passive($app.Id,$handle)) {throw 'retained pin set changed'}
        if (!$Hidden) {
            $bounds=[Desktop]::Client($app.Id,$handle)
            if ($bounds.Width -ne 450 -or $bounds.Height -ne 380){throw 'retained pin size changed'}
        }
        foreach ($side in 'Top','Right','Bottom','Left') {
            $strip=[Pin]::Edge($app.Id,$handle,$side,!$Hidden)
            if ($strip -eq [IntPtr]::Zero -or $strip -ne $Owners[$handle][$side]) {
                throw 'retained edge identity changed'
            }
        }
    }
}

function Add-RetainedOwner([hashtable]$Owners,[hashtable]$Current) {
    Confirm-PictureFixture
    Send-Key $Current.main 84 17
    Wait-RegionClosed $Current
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        $more=@([Pin]::VisiblePins($app.Id,$pinTitle) | Where-Object {!$Owners.ContainsKey($_)})
        if ($more.Count -eq 1) {break}
        if ($more.Count -gt 1 -or $watch.ElapsedMilliseconds -gt 3000) {throw 'retained pin not ready'}
        [Threading.Thread]::Sleep(20)
    } while ($true)
    $handle=$more[0]
    [void][Desktop]::DwmFlush()
    $edges=@{}
    foreach ($side in 'Top','Right','Bottom','Left') {$edges[$side]=[Pin]::Edge($app.Id,$handle,$side,$true)}
    $Owners[$handle]=$edges
    Confirm-RetainedOwners $Owners
    return $handle
}

function New-RegionKeyOrigin([IntPtr]$PinWindow) {
    Confirm-PictureFixture
    $owner=$desktopSource.Foreground
    $process=$desktopSource.Pid
    $outline=[IntPtr]::Zero
    if ($desktopSource.Closed -or $desktopSource.Process.HasExited -or
        $owner -ne [IntPtr]$card.Hwnd -or [Desktop]::GetForegroundWindow() -ne $owner -or
        ![Desktop]::Owned($process,$owner)) {throw 'held keyboard origin not available'}
    if ($case -eq 'reuseMenu') {
        $area=[Desktop]::Client($app.Id,$PinWindow)
        [Pin]::RightFromProbe($app.Id,$PinWindow,$process,$owner,($area.Left+74),($area.Top+84))
        $owner=Wait-Window $popupTitle
        [void](Wait-Controls $owner @('picture-menu-copy','picture-menu-edit'))
        $process=$app.Id
    } elseif ($case -in 'reuseHistory','reuseManager') {
        # Keep the real fixture as the return target of the hot panel. The
        # usual helper activates a different HWND before invoking Alt+Space.
        [Desktop]::Key($process,$owner,32,18)
        $panel=Wait-Window 'Lexift Next'
        $tree=Wait-Controls $panel @('panel-search')
        if (!$tree['panel-search'].focused) {throw 'held keyboard origin not available'}
        if ($case -eq 'reuseHistory') {
            $title=if ($zh){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
            Invoke-PanelCommand $panel 'tpls' 'history.images'
            $owner=Wait-Window $title
            [void](Wait-Controls $owner @('images-edit','images-preview'))
        } else {
            Invoke-PanelCommand $panel 'pin manager' 'pin.manage'
            $owner=Wait-Window $managerTitle
            [void](Wait-Controls $owner @('picture-manager','picture-manager-close'))
            Wait-Window 'Lexift Next' -Closed
            Send-Key $owner 13
            $outline=Wait-VisiblePin 'Lexift Next'
            if (![Pin]::Passive($app.Id,$outline) -or
                [Desktop]::GetForegroundWindow() -ne $owner){throw 'outline took focus'}
        }
        $process=$app.Id
    }
    return @{pid=$process;window=$owner;outline=$outline}
}

function Open-FromRetainedWindow([hashtable]$Origin,[hashtable]$Owners) {
    Confirm-PictureFixture
    $window=$Origin.window
    if (![Desktop]::Owned($Origin.pid,$window) -or $window -ne [Desktop]::GetForegroundWindow() -or
        [Lexift.Background.Source]::Free(1,83)) {throw 'held keyboard origin not available'}
    $cursor=[Desktop]::Cursor()
    if ($cursor.X -lt $card.X -or $cursor.X -ge $card.X+$card.Width -or $cursor.Y -lt $card.Y -or
        $cursor.Y -ge $card.Y+$card.Height) {throw 'wrong active display'}
    $watch=[Diagnostics.Stopwatch]::StartNew()
    # Do not activate the source, the Capture UI or another process here.
    [Desktop]::Key($Origin.pid,$window,83,18)
    $last=''
    $changes=0
    do {
        $front=[Desktop]::GetForegroundWindow()
        $old=[Desktop]::Alive($Origin.pid,$window)
        $actor=if ($front -eq $window){'origin'}elseif ($front -eq $desktopSource.Foreground){'probe'}
               elseif ($front -eq [IntPtr]::Zero){'none'}elseif ([Desktop]::Owned($app.Id,$front)){'host'}
               else {'external'}
        $anchors=@([Pin]::VisiblePins($app.Id,$pinTitle)).Count
        $layers=@([Pin]::VisiblePins($app.Id,$overlayTitle))
        $outlined=$Origin.outline -ne [IntPtr]::Zero -and [Desktop]::Alive($app.Id,$Origin.outline)
        $sig="$old/$actor/$anchors/$($layers.Count)/$outlined"
        if ($sig -cne $last -and $changes -lt 32) {
            Write-Record 'handoff.jsonl' @{stage=$stage;elapsed_ms=$watch.ElapsedMilliseconds;
                prior_alive=$old;foreground=$actor;visible_pins=$anchors;frames=$layers.Count;outline=$outlined}
            $last=$sig
            ++$changes
        }
        if ($front -in $layers -and $layers.Count -eq 2){break}
        if ($app.HasExited -or $watch.ElapsedMilliseconds -gt 6300) {
            Write-Record 'checks.jsonl' @{test=$stage;elapsed_ms=$watch.ElapsedMilliseconds;
                origin_retired=!$old;foreground=$actor;restored=$anchors -eq $Owners.Count;outline=$outlined}
            throw 'Alt+S did not transfer focus'
        }
        [Threading.Thread]::Sleep(12)
    } while ($true)
    $current=Wait-Region $scale $watch
    [void](Wait-Controls $current.main @('capture-rectangle','capture-polygon','capture-freehand'))
    if ($Origin.pid -eq $app.Id -and ([Desktop]::Alive($app.Id,$window) -or
        ($Origin.outline -ne [IntPtr]::Zero -and [Desktop]::Alive($app.Id,$Origin.outline)))) {
        throw 'retired keyboard origin still alive'
    }
    Confirm-RetainedOwners $Owners -Hidden
    return $current
}

function Restore-RetainedBlock($Current,[switch]$CheckChord) {
    if ($CheckChord) {
        Send-Key $Current.main 82 17
        [Threading.Thread]::Sleep(115)
        $before=Wait-Controls $Current.main @('capture-rectangle')
        if ($before.ContainsKey('anno-copy')) {throw 'Ctrl+R entered edit'}
    }
    Send-Key $Current.main 82
    $selection=Wait-Controls $Current.main @('capture-size','anno-copy','anno-pin')
    if ($selection['capture-size'].name -cne '450 × 380' -or !$selection['anno-copy'].enabled) {
        throw 'retained geometry unavailable'
    }
}

function Assert-RetainedOutput([int]$Offset) {
    Confirm-PictureFixture
    $path=Join-Path $directory 'capture-copy.png'
    if (![Native]::Inspect($path,$false)) {throw 'region output unavailable'}
    $bitmap=[Drawing.Bitmap]::new($path)
    try {
        if ($bitmap.Width -ne 450 -or $bitmap.Height -ne 380){throw 'frame dimensions'}
        $bounds=[Drawing.Rectangle]::new(0,0,450,380)
        $pixels=$bitmap.LockBits($bounds,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
        try {
            $exact=[Pin]::NumberedDocument($pixels.Scan0,$pixels.Stride,450,380,600,340,$true,$Offset)
        } finally {$bitmap.UnlockBits($pixels)}
    } finally {$bitmap.Dispose()}
    if ($exact -ne 171000){throw 'unexpected unverified area'}
    Write-Record 'checks.jsonl' @{test=$stage;offset=$Offset;exact=$exact;decoder='GDI+';clipboard=$false}
}

function Get-RetainedHistoryFrame($Current,[hashtable]$Owners,[IntPtr]$Window) {
    Confirm-PictureFixture
    $script:stage="$tag/older"
    Send-Key $Current.main 188
    $tree=Wait-Controls $Current.main @('capture-size','anno-copy')
    if ($tree['capture-size'].name -cne '450 × 380'){throw 'retained geometry unavailable'}
    $notice=if ($zh){'请先按句号键回到本次画面'}else{'Press . to return to the current screen'}
    foreach ($commandKey in 116,76,71,87) {
        $script:stage="$tag/guard-$commandKey"
        $alt=if ($commandKey -eq 87){18}else{0}
        Send-Key $Current.main $commandKey $alt
        $tree=Wait-Controls $Current.main @('capture-feedback','capture-size','anno-copy')
        if ($tree['capture-feedback'].name -cne $notice) {throw 'wrong historical command feedback'}
        if ($tree['capture-size'].name -cne '450 × 380' -or !$tree['anno-copy'].enabled -or
            [Desktop]::GetForegroundWindow() -ne $Current.main -or ![Desktop]::Owned($app.Id,$Current.second) -or
            [Native]::Inspect((Join-Path $directory 'capture-copy.png'),$false)) {
            throw 'historical command changed the source'
        }
        Confirm-RetainedOwners $Owners -Hidden
        if ($commandKey -eq 87) {[void](Save-Client $Current.main "$tag-protected")}
        Send-Key $Current.main 27
        Wait-Absent $Current.main @('capture-feedback')
        $tree=Wait-Controls $Current.main @('capture-size','anno-copy')
        if ($tree['capture-size'].name -cne '450 × 380' -or !$tree['anno-copy'].enabled -or
            [Desktop]::GetForegroundWindow() -ne $Current.main){throw 'Escape dismissed historical selection'}
        Write-Record 'checks.jsonl' @{test=$stage;code=$commandKey;alt=($alt -eq 18);returned=$true;feedback=$true}
    }
    $script:stage="$tag/publish-old"
    Send-Key $Current.main 67 17
    Wait-RegionClosed $Current
    Confirm-RetainedOwners $Owners
    Assert-RetainedOutput 149
    $script:stage="$tag/return-current"
    $next=Open-FromRetainedWindow (New-RegionKeyOrigin $Window) $Owners
    Send-Key $next.main 188
    [void](Wait-Controls $next.main @('capture-size','anno-copy'))
    Send-Key $next.main 190
    # A hovered window may already have a size hint. Only a confirmed
    # selection owns the output controls on return to the current frame.
    Wait-Absent $next.main @('anno-copy','anno-save','anno-pin')
    $tree=Wait-Controls $next.main @('capture-rectangle')
    if ($tree.ContainsKey('capture-feedback') -or $tree.ContainsKey('anno-save')) {
        throw 'prior region survived current frame'
    }
    return $next
}

function Test-RetainedRegions {
    $owners=@{}
    $total=if ($case -eq 'reusePins'){$Retained}else{1}
    $script:stage="$tag/first"
    Select-Block $pair 600 340 450 380
    $current=$pair
    for ($number=1;$number -le $total;++$number) {
        $script:stage="$tag/pin-$number"
        $latest=Add-RetainedOwner $owners $current
        $offset=201+73*$number
        [void](Set-CaptureDocument $desktopSource -Axis Vertical -Dpi $scale -Offset $offset)
        [void][Desktop]::DwmFlush()
        $script:stage="$tag/foreground-$number"
        $origin=New-RegionKeyOrigin $latest
        $script:stage="$tag/recall-$number"
        $current=Open-FromRetainedWindow $origin $owners
        if ($case -eq 'reuseFrame') {
            $current=Get-RetainedHistoryFrame $current $owners $latest
        }
        if ($case -eq 'reuseManager') {
            # An explicit cancellation while still in the empty chooser must
            # restore existing pins without restoring the transient locator.
            Send-Key $current.main 27
            Wait-RegionClosed $current
            Confirm-RetainedOwners $owners
            $script:stage="$tag/after-cancel"
            $current=Open-FromRetainedWindow @{window=$desktopSource.Foreground;
                pid=$desktopSource.Pid;outline=[IntPtr]::Zero} $owners
        }
        Restore-RetainedBlock $current -CheckChord:($number -eq 1)
        if ($number -eq 1 -or $number -eq $total) {
            [void](Save-Client $current.main "$tag-restored-$number")
        }
        Send-Key $current.main 67 17
        Wait-RegionClosed $current
        Confirm-RetainedOwners $owners
        Assert-RetainedOutput $offset
        if ($number -lt $total) {
            $script:stage="$tag/repeat-$number"
            $current=Open-FromRetainedWindow (New-RegionKeyOrigin $latest) $owners
            Restore-RetainedBlock $current
        }
    }
    $script:stage="$tag/retire"
    foreach ($handle in $owners.Keys) {[Desktop]::Close($app.Id,$handle)}
    # The title-only helper deliberately rejects multiple matches. Check
    # every known handle and edge first while these windows close together.
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-PictureFixture
        $left=0
        foreach ($handle in $owners.Keys) {
            if ([Desktop]::Alive($app.Id,$handle)){++$left}
            foreach ($edge in $owners[$handle].Values) {if ([Desktop]::Alive($app.Id,$edge)){++$left}}
        }
        if ($left -eq 0) {break}
        if ($watch.ElapsedMilliseconds -gt 4000){throw 'retained pin set changed'}
        [Threading.Thread]::Sleep(22)
    } while ($true)
    Wait-Window $pinTitle -Closed
    Write-Record 'checks.jsonl' @{test=$stage;retired=$owners.Count*5;images=$owners.Count;ctrl_r_ignored=$true}
}

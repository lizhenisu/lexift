using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace System.Drawing

# H-15/H-16. The origin DPI is a profile label. Within a single process
# each new capture explicitly chooses which fixture window owns the keys.
# Run on the guarded, horizontally adjacent 96/120 DPI fixture pair.
# Use -BusyBindings only with the existing Alt+1 and Alt+A conflicts.
# pwsh -NoProfile -File scripts/capture-style/run.ps1 -Case replay-seam -Binary $exe -Language en
# python -I -B scripts/capture-style/results.py replay-seam $sha $stamp
# The second command is required to independently verify the originals
# and GDI+ readbacks. -Dpi chooses the first host, not a topology change.
function Assert-SeamSession {
    Assert-OcrProfile
    if ($app.HasExited -or $app.Id -ne $sessionPid -or $desktopSource.Closed -or
        $desktopSource.Process.HasExited -or $desktopSource.Pid -ne $sourcePid -or
        [IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$sessionPid -or
        [IO.Path]::Exists((Join-Path $directory 'history-fixture'))) {throw 'replay session changed'}
}

function Open-SeamSurface([int]$Scale,[int]$Palette,[string]$Step) {
    $script:stage="$originDpi-cross-$Step"
    Assert-SeamSession
    Set-SourcePalette $Palette
    # Open-ShapeSource reads this local $Scale, verifies both controlled
    # HWNDs are unobscured and uses the existing guarded Alt+S launcher.
    $opened=Open-ShapeSource
    if ($desktopSource.Current.Dpi -ne $Scale -or [Desktop]::GetDpiForWindow($opened.main) -ne $Scale) {
        throw 'unexpected capture origin'
    }
    $events.Clear()
    $events.Add("start-$Scale-$Palette")
    return $opened
}

function Step-Seam([ValidateSet('older','newer','previous','next')][string]$Action,
        [ValidateSet('seam','peer','live')][string]$Geometry) {
    Assert-SeamSession
    $code=switch ($Action) {'older' {82} 'newer' {82} 'previous' {188} 'next' {190}}
    $size=switch ($Geometry) {'seam' {'452 × 204'} 'peer' {'312 × 163'} 'live' {''}}
    Invoke-ReplayKey $code $size -Shift:($Action -eq 'newer')
    $events.Add("$Action-$Geometry")
}

function Assert-SeamEditing([ValidateSet('drawn','undone','blank')][string]$State) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-SeamSession
        $tree=Wait-Controls $pair.main @('capture-size','anno-copy','anno-undo','anno-redo')
        if ([Desktop]::GetForegroundWindow() -ne $pair.main) {throw 'lost editing focus'}
        if ($tree['anno-undo'].enabled -eq ($State -eq 'drawn') -and
            $tree['anno-redo'].enabled -eq ($State -eq 'undone')) {break}
        if ($timer.ElapsedMilliseconds -gt 1700) {throw 'unexpected annotation stack'}
        [Threading.Thread]::Sleep(32)
    } while ($true)
    $events.Add($State)
}

function New-SeamInk([int]$X,[int]$Y) {
    Invoke-Control $pair.main 'anno-rectangle'
    [Threading.Thread]::Sleep(145)
    [Desktop]::Drag($app.Id,$pair.main,$X,$Y,96,84)
    Assert-SeamEditing drawn
}

function Confirm-SeamSwitch([switch]$Keep) {
    Assert-SeamSession
    Send-Key $pair.main 188
    $tree=Wait-Controls $pair.main @('capture-reset','capture-keep')
    $switch=if ($Language -eq 'zh') {'切换画面'} else {'Switch frame'}
    $edit=if ($Language -eq 'zh') {'继续编辑'} else {'Keep editing'}
    if ($tree['capture-reset'].name -cne $switch -or $tree['capture-keep'].name -cne $edit -or
        !$tree['capture-reset'].enabled -or !$tree['capture-keep'].enabled) {throw 'incorrect frame confirmation'}
    if ($Keep) {
        Send-Key $pair.main 27
        $events.Add('keep')
    } else {
        Send-Key $pair.main 13
        $events.Add('discard')
    }
    Wait-Switch $pair '452 × 204'
    if ($Keep) {Assert-SeamEditing drawn} else {Assert-SeamEditing blank}
}

function Save-SeamResult([IntPtr]$Owner,[switch]$Single) {
    Assert-SeamSession
    $startDpi=$desktopSource.Current.Dpi
    $endDpi=[Desktop]::GetDpiForWindow($Owner)
    $width,$height=if ($Single) {312,163} else {452,204}
    $tree=Wait-Controls $Owner @('capture-size','anno-copy')
    if ([Desktop]::GetForegroundWindow() -ne $Owner -or $Owner -notin $pair.main,$pair.second -or
        $tree['capture-size'].name -cne "$width × $height") {throw 'wrong output owner or dimensions'}
    $path=Join-Path $directory 'capture-copy.png'
    $before=if ([IO.File]::Exists($path)) {Assert-OcrPath $path $directory;[Native]::Hash($path)} else {''}
    # Native-tests writes this PNG in the verified profile, never to the clipboard.
    Send-Key $Owner 67 17
    Wait-RegionClosed $pair
    Assert-SeamSession
    Assert-OcrPath $path $directory
    Assert-OcrPath $evidence (Join-Path $root 'target/m10') -Directory
    $raw=Join-Path $evidence "$stage-source.png"
    $identityKey=[Native]::Inspect($path,$false)
    $lease=[IO.File]::Open($path,'Open','Read','Read')
    try {
        if ([Native]::FileIdentity($lease.SafeFileHandle) -cne $identityKey -or
            $lease.Length -le 0 -or $lease.Length -gt 8MB) {throw 'unexpected PNG source'}
        $copy=[IO.File]::Open($raw,'CreateNew','Write','None')
        try {$lease.CopyTo($copy)} finally {$copy.Dispose()}
    } finally {$lease.Dispose()}
    $digest=[Native]::Hash($raw)
    if ($digest -ceq $before) {throw 'stale capture destination'}
    $image=Read-Frame 'capture-copy.png' $width $height
    try {
        $first=$image.GetPixel(0,0)
        $last=$image.GetPixel(($width-1),($height-1))
        if ($first.A -ne 255 -or $last.A -ne 255 -or
            ($first.ToArgb() -eq $last.ToArgb()) -ne [bool]$Single) {throw 'unexpected card endpoints'}
    } finally {$image.Dispose()}
    if ([Native]::Inspect($path,$false) -cne $identityKey -or [Native]::Hash($path) -cne $digest) {
        throw 'capture changed while decoding'
    }
    $saved=Join-Path $evidence "$stage.png"
    Assert-OcrPath $saved $evidence
    Write-Record 'checks.jsonl' @{test=$stage;start=$startDpi;finish=$endDpi;left=$left.Dpi;right=$right.Dpi
        events=$events.ToArray();width=$width;height=$height;source_png=$digest;evidence_png=[Native]::Hash($saved)
        same_session=$true;both_retired=$true;focus_restored=$true}
    return $digest
}

function Test-ReplaySeam {
    $sessionPid=$app.Id
    $sourcePid=$desktopSource.Pid
    $originDpi=$scale
    $peerDpi=if ($scale -eq 96) {120} else {96}
    $events=[Collections.Generic.List[string]]::new()
    $left,$right=@($desktopSource.Displays|Sort-Object X)
    $joint=[int]$right.X
    $top=[Math]::Max([int]$left.Y,[int]$right.Y)+276
    if ($left.X+$left.Width -ne $joint -or $left.Dpi -eq $right.Dpi) {throw 'adjacent dual-DPI displays required'}
    foreach ($card in $left,$right) {
        if ($card.Y+$card.Height -lt $top+280 -or $card.TextRect.X-$card.X -lt 620 -or
            $card.X+$card.Width-($card.TextRect.X+$card.TextRect.Width) -lt 320) {
            throw 'fixture has insufficient unmarked physical margins'
        }
    }
    $isLeft=$left.Dpi -eq $originDpi
    $pair=Open-SeamSurface $originDpi 0 original
    # The release point is on the other display, in either drag direction.
    if ($isLeft) {[Desktop]::Drag($app.Id,$pair.main,($joint-208),$top,451,203)}
    else {[Desktop]::Drag($app.Id,$pair.main,($joint+243),($top+203),-451,-203)}
    $events.Add('release-peer')
    $original=Save-SeamResult $pair.second

    $pair=Open-SeamSurface $peerDpi 1 peer
    Select-Block $pair 242 212 312 163
    $events.Add('select-peer')
    [void](Save-SeamResult $pair.main -Single)

    $pair=Open-SeamSurface $originDpi 1 ink
    Step-Seam older peer
    Step-Seam older seam
    $start=if ($isLeft) {$joint-208} else {$joint}
    New-SeamInk ($start+56) ($top+58)
    Step-Seam newer peer
    Assert-SeamEditing drawn
    Send-Key $pair.main 90 17
    Assert-SeamEditing undone
    Step-Seam older seam
    Assert-SeamEditing undone
    Send-Key $pair.main 89 17
    Assert-SeamEditing drawn
    Confirm-SeamSwitch -Keep
    [void](Save-SeamResult $pair.main)

    $pair=Open-SeamSurface $originDpi 1 remote
    Select-Block $pair 211 233 330 168
    $card=$desktopSource.Current
    New-SeamInk ($card.X+262) ($card.Y+283)
    Confirm-SeamSwitch
    Step-Seam previous peer
    Step-Seam previous seam
    # Recall the other monitor's geometry on the first frozen desktop.
    # Leave the keyboard on the original monitor and verify the crop's colour.
    Step-Seam older seam
    Step-Seam older peer
    [void](Save-SeamResult $pair.main -Single)

    $pair=Open-SeamSurface $peerDpi 0 clean
    Step-Seam previous peer
    Step-Seam previous seam
    Assert-SeamEditing blank
    # The successful ink output contributes its underlying frozen desktop,
    # not the flattened annotation layer. Geometry and frame cursors differ.
    Step-Seam older peer
    Step-Seam older seam
    Step-Seam newer peer
    Step-Seam older seam
    [void](Save-SeamResult $pair.main)

    $pair=Open-SeamSurface $peerDpi 0 resume
    Set-SourcePalette 1
    $events.Add('underlay-changed')
    Step-Seam previous seam
    Step-Seam previous peer
    Step-Seam next seam
    Step-Seam next live
    Step-Seam older seam
    Assert-SeamEditing blank
    if ((Save-SeamResult $pair.main) -cne $original) {throw 'resuming the current frame recaptured the desktop'}
}

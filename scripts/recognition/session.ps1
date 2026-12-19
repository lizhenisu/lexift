using namespace Lexift.Appearance
using namespace System.IO.Compression
using namespace System.Windows.Automation

function Install-RecognitionInput {
    # Resolve approved names from the manifest, never from a ZIP member path.
    Assert-OcrProfile
    $catalog=$catalogs['base']
    $base=Join-Path $ocrRoot 'v1'
    New-Item -ItemType Directory -Path $base | Out-Null
    Assert-OcrPath $base $directory -Directory
    $zip=[ZipArchive]::new($leases[0],[ZipArchiveMode]::Read,$true)
    try {
        if ($zip.Entries.Count -ne $catalog.files.Count) {throw 'unexpected archive content'}
        foreach ($file in $catalog.files) {
            if ($file.name -cnotmatch '^[a-zA-Z0-9_-]+\.(txt|onnx|dll)$') {throw 'unsafe name'}
            $item=@($zip.Entries|Where-Object Name -ceq $file.name)
            if ($item.Count -ne 1 -or $item[0].Length -ne $file.bytes){throw 'unexpected archive member'}
            [ZipFileExtensions]::ExtractToFile($item[0],(Join-Path $base $file.name),$false)
        }
    } finally { $zip.Dispose() }
    Assert-OcrPackages -Base
}

function Save-RecognitionUsage([string]$Label) {
    $app.Refresh()
    Write-Record 'memory.jsonl' @{point=$Label; handles=$app.HandleCount; private=$app.PrivateMemorySize64; working=$app.WorkingSet64; threads=$app.Threads.Count}
}
function Open-Region([int]$Scale) {
    Set-OcrSourceForeground $desktopSource -Dpi $Scale
    $card=$desktopSource.Current
    $before=[Desktop]::Cursor()
    [Desktop]::Move(($card.X+104),($card.Y+108))
    $originCursor=[Desktop]::Cursor()
    if ($originCursor.X -ne $card.X+104 -or $originCursor.Y -ne $card.Y+108) {
        $unchanged=$before.X -eq $originCursor.X -and $before.Y -eq $originCursor.Y
        [void][Desktop]::DwmFlush()
        $originCursor=[Desktop]::Cursor()
        $retry=$unchanged -and $originCursor.X -eq $before.X -and $originCursor.Y -eq $before.Y
        if ($retry -and [Desktop]::GetForegroundWindow() -eq $desktopSource.Foreground) {
            [Desktop]::Move(($card.X+104),($card.Y+108))
            [void][Desktop]::DwmFlush()
            $originCursor=[Desktop]::Cursor()
        }
        $settled=$originCursor.X -eq $card.X+104 -and $originCursor.Y -eq $card.Y+108
        Write-Record 'input.jsonl' @{stage=$stage; prior=$unchanged; retry=$retry; settled=$settled}
        if (-not $settled) {throw 'test pointer not at requested display'}
    }
    if ($app.HasExited -or [Lexift.Background.Source]::Free(1,84)) {throw 'missing owned hotkey'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($desktopSource.Pid,$desktopSource.Foreground,84,18)
    return Wait-Region $Scale $clock
}
function Wait-Region([int]$Scale,[Diagnostics.Stopwatch]$Clock) {
    do {
        $front=[Desktop]::GetForegroundWindow()
        if ([Desktop]::Owned($app.Id,$front)) {
            $other=[Desktop]::FindExcept($app.Id,$overlayTitle,$front)
            if ($other -ne [IntPtr]::Zero -and [Desktop]::FindExcept($app.Id,$overlayTitle,$other) -eq $front) {break}
        }
        if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 6800) {
            $settings=[Desktop]::Find($app.Id,$settingsTitle)
            $notice=[Desktop]::Find($app.Id,'Lexift Next')
            Write-Record 'failure.json' @{settings=($settings -ne [IntPtr]::Zero); notice=($notice -ne [IntPtr]::Zero); exited=$app.HasExited}
            throw 'screen clients did not open'
        }
        [Threading.Thread]::Sleep(6)
    }while($true)
    $shown=$clock.Elapsed.TotalMilliseconds
    foreach ($w in $front,$other) {
        $dpi=[Desktop]::GetDpiForWindow($w)
        $area=[Desktop]::Client($app.Id,$w)
        $expected=$desktopSource.Displays|Where-Object Dpi -eq $dpi
        if ($area.Left -ne $expected.X -or $area.Top -ne $expected.Y -or $area.Width -ne $expected.Width -or $area.Height -ne $expected.Height) {throw 'wrong screen bounds'}
    }
    if ([Desktop]::GetDpiForWindow($front) -ne $Scale -or [Desktop]::GetDpiForWindow($other) -eq $Scale) {
        $pointer=[Desktop]::Cursor()
        [void][Desktop]::DwmFlush()
        Write-Record 'handoff.jsonl' @{expected=$Scale; first=[Desktop]::GetDpiForWindow($front);
            pointer_moved=($pointer.X -ne $desktopSource.Current.X+104 -or $pointer.Y -ne $desktopSource.Current.Y+108);
            focus_changed=([Desktop]::GetForegroundWindow() -ne $front)}
        throw 'wrong active display'
    }
    Write-Record 'timing.jsonl' @{stage=$stage; dpi=$Scale; visible_ms=$shown}
    return @{main=$front; second=$other}
}
function Wait-RegionClosed([hashtable]$Pair) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    # Hiding a frozen frame while a preview owns it is not destruction.
    while ([Desktop]::Alive($app.Id,$Pair.main) -or [Desktop]::Alive($app.Id,$Pair.second)) {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 3200) {throw 'overlay did not retire'}
        [Threading.Thread]::Sleep(18)
    }
    if ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground) {throw 'original focus not restored'}
}
function Wait-ErrorResult {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $result=[Desktop]::Find($app.Id,$resultsTitle)
        if ($result -ne [IntPtr]::Zero) {
            Wait-Controls $result @('ocr-error','ocr-retry') | Out-Null
            if ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground) {throw 'error stole focus'}
            return $result
        }
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 7500){throw 'no empty recognition feedback'}
        [Threading.Thread]::Sleep(20)
    }while ($true)
}
function Test-Recognition([int]$Scale) {
    $n=Get-RequestCount
    $script:stage="$Scale-first-show"
    $pair=Open-Region $Scale
    $card=$desktopSource.Current
    $main=$pair.main
    if (-not [Desktop]::Owned($desktopSource.Pid,$desktopSource.Foreground)) {throw 'fixture disappeared'}
    $mainImage=Save-Client $main "$Scale-overlay"
    $secondaryImage=Save-Client $pair.second "$Scale-second"
    $hint=Wait-Controls $main @('region-hint')
    if ($hint['region-hint'].width -lt 100 -or (Read-Controls $pair.second).ContainsKey('region-hint')) {throw 'incorrect hints'}
    foreach ($window in $main,$pair.second) {
        $image=if ($window -eq $main) {$mainImage} else {$secondaryImage}
        $dpi=[Desktop]::GetDpiForWindow($window)
        $physical=$desktopSource.Displays|Where-Object Dpi -eq $dpi
        $white=$physical.TextRect
        $area=$white.Width*$white.Height
        $count=$image.CountRegion('A2A2A8',4,($white.X-$physical.X),($white.Y-$physical.Y),$white.Width,$white.Height)
        if ($count -lt $area*0.55 -or $count -gt $area*0.999) {throw 'frozen shaded pixels absent'}
        Write-Record 'pixels.jsonl' @{dpi=$dpi; stage=$stage; matched=$count; expected_area=$area}
    }
    $mainImage=$null
    $secondaryImage=$null
    [Desktop]::Click($app.Id,$main,($card.X+72),($card.Y+170))
    [Threading.Thread]::Sleep(110)
    if ([Desktop]::GetForegroundWindow() -ne $main) {throw 'zero-area selection ended'}
    Send-Key $main 27
    Wait-RegionClosed $pair
    $script:stage="$Scale-cancel"
    $pair=Open-Region $Scale
    Send-Key $pair.main 84 18
    Wait-RegionClosed $pair
    $script:stage="$Scale-right-click"
    $pair=Open-Region $Scale
    [Desktop]::RightClick($app.Id,$pair.main,($card.X+144),($card.Y+96))
    Wait-RegionClosed $pair
    if ((Get-RequestCount) -ne $n) {throw 'cancellation started translation'}
    $script:stage="$Scale-empty"
    $pair=Open-Region $Scale
    [Desktop]::Drag($app.Id,$pair.main,($card.X+78),($card.Y+280),360,112)
    Wait-RegionClosed $pair
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $result=Wait-ErrorResult
    if ((Get-RequestCount) -ne $n) {throw 'empty selection reached server'}
    Save-Client $result "$Scale-empty" | Out-Null
    $script:stage="$Scale-retry"
    $timer.Restart()
    Invoke-Control $result 'ocr-retry'
    Wait-Window $resultsTitle -Closed
    $pair=Wait-Region $Scale $timer
    $script:stage="$Scale-cross"
    $second=$desktopSource.Displays|Where-Object Dpi -ne $Scale
    if ($second.X -eq $card.X+$card.Width) {
        $sx=$second.X-160
        $shift=379
    } elseif ($card.X -eq $second.X+$second.Width) {
        $sx=$card.X+224
        $shift=-379
    } else {throw 'expected adjacent displays'}
    $sy=[Math]::Max([int]$card.Y,[int]$second.Y)+251
    [Desktop]::DragWithCheck($app.Id,$pair.main,$sx,$sy,$shift,113,[Action]{
        $nodes=Wait-Controls $pair.second @('region-dimensions')
        if ($nodes['region-dimensions'].name -cne '379 × 113') {throw 'cross-screen coordinates are not in physical pixels'}
        foreach ($w in $pair.main,$pair.second) {
            $r=[Desktop]::Client($app.Id,$w)
            $p=Save-Client $w "$Scale-drag-$([Desktop]::GetDpiForWindow($w))"
            $display=$desktopSource.Displays|Where-Object Dpi -eq ([Desktop]::GetDpiForWindow($w))
            $x=if ($display.X -lt $sx -and $display.X -lt ($sx+$shift)) {$r.Width-104} else {30}
            $actual=$p.CountRegion($display.Color.TrimStart('#'),2,$x,($sy-$r.Top+42),40,18)
            if ($actual -ne 720) { throw 'selection not visible on both clients' }
        }
    })
    Wait-RegionClosed $pair
    $result=Wait-ErrorResult
    if ((Get-RequestCount) -ne $n) {throw 'blank seam reached server'}
    [Desktop]::Close($app.Id,$result)
    Wait-Window $resultsTitle -Closed
    $script:stage="$Scale-recognize"
    $pair=Open-Region $Scale
    $line=$card.TextRect
    $timer=[Diagnostics.Stopwatch]::StartNew()
    if ($Scale -eq 120) {
        [Desktop]::Drag($app.Id,$pair.main,$line.X,$line.Y,$line.Width,$line.Height)
    } else {
        [Desktop]::Drag($app.Id,$pair.main,($line.X+$line.Width),($line.Y+$line.Height),(-$line.Width),(-$line.Height))
    }
    Wait-RegionClosed $pair
    $w=Wait-Translator -Passive
    Wait-TranslationResult $w
    Assert-Request (++$n) $desktopSource.Text
    Write-Record 'timing.jsonl' @{stage=$stage; dpi=$Scale; drag_through_display_ms=$timer.Elapsed.TotalMilliseconds}
    if ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'translator unexpectedly active'}
    Save-Client $w "$Scale-recognized" | Out-Null
    Assert-TranslationCopy $w 'source' $desktopSource.Text
    Assert-TranslationCopy $w 'output' '已完成'
    Invoke-Control $w 'translator-close'
    Wait-Window $title -Closed
    Write-Record 'checks.jsonl' @{stage=$stage; dpi=$Scale; actual_ocr=$true; locale=$locale; correct_text=$true}
}

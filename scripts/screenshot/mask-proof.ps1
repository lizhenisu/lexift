using namespace Lexift.Appearance
using namespace Lexift.Installation

# Dot-sourced only by the two explicit OcrMask observations. Keep all writes
# in the generated local test identity or this run's evidence directory.
function Assert-MaskBinary {
    if ([IO.Path]::GetExtension($executable) -ine '.exe') {throw 'native test host required'}
    $marker='mask-ocr-proof'
    $block=[byte[]]::new(131072)
    $tail=''
    $stream=[IO.File]::OpenRead($executable)
    try {
        while (($n=$stream.Read($block,0,$block.Length)) -gt 0) {
            $text=$tail+[Text.Encoding]::ASCII.GetString($block,0,$n)
            if ($text.Contains($marker,[StringComparison]::Ordinal)) {return}
            $tail=$text.Substring([Math]::Max(0,$text.Length-$marker.Length+1))
        }
        throw 'test host lacks the input witness'
    } finally {$stream.Dispose()}
}

function Assert-MaskSource {
    Assert-OcrProfile
    if ($desktopSource.Closed -or $desktopSource.Process.HasExited -or $desktopSource.Process.Id -ne $desktopSource.Pid -or
        $desktopSource.Process.StartInfo.ArgumentList.Count -ne 1 -or
        $desktopSource.Process.StartInfo.ArgumentList[0] -cne '--ocr-window-source') {throw 'wrong synthetic source'}
    foreach ($c in $desktopSource.Displays) {
        $hwnd=[IntPtr]$c.Hwnd
        if (-not [Desktop]::Owned($desktopSource.Pid,$hwnd) -or [Desktop]::GetDpiForWindow($hwnd) -ne $c.Dpi) {throw 'stale source'}
        $area=[Desktop]::Client($desktopSource.Pid,$hwnd)
        if ($area.Left -ne $c.X -or $area.Top -ne $c.Y -or $area.Width -ne $c.Width -or $area.Height -ne $c.Height) {
            throw 'fixture changed shape'
        }
    }
}

function Initialize-MaskProof {
    Assert-MaskSource
    Assert-OcrPath $evidence (Join-Path $root 'target/m10/screen') -Directory
    $script:maskRoot=Join-Path $directory 'mask-ocr-proof'
    New-Item -ItemType Directory -Path $maskRoot -ErrorAction Stop | Out-Null
    $script:maskKey=[Native]::Inspect($maskRoot,$true)
    if (-not $maskKey) {throw 'unsafe observation directory'}
    $script:maskSlot=$null
    $script:retireClock=$null
    $mode=if ($MaskAudit) {'audit'} elseif ($ClosePending) {'close'} else {'escape'}
    $cards=@(foreach ($c in $desktopSource.Displays) {
        if ($c.Width*$c.Height -gt 8388608) {throw 'oversized synthetic card'}
        @{dpi=$c.Dpi;width=$c.Width;height=$c.Height;color=$c.Color}
    })
    Write-Record 'mask-run.json' @{mode=$mode;cards=$cards;reverse=[bool]$ReverseDisplays;
        fixture=(Get-FileHash -LiteralPath $desktopSource.Process.StartInfo.FileName).Hash}
}

function New-MaskHistorySeed([int]$Scale) {
    $script:stage='mask-history-seed'
    Assert-MaskSource
    $pair=Open-Screen $Scale
    # A small known image with its own R geometry precedes every OCR action.
    Select-Block $pair 82 110 245 117
    Invoke-Control $pair.main 'anno-copy'
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 245 117
    try {Assert-Frame $image $desktopSource.Current.Color} finally {$image.Dispose()}
    $script:seedHash=[Native]::Hash((Join-Path $directory 'capture-copy.png'))
}

function Test-MaskRecall([int]$Scale) {
    $script:stage='mask-recall'
    Assert-MaskSource
    $pair=Open-Screen $Scale
    Send-Key $pair.main 82
    $tree=Wait-Controls $pair.main @('capture-size','anno-save')
    if ($tree['capture-size'].name -cne '245 × 117' -or
        [Native]::Hash((Join-Path $directory 'capture-copy.png')) -cne $seedHash) {throw 'OCR altered R or the image output'}
    Send-Key $pair.main 87 17
    Wait-RegionClosed $pair
    Write-Record 'mask-history.jsonl' @{recall=$true;dpi=$Scale;seed=$seedHash}
}

function Test-MaskImageHistory {
    $script:stage='mask-image-history'
    Set-TestFocus
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $title=if ($Language -eq 'zh') {'Lexift Next · 图片历史'} else {'Lexift Next · Image history'}
    $window=Wait-Window $title
    $tree=Wait-Controls $window @('images-title','images-close','images-row-1')
    $rows=@($tree.Keys | Where-Object {$_ -match '^images-row-[0-9]+$'})
    if ($rows.Count -ne 1 -or $rows[0] -cne 'images-row-1') {throw 'OCR changed image history'}
    Send-Key $window 27
    Wait-Window $title -Closed
    Write-Record 'mask-history.jsonl' @{images=$rows.Count;original=$true}
}

function Start-MaskObservation([int]$Scale,[ValidateSet('polygon','freehand','windows')][string]$Kind,
    [ValidateSet('hole','bare','cancel','blocked','copy','view','undo','retire')][string]$Step) {
    Assert-MaskSource
    if ($null -ne $maskSlot -or $app.HasExited -or $desktopSource.Current.Dpi -ne $Scale -or
        [Native]::Inspect($maskRoot,$true) -cne $maskKey) {throw 'another masked operation active'}
    $path=$maskRoot
    foreach ($part in [string]$Scale,$Kind,$Step) {
        $path=Join-Path $path $part
        if ($part -eq $Step -or -not [Native]::Inspect($path,$true)) {
            New-Item -ItemType Directory -Path $path -ErrorAction Stop | Out-Null
        }
        Assert-OcrPath $path $maskRoot -Directory
    }
    $script:maskSlot=@{path=$path;key=[Native]::Inspect($path,$true);dpi=$Scale;kind=$Kind;step=$Step}
    $script:stage="$Scale-ocr-$Kind-$Step"
}

function Assert-MaskSlot {
    Assert-MaskSource
    if ($null -eq $maskSlot -or $app.HasExited -or [Native]::Inspect($maskSlot.path,$true) -cne $maskSlot.key -or
        [Native]::Inspect($maskRoot,$true) -cne $maskKey -or [Native]::Inspect((Join-Path $maskSlot.path 'timeout'),$false)) {
        throw 'invalid pending observation'
    }
}

function Wait-MaskMarker([ValidateSet('held','cancelled','returning')][string]$Name) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $limit=if ($Name -eq 'held') {10000} else {3500}
    do {
        Assert-MaskSlot
        $file=Join-Path $maskSlot.path $Name
        if ([Native]::Inspect($file,$false)) {
            if ([IO.FileInfo]::new($file).Length -ne 0) {throw 'marker has unexpected contents'}
            return
        }
        [Threading.Thread]::Sleep(20)
    } while ($clock.ElapsedMilliseconds -lt $limit)
    throw 'worker state not observed'
}

function Complete-MaskObservation($Pair,[int[]]$Initial,[string]$Step) {
    Assert-MaskSlot
    if ($maskSlot.step -cne $Step -or [Desktop]::Find($app.Id,$resultsTitle) -ne [IntPtr]::Zero) {throw 'unexpected OCR result'}
    $closed=$ClosePending -and $Step -eq 'retire'
    if ($closed) {
        if ([Desktop]::Alive($app.Id,$Pair.main) -or [Desktop]::Alive($app.Id,$Pair.second) -or
            [Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground) {throw 'closing retained the session'}
    } else {
        if ([Desktop]::GetForegroundWindow() -ne $Pair.main -or -not [Desktop]::Owned($app.Id,$Pair.second)) {throw 'lost masked editor'}
        $clock=[Diagnostics.Stopwatch]::StartNew()
        do {
            $tree=Wait-Controls $Pair.main @('capture-size','anno-ocr','anno-undo','anno-redo')
            if ($tree['anno-ocr'].enabled) {break}
            [Threading.Thread]::Sleep(20)
        } while ($clock.ElapsedMilliseconds -lt 3200)
        if ($tree['capture-size'].name -cne "$($Initial[0]) × $($Initial[1])" -or -not $tree['anno-ocr'].enabled -or
            [Desktop]::GetForegroundWindow() -ne $Pair.main -or
            ($Step -notin 'hole','bare','undo' -and -not $tree['anno-undo'].enabled) -or
            ($Step -eq 'undo' -and -not $tree['anno-redo'].enabled)) {throw 'masked geometry or annotation history changed'}
    }
    Assert-OcrPath $evidence (Join-Path $root 'target/m10/screen') -Directory
    $stem="$($maskSlot.dpi)-$($maskSlot.kind)-$Step"
    $markers=@('started')
    if ($Step -in 'cancel','retire') {$markers+=@('held','cancelled','release','returning')}
    $files=@('observation.json')
    if ($Step -in 'hole','bare') {$files+='coverage.bin'}
    $entries=@([IO.Directory]::EnumerateFileSystemEntries($maskSlot.path) |
        ForEach-Object {[IO.Path]::GetFileName($_)} | Sort-Object)
    if (($entries -join ',') -cne ((($markers+$files) | Sort-Object) -join ',')) {throw 'unexpected worker evidence'}
    foreach ($leaf in $markers) {
        $src=Join-Path $maskSlot.path $leaf
        if (-not [Native]::Inspect($src,$false) -or [IO.FileInfo]::new($src).Length -ne 0) {throw 'invalid marker'}
    }
    foreach ($leaf in $files) {
        $src=Join-Path $maskSlot.path $leaf
        $dest=Join-Path $evidence "$stem-$leaf"
        $limit=if ($leaf -eq 'coverage.bin') {8388608} else {4096}
        Assert-OcrPath $src $maskRoot
        if ([IO.FileInfo]::new($src).Length -gt $limit) {throw 'oversized proof'}
        $hash=[Native]::Hash($src)
        [IO.File]::Copy($src,$dest,$false)
        if ([Native]::Hash($dest) -cne $hash) {throw 'proof changed'}
    }
    Write-Record 'mask-events.jsonl' @{step=$Step;shape=$maskSlot.kind;dpi=$maskSlot.dpi;markers=$markers;
        width=$Initial[0];height=$Initial[1];retained=(-not $closed)}
    $script:maskSlot=$null
}

function Test-MaskDirect($Pair,[int[]]$Initial,[int]$Scale,[string]$Kind,[string]$Step) {
    Start-MaskObservation $Scale $Kind $Step
    $before=Get-ScreenReceipts
    Send-Key $Pair.main 67 16
    Wait-ScreenText $before.direct $desktopSource.Text
    Assert-ScreenUnchanged $before.result
    Complete-MaskObservation $Pair $Initial $Step
}

function Test-MaskCancellation($Pair,[int[]]$Initial,[int]$Scale,[string]$Kind,[string]$Step) {
    Start-MaskObservation $Scale $Kind $Step
    $before=Get-ScreenReceipts
    Send-Key $Pair.main 67 16
    Wait-MaskMarker 'held'
    Assert-ScreenUnchanged $before.direct
    Assert-ScreenUnchanged $before.result
    if ([Desktop]::GetForegroundWindow() -ne $Pair.main -or -not [Desktop]::Owned($app.Id,$Pair.second)) {
        throw 'lost active capture'
    }
    if ($MaskRetire) {
        if ([Native]::Inspect((Join-Path $directory 'ocr-released'),$false)) {throw 'not a first-use cancellation'}
        $script:retireClock=[Diagnostics.Stopwatch]::StartNew()
    }
    if ($ClosePending) {
        # Destruction of a companion overlay ends the whole owned group.
        [Desktop]::Close($app.Id,$Pair.second)
        Wait-RegionClosed $Pair
    } else {
        Send-Key $Pair.main 27
    }
    Wait-MaskMarker 'cancelled'
    [IO.File]::Open((Join-Path $maskSlot.path 'release'),[IO.FileMode]::CreateNew).Dispose()
    Wait-MaskMarker 'returning'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-MaskSlot
        Assert-ScreenUnchanged $before.direct
        Assert-ScreenUnchanged $before.result
        if ([Desktop]::Find($app.Id,$resultsTitle) -ne [IntPtr]::Zero) {throw 'retired result presented'}
        [Threading.Thread]::Sleep(25)
    } while ($timer.ElapsedMilliseconds -lt 450)
    Complete-MaskObservation $Pair $Initial $Step
}

function Test-MaskBlocked($Pair,[int[]]$Initial,[int]$Scale,[string]$Kind) {
    Start-MaskObservation $Scale $Kind 'blocked'
    $before=Get-ScreenReceipts
    $block=Join-Path $directory 'capture-text.tmp'
    if ([Native]::Inspect($block,$false)) {throw 'unexpected pending direct copy'}
    # Simulate publication failure with an exclusive, newly-created test file.
    $lease=[IO.FileStream]::new($block,'CreateNew','Write','None',4096,[IO.FileOptions]::DeleteOnClose)
    try {
        Send-Key $Pair.main 67 16
        $message=if ($Language -eq 'zh') {'未能复制，剪贴板可能已更改'} else {'Could not copy. Check the clipboard and retry.'}
        $clock=[Diagnostics.Stopwatch]::StartNew()
        do {
            $tree=Read-Controls $Pair.main
            if ($tree.ContainsKey('capture-feedback') -and $tree['capture-feedback'].name -ceq $message) {break}
            if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 9000) {throw 'missing publication failure feedback'}
            [Threading.Thread]::Sleep(25)
        } while ($true)
        Assert-ScreenUnchanged $before.direct
        Assert-ScreenUnchanged $before.result
        Complete-MaskObservation $Pair $Initial 'blocked'
    } finally {$lease.Dispose()}
    if ([Native]::Inspect($block,$false)) {throw 'test blocker was not retired'}
}

function Test-MaskRetire([int]$Scale) {
    # No earlier OCR, no successful completion or retry to arm an idle timer.
    $script:stage='mask-first-recognition'
    $pair=Open-Screen $Scale
    $w=$pair.main
    $card=$desktopSource.Current
    $line=$card.TextRect
    Invoke-Control $w 'capture-polygon'
    [void](Wait-Controls $w @('capture-polygon') @('capture-polygon'))
    Draw-OcrBoundary $w 'polygon' ($line.X-$card.X-56) ($line.Y-$card.Y-66) ($line.Width+112) ($line.Height+132) -Bevel
    $initial=Get-SelectionExtent $w
    Invoke-Control $w 'anno-rectangle'
    Invoke-Control $w 'anno-prop-fill'
    [Desktop]::Drag($app.Id,$w,($line.X+40),($line.Y+8),($line.Width-80),($line.Height-16))
    $tree=Wait-Controls $w @('anno-undo','anno-ocr')
    if (-not $tree['anno-undo'].enabled) {throw 'missing first annotation'}
    Test-MaskCancellation $pair $initial $Scale 'polygon' 'retire'
    if (-not $ClosePending) {
        Send-Key $w 87 17
        Wait-RegionClosed $pair
    }
}

function Wait-MaskRetirement {
    $script:stage='mask-first-retirement'
    $marker=Join-Path $directory 'ocr-released'
    Save-RecognitionUsage 'retiring'
    while (-not [Native]::Inspect($marker,$false)) {
        if ($app.HasExited -or $retireClock.Elapsed.TotalSeconds -gt 130) {throw 'missing OCR retirement after cancellation'}
        [Threading.Thread]::Sleep(500)
    }
    $elapsed=$retireClock.Elapsed.TotalSeconds
    Assert-OcrProfile
    if ($elapsed -lt 120 -or $elapsed -gt 131 -or [IO.FileInfo]::new($marker).Length -gt 16 -or
        [IO.File]::ReadAllText($marker) -cne [string]$app.Id) {throw 'retirement identity or timer'}
    Save-RecognitionUsage 'retired'
    Write-Record 'mask-idle.json' @{seconds=$elapsed;same_process=$true;closed=[bool]$ClosePending}
}

function Confirm-MaskProof {
    $script:stage='mask-replay'
    if ($null -ne $maskSlot -or (Get-FileHash -LiteralPath $executable).Hash -cne $sha) {throw 'incomplete proof'}
    $summary=& (Get-Command python -CommandType Application | Select-Object -First 1).Source -I -B (Join-Path $PSScriptRoot 'check-mask.py') --measure $stamp $sha
    if ($LASTEXITCODE -ne 0) {throw 'independent masked OCR replay failed'}
    Write-Record 'mask-verified.json' ($summary | ConvertFrom-Json -Depth 6)
}

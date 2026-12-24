using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace System.Drawing

# Full app with synthetic HWNDs, one verified test identity for all 103 seeds.
# Region widths encode insertion order. Alternating card colors distinguish
# geometry reuse from an accidental copy of the prior frozen frame.
function Assert-LimitSession {
    Assert-OcrProfile
    if ($app.HasExited -or $app.Id -ne $sessionPid -or $desktopSource.Closed -or
        $desktopSource.Process.HasExited -or $desktopSource.Pid -ne $sourcePid -or
        [IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$sessionPid) {
        throw 'screenshot session changed'
    }
    Assert-ExternalBindings $bindings
}

function Get-LimitExtent([int]$Number) {
    if ($Number -lt 1 -or $Number -gt 103) {throw 'invalid sample index'}
    return "$($Number+240) × 144"
}

function Save-LimitImage([int]$Number,[int]$Palette) {
    Assert-LimitSession
    $size=Get-LimitExtent $Number
    $tree=Wait-Controls $pair.main @('capture-size','anno-copy')
    if ([Desktop]::GetForegroundWindow() -ne $pair.main -or $tree['capture-size'].name -cne $size) {
        throw 'wrong replay surface'
    }
    $path=Join-Path $directory 'capture-copy.png'
    $before=if ([IO.File]::Exists($path)) {Assert-OcrPath $path $directory;[Native]::Hash($path)} else {''}
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    Assert-LimitSession
    Assert-OcrPath $path $directory
    Assert-OcrPath $evidence (Join-Path $root 'target/m10') -Directory
    $raw=Join-Path $evidence "$stage-source.png"
    $identityKey=[Native]::Inspect($path,$false)
    $lease=[IO.File]::Open($path,'Open','Read','Read')
    try {
        if (!$identityKey -or [Native]::FileIdentity($lease.SafeFileHandle) -cne $identityKey -or
            $lease.Length -le 0 -or $lease.Length -gt 8MB) {throw 'invalid PNG source'}
        $copy=[IO.File]::Open($raw,'CreateNew','Write','None')
        try {$lease.CopyTo($copy)} finally {$copy.Dispose()}
    } finally {$lease.Dispose()}
    $digest=[Native]::Hash($raw)
    if ($digest -ceq $before) {throw 'unchanged copy destination'}
    $image=Read-Frame 'capture-copy.png' ($Number+240) 144
    try {
        $color=if ($scale -eq 96) {if ($Palette) {'#C27334'} else {'#24465B'}}
               else {if ($Palette) {'#57724F'} else {'#584676'}}
        $wanted=[ColorTranslator]::FromHtml($color).ToArgb()
        if ($image.GetPixel(0,0).ToArgb() -ne $wanted -or
            $image.GetPixel(($image.Width-1),143).ToArgb() -ne $wanted) {throw 'incorrect replay frame'}
    } finally {$image.Dispose()}
    if ([Native]::Inspect($path,$false) -cne $identityKey -or [Native]::Hash($path) -cne $digest) {
        throw 'capture changed during decode'
    }
    $saved=Join-Path $evidence "$stage.png"
    Assert-OcrPath $saved $evidence
    $app.Refresh()
    Write-Record 'checks.jsonl' @{test=$stage;number=$Number;palette=$Palette;digest=$digest
        gdi=[Native]::Hash($saved);private_bytes=$app.PrivateMemorySize64;handles=$app.HandleCount
        retired=$true;focus_restored=$true;same_session=$true}
    return $digest
}

function Step-LimitHistory([int]$Key,[int]$Number,[switch]$Shift) {
    Assert-LimitSession
    $size=if ($Number) {Get-LimitExtent $Number} else {''}
    Invoke-ReplayKey $Key $size -Shift:$Shift
    $node=Read-Controls $pair.main
    if ($Number) {
        if (!$node.ContainsKey('capture-size') -or $node['capture-size'].name -cnotmatch '^(\d+) × 144$') {
            throw 'missing physical label'
        }
        $seen=[int]$Matches[1]-240
        if ($seen -ne $Number) {throw 'stale history identity'}
    } else {
        if ($node.ContainsKey('capture-size') -or $node.ContainsKey('anno-copy')) {throw 'not live'}
        $seen=0
    }
    Write-Record 'steps.jsonl' @{test=$stage;key=$Key;shift=$Shift.IsPresent;observed=$seen}
}

function Test-ReplayLimits {
    $sessionPid=$app.Id
    $sourcePid=$desktopSource.Pid
    Assert-LimitSession
    $cards=@($desktopSource.Displays | Sort-Object Dpi | ForEach-Object {
        if ($_.Width -lt 900 -or $_.Height -lt 580) {throw 'insufficient synthetic surface'}
        @{dpi=$_.Dpi;width=$_.Width;height=$_.Height}
    })
    $pixelBytes=[long]0
    foreach ($card in $cards) {$pixelBytes+=4L*$card.width*$card.height}
    # Pixel bytes plus two physical Rects give an independent upper bound.
    # The guarded color cards must saturate it. A smaller count needs review.
    $limit=[int][Math]::Floor(512MB/($pixelBytes+32))
    if ($cards.Count -ne 2 -or $limit -lt 3 -or $limit -ge 100) {throw 'need a byte-limited display pair'}
    Write-Record 'checks.jsonl' @{test="$scale-limits";cards=$cards;pixel_bytes=$pixelBytes;frames=$limit}
    $saved=@{}
    for ($n=1;$n -le 103;++$n) {
        $script:stage="$scale-limits-seed-$n"
        Assert-LimitSession
        Set-SourcePalette ($n%2)
        $pair=Open-Screen $scale
        Select-Block $pair 338 232 ($n+240) 144
        $saved[$n]=Save-LimitImage $n ($n%2)
    }
    $script:stage="$scale-limits-older"
    $pair=Open-Screen $scale
    for ($n=103;$n -ge 4;--$n) {Step-LimitHistory 82 $n}
    Assert-ReplayBoundary 82 (Get-LimitExtent 4)
    $script:stage="$scale-limits-newer"
    for ($n=5;$n -le 103;++$n) {Step-LimitHistory 82 $n -Shift}
    Assert-ReplayBoundary 82 (Get-LimitExtent 103) -Shift
    Send-Key $pair.main 27
    Wait-RegionClosed $pair

    $oldest=104-$limit
    $different=1-($oldest%2)
    $script:stage="$scale-limits-previous"
    Set-SourcePalette $different
    $pair=Open-Screen $scale
    for ($n=103;$n -ge $oldest;--$n) {Step-LimitHistory 188 $n}
    Assert-ReplayBoundary 188 (Get-LimitExtent $oldest)
    $script:stage="$scale-limits-next"
    for ($n=$oldest+1;$n -le 103;++$n) {Step-LimitHistory 190 $n}
    Step-LimitHistory 190 0
    Assert-ReplayBoundary 190 ''
    $script:stage="$scale-limits-recall"
    for ($n=103;$n -ge $oldest;--$n) {Step-LimitHistory 188 $n}
    $recalled=Save-LimitImage $oldest ($oldest%2)
    if ($recalled -cne $saved[$oldest]) {throw 'oldest frozen frame not preserved'}

    $script:stage="$scale-limits-current"
    $pair=Open-Screen $scale
    Step-LimitHistory 82 $oldest
    $current=Save-LimitImage $oldest $different
    if ($current -ceq $recalled) {throw 'reused stale pixels'}
    Stop-Style
    Start-Style
    $script:stage="$scale-limits-restart"
    $pair=Open-Screen $scale
    Assert-ReplayBoundary 82 ''
    Assert-ReplayBoundary 188 ''
    Send-Key $pair.main 27
    Wait-RegionClosed $pair
    $file=Join-Path $directory 'capture-copy.png'
    Assert-OcrPath $file $directory
    if ([Native]::Hash($file) -cne $current) {throw 'restart wrote an output'}
    Write-Record 'checks.jsonl' @{test="$scale-limits-end";regions=100;frames=$limit
        stable_output=$true;restarted=$true}
}

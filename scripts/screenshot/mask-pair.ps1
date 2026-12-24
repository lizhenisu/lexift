using namespace Lexift.Appearance
using namespace Lexift.Installation

# In this separate run no per-card observation folder exists. Use the same
# two opaque HWNDs as the application, then inspect the approved image export.
function Get-MaskPairPlan([object[]]$Cards) {
    if ($Cards.Count -ne 2 -or 96 -notin $Cards.Dpi -or 120 -notin $Cards.Dpi) {throw 'card pair'}
    $a,$b=$Cards
    $x=[Math]::Min([int]$a.X,[int]$b.X)
    $y=[Math]::Min([int]$a.Y,[int]$b.Y)
    $w=[Math]::Max([int]($a.X+$a.Width),[int]($b.X+$b.Width))-$x
    $h=[Math]::Max([int]($a.Y+$a.Height),[int]($b.Y+$b.Height))-$y
    if (($a.X -lt $b.X+$b.Width -and $a.X+$a.Width -gt $b.X -and $a.Y -lt $b.Y+$b.Height -and $a.Y+$a.Height -gt $b.Y) -or
        $w -gt 8192 -or $h -gt 8192 -or $w*$h -gt 16777216) {throw 'unsupported synthetic pair geometry'}
    $parts=@(foreach ($c in ($Cards | Sort-Object Dpi)) {
        if ($c.Width -lt 800 -or $c.Height -lt 600) {throw 'small synthetic pair'}
        @{x=($c.X-$x);y=($c.Y-$y);w=$c.Width;h=$c.Height;dpi=$c.Dpi}
    })
    return @{w=$w;h=$h;parts=$parts;negative=($x -lt 0 -or $y -lt 0)}
}

function Wait-MaskPairShape([IntPtr]$Window,[int]$Width,[int]$Height) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $Window @('capture-size','capture-add','capture-remove','anno-ocr')
        if ([Desktop]::GetForegroundWindow() -eq $Window -and $tree['capture-size'].name -ceq "$Width × $Height" -and
            $tree['anno-ocr'].enabled -and $tree['capture-add'].enabled -and $tree['capture-remove'].enabled) {return}
        [Threading.Thread]::Sleep(20)
    } while ($clock.ElapsedMilliseconds -lt 3200)
    throw 'multi-window selection lost focus, geometry or tools'
}

function Remove-MaskPairText([IntPtr]$Window,$Card,[int]$Width,[int]$Height) {
    Assert-MaskSource
    if ([Desktop]::GetDpiForWindow($Window) -ne $Card.Dpi) {throw 'wrong removal card'}
    Invoke-Control $Window 'capture-remove'
    Wait-Absent $Window @('anno-copy')
    $line=$Card.TextRect
    [Desktop]::Drag($app.Id,$Window,($line.X-28),($line.Y-28),($line.Width+55),($line.Height+55))
    Wait-MaskPairShape $Window $Width $Height
}

function Test-EmptyMaskPair([IntPtr]$Window) {
    $before=Get-ScreenReceipts
    $empty=if ($Language -eq 'en') {'No text found'} else {'未识别到文字'}
    $tree=Read-Controls $Window
    if ($tree.ContainsKey('capture-feedback') -and $tree['capture-feedback'].name -ceq $empty) {throw 'stale empty state'}
    Send-Key $Window 67 16
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Read-Controls $Window
        if ($tree.ContainsKey('capture-feedback') -and $tree['capture-feedback'].name -ceq $empty) {break}
        if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 10000) {throw 'paired hole leaked text'}
        [Threading.Thread]::Sleep(30)
    } while ($true)
    Assert-ScreenUnchanged $before.direct
    Assert-ScreenUnchanged $before.result
    if ([Desktop]::GetForegroundWindow() -ne $Window -or [Desktop]::Find($app.Id,$resultsTitle) -ne [IntPtr]::Zero) {
        throw 'paired empty result changed focus'
    }
    Write-Record 'mask-pair-events.jsonl' @{stage=$stage;empty=$true;no_copy=$true}
}

function Test-MaskPair([int]$Scale) {
    $script:stage="$Scale-pair-start"
    Assert-MaskSource
    if ([Native]::Inspect((Join-Path $directory 'mask-ocr-proof'),$true)) {throw 'pair must not use single-card witness'}
    $plan=Get-MaskPairPlan $desktopSource.Displays
    $pair=Open-Screen $Scale
    $a=$desktopSource.Current
    $b=$desktopSource.Displays | Where-Object Dpi -ne $Scale
    if ($a.Hwnd -eq $b.Hwnd -or [Desktop]::GetDpiForWindow($pair.second) -ne $b.Dpi) {throw 'card identity'}
    $png=Join-Path $directory 'capture-copy.png'
    $prior=[Native]::Inspect($png,$false)
    Invoke-Control $pair.main 'capture-windows'
    [void](Wait-Controls $pair.main @('capture-windows') @('capture-windows'))
    [Desktop]::Click($app.Id,$pair.main,($a.X+740),($a.Y+273))
    Wait-MaskPairShape $pair.main $a.Width $a.Height
    $script:stage="$Scale-pair-first-hole"
    Remove-MaskPairText $pair.main $a $a.Width $a.Height
    Test-EmptyMaskPair $pair.main
    $script:stage="$Scale-pair-add-second"
    Invoke-Control $pair.main 'capture-add'
    Wait-Absent $pair.main @('anno-copy')
    Assert-MaskSource
    if ([Desktop]::GetForegroundWindow() -ne $pair.main -or -not [Desktop]::Owned($app.Id,$pair.second)) {throw 'before handoff'}
    [Desktop]::Click($app.Id,$pair.second,($b.X+740),($b.Y+273))
    Wait-MaskPairShape $pair.second $plan.w $plan.h
    $before=Get-ScreenReceipts
    Send-Key $pair.second 67 16
    Wait-ScreenText $before.direct $desktopSource.Text
    Assert-ScreenUnchanged $before.result
    Wait-MaskPairShape $pair.second $plan.w $plan.h
    $script:stage="$Scale-pair-both-holes"
    Remove-MaskPairText $pair.second $b $plan.w $plan.h
    Test-EmptyMaskPair $pair.second
    if ([Native]::Inspect($png,$false) -cne $prior) {throw 'OCR published a new image'}
    # Explicit image output is the final, separate action. It is expected
    # to change the history, hence this case never runs with the R audit.
    $script:stage="$Scale-pair-image"
    $last=Get-ScreenReceipts
    Send-Key $pair.second 13
    Wait-RegionClosed $pair
    Assert-ScreenUnchanged $last.direct
    Assert-ScreenUnchanged $last.result
    Assert-MaskSource
    Assert-OcrPath $evidence (Join-Path $root 'target/m10/screen') -Directory
    $id=[Native]::Inspect($png,$false)
    if (-not $id -or $id -ceq $prior -or [IO.FileInfo]::new($png).Length -gt 2097152) {throw 'missing or large export'}
    $hash=[Native]::Hash($png)
    $target=Join-Path $evidence "pair-$Scale.png"
    [IO.File]::Copy($png,$target,$false)
    if ([Native]::Hash($target) -cne $hash) {throw 'changed PNG'}
    Write-Record 'mask-pair.jsonl' @{first=$Scale;second=$b.Dpi;plan=$plan;hash=$hash;fresh=$true}
    $script:checks++
}

function Confirm-MaskPair {
    $script:stage='pair-replay'
    if ((Get-FileHash -LiteralPath $executable).Hash -cne $sha) {throw 'host changed'}
    $python=(Get-Command python -CommandType Application | Select-Object -First 1).Source
    $summary=& $python -I -B (Join-Path $PSScriptRoot 'pair_image.py') --measure $stamp $sha
    if ($LASTEXITCODE -ne 0) {throw 'independent pair replay failed'}
    Write-Record 'pair-verified.json' ($summary | ConvertFrom-Json -Depth 6)
}

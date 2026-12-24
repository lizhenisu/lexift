#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace System.Drawing
using namespace System.Drawing.Imaging
using namespace System.Management.Automation.Language

# Offline checks only. Do not create a window, send input or read the desktop.
$ErrorActionPreference = 'Stop'
foreach ($scriptFile in Get-ChildItem -LiteralPath $PSScriptRoot -Filter '*.ps1' -File) {
    $parseErrors = $null
    [void][Parser]::ParseFile($scriptFile.FullName,[ref]$null,[ref]$parseErrors)
    if ($parseErrors.Count) { throw $parseErrors[0] }
}
. (Join-Path $PSScriptRoot 'browser-cases.ps1')
Test-BrowserFixtures
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot 'inspect.ps1')
. (Join-Path $PSScriptRoot 'fixture.ps1')
. (Join-Path $PSScriptRoot 'matrix.ps1')
. (Join-Path $PSScriptRoot 'tools.ps1')
. (Join-Path $PSScriptRoot 'live.ps1')
. (Join-Path $PSScriptRoot 'preview.ps1')
. (Join-Path $PSScriptRoot 'browser-focus.ps1')
[void](New-ContextCache)
if ($longText.Length -ne 1412 -or $longText.Substring(0,1024) -notmatch 'Line 29 [A-Z]+$') {
    throw 'incorrect long fixture'
}
if ($richText.Trim() -cne $plainBody -or ($richText.Length - $plainBody.Length) -ne 6 -or
    $richText[0] -ne [char]0x3000 -or $richText[-1] -ne [char]0x3000) { throw 'incorrect whitespace fixture' }
if ((Get-FixtureReceipt 'text.trim' 'clipboard' 'abc') -cne
    'text.trim clipboard BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD') { throw 'invalid SHA256' }
# Pure routing only. No live guard, process or clipboard is acquired here.
foreach ($kind in 'text','trim','selection') {
    $plan = Get-GuardedWritePlan $kind
    if ($plan.available[0] -ne $plan.initial -or $plan.matches[0] -ne $plan.chosen -or
        $plan.available -notcontains $plan.chosen -or
        ($plan.mode -eq 'live-passive') -ne ($kind -eq 'selection') -or
        ($plan.chosen -eq $selectionCopy) -ne ($kind -eq 'selection') -or
        ($plan.chosen -eq $clipboardTrim) -ne ($kind -eq 'trim')) { throw 'incorrect controlled routing' }
}

function Assert-Rejected {
    param([scriptblock]$Invalid)
    try { & $Invalid | Out-Null }
    catch { return }
    throw 'an invalid fixture passed'
}

foreach ($token in $selectionToken,$clipboardToken) {
    Assert-PrivateField 'panel-preview' 'name' $token
    Assert-Rejected { Assert-PrivateField 'panel-preview' 'help' $token }
    Assert-Rejected { Assert-PrivateField 'source-selection' 'name' $token }
    Assert-Rejected { Assert-PrivateField '' 'value' $token }
}

foreach ($locale in 'zh','en') {
    $tree = @{}
    $y = 0
    $ids = @('panel-search','source-selection') + $selectionActions + @('source-clipboard') + $clipboardActions + @('source-app') + $appRows
    foreach ($id in $ids) {
        $tree[$id] = @{
            name=''; value=''; focused=($id -eq 'panel-search'); enabled=$true
            visible=$true; selected=($id -eq $selectionRow); bounds=@{Top=$y}
        }
        $y += 25
    }
    $tree['app.settings'].name = if ($locale -eq 'zh') { '打开设置…' } else { 'Open settings…' }
    $tree[$selectionCopy].name = if ($locale -eq 'zh') { '复制为纯文本 · 选中文字' } else { 'Copy as plain text · Selection' }
    $tree[$selectionCount].name = if ($locale -eq 'zh') { '统计字数 · 选中文字' } else { 'Count words · Selection' }
    $tree[$clipboardCopy].name = if ($locale -eq 'zh') { '复制为纯文本 · 剪贴板' } else { 'Copy as plain text · Clipboard' }
    $tree[$clipboardTrim].name = if ($locale -eq 'zh') { '去除首尾空白并复制 · 剪贴板' } else { 'Trim and copy · Clipboard' }
    $tree['source-selection'].name = if ($locale -eq 'zh') { '选中文字 12 个字符' } else { 'Selection 12 characters' }
    $tree['source-clipboard'].name = if ($locale -eq 'zh') { '剪贴板 18 个字符' } else { 'Clipboard 18 characters' }
    $argsForBoth = @($tree,$bothRows,$selectionRow,'','','','text')
    if (Get-ContextMismatch @argsForBoth) { throw 'synthetic dual source rejected' }
    $tree['panel-preview'] = @{name="Metadata  $selectionToken"; visible=$true}
    if ((Get-ContextMismatch @argsForBoth) -ne 'unexpected-preview') { throw 'unexpected preview accepted' }
    $argsForBoth[4] = 'selection'
    if (Get-ContextMismatch @argsForBoth) { throw 'expected preview rejected' }
    $tree['panel-preview'].name = $clipboardToken
    if ((Get-ContextMismatch @argsForBoth) -ne 'preview-source') { throw 'wrong source accepted' }
    $tree[$clipboardRow].selected = $true
    if ((Get-ContextMismatch @argsForBoth) -ne 'selected-target') { throw 'multiple selections accepted' }
    $tree['panel-search'].focused = $false
    if ((Get-ContextMismatch @argsForBoth) -ne 'input-focus') { throw 'lost focus accepted' }
}

function New-PixelSample {
    param([Bitmap]$Bitmap)
    $rect = [Rectangle]::new(0,0,$Bitmap.Width,$Bitmap.Height)
    $locked = $Bitmap.LockBits($rect,[ImageLockMode]::ReadOnly,[PixelFormat]::Format32bppRgb)
    try { return [Pixels]::new($locked.Scan0,$locked.Stride,$Bitmap.Width,$Bitmap.Height) }
    finally { $Bitmap.UnlockBits($locked) }
}

foreach ($theme in 'light','dark') {
    $bitmap = [Bitmap]::new(200,120,[PixelFormat]::Format32bppRgb)
    $background = if ($theme -eq 'light') { 'f8f8fb' } else { '26262b' }
    $stripe = if ($theme -eq 'light') { 'f4aabf' } else { '8c435a' }
    $paint = [Graphics]::FromImage($bitmap)
    try {
        foreach ($r in @(@('3b6bd8',25,15,75,90),@('1fa688',100,15,75,90),@($background,80,40,40,40),@($stripe,25,15,4,90))) {
            $brush = [SolidBrush]::new([ColorTranslator]::FromHtml("#$($r[0])"))
            try { $paint.FillRectangle($brush,$r[1],$r[2],$r[3],$r[4]) }
            finally { $brush.Dispose() }
        }
    } finally { $paint.Dispose() }
    try {
        $sample = New-PixelSample $bitmap
        $metrics = Measure-ImagePreview $sample $bitmap
        if ($metrics.width -ne 150 -or $metrics.height -ne 90 -or $metrics.blue -ne 5590 -or
            $metrics.green -ne 5950 -or $metrics.half_alpha -ne 360) { throw 'sample geometry or colors incorrect' }
        $bitmap.SetPixel(100,60,[Color]::Black)
        Assert-Rejected { Measure-ImagePreview $sample $bitmap }
        $bitmap.RotateFlip([RotateFlipType]::RotateNoneFlipX)
        $sample = New-PixelSample $bitmap
        Assert-Rejected { Measure-ImagePreview $sample $bitmap }
    } finally { $bitmap.Dispose() }
}
Write-Output 'Offline context checks passed. No desktop or clipboard access.'

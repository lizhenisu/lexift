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
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot 'inspect.ps1')
. (Join-Path $PSScriptRoot 'fixture.ps1')
. (Join-Path $PSScriptRoot 'matrix.ps1')
. (Join-Path $PSScriptRoot 'preview.ps1')
. (Join-Path $PSScriptRoot 'browser-focus.ps1')
[void](New-ContextCache)
if ($longText.Length -ne 1412 -or $longText.Substring(0,1024) -notmatch 'Line 29 [A-Z]+$') {
    throw 'incorrect long fixture'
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
    $ids = @('panel-search','source-selection',$selectionRow,'source-clipboard',$clipboardRow,'source-app') + $appRows
    foreach ($id in $ids) {
        $tree[$id] = @{
            name=''; value=''; focused=($id -eq 'panel-search'); enabled=$true
            visible=$true; selected=($id -eq $selectionRow); bounds=@{Top=$y}
        }
        $y += 25
    }
    $tree['app.settings'].name = if ($locale -eq 'zh') { '打开设置…' } else { 'Open settings…' }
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
    $paint = [Graphics]::FromImage($bitmap)
    try {
        foreach ($r in @(@('3b6bd8',25,15,75,90),@('1fa688',100,15,75,90),@($background,80,40,40,40))) {
            $brush = [SolidBrush]::new([ColorTranslator]::FromHtml("#$($r[0])"))
            try { $paint.FillRectangle($brush,$r[1],$r[2],$r[3],$r[4]) }
            finally { $brush.Dispose() }
        }
    } finally { $paint.Dispose() }
    try {
        $sample = New-PixelSample $bitmap
        $metrics = Measure-ImagePreview $sample $bitmap
        if ($metrics.width -ne 150 -or $metrics.height -ne 90 -or $metrics.blue -ne 5950 -or
            $metrics.green -ne 5950) { throw 'sample geometry or colors incorrect' }
        $bitmap.SetPixel(100,60,[Color]::Black)
        Assert-Rejected { Measure-ImagePreview $sample $bitmap }
        $bitmap.RotateFlip([RotateFlipType]::RotateNoneFlipX)
        $sample = New-PixelSample $bitmap
        Assert-Rejected { Measure-ImagePreview $sample $bitmap }
    } finally { $bitmap.Dispose() }
}
Write-Output 'Offline context checks passed. No desktop or clipboard access.'

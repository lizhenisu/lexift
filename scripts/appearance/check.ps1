#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace System.Drawing

# Preflight only. No UI is launched, captured, queried or controlled.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
foreach ($scriptFile in Get-ChildItem -LiteralPath $PSScriptRoot -Filter '*.ps1' -File) {
    $errors = $null
    [void][Management.Automation.Language.Parser]::ParseFile($scriptFile.FullName, [ref]$null, [ref]$errors)
    if ($errors.Count) { throw "Invalid syntax in $($scriptFile.Name)" }
}
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Drawing.Common
Add-Type -Path (Join-Path $PSScriptRoot 'Desktop.cs'), (Join-Path $PSScriptRoot 'Pixels.cs')
. (Join-Path $PSScriptRoot 'automation.ps1')
. (Join-Path $PSScriptRoot 'matrix.ps1')
$cache = New-Cache
if ($null -eq $cache) { throw 'UIA cache unavailable' }
foreach ($locale in 'zh','en') {
    if ($labels[$locale].Count -ne $choices.Count) { throw 'missing UIA labels' }
}
foreach ($theme in 'light','dark') {
    if ($palette[$theme].primary.Count -ne $accents.Count) { throw 'missing palette entries' }
}
if ((Get-SelectionColor 'light' '7154BF') -ne 'EEEBF8' -or
    (Get-SelectionColor 'dark' '82C3FF') -ne '2D384A') { throw 'selected row blend' }
$bitmap = [Bitmap]::new(32,16,[Imaging.PixelFormat]::Format32bppRgb)
try {
    $graphics = [Graphics]::FromImage($bitmap)
    try { $graphics.Clear([Color]::FromArgb(0x71, 0x54, 0xbf)) }
    finally { $graphics.Dispose() }
    $region = [Rectangle]::new(0, 0, $bitmap.Width, $bitmap.Height)
    $locked = $bitmap.LockBits($region, [Imaging.ImageLockMode]::ReadOnly, [Imaging.PixelFormat]::Format32bppRgb)
    try { $frame = [Pixels]::new($locked.Scan0, $locked.Stride, $bitmap.Width, $bitmap.Height) }
    finally { $bitmap.UnlockBits($locked) }
} finally { $bitmap.Dispose() }
if ($frame.Count($palette.light.primary[0], 0) -ne 512 -or $frame.Count('7054BF', 1) -ne 512 -or
    $frame.Count('7154BE', 0) -ne 0 -or $frame.CountRegion('7154BF', 0, 8, 2, 6, 4) -ne 24) {
    throw 'BGR or region comparison incorrect'
}
# A thin 96 DPI stroke. No pixel is fully opaque. Include negative controls
# for a blank or solid tile, a weak stroke and a single wrong hue.
foreach ($variant in 'thin','empty','solid','weak','off-ramp') {
    $tile = [Bitmap]::new(16,16,[Imaging.PixelFormat]::Format32bppRgb)
    try {
        for ($y=0;$y -lt 16;++$y) {
            for ($x=0;$x -lt 16;++$x) {
                $ink = $x -in 7,8
                $color = if ($variant -eq 'solid') { 0xBCA6FF }
                    elseif (!$ink -or $variant -eq 'empty') { 0x37334A }
                    elseif ($variant -eq 'off-ramp' -and $y -eq 6 -and $x -eq 7) { 0x8272E0 }
                    elseif ($variant -eq 'weak') { 0x907FC4 }
                    else { 0xB19DF0 }
                $tile.SetPixel($x,$y,[Color]::FromArgb($color))
            }
        }
        $region = [Rectangle]::new(0,0,16,16)
        $locked = $tile.LockBits($region,[Imaging.ImageLockMode]::ReadOnly,[Imaging.PixelFormat]::Format32bppRgb)
        try { $frame = [Pixels]::new($locked.Scan0,$locked.Stride,16,16) }
        finally { $tile.UnlockBits($locked) }
    } finally { $tile.Dispose() }
    $count = $frame.StrokePixels('37334A','BCA6FF',0,0,16,16)
    if (($variant -eq 'thin' -and $count -ne 32) -or ($variant -ne 'thin' -and $count -ne -1)) {
        throw "selected icon comparison failed for $variant"
    }
}
Write-Output 'UIA cache, palette, locale and in-memory pixel checks passed.'

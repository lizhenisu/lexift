#Requires -Version 7.4
[CmdletBinding()]
param([Parameter(Mandatory)][ValidatePattern('^\d{8}T\d{6}\.\d{7}Z$')][string]$Run)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing.Common
$base = Join-Path $PSScriptRoot "../../target/preferences/$Run"
$index = Get-Content (Join-Path $base result.json) -Raw | ConvertFrom-Json
if ($index.status -ne 'passed' -or $index.case -ne 'gallery') { throw 'expected completed settings gallery' }
$records = Get-Content (Join-Path $base pages.jsonl) | ConvertFrom-Json
if ($records.Count -ne 112 -or @($records.capture | Sort-Object -Unique).Count -ne 112) { throw 'incomplete gallery' }
$folder = Join-Path $base review
New-Item -Force -ItemType Directory -Path $folder | Out-Null
foreach ($lang in 'en','zh') {
    foreach ($mode in 'light','dark') {
        $sheet = [Drawing.Bitmap]::new(1664,2184)
        $graphics = [Drawing.Graphics]::FromImage($sheet)
        $graphics.InterpolationMode = 'HighQualityBicubic'
        $graphics.Clear([Drawing.Color]::DimGray)
        try {
            $y = 4
            foreach ($page in 'general','appearance','panel','shortcuts','privacy','guide','about') {
                $x = 4
                foreach ($dpi in 96,120) {
                    foreach ($size in 'narrow','wide') {
                        $key = "$lang-$dpi-$size-$mode-$page"
                        $record = @($records | Where-Object capture -ceq $key)
                        if ($record.Count -ne 1 -or $record[0].dpi -ne $dpi) { throw "missing page $key" }
                        $image = [Drawing.Image]::FromFile((Join-Path $base "$key.png"))
                        try {
                            $height = [int](408 * $image.Height / $image.Width)
                            if ($height -gt 304) { throw 'unexpected window shape' }
                            $graphics.DrawImage($image,[Drawing.Rectangle]::new($x,$y,408,$height))
                        } finally { $image.Dispose() }
                        $x += 416
                    }
                }
                $y += 312
            }
            $sheet.Save((Join-Path $folder "$lang-$mode.png"),[Drawing.Imaging.ImageFormat]::Png)
        } finally { $graphics.Dispose(); $sheet.Dispose() }
    }
}
Write-Output 'Prepared four contact sheets of 28 pages each.'

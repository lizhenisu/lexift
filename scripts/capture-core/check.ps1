#requires -Version 7.4
# Build only deterministic RGBA fixtures. No desktop, clipboard or network input is needed.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows) { throw 'Windows GDI+ is required for independent decoding.' }
$repo = Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')
Push-Location -LiteralPath $repo.Path
try {
    $null = New-Item -ItemType Directory -Force -Path 'target/m10'
    $id = [Guid]::NewGuid().ToString('N')
    $directory = Join-Path $repo.Path "target/m10/decode-$id"
    $log = Join-Path $repo.Path "target/m10/decode-$id.log"
    "id=$id" | Set-Content -LiteralPath $log -Encoding utf8NoBOM
    cargo run --release --locked --offline -j 4 --quiet -p lexift-annotation --example render_fixtures -- $id 2>&1 |
        Tee-Object -FilePath $log -Append
    if ($LASTEXITCODE -ne 0) { throw "Fixture generation failed, id=$id" }
    Add-Type -AssemblyName System.Drawing.Common
    if (-not ('CaptureCompare' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
public static class CaptureCompare {
    public static int Compare(byte[] bgra, byte[] rgba, int width, bool scroll) {
        if (bgra.Length != rgba.Length) throw new InvalidOperationException("Raster length mismatch");
        int partial = 0;
        for (int i=0; i<bgra.Length; i+=4) {
            if (bgra[i+2]!=rgba[i] || bgra[i+1]!=rgba[i+1] || bgra[i]!=rgba[i+2] || bgra[i+3]!=rgba[i+3])
                throw new InvalidOperationException("Decoded pixel mismatch at " + (i/4));
            if (bgra[i+3]>0 && bgra[i+3]<255) partial++;
            if (scroll) {
                uint x = (uint)(i/4%width), y = (uint)(i/4/width);
                uint v = unchecked(y * 747796405u + x * 2891336453u) ^ (y*x);
                if (bgra[i+2]!=(byte)v || bgra[i+1]!=(byte)(v>>8) || bgra[i]!=(byte)(v>>16) || bgra[i+3]!=255)
                    throw new InvalidOperationException("Long image row mismatch at " + y);
            }
        }
        return partial;
    }
}
'@
    }
    function Assert-Pixel {
        param([int] $X, [int] $Y, [int[]] $Expected, [int] $Tolerance=0)
        $color = $bitmap.GetPixel($X, $Y)
        $actual = @($color.R, $color.G, $color.B, $color.A)
        foreach ($index in 0..3) {
            if ([Math]::Abs([int]$actual[$index] - $Expected[$index]) -gt $Tolerance) {
                throw "$name pixel mismatch at ($X,$Y), id=$id"
            }
        }
    }
    foreach ($name in 'plain.png', 'occluded.png', 'occluded.jpg', 'decorated.png', 'triangle.png', 'scroll.png', 'composite.png') {
        $path = Join-Path $directory $name
        $bitmap = [Drawing.Bitmap]::new($path)
        try {
            $width = $bitmap.Width
            $height = $bitmap.Height
            $partial = 0
            if ($name.EndsWith('.png')) {
                $raw = [IO.File]::ReadAllBytes([IO.Path]::ChangeExtension($path, 'rgba'))
                $rectangle = [Drawing.Rectangle]::new(0, 0, $width, $height)
                $bits = $bitmap.LockBits($rectangle, [Drawing.Imaging.ImageLockMode]::ReadOnly, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
                try {
                    if ($bits.Stride -ne $width*4) { throw 'Unexpected decoder stride' }
                    $bytes = [byte[]]::new($height*$bits.Stride)
                    [Runtime.InteropServices.Marshal]::Copy($bits.Scan0, $bytes, 0, $bytes.Length)
                    $partial = [CaptureCompare]::Compare($bytes, $raw, $width, $name -eq 'scroll.png')
                } finally { $bitmap.UnlockBits($bits) }
            }
            switch ($name) {
                'composite.png' {
                    Assert-Pixel 0 0 @(24,88,156,255)
                    Assert-Pixel 1919 1079 @(24,88,156,255)
                    # Top edge of the rectangle, ellipse apex and mid-arrow.
                    Assert-Pixel 500 214 @(217,71,43,255) 1
                    Assert-Pixel 1332 228 @(217,71,43,255) 1
                    Assert-Pixel 930 490 @(217,71,43,255) 1
                    Assert-Pixel 1332 465 @(24,88,156,255)
                    if ($partial -ne 0 -or $bitmap.GetPixel(721,822).ToArgb() -eq $bitmap.GetPixel(0,0).ToArgb()) {
                        throw 'missing composite or invalid alpha'
                    }
                }
                'plain.png' {
                    Assert-Pixel 159 89 @(24,88,156,255)
                    Assert-Pixel 160 89 @(218,235,74,255)
                }
                'occluded.png' {
                    Assert-Pixel 132 90 @(24,88,156,255)
                    Assert-Pixel 133 90 @(0,0,0,0)
                    Assert-Pixel 186 90 @(0,0,0,0)
                    Assert-Pixel 187 90 @(218,235,74,255)
                }
                'occluded.jpg' {
                    Assert-Pixel 16 16 @(24,88,156,255) 5
                    Assert-Pixel 160 90 @(255,255,255,255) 3
                    Assert-Pixel 301 90 @(218,235,74,255) 5
                }
                'decorated.png' {
                    Assert-Pixel 0 0 @(0,0,0,0)
                    Assert-Pixel 1 90 @(32,25,56,255)
                    Assert-Pixel 163 92 @(207,39,117,255)
                    Assert-Pixel 164 92 @(207,39,117,255)
                    Assert-Pixel 164 115 @(0,0,0,0)
                    Assert-Pixel 248 138 @(223,92,35,255)
                }
                'triangle.png' {
                    if ($partial -lt 100) { throw 'Subpixel contour coverage missing' }
                    Assert-Pixel 0 ($height-1) @(0,0,0,0)
                }
            }
            $size = switch ($name) {
                'composite.png' { '1920x1080' }
                'decorated.png' { '328x188' }
                'scroll.png' { '96x304' }
                'triangle.png' { '259x154' }
                default { '320x180' }
            }
            if ($size -ne "$($width)x$height") { throw "$name size mismatch" }
            $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
            "PASS $name $size partial=$partial SHA256=$hash" | Tee-Object -FilePath $log -Append
        } finally { $bitmap.Dispose() }
    }
    "Independent decode passed, id=$id" | Tee-Object -FilePath $log -Append
} catch {
    "FAILED $($_.Exception.Message)" | Add-Content -LiteralPath $log
    throw
} finally { Pop-Location }

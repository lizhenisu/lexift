#requires -Version 7.4
# Only controlled CLI instances and locally generated fixtures. No shell dialogs,
# window handles, user pictures or clipboard content are read by this suite.
[CmdletBinding()]
param([switch]$MeasureLarge)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'Independent decoding needs Windows GDI+.' }
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
Push-Location -LiteralPath $repo
try {
    $null = New-Item -ItemType Directory -Force -Path 'target/m12'
    $id = [Guid]::NewGuid().ToString('N')
    $folder = Join-Path $repo "target/m12/output-$id"
    $log = Join-Path $repo "target/m12/output-$id.log"
    "id=$id" | Set-Content -LiteralPath $log -Encoding utf8NoBOM
    cargo build --locked --release --offline --quiet -j 2 -p lexift-picture --example picture_fixtures 2>&1 |
        Tee-Object -FilePath $log -Append
    if ($LASTEXITCODE) { throw 'Could not build the picture fixture.' }
    $binary = (Resolve-Path -LiteralPath 'target/release/examples/picture_fixtures.exe').Path
    & $binary $id 2>&1 | Tee-Object -FilePath $log -Append
    if ($LASTEXITCODE) { throw 'Image generation failed.' }
    Add-Type -AssemblyName System.Drawing.Common
    if (-not ('LexiftPictureReference' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
public static class LexiftPictureReference {
    public static void Check(byte[] bgra, int width, string scene) {
        // Inverse mapping from the exported pixel center. All color transitions
        // are aligned with the halves of the two-dimensional area filter.
        for (int k = 0; k < bgra.Length; k += 4) {
            int x = k/4 % width, y = k/4 / width;
            bool export = scene=="edited" || scene=="redo" || scene=="ocr";
            int sx = export ? 16 + 2*y : scene=="viewport" ? (int)Math.Floor(132.5 + (x+0.5)/2) : x;
            int sy = export ? 143 - 2*x : y;
            var raw = sx < 160 ? (35,73,155,255) : sx < 192 ? (220,42,12,128)
                      : sx < 240 ? (191,196,44,255) : (0,0,0,0);
            if (export && scene!="ocr" && sx>=32 && sx<128 && sy>=32 && sy<96) {
                raw = (214,73,103,255);
            }
            int alpha=raw.Item4;
            int expected(int input) {
                if (!export || alpha==0) return input;
                int pm=(input * alpha+127) / 255;
                return ((alpha-pm)*255+alpha/2)/alpha;
            }
            if (bgra[k+2]!=expected(raw.Item1) || bgra[k+1]!=expected(raw.Item2)
                || bgra[k]!=expected(raw.Item3) || bgra[k+3]!=alpha) {
                throw new InvalidOperationException(scene+" mismatch at "+x+","+y+
                    " expected="+expected(raw.Item1)+","+expected(raw.Item2)+","+expected(raw.Item3)+","+alpha+
                    " got="+bgra[k+2]+","+bgra[k+1]+","+bgra[k]+","+bgra[k+3]);
            }
        }
    }
}
'@
    }
    $digests = @{}
    foreach ($name in 'original.png','edited.png','ocr.png','edited.jpg','undo.png','redo.png','viewport.png') {
        $path = Join-Path $folder $name
        $bitmap = [Drawing.Bitmap]::new($path)
        try {
            $size = "$($bitmap.Width)x$($bitmap.Height)"
            $expected = switch ($name) {
                'original.png' { '320x192' }
                'undo.png' { '320x192' }
                'viewport.png' { '110x60' }
                default { '64x128' }
            }
            if ($size -ne $expected) { throw "$name decoded dimensions were $size" }
            if ($name.EndsWith('.png')) {
                $rect = [Drawing.Rectangle]::new(0,0,$bitmap.Width,$bitmap.Height)
                $bits = $bitmap.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
                try {
                    if ($bits.Stride -ne $bitmap.Width * 4) { throw 'Unexpected GDI+ stride' }
                    $pixels = [byte[]]::new($bits.Stride*$bitmap.Height)
                    [Runtime.InteropServices.Marshal]::Copy($bits.Scan0,$pixels,0,$pixels.Length)
                    [LexiftPictureReference]::Check($pixels,$bitmap.Width,[IO.Path]::GetFileNameWithoutExtension($name))
                } finally { $bitmap.UnlockBits($bits) }
            } else {
                foreach ($sample in @(@(40,30,41,182,152), @(10,30,220,182,100), @(35,98,64,59,211), @(40,121,255,255,255))) {
                    $actual = $bitmap.GetPixel($sample[0],$sample[1])
                    if ([Math]::Abs($actual.R-$sample[2]) -gt 6 -or [Math]::Abs($actual.G-$sample[3]) -gt 6 -or
                        [Math]::Abs($actual.B-$sample[4]) -gt 6 -or $actual.A -ne 255) {
                        throw "JPEG mismatch at $($sample[0]),$($sample[1])"
                    }
                }
            }
            $digest = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
            $digests[$name] = $digest
            "PASS $name $size SHA256=$digest" | Tee-Object -FilePath $log -Append
        } finally { $bitmap.Dispose() }
    }
    if ($digests['original.png'] -ne $digests['undo.png'] -or $digests['edited.png'] -ne $digests['redo.png']) {
        throw 'Undo or redo failed to reproduce the encoded image.'
    }
    if (@(Get-ChildItem -LiteralPath $folder -Force -Filter '*.part').Count) { throw 'An unpublished file remains.' }
    if ($MeasureLarge) {
        foreach ($dimensions in @(@(1000,1000),@(4000,2000),@(5000,4000),@(8000,5000),@(600,16000),@(600,32768))) {
            $width,$height = $dimensions
            $key = "$($width)x$height"
            $stdout = Join-Path $folder "$key.out"
            $stderr = Join-Path $folder "$key.err"
            $start = [Diagnostics.ProcessStartInfo]::new($binary)
            $start.WorkingDirectory = $repo
            $start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
            $start.UseShellExecute = $false
            $start.CreateNoWindow = $true
            $start.RedirectStandardInput = $true
            $start.RedirectStandardOutput = $true
            $start.RedirectStandardError = $true
            foreach ($arg in @('--bench',$width,$height)) { $start.ArgumentList.Add([string]$arg) }
            $worker = [Diagnostics.Process]::Start($start)
            $private = 0L
            $working = 0L
            $watch = [Diagnostics.Stopwatch]::StartNew()
            try {
                $ready = $worker.StandardOutput.ReadLineAsync()
                if (-not $ready.Wait(60000) -or $ready.Result -ne 'frame-ready') { throw "$key missed the memory checkpoint." }
                $worker.Refresh()
                $private = $worker.PrivateMemorySize64
                $working = $worker.PeakWorkingSet64
                $worker.StandardInput.WriteLine('continue')
                $worker.StandardInput.Close()
                while (-not $worker.HasExited) {
                    $worker.Refresh()
                    if ($worker.HasExited) { break }
                    $private = [Math]::Max($private, $worker.PrivateMemorySize64)
                    $working = [Math]::Max($working, $worker.PeakWorkingSet64)
                    if ($watch.Elapsed.TotalMinutes -gt 2) {
                        $worker.Kill()
                        throw "$key fixture timed out."
                    }
                    $null = $worker.WaitForExit(8)
                }
                $worker.WaitForExit()
                $worker.StandardOutput.ReadToEnd() | Set-Content -LiteralPath $stdout
                $worker.StandardError.ReadToEnd() | Set-Content -LiteralPath $stderr
                if ($worker.ExitCode -ne 0) { throw "$key fixture failed. See local error output." }
                $line = (Get-Content -LiteralPath $stdout -Raw).Trim()
                if (-not $line.EndsWith('released=true')) { throw "$key did not confirm frame release." }
                "$line private_sample_bytes=$private peak_ws_bytes=$working" | Tee-Object -FilePath $log -Append
            } finally {
                if (-not $worker.HasExited) { $worker.Kill() }
                $worker.Dispose()
            }
        }
    }
    "Independent decode passed id=$id large=$MeasureLarge" | Tee-Object -FilePath $log -Append
} catch {
    "FAILED $($_.Exception.Message)" | Add-Content -LiteralPath $log
    throw
} finally { Pop-Location }

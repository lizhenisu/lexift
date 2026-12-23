#Requires -Version 7.4
[CmdletBinding()]
param([switch]$SkipBuild,[switch]$NativeOnly,[switch]$Long,[switch]$Palette,[switch]$Limits,[switch]$Storage,[switch]$Motion,[switch]$Minimum,[switch]$MinimumInput,[switch]$MotionMatrix,[switch]$PreviewClock,[switch]$Details,[switch]$Measure)
if (@($Long,$Palette,$Limits,$Storage,$Motion,$MotionMatrix,$Minimum,$MinimumInput,$PreviewClock,$Details | Where-Object {$_}).Count -gt 1){throw 'run each media fixture separately'}
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if (-not $IsWindows) {throw 'Media Foundation requires Windows'}
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$binary=Join-Path $root 'target/platform-check/release/examples/media_probe.exe'
if (-not $SkipBuild) {
    Push-Location $root
    try {
        cargo build --locked --release -j 2 -p lexift-media --features native-tests --example media_probe --target-dir target/platform-check
        if ($LASTEXITCODE -ne 0) {throw 'media probe build failed'}
    } finally {Pop-Location}
}
$stamp=[DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ')
$folder=Join-Path $root "target/m15/$stamp"
[void][IO.Directory]::CreateDirectory($folder)
Write-Host "media-$stamp"
[IO.File]::WriteAllText((Join-Path $folder 'probe.sha256'),(Get-FileHash -Algorithm SHA256 -LiteralPath $binary).Hash)
$process=[Diagnostics.Process]::new()
$start=$process.StartInfo
$start.FileName=$binary
$start.WorkingDirectory=$root
$start.UseShellExecute=$false
$start.CreateNoWindow=$true
$start.WindowStyle='Hidden'
$start.RedirectStandardInput=$true
$start.RedirectStandardOutput=$true
$start.RedirectStandardError=$true
$start.ArgumentList.Add($stamp)
if ($Long) {$start.ArgumentList.Add('--long')}
if ($PreviewClock) {$start.ArgumentList.Add('--preview-clock')}
if ($Palette) {$start.ArgumentList.Add('--palette')}
if ($Limits) {$start.ArgumentList.Add('--limits')}
if ($Storage) {$start.ArgumentList.Add('--storage')}
if ($Motion) {$start.ArgumentList.Add('--motion')}
if ($Minimum) {$start.ArgumentList.Add('--minimum')}
if ($MinimumInput) {$start.ArgumentList.Add('--minimum-input')}
if ($Details) {$start.ArgumentList.Add('--details')}
if ($MotionMatrix) {$start.ArgumentList.Add('--motion-matrix')}
$started=$false
try {
    if (-not $process.Start()) {throw 'could not launch media probe'}
    $started=$true
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $process.StandardInput.Close()
    $output=$process.StandardOutput.ReadToEndAsync()
    $errorOutput=$process.StandardError.ReadToEndAsync()
    $deadline=if($Long -or $PreviewClock){720000}else{120000}
    if ($Measure) {
        # Sample only our own live child. Keep a fixed-size summary regardless
        # of clip duration. Decoder subprocesses start after this child exits.
        $metrics=[ordered]@{interval_ms=100;samples=0;peak_working_set_bytes=0L;peak_paged_bytes=0L;
            sampled_private_max_bytes=0L;sampled_handles_max=0;sampled_threads_max=0}
        if ($Palette) {
            # The fixture completes its MP4 copy and closes its encoder
            # before starting GIF work. The file appears via one rename.
            $reference=Join-Path $folder 'media/chart.mp4'
            $phases=[ordered]@{
                source_and_copy=@{samples=0;private_max_bytes=0L}
                gif_and_retirement=@{samples=0;private_max_bytes=0L}
            }
        }
        while ($timer.ElapsedMilliseconds -lt $deadline -and -not $process.HasExited) {
            try {
                $process.Refresh()
                $metrics.peak_working_set_bytes=[Math]::Max($metrics.peak_working_set_bytes,$process.PeakWorkingSet64)
                $metrics.peak_paged_bytes=[Math]::Max($metrics.peak_paged_bytes,$process.PeakPagedMemorySize64)
                $privateBytes=$process.PrivateMemorySize64
                $metrics.sampled_private_max_bytes=[Math]::Max($metrics.sampled_private_max_bytes,$privateBytes)
                if ($Palette) {
                    $phase=if ([IO.File]::Exists($reference)){$phases.gif_and_retirement}else{$phases.source_and_copy}
                    $phase.samples++
                    $phase.private_max_bytes=[Math]::Max($phase.private_max_bytes,$privateBytes)
                }
                $metrics.sampled_handles_max=[Math]::Max($metrics.sampled_handles_max,$process.HandleCount)
                $metrics.sampled_threads_max=[Math]::Max($metrics.sampled_threads_max,$process.Threads.Count)
                $metrics.samples++
            } catch {
                if ($process.HasExited){break}
                throw
            }
            if ($process.WaitForExit($metrics.interval_ms)){break}
        }
        $metrics.elapsed_ms=$timer.ElapsedMilliseconds
        if ($Palette){$metrics.palette=$phases}
        [IO.File]::WriteAllText((Join-Path $folder 'metrics.json'),(ConvertTo-Json -Compress -InputObject $metrics))
    }
    $remaining=[Math]::Max(0L,([long]$deadline-$timer.ElapsedMilliseconds))
    if (-not $process.WaitForExit([int]$remaining)) {
        $process.Kill()
        [void]$process.WaitForExit(5000)
        [IO.File]::WriteAllText((Join-Path $folder 'native.log'),'failed deadline')
        throw 'media probe deadline'
    }
    if (-not $output.Wait(1000) -or -not $errorOutput.Wait(1000)) {throw 'media pipe timeout'}
    $lines=@(($output.Result+[Environment]::NewLine+$errorOutput.Result) -split '\r?\n' | Where-Object {$_})
    foreach($line in $lines) {
        if ($line -cnotmatch '^(?:passed|failed) [a-zA-Z0-9=_ ()-]{1,120}$'){throw 'invalid media probe output'}
    }
    [IO.File]::WriteAllLines((Join-Path $folder 'native.log'),[string[]]$lines)
    if ($process.ExitCode -ne 0 -or $lines.Count -lt 1 -or $lines[-1] -cne 'passed release') {
        if ($lines.Count) {Write-Host $lines[-1]}
        throw 'media fixture failed'
    }
} finally {
    if ($started -and -not $process.HasExited) {
        $process.Kill()
        [void]$process.WaitForExit(5000)
    }
    $process.Dispose()
}
if ($Storage) {
    . (Join-Path $PSScriptRoot 'storage.ps1')
    Test-InterruptedRecording 'writing'
    Test-InterruptedRecording 'sealed'
}
if ($NativeOnly) {Write-Host 'native export only, independent decode pending';return}
if ($PreviewClock) {
    python -B (Join-Path $PSScriptRoot 'preview-clock.py') $stamp
    if ($LASTEXITCODE -ne 0){throw 'independent playback verification failed'}
    return
}
if ($Details) {
    python -B (Join-Path $PSScriptRoot 'details.py') $stamp
    if ($LASTEXITCODE -ne 0){throw 'independent detail verification failed'}
    return
}
$review=if($Long){'long.py'}elseif($Palette){'palette.py'}elseif($Limits){'limits.py'}elseif($Storage){'storage.py'}elseif($Minimum -or $MinimumInput){'minimum.py'}elseif($Motion -or $MotionMatrix){'motion.py'}else{'verify.py'}
[string[]]$options=if ($MotionMatrix){'--matrix'}elseif($MinimumInput){'--input'}else{@()}
python -B (Join-Path $PSScriptRoot $review) $stamp @options
if ($LASTEXITCODE -ne 0) {throw 'independent decoder verification failed'}
if ($Palette -or $Limits -or $Storage -or $Motion -or $MotionMatrix -or $Minimum -or $MinimumInput){return}
python -B (Join-Path $PSScriptRoot 'timeline.py') $stamp
if ($LASTEXITCODE -ne 0) {throw 'thumbnail verification failed'}
if (-not $Long) {
    python -B (Join-Path $PSScriptRoot 'publication.py') $stamp
    if ($LASTEXITCODE -ne 0) {throw 'publication verification failed'}
}

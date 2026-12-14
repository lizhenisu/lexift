#Requires -Version 7.4
[CmdletBinding()]
param([switch]$Desktop, [switch]$SkipBuild)

Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if (-not $IsWindows) {throw 'Only the Windows runner is supported'}
. (Join-Path $PSScriptRoot 'source.ps1')
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$binary=Join-Path $root 'target/platform-check/release/examples/desktop_probe.exe'

function Write-ProbeRecord {
    param([Parameter(Mandatory)][string]$Result)
    $record=[ordered]@{
        dpi=$currentDpi
        stall=$stall
        result=$Result
    }
    $json=$record | ConvertTo-Json -Compress
    [IO.File]::AppendAllText($log, $json+[Environment]::NewLine)
    Write-Host $json
}

function Test-CaptureProbe {
    param([Parameter(Mandatory)]$Source)
    Set-OcrSourceForeground $Source -Dpi $currentDpi
    if (-not $stall) {
        [void](Set-CaptureDocument $Source -Axis Vertical -Dpi $currentDpi)
        [void](Set-CaptureDocument $Source -Axis Horizontal -Dpi $currentDpi)
        [void](Set-CaptureDocument $Source -Axis Clear -Dpi $currentDpi)
    }
    $probe=New-DesktopProbe -Binary $binary
    $probe.StartInfo.ArgumentList.Add('--verify')
    $probe.StartInfo.ArgumentList.Add($Source.Argument)
    if ($stall) {$probe.StartInfo.Environment['LEXIFT_GEOMETRY_STALL_FIXTURE']='1'}
    try {
        if (-not $probe.Start()) {throw 'probe launch'}
        $probe.StandardInput.Close()
        $out=$probe.StandardOutput.ReadToEndAsync()
        $err=$probe.StandardError.ReadToEndAsync()
        if (-not $probe.WaitForExit(10000)) {
            $probe.Kill()
            [void]$probe.WaitForExit(3000)
            Write-ProbeRecord 'failed deadline'
            throw 'probe timeout'
        }
        if (-not $out.Wait(1000) -or -not $err.Wait(1000)) {throw 'probe pipe timeout'}
        $lines=@(($out.Result+[Environment]::NewLine+$err.Result) -split '\r?\n' | Where-Object {$_})
        foreach ($line in $lines) {
            if ($line -cnotmatch '^(?:passed|failed) [a-z0-9_= -]{1,150}$') {throw 'invalid probe output'}
            Write-ProbeRecord $line
        }
        if ($probe.ExitCode -ne 0 -or $lines.Count -lt 3 -or
            $lines[1] -cnotmatch '^passed control_cold=\d+ control_warm=\d+ scene_us=\d+ ready_us=\d+$' -or
            $lines[0] -cne "passed dpi=$currentDpi layers=2 cursor=1") {
            throw 'native probe failed'
        }
        if ($stall) {
            if ($lines.Count -ne 3 -or $lines[2] -cnotmatch '^passed timeout_us=[1-9]\d* backoff=1 after=\d+$') {
                throw 'timeout check missing'
            }
        } elseif ($lines.Count -ne 5 -or
            $lines[2] -cnotmatch '^passed queries=25 cold_us=\d+ warm_us=\d+ p95_us=\d+ before=\d+ after=\d+$' -or
            $lines[3] -cne 'passed rows=1320 columns=1390 bands=2 guards=4 stable=1' -or
            $lines[4] -cne 'passed vertical=65 horizontal=45 interval=110 outside=1 retired=1') {
            throw 'geometry or scroll check missing'
        }
    } finally {
        $probe.Dispose()
    }
}

if (-not $SkipBuild) {
    Push-Location $root
    try {
        cargo build --locked --offline --release -p lexift-desktop-capture --features native-tests --example desktop_probe --target-dir target/platform-check
        if ($LASTEXITCODE -ne 0) {throw 'probe build failed'}
    } finally {Pop-Location}
}
if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {throw 'probe not available'}
if (-not $Desktop) {return}

$sha=(Get-FileHash -Algorithm SHA256 -LiteralPath $binary).Hash
$stamp=[DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ')
$folder=Join-Path $root "target/m10/desktop-capture-$stamp"
[void][IO.Directory]::CreateDirectory($folder)
$log=Join-Path $folder 'results.jsonl'
[IO.File]::WriteAllText((Join-Path $folder 'probe.sha256'),$sha)
Write-Host "desktop-capture-$stamp"
$currentDpi=96
$stall=$false
$source=$null
$phase='launch'
try {
    try {
        $source=Start-CaptureSource -Dpi 96
        foreach ($currentDpi in 96,120) {
            foreach ($stall in $true,$false) {
                $phase='verify'
                if ((Get-FileHash -Algorithm SHA256 -LiteralPath $binary).Hash -ne $sha) {throw 'probe changed'}
                Test-CaptureProbe $source
            }
        }
        $phase='release'
    } finally {
        if ($null -ne $source) {Stop-OcrSource $source}
    }
    Write-ProbeRecord 'passed release'
} catch {
    Write-ProbeRecord "failed $phase"
    throw
}

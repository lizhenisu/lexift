#Requires -Version 7.4
# Offline harness checks. No application is started and no input is sent.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'metrics.ps1')
. (Join-Path $PSScriptRoot 'probe.ps1')

$sample = Measure-Series @(1..100)
if ($sample.n -ne 100 -or $sample.median -ne 50.5 -or $sample.p95 -ne 95) { throw 'percentiles' }
$sample = Measure-Series @(2, $null, 1, 3)
if ($sample.n -ne 3 -or $sample.median -ne 2) { throw 'missing values' }
if ($null -ne (Measure-Series @()).median) { throw 'empty sample' }
$series = @(1..100 | ForEach-Object { @{ stable = 5; growing = $_; absent = $null } })
if ((Measure-RetiredSeries $series 'stable').sustained_rise) { throw 'false growth' }
if (-not (Measure-RetiredSeries $series 'growing').sustained_rise) { throw 'undetected growth' }
if ($null -ne (Measure-RetiredSeries $series 'absent').change) { throw 'missing GPU evidence' }
$rows = @(1..2 | ForEach-Object { @{ round = $_; gpu_committed_bytes = 1024; gpu_shared_bytes = 0; gpu_dedicated_bytes = 0 } })
$trials = @(@{ round = 1; display = 'primary' }, @{ round = 2; display = 'secondary' })
$active = @(@{ round = 1; gpu_committed_bytes = 2048 }, @{ round = 2; gpu_committed_bytes = $null })
$graphics = Measure-GraphicsLifecycle $active $rows $trials
if ($graphics.primary.open_minus_retired_bytes.median -ne 1024 -or $graphics.secondary.decrease_count -ne 0) {
    throw 'monitor-specific GPU pairing'
}
$boundaries = @(0..6 | ForEach-Object {
    @{ batch = $_; completed = $_ * 50; suspended = @{
        working_set_bytes = 2048; private_bytes = $_ * 10; handles = 8; threads = 2; gdi = 1; user = 3
        top_level_windows = 1; gpu_committed_bytes = 16384; gpu_dedicated_bytes = 0; gpu_shared_bytes = 0
    }}
})
$recoveries = @(1..6 | ForEach-Object { @{ open_to_focus_ms = 1; open_to_input_ms = $_; input_to_revision_ms = 1; input_to_render_ms = 1 } })
$comparison = Measure-BatchRelease $boundaries $recoveries
if ($comparison.measured_rounds -ne 300 -or $comparison.review.Count -ne 1 -or
    $comparison.review[0] -ne 'suspended_rise_private_bytes' -or $comparison.recovery.open_to_input_ms.median -ne 3.5 -or
    $comparison.suspended.private_bytes.change_from_first_batch -ne 50) { throw 'batch trend' }
$boundaries[6].suspended.gpu_dedicated_bytes = 512
if ((Measure-BatchRelease $boundaries $recoveries).review -notcontains 'nonzero_suspended_gpu_dedicated_bytes') {
    throw 'retained GPU allocation'
}

$fake = '{"ok":true,"windows":0,"created":4,"released":4,"callbacks":0,"inputs":0}'
$script:child = [pscustomobject]@{
    StandardOutput = [IO.StringReader]::new($fake)
    StandardInput = [IO.StringWriter]::new()
}
if ((Get-LiveStats).released -ne 4 -or $child.StandardInput.ToString().Trim() -ne 'stats') {
    throw 'probe protocol'
}
$child.StandardInput.Dispose()
$child.StandardOutput.Dispose()
Write-Output 'Statistics and in-memory probe protocol checks passed.'

if ($IsWindows) {
    Add-Type -Path (Join-Path $PSScriptRoot 'Counters.cs'), (Join-Path $PSScriptRoot 'CounterTests.cs')
    [Lexift.Lifecycle.CounterTests]::Check()
    $query = [Lexift.Lifecycle.GpuCounters]::new()
    try {
        $absent = $query.Read(-1)
        if ($absent.MemoryInstances -ne 0 -or $null -ne $absent.CommittedBytes) {
            throw 'missing process must not report allocations'
        }
        $self = Get-Process -Id $PID
        [Lexift.Lifecycle.Desktop]::Count($PID) | Out-Null
        [Lexift.Lifecycle.Desktop]::Objects($self, 0) | Out-Null
        [Lexift.Lifecycle.Desktop]::Objects($self, 1) | Out-Null
        $compositor = Get-Process -Name dwm | Where-Object SessionId -eq $self.SessionId | Select-Object -First 1
        if ($query.Read($compositor.Id).MemoryInstances -eq 0) { throw 'no DWM GPU memory counters' }
        Write-Output 'Native counter availability verified. No application measurements were taken.'
    } finally {
        $query.Dispose()
    }
}

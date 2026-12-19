#Requires -Version 7.4
# Parser, C# compilation, isolated marker validation and synthetic report math.
# No foreground, process launches, global hotkeys, screen reads or input.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
foreach ($path in Get-ChildItem -LiteralPath $PSScriptRoot -Filter '*.ps1') {
    $tokens = $errors = $null
    [void][Management.Automation.Language.Parser]::ParseFile($path.FullName, [ref]$tokens, [ref]$errors)
    if ($errors.Count -ne 0) { throw $errors[0].Message }
}
. (Join-Path $PSScriptRoot 'load.ps1')
if ($null -eq [Lexift.Background.Source].GetMethod('Free')) { throw 'missing hotkey probe' }
$searchId = [System.Windows.Automation.PropertyCondition]::new(
    [System.Windows.Automation.AutomationElement]::AutomationIdProperty, 'panel-search')
if ($searchId.Value -cne 'panel-search') { throw 'missing UIA property selector' }
$timer = [Lexift.Resident.Poll]::new()
try { $timer.Once() } finally { $timer.Dispose() }
if (-not [Lexift.Resident.Gesture]::Matches(80, $true) -or
    -not [Lexift.Resident.Gesture]::Matches(185, $false) -or
    [Lexift.Resident.Gesture]::Matches(130, $true) -or
    [Lexift.Resident.Gesture]::Matches(130, $false)) { throw 'theme threshold regression' }
$directory = Join-Path $PSScriptRoot "../../target/resident/check-$([Guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $directory | Out-Null
$app = [pscustomobject]@{ Id = $PID }
if (Test-ResidentMarker 'ready') { throw 'missing marker matched' }
$marker = Join-Path $directory 'ready'
[IO.File]::WriteAllText($marker, [string]$PID)
if (-not (Test-ResidentMarker 'ready')) { throw 'own marker rejected' }
$stamp = [IO.File]::GetLastWriteTimeUtc($marker).Ticks
if ((Test-ResidentMarker 'ready' $stamp) -or
    (Test-ResidentMarker 'ready' ($stamp + 1)) -or
    -not (Test-ResidentMarker 'ready' ($stamp - 1))) { throw 'stale marker matched' }
[IO.File]::WriteAllText($marker, '0')
$rejected = $false
try { [void](Test-ResidentMarker 'ready') } catch { $rejected = $true }
if (-not $rejected) { throw 'wrong marker matched' }
$configuration = Join-Path $directory 'config.toml'
[IO.File]::WriteAllLines($configuration, @('theme = "dark"', 'hotkey = "Ctrl+F9"'))
Wait-SavedTheme 'dark'
$trials = foreach ($index in 1..100) {
    [ordered]@{
        round = $index
        display = if ($index % 2) { 'primary' } else { 'secondary' }
        editable_ms = $index
        click_to_theme_ms = $index * 2
        gpu_committed_bytes = $null
        handles = 100 + $index
        threads = 18
    }
}
$report = Measure-ResidentCycles $trials $trials $trials
if ($report.latency.editable_ms.median -ne 50.5 -or $report.latency.click_to_theme_ms.p95 -ne 190 -or
    $report.by_display.secondary.editable_ms.n -ne 50 -or $report.by_display.primary.editable_ms.median -ne 50 -or
    $report.graphics.primary.open_minus_retired_bytes.n -ne 0 -or
    $report.batches.Count -ne 2 -or $report.batches[0].median.handles -ne 125.5 -or
    $report.batches[1].change_from_previous_median.handles -ne 50 -or
    $report.batches[1].final_sample.handles -ne 200 -or
    $null -ne $report.batches[1].change_from_previous_median.gpu_shared_bytes -or
    $report.trend.gpu_shared_bytes.distribution.n -ne 0 -or
    $report.review_rising.Count -ne 1 -or $report.review_rising[0] -ne 'handles') {
    throw 'synthetic aggregate mismatch'
}
$nativeOnly = Measure-ResidentLatency @(@{ foreground_ms = 20; native_frame_ms = 35; dismiss_to_source_ms = 5 })
if ($nativeOnly.native_frame_ms.median -ne 35 -or $nativeOnly.editable_ms.n -ne 0 -or
    $nativeOnly.click_to_theme_ms.n -ne 0 -or $null -ne $nativeOnly.input_to_value_ms.p95) {
    throw 'native-only diagnostics must not invent unobserved UIA or query samples'
}
$resumes = foreach ($index in 1..20) {
    [ordered]@{ round=$index; kind='recovery'; display=if($index%2){'primary'}else{'secondary'}; editable_ms=$index }
}
$series = Measure-RecoverySeries $resumes 20
if ($series.latency.editable_ms.p95 -ne 19 -or $series.primary.editable_ms.n -ne 10 -or
    $series.secondary.editable_ms.median -ne 11 -or
    (Measure-RecoverySeries @($resumes[0]) 1).secondary.editable_ms.n -ne 0) {
    throw 'cold recovery statistics mismatch'
}
foreach ($failure in 'count','round','kind','display') {
    $bad = @($resumes)
    $bad[7] = [ordered]@{} + $resumes[7]
    if ($failure -eq 'count') { $bad = $bad[0..18] }
    else { $bad[7][$failure] = if ($failure -eq 'round') { 7 } else { 'primary' } }
    $rejected = $false
    try { [void](Measure-RecoverySeries $bad 20) } catch { $rejected = $true }
    if (-not $rejected) { throw "invalid recovery $failure accepted" }
}
Write-Host 'Resident script compilation, PID guard and synthetic aggregates verified'

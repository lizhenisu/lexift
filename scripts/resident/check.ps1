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
if ([Lexift.Resident.Gesture]::ObserverHandles() -eq 0) { throw 'missing observer counter' }
foreach ($search in $true,$false) {
    $cache=New-ResidentCache -Search:$search
    if ($cache.AutomationElementMode -ne [System.Windows.Automation.AutomationElementMode]::None -or
        $cache.TreeScope -ne [System.Windows.Automation.TreeScope]::Element) { throw 'unexpected live UIA child' }
    $lease=$cache.Activate()
    try {
        if ([System.Windows.Automation.CacheRequest]::Current.AutomationElementMode -ne $cache.AutomationElementMode) {
            throw 'cache activation failed'
        }
    } finally { $lease.Dispose() }
}
$field=@{AutomationId='panel-search';HasKeyboardFocus=$true;IsEnabled=$true;IsOffscreen=$false;
    BoundingRectangle=@{IsEmpty=$false;Width=250;Height=32}}
if (!(Test-ResidentFieldValues $field '' $false '') -or
    !(Test-ResidentFieldValues $field 'theme' $false 'theme') -or
    (Test-ResidentFieldValues $field 'theme' $true 'theme') -or
    (Test-ResidentFieldValues $field ([object]::new()) $false '') -or
    (Test-ResidentFieldValues $field '' ([object]::new()) '') -or
    (Test-ResidentFieldValues $field 'theme' $false 'quit')) {throw 'snapshot value acceptance changed'}
foreach ($flag in 'HasKeyboardFocus','IsEnabled','IsOffscreen') {
    $bad=$field.Clone()
    $bad[$flag]=!$bad[$flag]
    if (Test-ResidentFieldValues $bad 'theme' $false 'theme') {throw 'unusable field accepted'}
}
$phases=foreach ($i in 1,2) {
    @{round=$i; kind='reopen'; observer_handles=@{before=[uint32]711;foreground=[uint32]710;bound=[uint32]713;
        editable=[uint32]714;verified=[uint32]714;dismiss=[uint32]717;retired=[uint32]713}}
}
$summary=Measure-ObserverPhases $phases
if ($summary.foreground.median -ne -1 -or $summary.bound.median -ne 3 -or $summary.editable.median -ne 1 -or
    $summary.verified.max -ne 0 -or $summary.retired.median -ne -4) { throw 'observer delta regression' }
$phases[1].observer_handles.Remove('editable')
$refused=$false
try { $null=Measure-ObserverPhases $phases } catch { $refused=$true }
if (!$refused) { throw 'incomplete observer reading accepted' }
$timer = [Lexift.Resident.Poll]::new()
try { $timer.Once() } finally { $timer.Dispose() }
if (-not [Lexift.Resident.Gesture]::Matches(80, $true) -or
    -not [Lexift.Resident.Gesture]::Matches(185, $false) -or
    [Lexift.Resident.Gesture]::Matches(130, $true) -or
    [Lexift.Resident.Gesture]::Matches(130, $false)) { throw 'theme threshold regression' }
$directory = Join-Path $PSScriptRoot "../../target/resident/check-$([Guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $directory | Out-Null
$app = [pscustomobject]@{ Id = $PID }
$SnapshotUia=$true
foreach ($NoUia in $true,$false) {
    # The mode or the synthetic owner fails before any desktop checks.
    $rejected=$false
    try { Confirm-ResidentTarget @{owner=-1;window=[IntPtr]::Zero} ([IntPtr]::Zero) }
    catch { $rejected=$_.Exception.Message -ceq 'snapshot target retired' }
    if (!$rejected) { throw 'wrong observer mode or stale owner accepted' }
}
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
$fixture=[IntPtr]244
foreach($front in $fixture,[IntPtr]281,[IntPtr]::Zero) {
    foreach($windows in 0,1) {
        foreach($last in 128,129,1) {
            $reason=Get-ResidentInterruption $fixture $front $windows 128 $last
            if ($front -eq $fixture -and !$windows -and $last -eq 128) {
                if ($null -ne $reason) {throw 'valid quiet sample rejected'}
                continue
            }
            $name=if($front -eq [IntPtr]::Zero){'none'}elseif($front -eq $fixture){'fixture'}else{'changed'}
            if ($null -eq $reason -or ($reason.Keys -join ',') -cne 'foreground,visible_windows,last_input_changed' -or
                $reason.foreground -cne $name -or $reason.visible_windows -ne $windows -or
                $reason.last_input_changed -ne ($last -ne 128)) {
                throw 'wrong or identifying quiet evidence'
            }
        }
    }
}
Write-Host 'Resident script compilation, PID guard, 18 quiet observations and synthetic aggregates verified'

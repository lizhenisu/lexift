#Requires -Version 7.4
[CmdletBinding()]
param(
    [ValidateSet('Check','Build','Original','Paired','Quiet')][string]$Task='Check',
    [string]$Binary,
    [ValidatePattern('^[A-F0-9]{64}$')][string]$AppSha256,
    [ValidatePattern('^[A-F0-9]{64}$')][string]$HelperSha256,
    [ValidateSet(96,120)][int]$Dpi=120
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$cpp=Join-Path $PSScriptRoot 'FirstPaint.cpp'
$bridge=Join-Path $PSScriptRoot 'FirstPaint.cs'
. (Join-Path $PSScriptRoot 'first-paint-core.ps1')
if ($Task -eq 'Check') {
    Test-PaintObservation
    Add-Type -AssemblyName Microsoft.CodeAnalysis.CSharp
    $tree=[Microsoft.CodeAnalysis.CSharp.CSharpSyntaxTree]::ParseText([IO.File]::ReadAllText($bridge))
    if (@($tree.GetDiagnostics()).Count){throw 'invalid bridge syntax'}
    $code=[IO.File]::ReadAllText($cpp)
    if ($code -match 'CreateForMonitor|GetDC\s*\(|BitBlt|PrintWindow|CapturePicker|GetWindowText|GetDesktopWindow' -or
        $code -cnotmatch 'CreateForWindow\(g\.b\.window,' -or
        $code -cnotmatch 'session\.IsCursorCaptureEnabled\(false\)' -or
        $code -cnotmatch 'CopySubresourceRegion\(.+&box\)' -or
        $code -cnotmatch 'a\.pixels == b\.pixels' -or
        $code -cnotmatch 'f\.pixels == a\.pixels'){throw 'invalid diagnostic scope'}
    Write-Host 'Verified offline timing controls, bridge syntax and source guards'
    return
}
if (!$IsWindows -or [IntPtr]::Size -ne 8){throw 'requires x64 Windows'}
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')
$target=Join-Path $root 'target'
$proof=Join-Path $target 'first-paint'
$bin=Join-Path $proof 'bin'
function New-ProofFolder([string]$Path,[switch]$Unique) {
    if (![IO.Path]::GetFullPath($Path).StartsWith($target+'\',[StringComparison]::OrdinalIgnoreCase)){
        throw 'invalid output folder'
    }
    $exists=[Lexift.Installation.Native]::Inspect($Path,$true)
    if ($Unique -and $exists){throw 'output collision'}
    if (!$exists){$null=[IO.Directory]::CreateDirectory($Path)}
    if (![Lexift.Installation.Native]::Inspect($Path,$true)){throw 'no output identity'}
}
New-ProofFolder $proof
New-ProofFolder $bin
if ($Task -eq 'Build'){
    # Use an x64 Developer PowerShell. No SDK discovery, downloads or package installation.
    $compiler=(Get-Command -Name cl.exe -CommandType Application -ErrorAction Stop|Select-Object -First 1).Source
    $build=Join-Path $proof 'build'
    New-ProofFolder $build
    $folder=Join-Path $build ([guid]::NewGuid().ToString('N'))
    New-ProofFolder $folder -Unique
    $tempBefore=$env:TEMP
    $tmpBefore=$env:TMP
    Push-Location -LiteralPath $folder
    try {
        $env:TEMP=$env:TMP=$folder
        & $compiler /nologo /std:c++20 /EHsc /permissive- /O2 /MT /utf-8 /LD /W4 /external:anglebrackets /external:W0 /FoFirstPaint.obj /FeFirstPaint.dll $cpp /link /INCREMENTAL:NO /IMPLIB:FirstPaint.lib windowsapp.lib d3d11.lib user32.lib dwmapi.lib runtimeobject.lib
        if ($LASTEXITCODE){throw 'capture helper build failed'}
        $dll=Join-Path $folder 'FirstPaint.dll'
        $hash=[Lexift.Installation.Native]::Hash($dll)
        $copy=Join-Path $bin "paint-$hash.dll"
        if (![Lexift.Installation.Native]::Inspect($copy,$false)){[IO.File]::Copy($dll,$copy)}
        if ([Lexift.Installation.Native]::Hash($copy) -cne $hash){throw 'capture helper changed'}
        [ordered]@{helper_sha256=$hash;cpp_sha256=[Lexift.Installation.Native]::Hash($cpp)}|ConvertTo-Json -Compress
    } finally {
        $env:TEMP=$tempBefore
        $env:TMP=$tmpBefore
        Pop-Location
    }
    return
}

if (!$Binary -or $AppSha256 -cnotmatch '^[A-F0-9]{64}$'){throw 'supply verified native-tests binary and SHA256'}
$inputBinary=[IO.Path]::GetFullPath($Binary,$root)
if (!$inputBinary.StartsWith($target+'\',[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetFileName($inputBinary) -cnotmatch '^lexift-next-(?:native|round[0-9]+)\.exe$' -or
    [Lexift.Installation.Native]::Hash($inputBinary) -cne $AppSha256){throw 'unverified native-tests binary'}
$paired=$Task -ne 'Original'
if ($paired){
    if (!$HelperSha256 -or $HelperSha256 -cnotmatch '^[A-F0-9]{64}$' -or
        [Lexift.Installation.Native]::Hash((Join-Path $bin "paint-$HelperSha256.dll")) -cne $HelperSha256){throw 'unverified capture helper'}
    Add-Type -Path $bridge
} elseif ($HelperSha256){throw 'original control must not specify a helper'}

# Reuse the existing controlled launcher and the actual UIA conditions.
# No change to run.ps1, exercise.ps1 or the qualification report format.
. (Join-Path $PSScriptRoot 'load.ps1')
function Confirm-PaintTarget([IntPtr]$Window,[switch]$Filtered) {
    if ($app.HasExited -or $identity -cnotmatch '^perf-[0-9a-f]{32}$' -or
        $directory -cne [IO.Path]::Combine($root,'target','m3','profiles',$identity) -or
        ![Lexift.Installation.Native]::Inspect($directory,$true) -or ![Lexift.Installation.Native]::Inspect((Join-Path $directory 'ready'),$false) -or
        !(Test-ResidentMarker 'ready') -or $app.MainModule.FileName -ine $executable -or
        [Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $Window -or ![Lexift.Appearance.Desktop]::Owned($app.Id,$Window) -or
        [Lexift.Appearance.Desktop]::Find($app.Id,'Lexift Next') -ne $Window -or
        [Lexift.Appearance.Desktop]::GetDpiForWindow($Window) -ne $Dpi){throw 'controlled panel unavailable'}
    $now=[Lexift.Appearance.Desktop]::Cursor()
    if ($now.X -ne $lastPointer.X -or $now.Y -ne $lastPointer.Y){throw 'pointer changed'}
    $rect=[Lexift.Appearance.Desktop]::Client($app.Id,$Window)
    if (!$display.Work.Contains($rect) -or $rect.Width -ne $display.Scale(568) -or
        ($Filtered -and $rect.Height -ne $display.Scale(176))){throw 'unexpected panel geometry'}
    [Lexift.Appearance.Desktop]::EnsureClear($app.Id,$Window,$rect)
    return $rect
}

function Confirm-PaintRow($Row) {
    if (!$Row.enabled -or $Row.offscreen -or $Row.selected -eq $false -or
        $Row.x -gt $display.Scale(22) -or $Row.y -gt $display.Scale(80) -or
        $Row.x+$Row.width -lt $display.Scale(248) -or $Row.y+$Row.height -lt $display.Scale(112)){
        throw 'sample outside result'
    }
}

$runs=Join-Path $proof 'runs'
New-ProofFolder $runs
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$output=Join-Path $runs $stamp
New-ProofFolder $output -Unique
$evidence=$output
Write-Host "Evidence target/first-paint/runs/$stamp"
$exeKey=[Lexift.Installation.Native]::Inspect($output,$true)
$executable=Join-Path $output 'lexift-next-native.exe'
[IO.File]::Copy($inputBinary,$executable)
if ([Lexift.Installation.Native]::Hash($executable) -cne $AppSha256){throw 'executable copy changed'}
$appLease=[IO.File]::Open($executable,'Open','Read','Read')
$sessionClock=[Diagnostics.Stopwatch]::StartNew()
$query=$source=$child=$app=$lastPointer=$poll=$cursor=$previous=$probe=$null
$startupFocusChanges=$fieldReads=$treeReads=0
[switch]$NoUia=$false
[switch]$TraceObserver=$false
[switch]$SnapshotUia=$false
[switch]$NoToggle=$paired
$step='initialize'
$trial=[ordered]@{round=1;kind='first';dpi=$Dpi;diagnostic=$true;mode=$Task}
try {
    if ([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($appLease)) -cne $AppSha256) {
        throw 'executable pin changed'
    }
    $previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $uiaCache=New-Cache
    $searchId=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty,'panel-search')
    $displays=@([Lexift.Appearance.Desktop]::Displays()|Sort-Object Primary -Descending)
    if ($displays.Count -ne 2 -or $displays.Dpi -notcontains 96 -or $displays.Dpi -notcontains 120){
        throw 'paired displays required'
    }
    $index=if($displays[0].Dpi -eq $Dpi){0}else{1}
    $display=$displays[$index]
    $poll=[Lexift.Resident.Poll]::new()
    for ($i=0;$i -lt 20;$i++){$poll.Once()}
    if (![Lexift.Background.Source]::Free(2,0x78)){throw 'shortcut unavailable'}
    $query=[Lexift.Lifecycle.GpuCounters]::new()
    $source=[Lexift.Background.Source]::new()
    [void][System.Windows.Automation.AutomationElement]::FromHandle($source.Window)
    Write-Evidence 'session.json' ([ordered]@{
        mode=$Task;dpi=$Dpi;diagnostic=$true;qualification=$false;clipboard=$false
        app_sha256=$AppSha256;helper_sha256=$HelperSha256;window_capture=$paired
        apartment=[Threading.Thread]::CurrentThread.GetApartmentState().ToString()
    })
    $null=Start-Resident 1
    $view=Open-ResidentPanel $display $trial
    $panel=$view.Window
    if ($paired){
        $step='arm'
        $lastInput=[Lexift.Resident.Gesture]::LastInputTick()
        $client=Confirm-PaintTarget $panel
        $probe=[Lexift.FirstPaint.Client]::new($bin,$HelperSha256)
        $probe.Arm($app,$identity,$panel,$Dpi,$client.Left,$client.Top,$client.Width,$client.Height,
            $lastPointer.X,$lastPointer.Y)
        $step='input'
        if (!(Confirm-PaintTarget $panel).Equals($client) -or
            [Lexift.Resident.Gesture]::LastInputTick() -ne $lastInput){throw 'input changed during capture setup'}
        $fieldsBefore=$fieldReads
        $treesBefore=$treeReads
        $started=[Diagnostics.Stopwatch]::GetTimestamp()
        [Lexift.Appearance.Desktop]::Unicode($app.Id,$panel,'theme')
        $sent=[Diagnostics.Stopwatch]::GetTimestamp()
        if ($Task -eq 'Quiet'){
            # No UIA search during this interval. Never interpret the later
            # UIA observation as a latency measurement for qualification.
            [Threading.Thread]::Sleep(180)
            while ([Diagnostics.Stopwatch]::GetElapsedTime($sent).TotalMilliseconds -lt 180){$poll.Once()}
        }
        Wait-EditableField $panel 'theme'
        $field=[Diagnostics.Stopwatch]::GetTimestamp()
        $row=Wait-ResultRow $panel 'app.toggle-theme'
        $result=[Diagnostics.Stopwatch]::GetTimestamp()
        if ([Lexift.Appearance.Desktop]::DwmFlush() -ne 0){throw 'DWM sync failed'}
        $flush=[Diagnostics.Stopwatch]::GetTimestamp()
        $trial.input_to_value_ms=[Diagnostics.Stopwatch]::GetElapsedTime($started,$field).TotalMilliseconds
        $trial.input_to_result_ms=[Diagnostics.Stopwatch]::GetElapsedTime($started,$result).TotalMilliseconds
        $trial.input_to_flush_ms=[Diagnostics.Stopwatch]::GetElapsedTime($started,$flush).TotalMilliseconds
        $trial.lookup_field_reads=$fieldReads-$fieldsBefore
        $trial.lookup_tree_reads=$treeReads-$treesBefore
        $trial.deferred_uia=$Task -eq 'Quiet'
        $step='verify-result'
        Confirm-PaintRow $row
        $null=Confirm-PaintTarget $panel -Filtered
        $observation=[Diagnostics.Stopwatch]::StartNew()
        Wait-EditableField $panel 'theme'
        $trial.field_read_ms=$observation.Elapsed.TotalMilliseconds
        $observation.Restart()
        $row=Wait-ResultRow $panel 'app.toggle-theme'
        $trial.tree_read_ms=$observation.Elapsed.TotalMilliseconds
        Confirm-PaintRow $row
        $quietTick=[Lexift.Resident.Gesture]::LastInputTick()
        while ([Diagnostics.Stopwatch]::GetElapsedTime($sent).TotalMilliseconds -lt 245) {
            [Threading.Thread]::Sleep(8)
        }
        $step='stable-reference'
        $raw=$probe.Finish($started,$sent,$field,$result,$flush)
        $measurement=Convert-PaintObservation $raw $Task
        $null=Confirm-PaintTarget $panel -Filtered
        if ([Lexift.Resident.Gesture]::LastInputTick() -ne $quietTick){throw 'input changed during validation'}
        Wait-EditableField $panel 'theme'
        Confirm-PaintRow (Wait-ResultRow $panel 'app.toggle-theme')
        Write-Evidence 'frames.json' $measurement
    } else {
        # Open-ResidentPanel has completed the unmodified qualified timing
        # sequence. This separate one-launch diagnostic never feeds run.ps1.
        $null=Confirm-PaintTarget $panel -Filtered
        Confirm-PaintRow $view.Row
    }
    Write-Evidence 'first.json' $trial
    $step='dismiss'
    [Lexift.Appearance.Desktop]::Key($app.Id,$panel,27,0)
    Wait-EditableField $panel ''
    [Lexift.Appearance.Desktop]::Key($app.Id,$panel,27,0)
    Wait-TestFocus
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while ([Lexift.Appearance.Desktop]::Alive($app.Id,$panel)){
        if ($watch.ElapsedMilliseconds -gt 3500){throw 'panel remained alive'}
        $poll.Once()
    }
    $step='exit'
    Invoke-ResidentTrial 0 $index 'quit'
    if ([Lexift.Installation.Native]::Inspect($output,$true) -cne $exeKey -or [Lexift.Installation.Native]::Hash($executable) -cne $AppSha256){
        throw 'diagnostic identity changed'
    }
    Write-Evidence 'result.json' @{status='measured';diagnostic=$true;mode=$Task;dpi=$Dpi}
    Write-Host "Measured $Task $Dpi"
} catch {
    $nativeStage=if ($null -ne $probe){$probe.Stage}else{0}
    $sites=@($_.ScriptStackTrace -split '\r?\n'|ForEach-Object{
        if ($_ -match '([a-zA-Z-]+\.ps1): line (\d+)'){"$($Matches[1])@$($Matches[2])"}
    })
    Write-Evidence 'failure.json' @{status='failed';stage=$step;native_stage=$nativeStage;trial=$trial;sites=$sites}
    throw "First paint observation failed at $step ($nativeStage)"
} finally {
    try {
        if ($null -ne $probe){$probe.Dispose()}
        if ($null -ne $app){
            if (!$app.HasExited){$app.Kill();[void]$app.WaitForExit(3000)}
            $app.Dispose()
        }
        if ($null -ne $query){$query.Dispose()}
        if ($null -ne $poll){$poll.Dispose()}
        if ($null -ne $source){
            $pointer=[Lexift.Appearance.Desktop]::Cursor()
            if ($null -ne $lastPointer -and $pointer.X -eq $lastPointer.X -and $pointer.Y -eq $lastPointer.Y){
                [Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y)
            }
            $source.Dispose()
        }
    } finally {
        if ($null -ne $previous){[Lexift.Appearance.Desktop]::RestoreCoordinates($previous)}
        $appLease.Dispose()
    }
}

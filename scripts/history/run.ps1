#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation
[CmdletBinding()]
param(
    [string]$Binary='target/m10/lexift-next-native.exe',
    [ValidateSet('en','zh')][string[]]$Languages=@('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [ValidateSet('text','images')][string[]]$Cases=@('text','images'),
    [switch]$GeometryOnly,
    [switch]$ReopenOnly,
    [switch]$CorruptionOnly,
    [switch]$CommandsOnly,
    [switch]$RapidCommands,
    [switch]$WriterLock,
    [switch]$RetiredPreview,
    [switch]$SkewedClock,
    [switch]$LongTextOnly,
    [switch]$EditorOnly,
    [switch]$FeedbackOnly,
    [switch]$StorageOnly,
    [ValidateSet('consent','preferences','readonly','slow','retry','discard','review-page','review-close','review-new')]
    [string[]]$StorageCases=@('consent','preferences','readonly','slow','retry','discard','review-page','review-close','review-new'),
    [ValidateSet('writable','readonly','password','button','changed','closed','toolbar')]
    [string[]]$Editors=@('writable','readonly','password','button','changed','closed'),
    [switch]$ImageCapacityOnly,
    [switch]$ImageCyclesOnly,
    [ValidateRange(1,120)][int]$Cycles=100,
    [switch]$MeasureSuspend,
    [switch]$BusyAnnotation,
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if ($BusyAnnotation -and $EditorOnly) {throw 'editor mode requires an available annotation key'}
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs'),(Join-Path $PSScriptRoot 'Passive.cs'),(Join-Path $PSScriptRoot 'Archive.cs')
. (Join-Path $PSScriptRoot 'controls.ps1')
. (Join-Path $PSScriptRoot 'fit.ps1')
. (Join-Path $PSScriptRoot 'text.ps1')
. (Join-Path $PSScriptRoot 'images.ps1')
. (Join-Path $PSScriptRoot 'commands.ps1')
. (Join-Path $PSScriptRoot 'retired.ps1')
. (Join-Path $PSScriptRoot 'long-text.ps1')
. (Join-Path $PSScriptRoot 'image-list.ps1')
. (Join-Path $PSScriptRoot 'image-cycles.ps1')
. (Join-Path $PSScriptRoot 'editor.ps1')
. (Join-Path $PSScriptRoot 'toolbar.ps1')
. (Join-Path $PSScriptRoot 'feedback.ps1')
. (Join-Path $PSScriptRoot 'storage.ps1')
. (Join-Path $PSScriptRoot 'review.ps1')
if ($Check -or $EditorOnly){Add-Type -Path (Join-Path $PSScriptRoot 'Editor.cs')}
if ($Check -or $ImageCyclesOnly){Add-Type -Path (Join-Path $PSScriptRoot '../lifecycle/Counters.cs')}
$inspector=Join-Path $PSScriptRoot 'commands.py'
$decoder=Join-Path $PSScriptRoot 'pixels.py'
$digest='eea88d29c18cbe29002896c74e1264dd774ef6259929f3030d3855e89e2b2b0e'
if ($Check) {
    $checkPixels=python -I -B $decoder --check | ConvertFrom-Json
    if ($LASTEXITCODE -or $checkPixels.rgba_sha256 -cne $digest) {throw 'pixel reference failed'}
    $checkSqlite=python -I -B $inspector --check |ConvertFrom-Json
    if ($LASTEXITCODE -or !$checkSqlite.checked){throw 'command inspector failed'}
    $checked=python -I -B (Join-Path $PSScriptRoot 'results.py') --check |ConvertFrom-Json
    if ($LASTEXITCODE -or !$checked.checked){throw 'result consistency control failed'}
    Test-LongHistoryPayload
    Test-ArchivePermissions
    Test-HistoryFit
    Write-Host 'Verified history harness, PNG, SQLite, WAL and synthetic DPAPI controls'
    return
}
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$source=$null
$app=$null
$observed=@()
$previous=$null
$cursor=$null
$evidence=$null
$stage='preflight'
$profiles=0
if ($GeometryOnly) { $Cases=@('text') }
if ($ReopenOnly) {
    if ($GeometryOnly){throw 'separate suites required'}
    $Cases=@('images')
}
if ($CorruptionOnly){
    if ($GeometryOnly -or $ReopenOnly){throw 'separate suites required'}
    $Cases=@('text')
}
$runs=$Cases
if ($RapidCommands -and !$CommandsOnly){throw 'choose the commands-only suite for double clicks'}
if ($WriterLock -and !$CommandsOnly){throw 'choose the commands-only suite for writer contention'}
if ($RetiredPreview -and !$CommandsOnly){throw 'choose the commands-only suite for a retired operation'}
if ($SkewedClock -and (!$CommandsOnly -or $WriterLock -or $RapidCommands -or $RetiredPreview)) {
    throw 'use SkewedClock with CommandsOnly as a separate run'
}
if ($CommandsOnly){
    if ($GeometryOnly -or $ReopenOnly -or $CorruptionOnly){throw 'separate suites required'}
    $runs=@('commands')
}
if ($LongTextOnly){
    if ($GeometryOnly -or $ReopenOnly -or $CorruptionOnly -or $CommandsOnly){throw 'separate suites required'}
    $runs=@('text')
}
if ($ImageCapacityOnly) {
    if ($GeometryOnly -or $ReopenOnly -or $CorruptionOnly -or $CommandsOnly -or $LongTextOnly){throw 'separate suites required'}
    $runs=@('image-list')
}
if ($MeasureSuspend -and !$ImageCyclesOnly){throw 'choose the repeated windows suite to measure suspension'}
if ($ImageCyclesOnly) {
    if ($GeometryOnly -or $ReopenOnly -or $CorruptionOnly -or $CommandsOnly -or $LongTextOnly -or $ImageCapacityOnly){
        throw 'choose only one history suite for repeated windows'
    }
    $runs=@('images')
}
if ($EditorOnly){
    if ($GeometryOnly -or $ReopenOnly -or $CorruptionOnly -or $CommandsOnly -or $LongTextOnly -or
        $ImageCapacityOnly -or $ImageCyclesOnly){throw 'choose only the controlled editor suite'}
    $runs=$Editors
}
if ($StorageOnly) {
    if ($GeometryOnly -or $ReopenOnly -or $CorruptionOnly -or $CommandsOnly -or $LongTextOnly -or
        $ImageCapacityOnly -or $ImageCyclesOnly -or $EditorOnly){throw 'choose only the history storage suite'}
    $runs=$StorageCases
}
if ($FeedbackOnly) {
    if ($GeometryOnly -or $ReopenOnly -or $CorruptionOnly -or $CommandsOnly -or $LongTextOnly -or
        $ImageCapacityOnly -or $ImageCyclesOnly -or $EditorOnly -or $StorageOnly){throw 'choose only the copy feedback suite'}
    $runs=@('text')
}
try {
    $executable=[IO.Path]::GetFullPath($Binary,$root)
    $target=Join-Path $root 'target'
    if (-not $executable.StartsWith($target+'\',[StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetExtension($executable) -ine '.exe') { throw 'native-tests executable required' }
    $hash=[Lexift.Installation.Native]::Hash($executable)
    $stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
    $folder=Join-Path $root "target/m11/history/ui/$stamp"
    if ([Lexift.Installation.Native]::Inspect($folder,$true)) { throw 'evidence collision' }
    New-Item -ItemType Directory -Path $folder | Out-Null
    if (-not [Lexift.Installation.Native]::Inspect($folder,$true)) { throw 'new evidence directory missing' }
    $evidence=$folder
    Write-Host "Evidence target/m11/history/ui/$stamp"
    Write-Record 'session.json' @{
        suite_version=4
        busy_annotation=$BusyAnnotation.IsPresent
        sha256=$hash;cases=$runs;locales=$Languages;dpi=$Dpi;synthetic=$true;clipboard='in-memory'
        geometry_only=$GeometryOnly.IsPresent;reopen_only=$ReopenOnly.IsPresent;corruption_only=$CorruptionOnly.IsPresent
        commands_only=$CommandsOnly.IsPresent;rapid_commands=$RapidCommands.IsPresent;long_text_only=$LongTextOnly.IsPresent
        writer_lock=$WriterLock.IsPresent
        retired_preview=$RetiredPreview.IsPresent;skewed_clock=$SkewedClock.IsPresent
        image_capacity_only=$ImageCapacityOnly.IsPresent
        image_cycles=$(if($ImageCyclesOnly){$Cycles}else{0})
        measure_suspend=$MeasureSuspend.IsPresent
        controlled_editor=$EditorOnly.IsPresent
        storage_guards=$StorageOnly.IsPresent
        feedback_only=$FeedbackOnly.IsPresent
    }
    $uiaCache=New-Cache
    $previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    foreach ($requestedDpi in $Dpi) {
        if ($displays.Dpi -notcontains $requestedDpi) { throw 'display unavailable' }
    }
    foreach ($key in 32,49,65,83,84,88) {
        $expectedFree=($key -ne 65 -or !$BusyAnnotation)
        if ([Lexift.Background.Source]::Free(1,$key) -ne $expectedFree) { throw 'unexpected shortcut registration' }
    }
    $source=if ($EditorOnly){[Lexift.HistoryTests.Editor]::new()}else{[Lexift.Background.Source]::new()}
    foreach ($locale in $Languages) {
        $settingsTitle=if ($locale -eq 'zh') {'Lexift Next · 设置'} else {'Lexift Next · Settings'}
        foreach ($requestedDpi in $Dpi) {
            $display=$displays|Where-Object Dpi -eq $requestedDpi|Select-Object -First 1
            $language=if ($locale -eq 'zh') { 'zh-CN' } else { 'en' }
            $mode=if (($requestedDpi -eq 96) -eq ($locale -eq 'en')) { 'light' } else { 'dark' }
            foreach ($scenario in $runs) {
                $kind=if ($EditorOnly -or $StorageOnly){'text'}else{$scenario}
                $tag="$locale-$requestedDpi-$scenario"
                $stage="$tag/identity"
                Set-TestProfile "h$locale$requestedDpi"
                if ([Lexift.Installation.Native]::Inspect($directory,$true)) { throw 'profile already exists' }
                New-Item -ItemType Directory -Path $directory | Out-Null
                $dirKey=[Lexift.Installation.Native]::Inspect($directory,$true)
                $monitor=if ($EditorOnly -and $scenario -eq 'toolbar'){'true'}else{'false'}
                New-HistoryData 'config.toml' @"
version = 1
language = "$language"
theme = "$mode"
accent = "lavender"
hotkey = "Alt+Space"
selection_toolbar = $monitor
first_tip_shown = true
show_recent = true
recent_limit = 5
"@
                New-HistoryData 'context' 'empty'
                New-HistoryData 'history-fixture' $kind
                $markerKey=[Lexift.Installation.Native]::Inspect((Join-Path $directory 'history-fixture'),$false)
                if ($EditorOnly -and $scenario -eq 'toolbar'){Test-HistoryToolbar}
                elseif ($EditorOnly){Test-HistoryEditor $scenario}
                elseif ($FeedbackOnly){Test-HistoryFeedback}
                elseif ($StorageOnly){Test-HistoryStorage $scenario}
                elseif ($SkewedClock){Test-CommandClock}
                elseif ($CommandsOnly){Test-CommandHistory}
                elseif ($ImageCyclesOnly){Test-HistoryCycles}
                elseif ($ImageCapacityOnly){Test-ImageList}
                elseif ($LongTextOnly){Test-LongHistory}
                elseif ($CorruptionOnly){Test-HistoryCorruption}
                elseif ($kind -eq 'text') { Test-TextHistory } else { Test-ImageHistory }
                if ($null -ne $app) { throw 'process still active' }
                Wait-KeyState 65 (!$BusyAnnotation)
                ++$profiles
                Write-Host "Passed $tag"
            }
        }
    }
    Write-Record 'result.json' @{status='passed'; profiles=$profiles; system_clipboard=$false; injected_paste=$false}
} catch {
    if ($null -ne $evidence) {
        $sites=@($_.ScriptStackTrace -split '\r?\n' | ForEach-Object {
            if ($_ -match '([a-zA-Z0-9_-]+\.ps1): line (\d+)') { "$($Matches[1])@$($Matches[2])" }
        })
        Write-Record 'result.json' @{
            status='failed'; stage=$stage; controls=$observed; sites=$sites; line=$_.InvocationInfo.ScriptLineNumber
            error=$_.Exception.GetBaseException().GetType().Name
        }
    }
    throw "History fixture failed at $stage"
} finally {
    if ($null -ne $app) {
        if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(3000) }
        $app.Dispose()
    }
    if ($null -ne $source) { $source.Dispose() }
    if ($null -ne $cursor) { [Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y) }
    if ($null -ne $previous) { [Lexift.Appearance.Desktop]::RestoreCoordinates($previous) }
}

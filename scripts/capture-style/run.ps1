#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
[CmdletBinding()]
param(
    [string]$Binary='target/m10/lexift-next-native.exe',
    [ValidateSet('zh','en')][string]$Language='zh',
    [ValidateSet(96,120)][int[]]$Dpi=@(120,96),
    [ValidateSet('all','radius','shadow','border','seam','shaped','quick','shared-folder','automatic','queue','quit','drain','pin-failure','accessibility','history-entry','history-mouse','history-ink-edit','history-browse','history-ink-output','history-reuse','manager-reuse','parameters','history-ocr','history-static','replay','replay-shapes','replay-seam','replay-limits')][string]$Case='all',
    [switch]$TrayHistory,
    [switch]$LongCrop,
    [switch]$InkAfterOcr,
    [switch]$SameSource,
    [switch]$BusyBindings,
    [switch]$BusyAnnotation,
    [ValidateSet('Plain','Rounded','Border')][string]$OcrStyle='Plain',
    [string]$Archives,
    [switch]$Check
)
if (($TrayHistory -or $LongCrop) -and $Case -ne 'shared-folder'){throw 'choose the shared-folder scenario'}
if ($InkAfterOcr -and $Case -ne 'history-static'){throw 'choose the static history scenario'}
if ($SameSource -and $Case -notin 'history-reuse','manager-reuse'){throw 'choose a source reuse scenario'}
if ($OcrStyle -ne 'Plain' -and $Case -ne 'history-ocr'){throw 'choose the OCR history scenario'}
if ($BusyBindings -and $Case -notin 'history-entry','history-mouse','history-ink-edit','history-ink-output',
    'history-reuse','manager-reuse','history-browse','history-static','history-ocr','replay-seam'){
    throw 'use the history trials without custom capture hotkeys'
}
if ($BusyAnnotation -and $Case -notin 'replay','replay-shapes','replay-seam','replay-limits'){
    throw 'annotation conflict only supported for controlled replay'
}
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1') -WithTrayProbe:($TrayHistory -or $Check)
$bindings=New-TestBindings -BusyBindings:$BusyBindings -BusyAnnotation:$BusyAnnotation
. (Join-Path $PSScriptRoot '../ocr/source.ps1')
. (Join-Path $PSScriptRoot '../ocr-settings/integrity.ps1')
. (Join-Path $PSScriptRoot '../recognition/session.ps1')
. (Join-Path $PSScriptRoot '../screenshot/client.ps1')
. (Join-Path $PSScriptRoot '../screenshot/desktop.ps1')
. (Join-Path $PSScriptRoot '../screenshot/custom.ps1')
. (Join-Path $PSScriptRoot '../screenshot/workflow.ps1')
. (Join-Path $PSScriptRoot 'presets.ps1')
. (Join-Path $PSScriptRoot 'controls.ps1')
. (Join-Path $PSScriptRoot 'cases.ps1')
. (Join-Path $PSScriptRoot 'shape.ps1')
. (Join-Path $PSScriptRoot 'history-entry.ps1')
. (Join-Path $PSScriptRoot 'history-ocr.ps1')
. (Join-Path $PSScriptRoot 'replay.ps1')
. (Join-Path $PSScriptRoot 'replay-limits.ps1')
if ($Case -in 'replay-shapes','replay-seam','history-static','history-ink-edit','history-reuse','manager-reuse','history-browse','history-ink-output' -or $Check) {
    . (Join-Path $PSScriptRoot '../screenshot/masks.ps1')
    . (Join-Path $PSScriptRoot 'replay-shapes.ps1')
    . (Join-Path $PSScriptRoot 'replay-seam.ps1')
}
if ($Case -in 'history-browse','history-ink-output' -or $Check) {
    . (Join-Path $PSScriptRoot 'history-availability.ps1')
}
if ($Case -in 'history-reuse','manager-reuse' -or $Check) {
    . (Join-Path $PSScriptRoot 'history-origin.ps1')
}
if ($Case -eq 'history-ink-edit' -or $Check) {
    . (Join-Path $PSScriptRoot 'history-ink-edit.ps1')
}
if ($Case -eq 'history-static' -or $Check) {
    . (Join-Path $PSScriptRoot 'empty-history.ps1')
    . (Join-Path $PSScriptRoot 'history-static.ps1')
}
if ($Case -eq 'replay' -or $Check){Add-Type -Path (Join-Path $PSScriptRoot 'RegionKeys.cs')}
. (Join-Path $PSScriptRoot 'quick.ps1')
if ($Case -eq 'shared-folder' -or $Check){
    . (Join-Path $PSScriptRoot '../desktop-capture/source.ps1')
    . (Join-Path $PSScriptRoot '../scrolling/workflow.ps1')
    . (Join-Path $PSScriptRoot '../history/fit.ps1')
    . (Join-Path $PSScriptRoot 'shared-folder.ps1')
    . (Join-Path $PSScriptRoot 'long-crop.ps1')
    $sharedDecoder=Join-Path $PSScriptRoot 'shared_pixels.py'
    if ($TrayHistory -or $Check) {
        . (Join-Path $PSScriptRoot 'shared-tray.ps1')
    }
}
. (Join-Path $PSScriptRoot 'automatic.ps1')
if ($Case -eq 'history-ocr' -or $Check){
    . (Join-Path $PSScriptRoot '../screenshot/ocr.ps1')
    . (Join-Path $PSScriptRoot 'ocr-card.ps1')
}
. (Join-Path $PSScriptRoot 'queue.ps1')
$decoder=Join-Path $PSScriptRoot 'pixels.py'
$test=python -I -B $decoder --check |ConvertFrom-Json
if ($LASTEXITCODE -or !$test.checked){throw 'invalid pixel oracle'}
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$leases=[Collections.Generic.List[IO.Stream]]::new()
$catalogs=@{}
$usesRecognition=$Case -in 'history-ocr','history-static'
if ($usesRecognition -and !$Archives){throw 'verified OCR archives are required'}
if ($Check) {
    Test-HistoryFit
    Test-TrayHistoryChecks
    $proof=python -I -B (Join-Path $PSScriptRoot 'results.py') --check |ConvertFrom-Json
    if ($LASTEXITCODE -or !$proof.checked){throw 'readback decoder control failed'}
    $shared=python -I -B $sharedDecoder --check |ConvertFrom-Json
    if ($LASTEXITCODE -or $shared.observations -ne 4){throw 'missing document references'}
    if ($Archives){
        try {Open-OcrArchives} finally {foreach ($lease in $leases){$lease.Dispose()}}
    }
    Write-Host 'Checked controlled image decoder and style helpers'
    return
}
$executable=[IO.Path]::GetFullPath($Binary,$root)
Assert-OcrPath $executable (Join-Path $root 'target')
$sha=[Lexift.Installation.Native]::Hash($executable)
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$folder=Join-Path $root "target/m10/style/ui/$stamp"
if ([Lexift.Installation.Native]::Inspect($folder,$true)) {throw 'evidence collision'}
New-Item -ItemType Directory -Path $folder|Out-Null
Assert-OcrPath $folder (Join-Path $root 'target/m10') -Directory
$evidence=$folder
Write-Host "Evidence target/m10/style/ui/$stamp"
$stage='setup'
$desktopSource=$app=$source=$previous=$cursor=$null
$lastTree=@{}
$settingsTitle=if ($Language -eq 'zh'){'Lexift Next · 设置'}else{'Lexift Next · Settings'}
$overlayTitle=if ($Language -eq 'zh'){'Lexift Next · 截图'}else{'Lexift Next · Screenshot'}
$saveTitle=if ($Language -eq 'zh'){'Lexift Next · 保存图片'}else{'Lexift Next · Save image'}
$pinTitle=if ($Language -eq 'zh'){'Lexift Next · 图片贴图'}else{'Lexift Next · Image pin'}
$checks=0
try {
    Write-Record 'setup.json' @{sha=$sha;locale=$Language;case=$Case;dpi=$Dpi;system_clipboard=$false;synthetic=$true
        tray_history=$TrayHistory.IsPresent;long_crop=$LongCrop.IsPresent;ink_after_ocr=$InkAfterOcr.IsPresent
        same_source=$SameSource.IsPresent;annotation=$bindings.chord;external_keys=$bindings.external;ocr_style=$OcrStyle}
    if ($usesRecognition){Open-OcrArchives}
    $previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    if ($displays.Count -ne 2 -or 96 -notin $displays.Dpi -or 120 -notin $displays.Dpi){throw 'dual displays unavailable'}
    $source=[Lexift.Background.Source]::new()
    $uiaCache=New-Cache
    if ($Case -eq 'accessibility') {
        $uiaCache.Add([System.Windows.Automation.ExpandCollapsePattern]::ExpandCollapseStateProperty)
    }
    foreach ($scale in $Dpi) {
        $stage="$scale/setup"
        Set-TestProfile "o$Language$scale"
        if ([Lexift.Installation.Native]::Inspect($directory,$true)){throw 'profile collision'}
        New-Item -ItemType Directory -Path $directory|Out-Null
        $profileKey=[Lexift.Installation.Native]::Inspect($directory,$true)
        $ocrRoot=Join-Path $directory 'ocr'
        Assert-OcrProfile
        if ($usesRecognition){Install-RecognitionInput}
        $tag=if($Language -eq 'en'){'en'}else{'zh-CN'}
        $mode=if(($Language -eq 'en') -eq ($scale -eq 96)){'dark'}else{'light'}
        [IO.File]::WriteAllText($configuration,@"
version = 1
language = "$tag"
theme = "$mode"
accent = "lavender"
hotkey = "Alt+Space"
annotation_hotkey = "$($bindings.chord)"
first_tip_shown = true
show_recent = true
recent_limit = 5
"@)
        $prefs=Join-Path $directory 'capture.toml'
        $outputPrefs=Initialize-StyleOutput
        [IO.File]::WriteAllText($prefs,@"
version = 1
ask_mode = false
pin_copy = true
$outputPrefs
"@)
        [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
        Start-Style
        if ($Case -in 'all','radius'){Test-Radius}
        if ($Case -in 'all','shadow'){Test-Shadow}
        if ($Case -in 'all','seam'){Test-StyleSeam}
        if ($Case -in 'all','border'){Test-Border}
        # This suite needs its own empty target name and region history.
        if ($Case -eq 'shaped'){Test-ShapedSave}
        if ($Case -in 'history-entry','history-mouse','history-ink-edit'){Test-HistoryEntry}
        if ($Case -in 'history-reuse','manager-reuse'){Test-ReusedOrigin}
        if ($Case -in 'history-browse','history-ink-output'){Test-HistoryAvailability}
        if ($Case -eq 'quick'){Test-StyleQuick}
        if ($Case -eq 'shared-folder'){Test-SharedFolder}
        if ($Case -eq 'automatic'){Test-StyleAutomatic}
        if ($Case -eq 'queue'){Test-StyleQueue}
        if ($Case -in 'drain','quit'){Test-StyleShutdown}
        if ($Case -eq 'pin-failure'){Test-StylePinFailure}
        if ($Case -eq 'accessibility'){Test-StyleSemantics}
        if ($Case -eq 'parameters'){Test-GeometryPresets}
        if ($Case -eq 'history-ocr'){
            if ($OcrStyle -eq 'Plain'){Test-HistoryRecognition}else{Test-StyledRecognition}
        }
        if ($Case -eq 'history-static'){Test-StaticHistory}
        if ($Case -eq 'replay'){Test-ReplayHistory}
        if ($Case -eq 'replay-shapes'){Test-ReplayShapes}
        if ($Case -eq 'replay-seam'){Test-ReplaySeam}
        if ($Case -eq 'replay-limits'){Test-ReplayLimits}
        if ($null -ne $app){Stop-Style}
        Write-Host "Passed $Language $scale DPI $Case"
    }
    Write-Record 'result.json' @{status='passed';outputs=$checks}
} catch {
    $sites=@($_.ScriptStackTrace -split '\r?\n'|ForEach-Object{
        if ($_ -match '([a-z0-9_-]+\.ps1): line (\d+)'){"$($Matches[1])@$($Matches[2])"}
    })
    $ids=@($lastTree.Keys|Where-Object{$_ -cmatch '^(?:style|capture|anno|picture|images)-[a-z0-9-]+$'}|Sort-Object)
    Write-Record 'result.json' @{stage=$stage;status='failed';code=$_.Exception.GetBaseException().GetType().Name;controls=$ids;sites=$sites}
    throw "Style test failed at $stage ($sites)"
} finally {
    try {
        if ($null -ne $app){
            if (!$app.HasExited){$app.Kill(); [void]$app.WaitForExit(5000)}
            $app.Dispose()
        }
        if ($null -ne $desktopSource) {Stop-OcrSource $desktopSource}
    } finally {
        foreach ($lease in $leases){$lease.Dispose()}
        if ($null -ne $source){$source.Dispose()}
        if ($null -ne $cursor){[Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y)}
        if ($null -ne $previous){[Lexift.Appearance.Desktop]::RestoreCoordinates($previous)}
    }
}

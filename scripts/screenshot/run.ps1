#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Drawing
using namespace System.Windows.Automation
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][string]$Archives,
    [ValidateSet('zh','en')][string]$Language='zh',
    [ValidateSet('All','Basic','Ink','Seam','Shapes','Text','Frames','Masks','Cursor','Pin','Quick','Keys','Adjust','Custom','Library','Hold','Batch','Offer','Delay','AllDelays','Folder','InkDesktop','InkDelay','InkSave','InkText','InkSeam','Targets','WindowMode','InkGrip','InkKeys','InkBindings','InkFields','InkFocus','InkHistory','InkHeld','InkPointer','InkCadence','InkCaption','InkOrder','InkIme','InkLimit','InkNumbers','InkWatermark','InkFamilies','InkTexture','InkMosaic','InkLens','InkPolyline','InkArrow','InkTips','OcrMask','InkErase','InkPaint','InkSpot','Loop')][string]$Suite='All',
    [ValidateSet('All','enter','copy','save','quick','pin','finish')][string]$During='All',
    [ValidateRange(1,500)][int]$Cycles=20,
    [switch]$Burst,
    [switch]$ReverseDisplays,
    [switch]$MeasureIdle,
    [switch]$SceneProof,
    [switch]$MaskAudit,
    [switch]$MaskPair,
    [switch]$MaskRetire,
    [switch]$ClosePending,
    [switch]$BusyBindings,
    [switch]$BusyAnnotation,
    [switch]$Check
)
if ($Suite -in 'InkIme','InkLimit' -and ($Burst -or $SceneProof -or $MeasureIdle)) {throw 'use a dedicated IME trial'}
$inspectMasks=$MaskAudit -or $MaskRetire
if ((($inspectMasks -or $MaskPair) -and ($Suite -ne 'OcrMask' -or $MeasureIdle -or $SceneProof -or $Burst -or $Check)) -or
    ($MaskPair -and $inspectMasks) -or ($MaskAudit -and $MaskRetire) -or
    ($ClosePending -and -not $MaskRetire)) {throw 'use separate OcrMask runs'}
if ($inspectMasks -or $MaskPair) {
    $Language=$Language.ToLowerInvariant()
    $Suite='OcrMask'
}
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
if ($BusyBindings -and $Suite -notin 'Text','OcrMask') {throw 'alternate fixture shortcut is restricted to OCR'}
if ($BusyAnnotation -and $Suite -notin 'InkWatermark','InkFamilies','InkCaption','InkOrder','InkIme','InkLimit','InkPointer','InkCadence') {
    throw 'alternate annotation key requires a dedicated drawing fixture'
}
$bindings=New-TestBindings -BusyBindings:$BusyBindings -BusyAnnotation:$BusyAnnotation
. (Join-Path $PSScriptRoot '../ocr/source.ps1')
. (Join-Path $PSScriptRoot '../ocr-settings/integrity.ps1')
. (Join-Path $PSScriptRoot '../recognition/session.ps1')
. (Join-Path $PSScriptRoot 'client.ps1')
. (Join-Path $PSScriptRoot 'cases.ps1')
. (Join-Path $PSScriptRoot 'workflow.ps1')
. (Join-Path $PSScriptRoot 'custom.ps1')
. (Join-Path $PSScriptRoot 'regions.ps1')
. (Join-Path $PSScriptRoot 'mode.ps1')
. (Join-Path $PSScriptRoot 'batch.ps1')
. (Join-Path $PSScriptRoot 'masks.ps1')
. (Join-Path $PSScriptRoot 'desktop.ps1')
. (Join-Path $PSScriptRoot 'targets.ps1')
. (Join-Path $PSScriptRoot 'keys.ps1')
. (Join-Path $PSScriptRoot 'tools.ps1')
. (Join-Path $PSScriptRoot 'glyphs.ps1')
. (Join-Path $PSScriptRoot 'ink-limit.ps1')
if ($Suite -eq 'InkIme' -or $Check) {
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -Path (Join-Path $PSScriptRoot '../native/ShellProbe.cs')
    . (Join-Path $PSScriptRoot '../appearance/edit.ps1')
    . (Join-Path $PSScriptRoot '../translator/input.ps1')
    . (Join-Path $PSScriptRoot '../translator/checks.ps1')
    . (Join-Path $PSScriptRoot '../preferences/ime-placement.ps1')
    . (Join-Path $PSScriptRoot '../preferences/compound-ime.ps1')
    . (Join-Path $PSScriptRoot 'ink-ime.ps1')
}
if ($Suite -eq 'InkWatermark' -or $Check) {. (Join-Path $PSScriptRoot 'watermarks.ps1')}
if($Suite -in 'InkPointer','InkCadence' -or $Check){
    Add-Type -Path (Join-Path $PSScriptRoot 'StrokeTiming.cs')
    . (Join-Path $PSScriptRoot 'strokes.ps1')
}
. (Join-Path $PSScriptRoot 'privacy.ps1')
. (Join-Path $PSScriptRoot 'paths.ps1')
. (Join-Path $PSScriptRoot 'ocr.ps1')
if ($inspectMasks -or $MaskPair) {
    . (Join-Path $PSScriptRoot '../scrolling/shape.ps1')
    . (Join-Path $PSScriptRoot 'mask-proof.ps1')
    if ($MaskPair) {. (Join-Path $PSScriptRoot 'mask-pair.ps1')}
}
. (Join-Path $PSScriptRoot 'effects.ps1')
. (Join-Path $PSScriptRoot '../desktop-capture/source.ps1')
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable=[IO.Path]::GetFullPath($Binary,$root)
Assert-OcrPath $executable (Join-Path $root 'target')
$sha=(Get-FileHash -LiteralPath $executable).Hash
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $root "target/m10/screen/$stamp"
New-Item -ItemType Directory -Path $evidence|Out-Null
Write-Host "Evidence target/m10/screen/$stamp"
$stage='input'
$leases=[Collections.Generic.List[IO.Stream]]::new()
$catalogs=@{}
$desktopSource=$app=$source=$previous=$cursor=$null
$lastTree=@{}
$settingsTitle=if ($Language -eq 'zh') {'Lexift Next · 设置'}else{'Lexift Next · Settings'}
$overlayTitle=if ($Language -eq 'zh') {'Lexift Next · 截图'}else{'Lexift Next · Screenshot'}
$resultsTitle=if ($Language -eq 'zh') {'Lexift Next · 识别结果'}else{'Lexift Next · Recognized text'}
$customTitle=if($Language -eq 'zh'){'Lexift Next · 自定义截图'}else{'Lexift Next · Custom screenshot'}
$adjustTitle=if($Language -eq 'zh'){'Lexift Next · 调整选区'}else{'Lexift Next · Adjust selection'}
$regionTitle=if($Language -eq 'zh'){'Lexift Next · 区域预设'}else{'Lexift Next · Saved regions'}
$checks=0
try {
    if ($inspectMasks -or $MaskPair) {Assert-MaskBinary}
    Open-OcrArchives
    if ($Check) {Write-Host 'Verified archives and scripts';return}
    $previous=[Desktop]::UsePhysicalCoordinates()
    $cursor=[Desktop]::Cursor()
    $displays=@([Desktop]::Displays())
    if ($displays.Count -ne 2 -or 96 -notin $displays.Dpi -or 120 -notin $displays.Dpi){throw 'dual display expected'}
    Assert-TestBindings $bindings
    $source=[Lexift.Background.Source]::new()
    $uiaCache=New-Cache
    Set-TestProfile "o${Language}96"
    if (Test-Path -LiteralPath $directory) {throw 'profile collision'}
    New-Item -ItemType Directory -Path $directory|Out-Null
    $profileKey=[Lexift.Installation.Native]::Inspect($directory,$true)
    $ocrRoot=Join-Path $directory 'ocr'
    $exports=Join-Path $directory 'exports'
    New-Item -ItemType Directory -Path $exports|Out-Null
    Assert-OcrPath $exports $directory -Directory
    Install-RecognitionInput
    $tag=if($Language -eq 'en'){'en'}else{'zh-CN'}
    $mode=if($Language -eq 'en'){'dark'}else{'light'}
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
    $askMode=if($Suite -eq 'Offer'){'true'}else{'false'}
    $folderSetting=if($Suite -eq 'Folder'){''}else{"directory = '$exports'"}
    [IO.File]::WriteAllText((Join-Path $directory 'capture.toml'),@"
version = 1
ask_mode = $askMode
mode = "rectangle"
pin_copy = true
$folderSetting
prefix = 'Frame'
"@)
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    if($SceneProof){
        if($Suite -notin 'InkDesktop','InkSave','InkDelay'){throw 'unsupported proof suite'}
        [IO.File]::Open((Join-Path $directory 'ink-tools'),'CreateNew','Write','None').Dispose()
    }
    if($Suite -eq 'InkKeys'){Test-InkKeys;return}
    $stage='source'
    $desktopSource=if($Suite -in 'Targets','WindowMode'){Open-TargetSource}else{Start-OcrSource -Dpi 120 -Selectable:($Suite -eq 'OcrMask')}
    if ($inspectMasks) {Initialize-MaskProof}
    $stage='launch'
    $app=New-Launch @("--$Language",'--background','--test-ocr-source',$desktopSource.Argument)
    $ready=Join-Path $directory 'ready'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 7200) {throw 'isolated launch failed'}
        [Threading.Thread]::Sleep(20)
    } until ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    foreach($key in $bindings.required){Wait-KeyState $key $false}
    Assert-ExternalBindings $bindings
    Write-Record 'setup.json' @{sha=$sha; locale=$Language; clipboard='isolated'; source='generated HWND'; suite=$Suite; ambient_conflict=$BusyBindings.IsPresent}
    if ($Suite -in 'InkCaption','InkOrder','InkIme','InkLimit','InkPointer','InkCadence') {
        Write-Record 'ink-setup.json' @{external=$bindings.external;required=$bindings.required;
            order_reversed=[bool]$ReverseDisplays;burst=[bool]$Burst}
    }
    if ($Suite -eq 'InkWatermark') {
        Write-Record 'mark-setup.json' @{external=$bindings.external;required=$bindings.required;order_reversed=[bool]$ReverseDisplays}
    }
    $order=if ($ReverseDisplays){96,120}else{120,96}
    if ($MaskRetire) {$order=@($order[0])}
    if ($inspectMasks) {New-MaskHistorySeed $order[0]}
    foreach($dpi in $order){
        foreach ($case in 'Basic','Seam','Ink','Shapes','Text','Frames','Masks','Cursor','Pin','Quick','Keys','Adjust','Custom','Library','Hold','Batch','Offer','Delay','AllDelays','Folder','InkDesktop','InkDelay','InkSave','InkText','InkSeam','Targets','WindowMode','InkGrip','InkKeys','InkBindings','InkFields','InkFocus','InkHistory','InkHeld','InkPointer','InkCadence','InkCaption','InkOrder','InkIme','InkLimit','InkNumbers','InkWatermark','InkFamilies','InkTexture','InkMosaic','InkLens','InkPolyline','InkArrow','InkTips','OcrMask','InkErase','InkPaint','InkSpot','Loop'){
            if ($case -in 'Loop','Folder','Batch','Offer','AllDelays','Delay','InkDesktop','InkDelay','InkSave','InkText','InkSeam','Targets','WindowMode','InkGrip','InkKeys','InkBindings','InkFields','InkFocus','InkHistory','InkHeld','InkPointer','InkCadence','InkCaption','InkOrder','InkIme','InkLimit','InkNumbers','InkWatermark','InkFamilies','InkTexture','InkMosaic','InkLens','InkPolyline','InkArrow','InkTips','OcrMask','InkErase','InkPaint','InkSpot' -and $Suite -ne $case){ continue }
            if ($Suite -ne 'All' -and $Suite -ne $case){ continue }
            switch ($case){
                Basic {Test-Rectangle $dpi}
                Ink {Test-Ink $dpi}
                Seam {Test-Seam $dpi}
                Shapes {Test-Shape $dpi}
                Text {Test-Text $dpi}
                Masks {Test-Masks $dpi}
                Cursor {Test-Cursor $dpi}
                Frames {Test-Frames $dpi}
                Pin {Test-Pin $dpi}
                Quick {Test-Quick $dpi}
                Keys {Test-Keys $dpi}
                Adjust {Test-Adjust $dpi}
                Custom {Test-Custom $dpi}
                Library {Test-Library $dpi}
                Offer {Test-ModeOffer $dpi}
                Batch {Test-Batch $dpi}
                Hold {Test-HoldRefresh $dpi}
                Delay {
                    Test-Delay $dpi 3 -Stop
                    Test-Delay $dpi 3
                    Test-Delay $dpi 1
                }
                AllDelays {
                    Test-Delay $dpi 3 -Stop
                    foreach ($index in 0..7){Test-Delay $dpi $index}
                }
                InkDesktop {Test-InkDesktop $dpi}
                InkDelay {Test-InkDelays $dpi}
                InkSave {Test-InkSave $dpi}
                InkText {Test-InkText $dpi}
                InkSeam {Test-InkSeam $dpi}
                Targets {Test-Targets $dpi}
                InkGrip {Test-InkGrip $dpi}
                InkBindings {Test-InkBindings $dpi}
                InkFields {Test-InkFields $dpi}
                InkFocus {Test-InkFocus $dpi}
                InkHistory {Test-InkHistory $dpi}
                InkHeld {Test-InkHeld $dpi}
                InkPointer {Test-InkPointer $dpi}
                InkCadence {Test-InkCadence $dpi}
                InkCaption {Test-InkCaption $dpi}
                InkOrder {Test-InkOrder $dpi}
                InkIme {Test-InkIme $dpi}
                InkLimit {Test-InkLimit $dpi}
                InkNumbers {Test-InkNumbers $dpi}
                InkWatermark {Test-InkWatermark $dpi}
                InkFamilies {Test-InkFamilies $dpi}
                InkTexture {Test-InkTexture $dpi}
                InkMosaic {Test-InkMosaic $dpi}
                InkLens {Test-InkLens $dpi}
                InkPolyline {Test-InkPolyline $dpi}
                InkArrow {Test-InkArrow $dpi}
                InkTips {Test-InkTips $dpi}
                OcrMask {
                    if ($MaskPair) {Test-MaskPair $dpi}
                    elseif ($MaskRetire) {Test-MaskRetire $dpi}
                    else {Test-OcrMask $dpi}
                }
                InkErase {Test-InkErase $dpi}
                InkPaint {Test-InkPaint $dpi}
                InkSpot {Test-InkSpot $dpi}
                WindowMode {Test-WindowMode $dpi}
                Folder {Test-FirstFolder $dpi}
                Loop {Test-Cycles $dpi $Cycles}
            }
            Write-Host "Passed $Language $dpi DPI $case"
        }
    }
    if ($MeasureIdle) {
        $stage='idle'
        if ($Suite -ne 'Loop'){throw 'idle measurement requires the lifecycle suite'}
        Save-RecognitionUsage 'immediate'
        $t=[Diagnostics.Stopwatch]::StartNew()
        foreach ($seconds in 3,20,67,82){
            while ($t.Elapsed.TotalSeconds -lt $seconds) {
                if ($app.HasExited -or $desktopSource.Process.HasExited){throw 'unexpected shutdown during idle test'}
                [Threading.Thread]::Sleep(300)
            }
            Save-RecognitionUsage "idle-$seconds"
        }
        $stage='cold-reopen'
        $pair=Open-Screen 120
        Send-Key $pair.main 27
        Wait-RegionClosed $pair
        Save-RecognitionUsage 'cold-reopen'
    }
    if ($inspectMasks) {Test-MaskRecall $order[0]}
    $stage='exit'
    Stop-OcrSource $desktopSource
    $desktopSource=$null
    if ($inspectMasks) {Test-MaskImageHistory}
    if ($MaskRetire) {Wait-MaskRetirement}
    $stage='exit'
    Quit-FromPanel
    foreach($key in $bindings.required){Wait-KeyState $key $true}
    Assert-ExternalBindings $bindings
    if ($inspectMasks) {Confirm-MaskProof}
    if ($MaskPair) {Confirm-MaskPair}
    $testedDpi=if ($inspectMasks -or $MaskPair) {$order} else {120,96}
    Write-Record 'result.json' @{status='passed'; outputs=$checks; dpi=@($testedDpi); suite=$Suite}
} catch {
    $row=@{stage=$stage; status='failed'; code=$_.Exception.GetBaseException().GetType().Name;
        controls=@($lastTree.Keys|Where-Object {$_ -match '^(anno|capture|ocr)-[a-z0-9-]+$'}|Sort-Object);
        sites=@($_.ScriptStackTrace -split "`n"|ForEach-Object{if($_ -match '([a-zA-Z0-9_-]+\.ps1): line (\d+)'){"$($Matches[1])@$($Matches[2])"}})}
    if ($null -ne $app -and $app.HasExited) {
        $row.exit=$app.ExitCode
        if ($app.FixtureError.Result -match '([a-z_0-9]+\.rs:\d+:\d+)'){$row.panic=$Matches[1]}
    }
    Write-Record 'result.json' $row
    throw "Screen test failed at $stage ($($row.sites))"
} finally {
    try {
        if ($null -ne $app){
            if (-not $app.HasExited){$app.Kill();[void]$app.WaitForExit(5000)}
            $app.Dispose()
        }
        if ($null -ne $desktopSource) { Stop-OcrSource $desktopSource }
    } finally {
        if ($null -ne $source) {$source.Dispose()}
        foreach ($lease in $leases){$lease.Dispose()}
        if ($null -ne $cursor) {[Desktop]::Move($cursor.X,$cursor.Y)}
        if ($null -ne $previous) {[Desktop]::RestoreCoordinates($previous)}
    }
}

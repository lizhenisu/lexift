#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation
using namespace Lexift.PictureTests
[CmdletBinding()]
param(
    [string]$Binary='target/m10/lexift-next-native.exe',
    [ValidateSet('en','zh')][string[]]$Languages=@('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [switch]$BusyBindings,
    [ValidateSet('all','layout','sizes','directories','paste','presets','shared','faults','capacity','formats','accessibility','history','blocked-history','blocked-import','edited','crop-history','appearance','budget','pixel-limit','viewport')][string]$Case='all',
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$guardCase=$Case -in 'blocked-history','blocked-import'
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1') -WithTrayProbe:$guardCase
if ($BusyBindings -and !$guardCase) {throw 'busy key test is scoped to the history guard'}
$bindings=New-TestBindings -BusyBindings:$BusyBindings
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs'),(Join-Path $PSScriptRoot '../picture-ui/Pin.cs')
. (Join-Path $PSScriptRoot '../picture-ui/common.ps1')
. (Join-Path $PSScriptRoot 'controls.ps1')
. (Join-Path $PSScriptRoot 'cases.ps1')
. (Join-Path $PSScriptRoot 'capacity.ps1')
. (Join-Path $PSScriptRoot 'shared.ps1')
. (Join-Path $PSScriptRoot 'formats.ps1')
. (Join-Path $PSScriptRoot 'history.ps1')
if ($guardCase){
    . (Join-Path $PSScriptRoot 'blocked-history.ps1')
    if ($Case -eq 'blocked-import') {
        . (Join-Path $PSScriptRoot '../picture-ui/import-guard.ps1')
        . (Join-Path $PSScriptRoot '../picture-ui/pin.ps1')
        . (Join-Path $PSScriptRoot 'blocked-import.ps1')
    }
    $dbProbe=Join-Path $PSScriptRoot 'blocked.py'
    $dbControl=python -I -B $dbProbe --check |ConvertFrom-Json
    if ($LASTEXITCODE -or !$dbControl.checked){throw 'SQLite publication control failed'}
}
. (Join-Path $PSScriptRoot 'edited.ps1')
. (Join-Path $PSScriptRoot 'crop-history.ps1')
. (Join-Path $PSScriptRoot 'appearance.ps1')
. (Join-Path $PSScriptRoot 'budget.ps1')
. (Join-Path $PSScriptRoot 'pixel-limit.ps1')
. (Join-Path $PSScriptRoot 'viewport.ps1')
. (Join-Path $PSScriptRoot 'jpeg.ps1')

$quality95=Get-JpegReference 95
if ($quality95.Length -ne 256 -or $quality95 -ceq (Get-JpegReference 94) -or
    $quality95 -ceq (Get-JpegReference 96)){throw 'inconclusive JPEG quantization control'}

$decoder=Join-Path $PSScriptRoot '../picture-ui/pixels.py'
$expected=python -I -B $decoder --check |ConvertFrom-Json
if ($LASTEXITCODE -or $expected.source -cne '6546da50d44be2566dd44bbd57f7de0dab710973b6d13fe98ed3c750c095f943') {throw 'reference image mismatch'}
$proof=Join-Path $PSScriptRoot 'verify.py'
$seed=Get-PresetSeed |python -I -B $proof --check-seed |ConvertFrom-Json
if ($LASTEXITCODE -or $seed.count -ne 100 -or $seed.last_id -ne 100){throw 'invalid preset fixture'}
$references=python -I -B $proof --check |ConvertFrom-Json
if ($LASTEXITCODE -or $references.half.rgba -cne $expected.resize -or
    $references.unlocked.rgba -cne '0b18a1320c09859bced299ba40a8100d37f3d9853a4a6bab71d43139ddb22678') {throw 'output reference mismatch'}
if ($Case -eq 'pixel-limit'){
    $limitReference=python -I -B $proof --pixel-limit |ConvertFrom-Json
    if ($LASTEXITCODE -or $limitReference.pixels -ne 40000000 -or
        $limitReference.bgra -cnotmatch '^[0-9a-f]{64}$'){throw 'invalid large image oracle'}
}
if ($Check) {Test-CanvasDigest;Write-Host 'Checked save preview helpers and independent pixel references';return}

$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable=[IO.Path]::GetFullPath($Binary,$root)
if (-not $executable.StartsWith((Join-Path $root 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($executable) -ine '.exe') {throw 'native-tests executable under target required'}
$digest=[Lexift.Installation.Native]::Hash($executable)
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$folder=Join-Path $root "target/m10/save-preview/ui/$stamp"
if ([Lexift.Installation.Native]::Inspect($folder,$true)) {throw 'evidence collision'}
New-Item -ItemType Directory -Path $folder | Out-Null
if (-not [Lexift.Installation.Native]::Inspect($folder,$true)) {throw 'evidence identity failed'}
$evidence=$folder
Write-Host "Evidence target/m10/save-preview/ui/$stamp"
Write-Record 'session.json' @{release_sha256=$digest; locales=$Languages; dpi=$Dpi; synthetic=$true;system_clipboard=$false;
    case=$Case;external_keys=$bindings.external}
$previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
$stage='preflight'
$cursor=$null
$app=$null
$source=$null
$lastTree=@{}
$profiles=0
$suite='editor'
try {
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $uiaCache=New-Cache
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    foreach ($value in $Dpi) {if ($value -notin $displays.Dpi){throw 'required display unavailable'}}
    Assert-TestBindings $bindings
    $source=[Lexift.Background.Source]::new()
    foreach ($locale in $Languages) {
        $zh=$locale -eq 'zh'
        $editorTitle=if ($zh){'Lexift Next · 图片编辑器'}else{'Lexift Next · Image editor'}
        $saveTitle=if ($zh){'Lexift Next · 保存图片'}else{'Lexift Next · Save image'}
        $managerTitle=if ($zh){'Lexift Next · 截图预设'}else{'Lexift Next · Capture presets'}
        foreach ($dpiValue in $Dpi){
            $display=$displays|Where-Object Dpi -eq $dpiValue|Select-Object -First 1
            $theme=if (($dpiValue -eq 96) -eq (!$zh)){'light'}else{'dark'}
            if ($Case -eq 'appearance'){
                $selectedTheme=$theme
                foreach($choice in 'lavender','lake','teal','amber','rose','graphite','system'){
                    $theme=if($choice -eq 'system'){'system'}else{$selectedTheme}
                    $accent=if($choice -eq 'system'){'lavender'}else{$choice}
                    $tag="$locale-$dpiValue-$theme-$accent"
                    $lastTree=@{}
                    if (![Lexift.Background.Source]::Free(1,65)){throw 'annotation shortcut unavailable'}
                    Start-PictureFixture
                    Wait-KeyState 65 $true
                    Initialize-OutputProfile
                    Test-PreviewAppearance
                    Close-OutputProfile
                    ++$profiles
                    Write-Host "Passed $tag"
                }
                continue
            }
            $accent='lavender'
            $tag="$locale-$dpiValue"
            $lastTree=@{}
            Assert-TestBindings $bindings
            Start-PictureFixture
            # Without an explicit source this test build binds only the launcher.
            foreach ($code in $bindings.required) {
                if ($code -ne 32) {Wait-KeyState $code $true}
            }
            Assert-ExternalBindings $bindings
            Initialize-OutputProfile
            if ($Case -in 'all','layout') {Test-Layout}
            if ($Case -in 'all','sizes') {Test-OutputSize}
            if ($Case -in 'all','directories') {Test-FolderTags}
            if ($Case -in 'all','paste') {Test-Destinations}
            if ($Case -in 'all','presets') {Test-ParameterSets}
            if ($Case -in 'all','faults') {Test-SaveFaults}
            if ($Case -eq 'capacity') {Test-PresetCapacity}
            if ($Case -eq 'shared') {Test-SiblingPresets}
            if ($Case -eq 'formats') {Test-ExplicitFormats}
            if ($Case -eq 'accessibility') {Test-ExportSemantics}
            if ($Case -eq 'history') {Test-ImportedHistory}
            if ($Case -eq 'blocked-history') {Test-BlockedHistory}
            if ($Case -eq 'blocked-import') {Test-BlockedImport}
            if ($Case -eq 'edited') {Test-EditedHistory}
            if ($Case -eq 'crop-history') {Test-HistoryCrop}
            if ($Case -eq 'budget') {Test-HistoryBudget}
            if ($Case -eq 'pixel-limit') {Test-PixelLimit}
            if ($Case -eq 'viewport') {Test-PreviewViewport}
            Close-OutputProfile
            ++$profiles
            Write-Host "Passed $tag"
        }
    }
    Write-Record 'result.json' @{status='passed';profiles=$profiles;system_clipboard=$false}
} catch {
    $sites=@($_.ScriptStackTrace -split '\r?\n'|ForEach-Object{
        if ($_ -match '([a-z0-9_-]+\.ps1): line (\d+)') { "$($Matches[1])@$($Matches[2])" }
    })
    $controls=@($lastTree.Keys|Where-Object{$_ -cmatch '^(?:picture|preset|dialog|images)-[a-z0-9-]+$'}|Sort-Object)
    Write-Record 'result.json' @{status='failed';stage=$stage;sites=$sites;controls=$controls;kind=$_.Exception.GetBaseException().GetType().Name}
    throw "Save preview fixture failed at $stage"
} finally {
    if ($null -ne $app) {
        if (-not $app.HasExited) {$app.Kill(); [void]$app.WaitForExit(3000)}
        $app.Dispose()
    }
    if ($null -ne $source) {$source.Dispose()}
    if ($null -ne $cursor){[Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y)}
    [Lexift.Appearance.Desktop]::RestoreCoordinates($previous)
}

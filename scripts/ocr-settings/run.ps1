#Requires -Version 7.4
[CmdletBinding()]
param(
    [string]$Binary='target/m9/lexift-next-native.exe',
    [Parameter(Mandatory)][string]$Archives,
    [ValidateSet('en','zh')][string[]]$Languages=@('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [switch]$QuitActive,
    [switch]$Check
)

Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../context/preview.ps1')
. (Join-Path $PSScriptRoot 'integrity.ps1')
. (Join-Path $PSScriptRoot 'controls.ps1')
. (Join-Path $PSScriptRoot 'scenario.ps1')

$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$leases=[Collections.Generic.List[IO.Stream]]::new()
$catalogs=@{}
$archiveRoot=$null
$source=$null
$app=$null
$observed=@()
$previous=$null
$cursor=$null
$evidence=$null
$stage='preflight'
$profiles=0
try {
    Open-OcrArchives
    if ($Check) {
        Write-Host 'Offline OCR settings fixture verified two complete archives'
        return
    }
    $executable=[IO.Path]::GetFullPath($Binary,$root)
    Assert-OcrPath $executable (Join-Path $root 'target')
    if ([IO.Path]::GetExtension($executable) -ine '.exe') { throw 'native-tests executable required' }
    $hash=(Get-FileHash -LiteralPath $executable).Hash
    $stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
    $folder=Join-Path $root "target/m9/ocr-settings/$stamp"
    New-Item -ItemType Directory -Path $folder | Out-Null
    Assert-OcrPath $folder (Join-Path $root 'target/m9') -Directory
    $evidence=$folder
    Write-Host "Evidence target/m9/ocr-settings/$stamp"
    Write-Record 'session.json' @{
        release_sha256=$hash; locales=$Languages; dpi=$Dpi; isolated=$true; quit_active=[bool]$QuitActive
        source='verified local ZIP'; test_pause_ms=1200; base_sha256=$catalogs['base'].sha256
        korean_sha256=$catalogs['korean'].sha256
    }
    $uiaCache=New-Cache
    $previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    foreach ($requestedDpi in $Dpi) {
        if ($displays.Dpi -notcontains $requestedDpi) { throw 'display unavailable' }
    }
    if (-not [Lexift.Background.Source]::Free(1,32)) { throw 'Alt+Space unavailable' }
    $source=[Lexift.Background.Source]::new()
    foreach ($locale in $Languages) {
        foreach ($requestedDpi in $Dpi) {
            $stage='profile-identity'
            Set-TestProfile "o$locale$requestedDpi"
            if (Test-Path -LiteralPath $directory) { throw 'profile already exists' }
            New-Item -ItemType Directory -Path $directory | Out-Null
            $profileKey=[Lexift.Installation.Native]::Inspect($directory,$true)
            if (-not $profileKey) { throw 'new profile identity' }
            $ocrRoot=Join-Path $directory 'ocr'
            if ((Get-FileHash -LiteralPath $executable).Hash -cne $hash) { throw 'binary changed' }
            Start-OcrSettings
            if ($QuitActive) {
                Test-OcrQuitActive
            } else {
                Test-OcrInitial
                Test-OcrCancellation
                Test-OcrInstall
                Test-OcrRepair
                Test-OcrRetirement
            }
            if ($null -ne $app) { throw 'process still active' }
            ++$profiles
            Write-Host "Passed $locale $requestedDpi DPI"
        }
    }
    Write-Record 'result.json' @{status='passed'; profiles=$profiles; controlled_archives=$true; production_url_tested=$false}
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
    throw "OCR settings test failed at $stage"
} finally {
    try {
        if ($null -ne $app) {
            if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(3000) }
            $app.Dispose()
        }
        if ($null -ne $source) { $source.Dispose() }
        if ($null -ne $cursor) { [Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y) }
        if ($null -ne $previous) { [Lexift.Appearance.Desktop]::RestoreCoordinates($previous) }
    } finally {
        foreach ($lease in $leases) { $lease.Dispose() }
    }
}

#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation

<#
.SYNOPSIS
    Verifies one finished per-user Lexift Next installer and its previous version.
.DESCRIPTION
    Requires an exclusive desktop, an unused Lexift Next identity, and the
    authorized ordinary Release packages and hashes. No user profile is moved
    aside. -PreflightOnly checks package provenance and absence without launch.
    Never grant elevation. A failure preserves evidence and the failed fixture.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Previous,
    [Parameter(Mandatory)][string]$Binary,
    [ValidatePattern('^\d+\.\d+\.\d+(?:-(?:alpha|beta|rc)\.\d+)?$')][string]$PreviousVersion='0.1.0-alpha.0',
    [switch]$PreflightOnly,
    [switch]$Extended
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or [IntPtr]::Size -ne 8) { throw '64-bit Windows required' }
. (Join-Path $PSScriptRoot 'load.ps1')
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$runId = [Guid]::NewGuid().ToString('N')
$evidence = $root
foreach ($part in 'target','m7','installation',$run) {
    $evidence = Join-Path $evidence $part
    if ([Native]::Inspect($evidence,$true)) {
        if ($part -eq $run) { throw 'evidence collision' }
    } else {
        New-Item -ItemType Directory -Path $evidence | Out-Null
        if (-not [Native]::Inspect($evidence,$true)) { throw 'missing evidence location' }
    }
}
Write-Host "Evidence target/m7/installation/$run"
$stage = 'preflight'
$app = $null
$wasEmpty = $false
$retentionPassed = $false
$cursor = $null
$awareness = $null
$exitStatus = $null
$failed = $false
$startMs = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
try {
    $stage = 'build-identity'
    $version = Get-LexiftBuildVersion
    if ([semver]$PreviousVersion -ge [semver]$version) { throw 'previous build must be older' }
    $current = Read-Package (Resolve-BuildFile $Setup) $version
    $earlier = Read-Package (Resolve-BuildFile $Previous) $PreviousVersion
    $image = Resolve-BuildFile $Binary
    Assert-Product $image $current.spec.version 'Lexift Next'
    Assert-ManifestProof $image $current.spec
    if ($current.identity -ceq $earlier.identity -or $current.digest -ceq $earlier.digest -or
        $current.spec.binary_sha256 -ceq $earlier.spec.binary_sha256 -or
        [Native]::Hash($image) -cne $current.spec.binary_sha256) { throw 'package pairing' }
    if (-not (Get-Command python -CommandType Application -ErrorAction SilentlyContinue)) {
        throw 'python required'
    }
    $stage = 'known-folders'
    $local = [Environment]::GetFolderPath('LocalApplicationData','DoNotVerify')
    $roaming = [Environment]::GetFolderPath('ApplicationData','DoNotVerify')
    $programs = [Environment]::GetFolderPath('Programs','DoNotVerify')
    $desktop = [Environment]::GetFolderPath('DesktopDirectory','DoNotVerify')
    foreach ($folder in $local,$roaming,$programs,$desktop) {
        if ($folder -match '\\AppData\\Local\\Packages(?:\\|$)') { throw 'MSIX redirect' }
        if (-not [Native]::Inspect($folder,$true)) { throw 'unknown shell folder' }
    }
    if ($local -ine $env:LOCALAPPDATA -or $programs -ieq $desktop) { throw 'redirected folders' }
    $installRoot = Join-Path $local 'Programs\Lexift Next'
    $installedExe = Join-Path $installRoot 'lexift-next.exe'
    $uninstaller = Join-Path $installRoot 'Uninstall.exe'
    $knownFiles = @('lexift-next.exe','Uninstall.exe','LICENSE.txt','THIRD-PARTY-NOTICES.txt')
    $profileRoot = Join-Path $local 'LexiftNext'
    $profileNames = @('config.toml','recent.sqlite3')
    $programLink = Join-Path $programs 'Lexift Next.lnk'
    $desktopLink = Join-Path $desktop 'Lexift Next.lnk'
    $startupCommand = '"' + $installedExe + '" --background'
    $sentinelName = "Lexift-test-$runId.txt"
    $stage = 'unused-identity'
    Assert-EmptyState
    $oldState = Get-OldState
    Assert-OldState
    $wasEmpty = $true
    Write-Record 'session.json' @{
        setup=$current.digest; previous=$earlier.digest; app=$current.spec.binary_sha256
        old_app=$earlier.spec.binary_sha256; previous_empty=$wasEmpty; preflight_only=[bool]$PreflightOnly
        reads_legacy_contents=$false; system_clipboard=$false; installer_ui=$false
    }
    if ($PreflightOnly) {
        Write-Record 'result.json' @{status='preflight-only'; installed=$false}
        Write-Host 'Preflight passed without running setup or the application'
        return
    }
    $uiaCache = New-Cache
    $awareness = [Desktop]::UsePhysicalCoordinates()
    $cursor = [Desktop]::Cursor()
    if ($Extended) { . (Join-Path $PSScriptRoot 'extended.ps1') }
    else { . (Join-Path $PSScriptRoot 'sequence.ps1') }
    $stage = 'restore-coordinates'
} catch {
    $sites = @($_.ScriptStackTrace -split '\r?\n' | ForEach-Object {
        if ($_ -match '([a-zA-Z0-9_-]+\.ps1): line (\d+)') { "$($Matches[1])@$($Matches[2])" }
    })
    Write-Record 'result.json' @{
        status='failed'; test=$stage; error=$_.Exception.GetBaseException().GetType().Name
        sites=$sites; line=$_.InvocationInfo.ScriptLineNumber; last_installer_exit=$exitStatus
        preflight_passed=$wasEmpty; retention_passed=$retentionPassed; preserved=$true
    }
    $failed = $true
} finally {
    # Do not terminate processes, uninstall or delete anything on a failed run.
    if ($null -ne $app) { $app.Dispose() }
    try {
        if ($null -ne $cursor) { [Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y) }
    } finally {
        if ($null -ne $awareness) { [Lexift.Appearance.Desktop]::RestoreCoordinates($awareness) }
    }
}
if ($failed) {
    [Console]::Error.WriteLine("Installation verification stopped at $stage")
    exit 1
}
if ($Extended) {
    Write-Record 'result.json' @{
        status='passed'; extended=$true; clean=$true; rejected_nonempty=$rejectionPassed
        migrated=$migrationPassed; restored=$restoredPassed; verified_samples_deleted=$true
        legacy_metadata_unchanged=$true; setup_sha256=$current.digest
    }
    Write-Host 'Verified rejected destination, launch after migration and removal of controlled samples'
    return
}
Write-Record 'result.json' @{
    status='passed'; upgraded=$true; verified_retention=$retentionPassed; clean=$true
    legacy_metadata_unchanged=$true; old_version_launched=$false; setup_sha256=$current.digest
}
Write-Host 'Verified fresh installation, protected upgrade, restart, removal and retained data'

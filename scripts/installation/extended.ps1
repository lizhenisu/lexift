using namespace Lexift.Installation

# Independent alternative to sequence.ps1. Never resume a partially installed
# state and never use an existing profile, even if it looks like the fixture.
if (-not $Extended -or -not $wasEmpty -or $PreflightOnly -or $null -ne $app) { throw 'preflight required' }
. (Join-Path $PSScriptRoot 'migration.ps1')
$defaultRoot = $installRoot
$programHome = Join-Path $local 'Programs'
$rejectionPassed = $false
$migrationPassed = $false
$restoredPassed = $false
$stage = 'previous-for-migration'
Assert-EmptyState
Assert-OldState
Invoke-Package $earlier -DesktopShortcut
$installed = Get-InstallProof $earlier $true
$programIdentity = [Native]::Inspect($programHome,$true)
if (-not $programIdentity) { throw 'unknown application folder' }
$stage = 'migration-preferences'
Start-InstalledApp
Stop-InstalledApp
$saved = Get-ProfileProof
Assert-Installed $earlier $true

$stage = 'create-occupied-destination'
$blocked = New-MoveSlot $true
Assert-MoveSlot $blocked 'Blocked'
$stage = 'reject-nonempty-location'
Invoke-MoveStep 'Reject'
Assert-ProcessState
Assert-Installed $earlier $true
Assert-StartupValue $true
Assert-Profile
Assert-MoveSlot $blocked 'Blocked'
$stage = 'reopen-after-rejection'
$started = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
Start-InstalledApp -Restored
Stop-InstalledApp
$startMs = $started
$updated = Get-ProfileProof
if ($updated['config.toml'].digest -cne $saved['config.toml'].digest -or
    $updated['config.toml'].id -cne $saved['config.toml'].id -or
    $updated['recent.sqlite3'].id -cne $saved['recent.sqlite3'].id) { throw 'prior data replaced' }
$saved = $updated
Assert-Installed $earlier $true
Assert-MoveSlot $blocked 'Blocked'
$rejectionPassed = $true
Write-Record 'checks.jsonl' @{
    test='preserved-prior'; sentinel=$true; files=$true; registry=$true; settings=$true
    history=$true; startup=$true; shortcuts=$true; relaunched=$true
}

$stage = 'create-empty-destination'
$targetSlot = New-MoveSlot $false
Assert-MoveSlot $targetSlot 'Empty'
$stage = 'migrate-location'
Invoke-MoveStep 'Migrate'
$installRoot = $targetSlot.path
$installedExe = Join-Path $installRoot 'lexift-next.exe'
$uninstaller = Join-Path $installRoot 'Uninstall.exe'
$startupCommand = '"' + $installedExe + '" --background'
$installed = Get-InstallProof $current $true
Assert-MoveSlot $targetSlot 'Installed'
Assert-MoveSlot $blocked 'Blocked'
Assert-ProcessState
Assert-StartupValue $true
Assert-Profile
if ([Native]::Inspect($defaultRoot,$true)) { throw 'old location not retired' }
$migrationPassed = $true
Write-Record 'checks.jsonl' @{
    test='migrated'; unicode_spaces=$true; menu=$true; desktop=$true; startup_moved=$true
    old_location_gone=$true; settings=$true; history=$true
}

$stage = 'verify-migrated-app'
$started = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
Start-InstalledApp -Restored
Stop-InstalledApp
$startMs = $started
$updated = Get-ProfileProof
if ($updated['config.toml'].digest -cne $saved['config.toml'].digest -or
    $updated['config.toml'].id -cne $saved['config.toml'].id -or
    $updated['recent.sqlite3'].id -cne $saved['recent.sqlite3'].id) { throw 'migrated data replaced' }
$saved = $updated
$restoredPassed = $true
$stage = 'uninstall-with-verified-samples'
Invoke-MoveStep 'RemoveSample'
Wait-SampleRemoval
Write-Record 'checks.jsonl' @{
    test='sample-removal'; sample_data_deleted=$true; install_removed=$true; startup_removed=$true
    shortcuts_removed=$true; unrelated_marker_unchanged=$true
}

$stage = 'retire-migration-fixtures'
[Native]::RetireMoveFixtures($runId,$programIdentity,$blocked.parentId,$blocked.id,$blocked.markerId,$targetSlot.parentId)
if ([Native]::Inspect($blocked.parent,$true) -or [Native]::Inspect($targetSlot.parent,$true) -or
    [Native]::Inspect($defaultRoot,$true)) { throw 'fixture remains' }
Assert-EmptyState
Assert-OldState
Write-Record 'checks.jsonl' @{test=$stage; clean=$true; recursive_delete=$false}

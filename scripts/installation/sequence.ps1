using namespace Lexift.Installation

# Dot-sourced only after run.ps1 has verified that every owned location
# was absent and the two packages match distinct trusted Release artifacts.
if (-not $wasEmpty -or $PreflightOnly -or $null -ne $app) { throw 'preflight required' }

$stage = 'fresh-install'
Assert-EmptyState
Invoke-Package $current
$installed = Get-InstallProof $current $false
Assert-StartupValue $false
Assert-ProcessState
if ([Native]::Inspect($profileRoot,$true)) { throw 'silent install launched app or created data' }
$stage = 'fresh-uninstall'
Invoke-Removal
Assert-EmptyState
Write-Record 'checks.jsonl' @{test='clean-cycle'; menu=$true; desktop=$false; removed=$true}

$stage = 'install-previous'
Invoke-Package $earlier
$installed = Get-InstallProof $earlier $false
Assert-StartupValue $false
$stage = 'previous-preferences'
Start-InstalledApp
$stage = 'settled-preferences'
[Threading.Thread]::Sleep(200)
$config = Join-Path $profileRoot 'config.toml'
$initialSettings = [Native]::Hash($config)
$initialIdentity = [Native]::Inspect($config,$false)

foreach ($attempt in 'busy-upgrade','busy-uninstall') {
    $stage = $attempt
    Assert-ProcessState $app.Id
    Assert-Installed $earlier $false
    if ($attempt -eq 'busy-upgrade') { Invoke-Package $current -DesktopShortcut -Expected 10 }
    else { Invoke-Removal -Running }
    Assert-ProcessState $app.Id
    Assert-Installed $earlier $false
    Assert-StartupValue $true
    if ([Native]::Inspect($profileRoot,$true) -cne $profileIdentity -or
        [Native]::Inspect($config,$false) -cne $initialIdentity -or
        [Native]::Hash($config) -cne $initialSettings) { throw 'busy check changed preferences' }
    Write-Record 'checks.jsonl' @{test="$attempt-protection"; app_running=$true; files_unchanged=$true}
}

$stage = 'previous-quit'
Stop-InstalledApp
$stage = 'previous-data'
$saved = Get-ProfileProof
Assert-Installed $earlier $false
$stage = 'upgrade'
Invoke-Package $current -DesktopShortcut
$installed = Get-InstallProof $current $true
Assert-StartupValue $true
Assert-Profile
Assert-ProcessState
Write-Record 'checks.jsonl' @{test='upgrade-retention'; settings=$true; history=$true; startup=$true; desktop=$true}

$stage = 'reject-downgrade'
Invoke-Package $earlier -Expected 13
Assert-Installed $current $true
Assert-StartupValue $true
Assert-Profile
Assert-ProcessState

$stage = 'restored-preferences'
Start-InstalledApp -Restored
$stage = 'duplicate'
Test-DuplicateLaunch
$stage = 'current-quit'
Stop-InstalledApp
$stage = 'current-data'
$updated = Get-ProfileProof
if ($updated['config.toml'].digest -cne $saved['config.toml'].digest -or
    $updated['config.toml'].id -cne $saved['config.toml'].id -or
    $updated['recent.sqlite3'].id -cne $saved['recent.sqlite3'].id) { throw 'unexpected profile replacement' }
$saved = $updated

$stage = 'create-test-sentinel'
Assert-Installed $current $true
New-Sentinel
Assert-Installed $current $true -WithSentinel
Assert-Profile
$stage = 'remove-current'
Invoke-Removal -KeepSentinel
$stage = 'retained-after-uninstall'
Assert-StartupValue $false
Assert-Profile
Assert-Sentinel
Assert-OldState
$retentionPassed = $true
Write-Record 'checks.jsonl' @{
    test=$stage; settings=$true; history=$true; user_file=$true; startup_removed=$true
    registration_removed=$true; links_removed=$true; legacy_metadata_unchanged=$true
}
$stage = 'retire-verified-test-files'
Remove-VerifiedFixtures
Write-Record 'checks.jsonl' @{test=$stage; clean=$true; recursive_delete=$false}

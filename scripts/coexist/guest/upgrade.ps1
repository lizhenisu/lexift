# Dot-sourced only after a single-case console has rechecked its medium.
# The archived M7 installer keeps its original current-package manifest.
function Confirm-UpgradeSession([hashtable]$Record,[object]$Proof) {
    foreach ($name in 'previous_empty','preflight_only','system_clipboard','reads_legacy_contents','installer_ui') {
        if ($Record[$name] -isnot [bool] -or $Record[$name] -ne ($name -ceq 'previous_empty')) {
            throw 'unexpected upgrade options'
        }
    }
    foreach ($target in @(
        @('previous',$Proof.upgrade_fixture.setup_sha256),@('old_app',$Proof.upgrade_fixture.binary_sha256),
        @('setup',$Proof.next.setup_sha256),@('app',$Proof.next.binary_sha256)
    )) {
        $digest=$Record[$target[0]]
        if ($digest -isnot [string] -or $digest -cnotmatch '^[A-F0-9]{64}$' -or
            $digest -ine $target[1]) {throw 'wrong upgrade payload'}
    }
}

function Invoke-GuestUpgrade {
    $script:stage='upgrade-isolation'
    if ($Scenario -cne 'I' -or ($inventory.scenarios -join '') -cne 'I' -or
        $run -cnotmatch '^[a-f0-9]{10}$' -or $PSHOME -ine "$runtime\sh" -or
        $PSScriptRoot -ine "$qadir\scripts\coexist\guest" -or $env:USERNAME -cne "LxGuest-$run" -or
        $env:COMPUTERNAME -ine "LX$run" -or $qadir -ine "$local\QA-$run-I" -or
        (Get-CimInstance Win32_ComputerSystem).Model -ine 'Virtual Machine' -or
        @(Get-CimInstance Win32_NetworkAdapter|Where-Object {$_.PhysicalAdapter -or $_.NetEnabled}).Count -or
        @(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=4').Count) {throw 'guest binding'}
    Assert-BlankProducts
    $scriptPath=Join-Path $qadir 'scripts/installation/run.ps1'
    $setup=Join-Path $qadir $inventory.current
    $previous=Join-Path $qadir $inventory.previous
    $image=Join-Path $qadir 'target/next/lexift-next.exe'
    Assert-File $setup $spec.next.setup_sha256
    Assert-File $previous $spec.upgrade_fixture.setup_sha256
    Assert-File $image $spec.next.binary_sha256
    if (!$spec.next.record_digest_checked -or !$spec.upgrade_fixture.record_digest_checked -or
        $spec.next.archived_m7 -or !$spec.next.manifest_digest_checked -or
        $spec.next.role -cne 'current' -or $spec.upgrade_fixture.role -cne $(if ($trial){'current'}else{'previous'}) -or
        ($trial -and (!$spec.upgrade_fixture.archived_m7 -or $spec.upgrade_fixture.app.version -cne '0.1.0-alpha.1')) -or
        [semver]$spec.next.app.version -le [semver]$spec.upgrade_fixture.app.version) {throw 'wrong upgrade order'}
    $report=Join-Path $qadir 'installation.log'
    $script:stage='upgrade-run'
    & $shell -NoProfile -NonInteractive -File $scriptPath -Setup $setup -Previous $previous -PreviousVersion $spec.upgrade_fixture.app.version -Binary $image *> $report
    $processExit=$LASTEXITCODE
    $script:stage='upgrade-result'
    $marker=Get-Content -LiteralPath $report -First 1
    if ($marker -cnotmatch '^Evidence (target/m7/installation/[0-9]{8}T[0-9]{6}[.][0-9]{7}Z)$') {throw 'evidence'}
    $evidence=Join-Path $qadir $Matches[1]
    $summary=Get-Content -LiteralPath (Join-Path $evidence 'result.json') -Raw|ConvertFrom-Json
    if ($processExit -ne 0 -or $summary.status -cne 'passed') {
        Write-LabSignal 'matrix-rejection' @{stage=$summary.test;line=$summary.line;error=$summary.error;
            sites=$summary.sites;last_exit=$summary.last_installer_exit}
        throw 'upgrade test failed'
    }
    if (!$summary.upgraded -or !$summary.verified_retention -or !$summary.clean -or
        !$summary.legacy_metadata_unchanged -or $summary.setup_sha256 -ine $spec.next.setup_sha256) {
        throw 'unexpected upgrade result'
    }
    Assert-BlankProducts
    $record=Get-Content -LiteralPath (Join-Path $evidence 'session.json') -Raw|ConvertFrom-Json -AsHashtable
    Confirm-UpgradeSession $record $spec
    $result=@{case='I';verified_retention=$true;upgraded=$true;clean=$true;source=$spec.next.setup_sha256}
    if ($trial) {
        $result+=@{from_m7=$true;previous=$record.previous.ToLowerInvariant();previous_app=$record.old_app.ToLowerInvariant()}
    }
    Write-LabSignal 'passed' $result
}

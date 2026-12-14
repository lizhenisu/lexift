using namespace Lexift.Installation

function Get-ProfileProof {
    Assert-ExactEntries $profileRoot $profileIdentity $profileNames
    $proof = [ordered]@{root=$profileIdentity}
    foreach ($name in $profileNames) {
        $file = Join-Path $profileRoot $name
        if ([IO.FileInfo]::new($file).Length -gt 256KB) { throw 'unexpected data retained' }
        $proof[$name] = @{id=[Native]::Inspect($file,$false); digest=[Native]::Hash($file)}
    }
    $endMs = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $null = python -I -B (Join-Path $PSScriptRoot 'verify-profile.py') $startMs $endMs 2>&1
    if ($LASTEXITCODE -ne 0) { throw 'unrecognized data retained' }
    Assert-ExactEntries $profileRoot $profileIdentity $profileNames
    foreach ($name in $profileNames) {
        $file = Join-Path $profileRoot $name
        if ([Native]::Inspect($file,$false) -cne $proof[$name].id -or
            [Native]::Hash($file) -cne $proof[$name].digest) { throw 'data changed during validation' }
    }
    return $proof
}

function Assert-Profile {
    $next = Get-ProfileProof
    foreach ($name in $profileNames) {
        if ($next[$name].id -cne $saved[$name].id -or
            $next[$name].digest -cne $saved[$name].digest) { throw 'preferences or history changed' }
    }
}

function New-Sentinel {
    Assert-ExactEntries $installRoot $installed.root $knownFiles
    $path = Join-Path $installRoot $sentinelName
    $bytes = [Text.Encoding]::UTF8.GetBytes("Owned installation fixture $runId")
    $stream = [IO.File]::Open($path,'CreateNew','Write','None')
    try {
        $stream.Write($bytes,0,$bytes.Length)
        $stream.Flush($true)
        $script:sentinelIdentity = [Native]::FileIdentity($stream.SafeFileHandle)
    } finally { $stream.Dispose() }
    $script:sentinelDigest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
    Assert-Sentinel
}

function Assert-Sentinel {
    $path = Join-Path $installRoot $sentinelName
    if (-not $sentinelIdentity -or [Native]::Inspect($installRoot,$true) -cne $installed.root -or
        [Native]::Inspect($path,$false) -cne $sentinelIdentity -or
        [Native]::Hash($path) -cne $sentinelDigest) { throw 'sentinel changed' }
}

function Remove-VerifiedFixtures {
    if (-not $wasEmpty -or -not $retentionPassed) { throw 'no cleanup authority' }
    Assert-ProcessState
    Assert-OldState
    Assert-StartupValue $false
    if ($null -ne (Get-Registration)) { throw 'application remains installed' }
    Assert-ExactEntries $installRoot $installed.root @($sentinelName)
    Assert-Sentinel
    Assert-Profile
    # The two directories did not exist at preflight. No deletion is attempted
    # on a failed test. Native retirement rechecks each approved file under an
    # exclusive handle and never deletes by path, wildcard or recursive walk.
    [Native]::RemoveTestFiles($installRoot,$installed.root,@($sentinelName),@($sentinelIdentity),@($sentinelDigest))
    Assert-ProcessState
    Assert-Profile
    [Native]::RemoveTestFiles($profileRoot,$profileIdentity,$profileNames,
        @($saved['config.toml'].id,$saved['recent.sqlite3'].id),
        @($saved['config.toml'].digest,$saved['recent.sqlite3'].digest))
    Assert-EmptyState
    Assert-OldState
}

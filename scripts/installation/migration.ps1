using namespace Lexift.Installation

function New-MoveSlot {
    param([bool]$Occupied)
    if (-not $Extended -or -not $wasEmpty -or $PreflightOnly -or
        [Native]::Inspect($programHome,$true) -cne $programIdentity) { throw 'unapproved setup location' }
    $path = [Native]::MoveFixture($runId,$Occupied)
    $parent = [IO.Path]::GetDirectoryName($path)
    if ([IO.Path]::GetDirectoryName($parent) -cne $programHome -or $path.Length -ge 185 -or
        [Native]::Inspect($parent,$true) -or [Native]::Inspect($path,$true)) { throw 'location collision' }
    New-Item -ItemType Directory -Path $parent -ErrorAction Stop | Out-Null
    $parentId = [Native]::Inspect($parent,$true)
    if (-not $parentId -or [IO.Directory]::GetFileSystemEntries($parent).Length -ne 0) {
        throw 'new parent not empty'
    }
    New-Item -ItemType Directory -Path $path -ErrorAction Stop | Out-Null
    $identity = [Native]::Inspect($path,$true)
    Assert-ExactEntries $path $identity @()
    $slot = @{path=$path; parent=$parent; parentId=$parentId; id=$identity; occupied=$Occupied}
    if ($Occupied) {
        $marker = Join-Path $path $sentinelName
        $bytes = [Text.Encoding]::UTF8.GetBytes("Owned installation fixture $runId")
        $stream = [IO.File]::Open($marker,'CreateNew','Write','None')
        try {
            $stream.Write($bytes,0,$bytes.Length)
            $stream.Flush($true)
            $slot.markerId = [Native]::FileIdentity($stream.SafeFileHandle)
        } finally { $stream.Dispose() }
        $slot.digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
    }
    return $slot
}

function Assert-MoveSlot {
    param([hashtable]$Slot, [ValidateSet('Blocked','Empty','Installed','Gone')][string]$State)
    if (-not $Extended -or -not $wasEmpty -or -not $programIdentity -or
        [Native]::Inspect($programHome,$true) -cne $programIdentity -or
        $Slot.occupied -ne ($State -eq 'Blocked') -or
        $Slot.path -cne [Native]::MoveFixture($runId,$Slot.occupied) -or
        $Slot.parent -cne [IO.Path]::GetDirectoryName($Slot.path) -or
        [Native]::Inspect($Slot.parent,$true) -cne $Slot.parentId) { throw 'ambiguous migration location' }
    $contents = [IO.Directory]::GetFileSystemEntries($Slot.parent)
    if ($State -eq 'Gone') {
        if ($contents.Length -ne 0 -or [Native]::Inspect($Slot.path,$true)) { throw 'migration files remain' }
        return
    }
    if ($contents.Length -ne 1 -or $contents[0] -cne $Slot.path -or
        [Native]::Inspect($Slot.path,$true) -cne $Slot.id) { throw 'migration directory changed' }
    switch ($State) {
        'Empty' { Assert-ExactEntries $Slot.path $Slot.id @() }
        'Installed' { Assert-ExactEntries $Slot.path $Slot.id $knownFiles }
        'Blocked' {
            Assert-ExactEntries $Slot.path $Slot.id @($sentinelName)
            $marker = Join-Path $Slot.path $sentinelName
            if ([Native]::Inspect($marker,$false) -cne $Slot.markerId -or
                [Native]::Hash($marker) -cne $Slot.digest) { throw 'migration marker changed' }
        }
    }
}

function Invoke-MoveStep {
    param([ValidateSet('Reject','Migrate','RemoveSample')][string]$Mode)
    if (-not $Extended -or $PreflightOnly -or -not $wasEmpty -or $null -ne $app) {
        throw 'migration requires a verified unused identity'
    }
    Assert-ProcessState
    Assert-OldState
    Assert-MoveSlot $blocked 'Blocked'
    Assert-StartupValue $true
    Assert-Profile
    if ($Mode -eq 'RemoveSample') {
        if (-not $migrationPassed -or -not $restoredPassed -or $installRoot -cne $targetSlot.path -or
            $uninstaller -cne (Join-Path $targetSlot.path 'Uninstall.exe') -or
            [Native]::Inspect($defaultRoot,$true)) { throw 'unapproved sample removal' }
        Assert-MoveSlot $targetSlot 'Installed'
        Assert-Installed $current $true
        $path = $uninstaller
        $proof = $installed['Uninstall.exe']
        $id = $proof.id
        $digest = $proof.digest
        $arguments = '/S /DELETEUSERDATA'
        $expected = 0
    } else {
        if ($installRoot -cne $defaultRoot) { throw 'unexpected source location' }
        Assert-Installed $earlier $true
        $path = $current.path
        $id = $current.identity
        $digest = $current.digest
        if ($Mode -eq 'Reject') {
            $destination = $blocked.path
            $expected = 12
        } else {
            if (-not $rejectionPassed) { throw 'missing foreign directory protection' }
            Assert-MoveSlot $targetSlot 'Empty'
            $destination = $targetSlot.path
            $expected = 0
        }
        # NSIS /D= must be last and unquoted, including for paths containing spaces.
        $arguments = '/S /D=' + $destination
    }

    $proc = [Diagnostics.Process]::new()
    try {
        $proc.StartInfo.FileName = $path
        $proc.StartInfo.WorkingDirectory = $evidence
        $proc.StartInfo.UseShellExecute = $false
        $proc.StartInfo.WindowStyle = 'Hidden'
        $proc.StartInfo.CreateNoWindow = $true
        $proc.StartInfo.Arguments = $arguments
        if ([Native]::Inspect($path,$false) -cne $id) { throw 'untrusted executable' }
        $guards = [Collections.Generic.List[IO.FileStream]]::new()
        try {
            $guard = [IO.File]::Open($path,'Open','Read','Read')
            $guards.Add($guard)
            if ([Native]::FileIdentity($guard.SafeFileHandle) -cne $id -or
                [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($guard)) -cne $digest) {
                throw 'migration command changed'
            }
            if ($Mode -eq 'RemoveSample') {
                # Verify both already validated sample files on open read handles.
                # No write/delete sharing before the approved uninstaller starts.
                foreach ($name in $profileNames) {
                    $guard = [IO.File]::Open((Join-Path $profileRoot $name),'Open','Read','Read')
                    $guards.Add($guard)
                    if ([Native]::FileIdentity($guard.SafeFileHandle) -cne $saved[$name].id -or
                        [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($guard)) -cne $saved[$name].digest) {
                        throw 'sample replaced'
                    }
                }
                Assert-ExactEntries $profileRoot $profileIdentity $profileNames
            }
            Assert-ProcessState
            if (-not $proc.Start()) { throw 'migration did not start' }
        } finally { foreach ($guard in $guards) { $guard.Dispose() } }
        if (-not $proc.WaitForExit(60000)) { throw 'migration timed out' }
        $script:exitStatus = $proc.ExitCode
        if ($exitStatus -ne $expected) { throw 'unexpected migration exit code' }
        Write-Record 'checks.jsonl' @{test=$stage; exit_code=$exitStatus; expected=$expected}
    } finally { $proc.Dispose() }
}

function Wait-SampleRemoval {
    # Silent NSIS removal uses a self-copy. Check the actual system state too.
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($timer.ElapsedMilliseconds -ge 30000) { throw 'sample removal incomplete' }
        [Threading.Thread]::Sleep(100)
    } while ([Native]::Inspect($installRoot,$true) -or [Native]::Inspect($profileRoot,$true) -or
        [Native]::Inspect($programLink,$false) -or [Native]::Inspect($desktopLink,$false) -or
        $null -ne (Get-Registration) -or $null -ne (Get-StartupValue))
    Assert-EmptyState
    Assert-OldState
    Assert-MoveSlot $blocked 'Blocked'
    Assert-MoveSlot $targetSlot 'Gone'
    if ([Native]::Inspect($defaultRoot,$true)) { throw 'unexpected original installation' }
}

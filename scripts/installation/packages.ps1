using namespace Lexift.Installation

function Assert-Link {
    param([string]$Path,[bool]$Expected)
    $id = [Native]::Inspect($Path,$false)
    if (-not $Expected) {
        if ($id) { throw 'unexpected shortcut' }
        return
    }
    if (-not $id) { throw 'missing shortcut' }
    $shell = New-Object -ComObject WScript.Shell
    $link = $null
    try {
        $link = $shell.CreateShortcut($Path)
        if ($link.TargetPath -ine $installedExe -or $link.Arguments -cne '' -or
            $link.WorkingDirectory -ine $installRoot) { throw 'wrong shortcut target' }
        if ([Native]::Inspect($link.TargetPath,$false) -cne [Native]::Inspect($installedExe,$false)) {
            throw 'shortcut identity'
        }
    } finally {
        if ($null -ne $link) { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($link) }
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell)
    }
}

function Get-InstallProof {
    param([hashtable]$Package,[bool]$DesktopShortcut,[switch]$WithSentinel)
    $manifest = $Package.spec
    $entry = Get-Registration
    if ($null -eq $entry -or $entry.InstallId -cne $manifest.product -or
        $entry.DisplayName -cne 'Lexift Next' -or $entry.Publisher -cne 'Lexift' -or
        $entry.DisplayVersion -cne $manifest.version -or $entry.InstallLocation -ine $installRoot -or
        $entry.UninstallString -ine ('"' + $uninstaller + '"') -or
        $entry.QuietUninstallString -ine ('"' + $uninstaller + '" /S') -or
        $entry.DisplayIcon -ine $installedExe) { throw 'uninstall metadata' }
    $dir = [Native]::Inspect($installRoot,$true)
    $files = $knownFiles
    if ($WithSentinel) { $files = $files + $sentinelName }
    Assert-ExactEntries $installRoot $dir $files
    $proof = [ordered]@{root=$dir}
    foreach ($file in $knownFiles) {
        $path = Join-Path $installRoot $file
        $proof[$file] = @{id=[Native]::Inspect($path,$false); digest=[Native]::Hash($path)}
    }
    if ($proof['lexift-next.exe'].digest -cne $manifest.binary_sha256 -or
        $proof['LICENSE.txt'].digest -cne $manifest.license_sha256 -or
        $proof['THIRD-PARTY-NOTICES.txt'].digest -cne $manifest.notices_sha256) { throw 'installed hash' }
    Assert-Product $installedExe $manifest.version 'Lexift Next'
    Assert-ManifestProof $installedExe $manifest
    Assert-Link $programLink $true
    Assert-Link $desktopLink $DesktopShortcut
    $desktopDigest = if ($DesktopShortcut) { [Native]::Hash($desktopLink) } else { '' }
    if ($entry.BinarySHA256 -cne $manifest.binary_sha256 -or
        $entry.LicenseSHA256 -cne $manifest.license_sha256 -or
        $entry.NoticesSHA256 -cne $manifest.notices_sha256 -or
        $entry.UninstallerSHA256 -cne $proof['Uninstall.exe'].digest -or
        $entry.MenuSHA256 -cne [Native]::Hash($programLink) -or $entry.DesktopSHA256 -cne $desktopDigest) {
        throw 'registered hash'
    }
    $proof.start = [Native]::Inspect($programLink,$false)
    $proof.desktop = [Native]::Inspect($desktopLink,$false)
    if ($WithSentinel) { Assert-Sentinel }
    Assert-OldState
    return $proof
}

function Assert-Installed {
    param([hashtable]$Package,[bool]$DesktopShortcut,[switch]$WithSentinel)
    $actual = Get-InstallProof $Package $DesktopShortcut -WithSentinel:$WithSentinel
    if ($actual.root -cne $installed.root -or $actual.start -cne $installed.start -or
        $actual.desktop -cne $installed.desktop) { throw 'installation changed' }
    foreach ($file in $knownFiles) {
        if ($actual[$file].id -cne $installed[$file].id -or
            $actual[$file].digest -cne $installed[$file].digest) { throw 'artifact changed' }
    }
}

function Invoke-Silent {
    param([string]$Path,[string]$Id,[string]$Digest,[string]$Arguments,[ValidateSet(0,10,13)][int]$Expected=0)
    if ($Arguments -cnotin '/S','/S /DESKTOP',("/S _?=" + $installRoot)) { throw 'unapproved command' }
    $proc = [Diagnostics.Process]::new()
    try {
        $proc.StartInfo.FileName = $Path
        $proc.StartInfo.WorkingDirectory = $evidence
        $proc.StartInfo.UseShellExecute = $false
        $proc.StartInfo.WindowStyle = 'Hidden'
        $proc.StartInfo.CreateNoWindow = $true
        # NSIS expects the final _?= path literally, unquoted even with spaces.
        $proc.StartInfo.Arguments = $Arguments
        if ([Native]::Inspect($Path,$false) -cne $Id) { throw 'setup identity changed' }
        $guard = [IO.File]::Open($Path,'Open','Read','Read')
        try {
            if ([Native]::FileIdentity($guard.SafeFileHandle) -cne $Id -or
                [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($guard)) -cne $Digest) {
                throw 'setup hash changed'
            }
            if (-not $proc.Start()) { throw 'installer failed to launch' }
        } finally { $guard.Dispose() }
        if (-not $proc.WaitForExit(60000)) { throw 'installer timed out' }
        $script:exitStatus = $proc.ExitCode
        if ($exitStatus -ne $Expected) {
            throw 'unexpected installer result'
        }
        Write-Record 'checks.jsonl' @{test=$stage; exit_code=$exitStatus; expected=$Expected}
    } finally { $proc.Dispose() }
}

function Invoke-Package {
    param([hashtable]$Package,[switch]$DesktopShortcut,[ValidateSet(0,10,13)][int]$Expected=0)
    $options = if ($DesktopShortcut) { '/S /DESKTOP' } else { '/S' }
    Invoke-Silent $Package.path $Package.identity $Package.digest $options -Expected $Expected
}

function Invoke-Removal {
    param([switch]$Running,[switch]$KeepSentinel)
    $proof = $installed['Uninstall.exe']
    if ($Running) {
        Invoke-Silent $uninstaller $proof.id $proof.digest ("/S _?=" + $installRoot) -Expected 10
        return
    }
    Assert-ProcessState
    Invoke-Silent $uninstaller $proof.id $proof.digest '/S'
    # The NSIS self-copy returns before its child completes. Never use the
    # process exit code alone as evidence of successful removal.
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        [Threading.Thread]::Sleep(100)
        if ($timer.ElapsedMilliseconds -gt 30000) { throw 'uninstaller did not finish' }
        $present = $null -ne (Get-Registration) -or
            [Native]::Inspect($programLink,$false) -or [Native]::Inspect($desktopLink,$false) -or
            $null -ne (Get-StartupValue)
        foreach ($file in $knownFiles) {
            if ([Native]::Inspect((Join-Path $installRoot $file),$false)) { $present = $true }
        }
        if (-not $KeepSentinel -and [Native]::Inspect($installRoot,$true)) { $present = $true }
    } while ($present)
    Assert-OldState
    Assert-ProcessState
    if ($KeepSentinel) {
        Assert-ExactEntries $installRoot $installed.root @($sentinelName)
        Assert-Sentinel
    }
}

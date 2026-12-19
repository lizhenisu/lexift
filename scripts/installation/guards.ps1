using namespace Lexift.Installation
using namespace Microsoft.Win32

function Resolve-BuildFile {
    param([string]$Name)
    if ([string]::IsNullOrWhiteSpace($Name) -or $Name -match '(^|[\\/])\.\.?([\\/]|$)') { throw 'artifact path' }
    $path = [IO.Path]::GetFullPath($Name,$root)
    if ($path -match '\\AppData\\Local\\Packages(?:\\|$)') { throw 'MSIX redirect' }
    $valid = $false
    foreach ($dir in 'dist','target') {
        $prefix = [IO.Path]::Combine($root,$dir) + '\'
        if ($path.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) { $valid = $true }
    }
    if (-not $valid -or [IO.Path]::GetExtension($path) -ine '.exe' -or
        -not [Native]::Inspect($path,$false)) { throw 'artifact unavailable' }
    return $path
}

function Assert-Product {
    param([string]$Path, [string]$Version, [string]$Description)
    if (-not [Native]::Inspect($Path,$false)) { throw 'missing product' }
    $pe = [Diagnostics.FileVersionInfo]::GetVersionInfo($Path)
    if ($pe.FileDescription -cne $Description -or $pe.ProductName -cne 'Lexift Next' -or
        $pe.ProductVersion -cne $Version) { throw 'product identity' }
}

function Get-LexiftBuildVersion {
    $file = Join-Path $root 'Cargo.toml'
    $version = python -I -B -c 'import sys,tomllib;print(tomllib.load(open(sys.argv[1],"rb"))["workspace"]["package"]["version"])' $file
    if ($LASTEXITCODE -ne 0 -or $version -cnotmatch '^\d+\.\d+\.\d+(?:-(?:alpha|beta|rc)\.\d+)?$') {
        throw 'workspace version unavailable'
    }
    return $version
}

function Assert-ManifestProof {
    param([string]$Image, [Collections.IDictionary]$Spec)
    if ($Spec.Contains('application_manifest_sha256') -and
        [Native]::ManifestDigest($Image,$Spec.binary_sha256) -cne $Spec.application_manifest_sha256) {
        throw 'application manifest differs from staged image'
    }
}

function Read-Package {
    param([string]$Path,[string]$Version)
    $manifest = "$Path.json"
    if (-not [Native]::Inspect($manifest,$false) -or [IO.FileInfo]::new($manifest).Length -gt 65536) {
        throw 'missing package information'
    }
    $entry = [IO.File]::ReadAllText($manifest) | ConvertFrom-Json -AsHashtable
    if ($entry.product -cne 'com.lexift.next' -or $entry.version -cne $Version) { throw 'wrong product' }
    $names = @('setup_sha256','binary_sha256','notices_sha256','license_sha256','deploy_sha256')
    # Only the two exact archived M7 binaries predate manifest composition.
    # Rebuilt previous-version fixtures must still supply the new evidence.
    $originalM7 = ($Version -ceq '0.1.0-alpha.0' -and
        $entry.binary_sha256 -ceq '5867DD16716302913AB835E169867492173781D3F0EFE23DEDE13ECE62962124') -or
        ($Version -ceq '0.1.0-alpha.1' -and
        $entry.binary_sha256 -ceq 'A3CA77AA387AEEC06FE2D6A1A052E549D629FCD249A4D8CAB62ED0C49694B87F')
    if (!$originalM7 -or $entry.Contains('application_manifest_sha256')) {
        $names += 'cargo_binary_sha256','application_manifest_sha256','mt_sha256'
    }
    foreach ($name in $names) {
        if ($entry[$name] -isnot [string] -or $entry[$name] -cnotmatch '^[A-F0-9]{64}$') {
            throw 'invalid hash'
        }
    }
    if ([Native]::Hash($Path) -cne $entry.setup_sha256) { throw 'package changed' }
    Assert-Product $Path $Version 'Lexift Next Setup'
    return @{path=$Path; identity=[Native]::Inspect($Path,$false); digest=$entry.setup_sha256; spec=$entry}
}

function Get-Registration {
    param([string]$Key='LexiftNext', [RegistryHive]$Hive='CurrentUser', [RegistryView]$View='Registry64')
    $base = [RegistryKey]::OpenBaseKey($Hive,$View)
    try {
        $item = $base.OpenSubKey("Software\Microsoft\Windows\CurrentVersion\Uninstall\$Key",$false)
        if ($null -eq $item) { return }
        try {
            $record = [ordered]@{}
            $fields = @('InstallId','DisplayName','DisplayVersion','InstallLocation','UninstallString',
                'QuietUninstallString','DisplayIcon','Publisher')
            if ($Key -eq 'LexiftNext') {
                $fields += @('BinarySHA256','UninstallerSHA256','LicenseSHA256','NoticesSHA256','MenuSHA256','DesktopSHA256')
            }
            foreach ($name in $fields) {
                $record[$name] = $item.GetValue($name,$null,[RegistryValueOptions]::DoNotExpandEnvironmentNames)
                if ($Key -eq 'LexiftNext' -and $null -ne $record[$name] -and
                    $item.GetValueKind($name) -ne [RegistryValueKind]::String) { throw 'registration type' }
            }
            return $record
        } finally { $item.Dispose() }
    } finally { $base.Dispose() }
}

function Get-StartupValue {
    param([string]$Name='LexiftNext', [RegistryView]$View='Registry64')
    $base = [RegistryKey]::OpenBaseKey([RegistryHive]::CurrentUser,$View)
    try {
        $item = $base.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Run',$false)
        if ($null -eq $item) { return }
        try {
            $missing = [object]::new()
            $value = $item.GetValue($Name,$missing,[RegistryValueOptions]::DoNotExpandEnvironmentNames)
            if ([object]::ReferenceEquals($value,$missing)) { return }
            if ($value -isnot [string] -or ($Name -eq 'LexiftNext' -and
                $item.GetValueKind($Name) -ne [RegistryValueKind]::String)) { throw 'startup type' }
            return $value
        } finally { $item.Dispose() }
    } finally { $base.Dispose() }
}

function Assert-StartupValue {
    param([bool]$Enabled)
    $value = Get-StartupValue
    if (($Enabled -and $value -cne $startupCommand) -or (-not $Enabled -and $null -ne $value)) {
        throw 'startup mismatch'
    }
}

function Assert-ProcessState {
    param([int]$Expected=0)
    $running = [Diagnostics.Process]::GetProcessesByName('lexift-next')
    try {
        if ($Expected -eq 0) {
            if ($running.Length -ne 0) { throw 'another application is running' }
        } elseif ($running.Length -ne 1 -or $running[0].Id -ne $Expected -or
            $running[0].MainModule.FileName -ine $installedExe -or $app.HasExited) { throw 'wrong process' }
    } finally { foreach ($child in $running) { $child.Dispose() } }
    $mutex = $null
    if ([Threading.Mutex]::TryOpenExisting('Local\LexiftNext.Desktop',[ref]$mutex)) {
        $mutex.Dispose()
        if ($Expected -eq 0) { throw 'instance already exists' }
    } elseif ($Expected) { throw 'missing instance' }
}

function Assert-EmptyState {
    Assert-ProcessState
    foreach ($path in $installRoot,$profileRoot) {
        if ([Native]::Inspect($path,$true)) { throw 'existing installation or profile' }
    }
    foreach ($path in $programLink,$desktopLink) {
        if ([Native]::Inspect($path,$false)) { throw 'existing shortcut' }
    }
    foreach ($view in 'Registry64','Registry32') {
        foreach ($hive in 'CurrentUser','LocalMachine') {
            if ($null -ne (Get-Registration LexiftNext $hive $view)) { throw 'existing registration' }
        }
        if ($null -ne (Get-StartupValue LexiftNext $view)) { throw 'existing startup value' }
    }
}

function Get-OldState {
    # Memory only. No legacy configuration, database, document, window text
    # or credentials are opened. File identities cover only these fixed paths.
    $snapshot = [ordered]@{
        run = Get-StartupValue Lexift
        registration = Get-Registration Lexift
    }
    foreach ($path in @("$local\Lexift","$local\Programs\Lexift","$roaming\Lexift",
        "$local\com.lexift.app","$roaming\com.lexift.app")) {
        $snapshot[$path] = [Native]::Inspect($path,$true)
    }
    foreach ($path in @("$local\Lexift\lexift.exe","$local\Programs\Lexift\lexift.exe","$roaming\Lexift\config.toml",
        "$programs\Lexift.lnk","$programs\Lexift\Lexift.lnk","$desktop\Lexift.lnk")) {
        $snapshot[$path] = [Native]::Metadata($path)
    }
    return ($snapshot | ConvertTo-Json -Compress -Depth 6)
}

function Assert-OldState {
    if ((Get-OldState) -cne $oldState) { throw 'legacy identity or startup changed' }
}

function Assert-ExactEntries {
    param([string]$Folder,[string]$Identity,[string[]]$Names)
    if (-not $Identity -or [Native]::Inspect($Folder,$true) -cne $Identity) { throw 'directory changed' }
    $files = [IO.Directory]::GetFileSystemEntries($Folder)
    if ($files.Length -ne $Names.Count) { throw 'unexpected files retained' }
    foreach ($file in $files) {
        if ($Names -cnotcontains [IO.Path]::GetFileName($file) -or
            -not [Native]::Inspect($file,$false)) { throw 'unrecognized file retained' }
    }
}

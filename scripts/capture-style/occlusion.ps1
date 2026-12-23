#Requires -Version 7.4
using namespace Lexift.Installation
[CmdletBinding()]
param(
    [ValidateSet('Check', 'Build', 'Desktop', 'LayerPair', 'LayerScene')][string]$Task = 'Check',
    [ValidatePattern('\A[A-F0-9]{64}\z')][string]$Sha256
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$verifier = Join-Path $PSScriptRoot 'occlusion.py'
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')
$control = python -I -B $verifier --check | ConvertFrom-Json
if ($LASTEXITCODE -or !$control.checked) {throw 'Invalid geometry controls'}
if ($Task -in 'Check','Build') {
    python -I -B (Join-Path $PSScriptRoot 'test_occlusion.py')
    if ($LASTEXITCODE) {throw 'Invalid native readback controls'}
}
$manifest = Join-Path $PSScriptRoot 'occlusion.manifest'
$null = [Native]::Hash($manifest)
[xml]$xml = Get-Content -LiteralPath $manifest -Raw
$controls = $xml.assembly.dependency.dependentAssembly.assemblyIdentity
if ($controls.name -cne 'Microsoft.Windows.Common-Controls' -or $controls.version -cne '6.0.0.0') {
    throw 'Missing controls for subclass ownership checks'
}
$systems = @($xml.assembly.compatibility.application.supportedOS.Id)
if ($systems.Count -ne 2 -or '{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}' -notin $systems -or
    '{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}' -notin $systems) {
    throw 'Missing compatibility declaration for layered child HWNDs'
}
if ($Task -eq 'Check') {
    Write-Host 'Checked S20 constants, clipping controls and compatibility manifest'
    return
}

function Confirm-OcclusionDirectory([string]$Path) {
    if (![Native]::Inspect($Path, $true)) {
        $null = [IO.Directory]::CreateDirectory($Path)
        if (![Native]::Inspect($Path, $true)) {throw 'Directory identity unavailable'}
    }
}
function Write-OcclusionFile([string]$Name, [string]$Text) {
    if ([Native]::Inspect($folder, $true) -cne $identity) {throw 'Evidence directory replaced'}
    $bytes = [Text.Encoding]::UTF8.GetBytes($Text)
    if (!$bytes.Length -or $bytes.Length -gt 4096) {throw 'Invalid proof length'}
    $writer = [IO.File]::Open((Join-Path $folder $Name), 'CreateNew', 'Write', 'None')
    try {
        $writer.Write($bytes)
        $writer.Flush($true)
    } finally {
        $writer.Dispose()
    }
}

$build = Join-Path $root 'target/platform-style'
$bin = Join-Path $build 'bin'
if ($Task -eq 'Build') {
    Confirm-OcclusionDirectory $build
    $base = @('--release','--locked','--offline','-p','lexift-desktop-capture',
        '--target-dir',$build,'--features','native-tests','-j2')
    $example = @('--example','occlusion_probe')
    Push-Location -LiteralPath $root
    try {
        cargo rustc @base @example -- '-Clink-arg=/MANIFEST:EMBED' "-Clink-arg=/MANIFESTINPUT:$manifest"
        if ($LASTEXITCODE) {throw 'Occlusion probe build failed'}
        # Cargo may expose a hard-linked copy below examples. Use a new,
        # single-link immutable path and verify it while pinning the source.
        $out = Join-Path $build 'release/examples/occlusion_probe.exe'
        if (![Native]::Inspect([IO.Path]::GetDirectoryName($out), $true)) {throw 'Missing examples'}
        if ([IO.File]::GetAttributes($out) -band [IO.FileAttributes]::ReparsePoint) {throw 'Linked source'}
        $source = [IO.File]::Open($out, 'Open', 'Read', 'Read')
        try {
            $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($source))
            Confirm-OcclusionDirectory $bin
            $copy = Join-Path $bin "occlusion-$($digest.Substring(0,12)).exe"
            if (![Native]::Inspect($copy, $false)) {
                $source.Position = 0
                $new = [IO.File]::Open($copy, 'CreateNew', 'Write', 'None')
                try { $source.CopyTo($new); $new.Flush($true) } finally { $new.Dispose() }
            }
            if ([Native]::Hash($copy) -cne $digest) {throw 'Snapshot changed'}
            $resource = [Native]::ManifestDigest($copy, $digest)
        } finally {
            $source.Dispose()
        }
        cargo clippy @base @example -- -D warnings
        if ($LASTEXITCODE) {throw 'Clippy failed'}
        cargo test @base @example
        if ($LASTEXITCODE) {throw 'Probe controls failed'}
        cargo test @base --lib
        if ($LASTEXITCODE) {throw 'Desktop capture tests failed'}
        [pscustomobject]@{sha=$digest;manifest=$resource} | ConvertTo-Json -Compress
    } finally {
        Pop-Location
    }
    return
}

if (!$Sha256 -or $Sha256 -cnotmatch '\A[A-F0-9]{64}\z') {throw 'Supply the verified build SHA256'}
if (Get-Process -Name 'lexift-next-native','lexift-next-round*','desktop_probe','record_probe','freeze','occlusion-*' -ErrorAction Ignore) {
    throw 'Another native suite is running'
}
$binary = Join-Path $bin "occlusion-$($Sha256.Substring(0,12)).exe"
$owner = [Native]::Inspect($binary, $false)
if (!$owner) {throw 'Missing immutable snapshot'}
$lease = [IO.File]::Open($binary, 'Open', 'Read', 'Read')
try {
    if ([Native]::FileIdentity($lease.SafeFileHandle) -cne $owner -or [Native]::Hash($binary) -cne $Sha256) {
        throw 'Unexpected executable'
    }
    $resource = [Native]::ManifestDigest($binary, $Sha256)
    $token = [guid]::NewGuid().ToString('N')
    $folder = Join-Path $root "target/m10/style/occlusion/$token"
    if ([Native]::Inspect($folder, $true)) {throw 'Evidence collision'}
    Confirm-OcclusionDirectory $folder
    $identity = [Native]::Inspect($folder, $true)
    Write-Host "Evidence target/m10/style/occlusion/$token"
    $setup=@{
        token=$token;sha=$Sha256;manifest=$resource;synthetic=$true;desktop_dc=$false;system_clipboard=$false
    }
    $operation='--verify'
    if ($Task -eq 'LayerPair') {
        $setup.layer_pair=$true
        $operation='--layer-pair'
    } elseif ($Task -eq 'LayerScene') {
        $setup.layer_scene=$true
        $setup.print_flags=3
        $operation='--layer-scene'
    }
    Write-OcclusionFile 'setup.json' ($setup | ConvertTo-Json -Compress)
    $launch = [Diagnostics.ProcessStartInfo]::new($binary)
    $launch.UseShellExecute = $false
    $launch.CreateNoWindow = $true
    $launch.WindowStyle = 'Hidden'
    $launch.WorkingDirectory = $folder
    $launch.Environment['LEXIFT_OCCLUSION_FIXTURE'] = $token
    $launch.ArgumentList.Add($operation)
    $launch.RedirectStandardOutput = $true
    $launch.RedirectStandardError = $true
    $process = [Diagnostics.Process]::Start($launch)
    try {
        $output = $process.StandardOutput.ReadToEndAsync()
        $errors = $process.StandardError.ReadToEndAsync()
        if (!$process.WaitForExit(45000)) {throw 'Test time limit exceeded'}
        if (!$output.Wait(2000) -or !$errors.Wait(2000)) {throw 'Unreleased output pipe'}
        $events = $output.Result
        $report = $errors.Result
        if ($events -cnotmatch '\A[a-z0-9 \r\n-]*\z' -or $report -cnotmatch '\A(?:failed [a-z0-9-]+\r?\n)*\z') {
            throw 'Unexpected process response'
        }
        if (!$events -and !$report) {
            Write-OcclusionFile 'exit.json' (@{exit=$process.ExitCode;empty=$true} | ConvertTo-Json -Compress)
            throw ('No probe events, exit 0x{0:X8}' -f $process.ExitCode)
        }
        Write-OcclusionFile 'events.txt' ($events + $report)
        if ($process.ExitCode -ne 0 -or $report) {throw "Probe failed $report"}
    } finally {
        if (!$process.HasExited) { $process.Kill($true); $process.WaitForExit() }
        $process.Dispose()
    }
    if (Get-Process -Name "occlusion-$($Sha256.Substring(0,12))" -ErrorAction Ignore) {
        throw 'Fixture still running'
    }
    if ([Native]::Inspect($folder,$true) -cne $identity) {throw 'Evidence identity changed'}
    $proof = python -I -B $verifier $operation $token $Sha256
    if ($LASTEXITCODE) {throw 'Independent pixel check failed'}
    Write-OcclusionFile 'proof.json' $proof
    $proof
    if ($Task -eq 'LayerPair') {
        $comparison = $proof | ConvertFrom-Json
        if (!$comparison.gdi_matched -or !$comparison.wgc_matched) {
            throw 'At least one parent-card readback was missing or different. See the separate GDI and WGC verdicts in proof.json.'
        }
    } elseif ($Task -eq 'LayerScene') {
        $comparison = $proof | ConvertFrom-Json
        if (!$comparison.print_matched -or !$comparison.wgc_matched) {
            throw 'One or more raw parent-card scenes failed. See the separate PrintWindow and WGC verdicts in proof.json.'
        }
    }
} finally {
    $lease.Dispose()
}

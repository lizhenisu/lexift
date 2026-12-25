#Requires -Version 7.4
# Build a real x64 per-user setup. The earlier package is an isolated version
# fixture, never uploaded or copied to the distribution directory.
[CmdletBinding()]
param(
    [string]$MakeNsis,
    [ValidatePattern('^\d+\.\d+\.\d+-(?:alpha|beta|rc)\.\d+$')][string]$Previous,
    [ValidateRange(1,16)][int]$Jobs=6,
    [switch]$LanguageProof,
    [switch]$PublishLocal
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
if (-not $IsWindows -or [IntPtr]::Size -ne 8) {throw '64-bit Windows required'}
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
. (Join-Path $root 'packaging/windows/build-flags.ps1')
. (Join-Path $root 'packaging/windows/brand.ps1')
. (Join-Path $root 'packaging/windows/manifest.ps1')
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$base=Join-Path $root "target/m7/packaging/$stamp"
New-Item -ItemType Directory -Path $base | Out-Null
Write-Host "Evidence target/m7/packaging/$stamp"
if (-not $MakeNsis) {
    $installed=Get-Command makensis.exe -ErrorAction SilentlyContinue
    $MakeNsis=if($installed){$installed.Source}else{Join-Path $env:LOCALAPPDATA '.cargo-packager/NSIS/makensis.exe'}
}
$compiler=(Get-Item -LiteralPath $MakeNsis).FullName
$copying=Join-Path (Split-Path -Parent $compiler) 'COPYING'
$triple='x86_64-pc-windows-msvc'
$target=Join-Path $root 'target/windows-static'
$release=Join-Path $target "$triple/release"
$license=Join-Path $root 'LICENSE'
$notice=Join-Path $base 'THIRD-PARTY-NOTICES.txt'
$scriptFile=Join-Path $root 'packaging/windows/installer.nsi'
function Get-ArtifactHash([string]$Path) {
    return (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash
}
function New-EarlierSource([string]$Version) {
    $source=Join-Path $base 'prior-src'
    $list=@(git -c core.quotepath=false ls-files --cached --others --exclude-standard -- 'assets' 'crates' 'third_party' 'Cargo.toml' 'Cargo.lock')
    if($LASTEXITCODE){throw 'Cannot enumerate product inputs'}
    foreach($name in $list) {
        if($name -match '(^|/)\.\.(/|$)|^[/\\]|:|(^|/)\.env' -or $name -notmatch '^(assets|crates|third_party)/|^Cargo\.(lock|toml)$'){
            throw 'Unexpected source entry'
        }
        $entry=Get-Item -LiteralPath (Join-Path $root $name)
        if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) {throw 'Linked source refused'}
        $to=Join-Path $source $name
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $to))
        [IO.File]::Copy($entry.FullName,$to,$false)
    }
    $manifest=Join-Path $source 'Cargo.toml'
    $lock=Join-Path $source 'Cargo.lock'
    $package='version = "'+$Version+'"'
    $replacement='version = "'+$Previous+'"'
    [IO.File]::WriteAllText($manifest,[IO.File]::ReadAllText($manifest).Replace($package,$replacement))
    $pattern='(?m)(^name = "lexift-[^"]+"\r?\n)'+[regex]::Escape($package)
    $contents=[regex]::Replace([IO.File]::ReadAllText($lock),$pattern,('$1'+$replacement))
    [IO.File]::WriteAllText($lock,$contents)
    return $manifest
}
function Invoke-ProductBuild([string]$Manifest,[string]$Version,[string]$Tag) {
    $output=Join-Path $base $Tag
    New-Item -ItemType Directory -Path $output | Out-Null
    $buildLog=Join-Path $output 'build.log'
    $events=Join-Path $output 'artifacts.jsonl'
    # Keep the install helper's feature graph independent. Building both
    # packages in one invocation enables the application's image codecs in
    # the helper and invalidates its independent cargo tree comparison.
    cargo build --locked --release --manifest-path $Manifest --target $triple --target-dir $target -j $Jobs @(
        '-p','lexift-next','--bin','lexift-next','--message-format=json-render-diagnostics'
    ) 1> $events 2> $buildLog
    if ($LASTEXITCODE){throw "Product build failed for $Tag"}
    $helperLog=Join-Path $output 'deploy-build.log'
    $helperEvents=Join-Path $output 'deploy-artifacts.jsonl'
    cargo build --locked --release --manifest-path $Manifest --target $triple --target-dir $target -j $Jobs @(
        '-p','lexift-deploy','--bin','lexift-deploy','--message-format=json-render-diagnostics'
    ) 1> $helperEvents 2> $helperLog
    if ($LASTEXITCODE){throw "Deployment helper build failed for $Tag"}
    $dir=@(Get-Content -LiteralPath $events | ForEach-Object {
        $event = $_ | ConvertFrom-Json -Depth 64
        if ($event.reason -eq 'build-script-executed' -and $event.package_id -match '#lexift-next@' ) { $event.out_dir }
    })
    if ($dir.Count -ne 1) {throw 'No unique icon build record'}
    $icon=Join-Path $dir[0] 'lexift-next.ico'
    $app=Join-Path $release 'lexift-next.exe'
    $engine=Join-Path $release 'lexift-deploy.exe'
    $hash=Get-ArtifactHash $app
    $deployHash=Get-ArtifactHash $engine
    $info=[Diagnostics.FileVersionInfo]::GetVersionInfo($app)
    if ($info.ProductVersion -cne $Version -or $info.ProductName -cne 'Lexift Next' -or
        $info.FileVersion -cne $Version -or $info.IsDebug) {throw 'Version or build type mismatch'}
    foreach ($path in $engine,$icon) {
        [IO.File]::Copy($path, (Join-Path $output (Split-Path $path -Leaf)), $false)
    }
    if($Tag -eq 'current') {
        pwsh -NoProfile -File scripts/distribution/audit.ps1 -Binary $app -ExpectedSha256 $hash -DeployBinary $engine -DeploySha256 $deployHash *> (Join-Path $output 'audit.log')
        if($LASTEXITCODE){throw 'Joint distribution audit failed'}
        $notices=[IO.File]::ReadAllText((Join-Path $root 'target/m7/legal/THIRD-PARTY-NOTICES.txt'))
        $notices += [Environment]::NewLine + "NSIS installer engine and zlib compression" + [Environment]::NewLine
        $notices += [IO.File]::ReadAllText($copying)
        [IO.File]::WriteAllText($notice,$notices)
    }
    $image=New-LexiftWindowsImage -Original $app -Destination $output -Expected $hash
    return @{version=$Version; dir=$output; app=$image.binary_sha256; deploy=$deployHash; type=$Tag
        cargo=$image.cargo_sha256; manifest=$image.manifest_sha256; mt=$image.tool_sha256}
}
function New-Installer($Build,[string]$Language='auto') {
    $v=$Build.version
    if($v -notmatch '^(\d+)\.(\d+)\.(\d+)(?:-(alpha|beta|rc)\.(\d+))?$'){throw 'Unsupported package version'}
    $rev=if ($Matches[4]){[int]$Matches[5]}else{0}
    $number="$($Matches[1]).$($Matches[2]).$($Matches[3]).$rev"
    $suffix=if($Language -eq 'auto'){''}else{"-proof-$Language"}
    $out=Join-Path $Build.dir "Lexift-Next-$v-windows-x86_64-setup$suffix.exe"
    $icon=Join-Path $Build.dir 'lexift-next.ico'
    $app=Join-Path $Build.dir 'lexift-next.exe'
    $engine=Join-Path $Build.dir 'lexift-deploy.exe'
    if((Get-ArtifactHash $app) -cne $Build.app -or (Get-ArtifactHash $engine) -cne $Build.deploy){
        throw 'Build changed before packaging'
    }
    New-InstallerArt $icon $Build.dir
    $params=@('/INPUTCHARSET','UTF8','/WX','/V3',"/DVERSION=$v","/DNUMBER=$number","/DOUTPUT=$out",
        "/DICON=$icon","/DBINARY=$app","/DDEPLOY=$engine","/DLICENSE=$license","/DNOTICES=$notice","/DBITMAPS=$($Build.dir)")
    if ($Language -eq 'en') { $params+='/DPROOF_LANG=1033' }
    if ($Language -eq 'zh') { $params+='/DPROOF_LANG=2052' }
    $params+=$scriptFile
    & $compiler @params *> (Join-Path $Build.dir "nsis$suffix.log")
    if($LASTEXITCODE){throw "NSIS failed for $v"}
    $info=[Diagnostics.FileVersionInfo]::GetVersionInfo($out)
    if ($info.ProductVersion -cne $v -or $info.ProductName -cne 'Lexift Next' -or $info.FileDescription -cne 'Lexift Next Setup') {
        throw 'Installer version mismatch'
    }
    $sha=Get-ArtifactHash $out
    $report=[ordered]@{
        product='com.lexift.next'; version=$v; target=$triple; install_mode='current-user'
        setup_sha256=$sha; binary_sha256=$Build.app; deploy_sha256=$Build.deploy
        cargo_binary_sha256=$Build.cargo; application_manifest_sha256=$Build.manifest; mt_sha256=$Build.mt
        notices_sha256=Get-ArtifactHash $notice; license_sha256=Get-ArtifactHash $license
        signing=(Get-AuthenticodeSignature -LiteralPath $out).Status.ToString()
        nsis_sha256=Get-ArtifactHash $compiler; payload=$Build.type
    }
    $report | ConvertTo-Json | Set-Content -LiteralPath "$out.json" -Encoding utf8NoBOM
    "$sha  $([IO.Path]::GetFileName($out))" | Set-Content -LiteralPath "$out.sha256" -Encoding ascii
    if ($Build.type -eq 'current' -and $Language -eq 'auto') {
        $Build.name=[IO.Path]::GetFileName($out)
        $Build.setup=$sha
        $Build.metadata=Get-ArtifactHash "$out.json"
        $Build.checksum=Get-ArtifactHash "$out.sha256"
    }
    Write-Host "$v $sha"
}
$original=$env:CARGO_ENCODED_RUSTFLAGS
Push-Location -LiteralPath $root
try {
    python -I -B scripts/distribution/source.py begin $stamp
    if ($LASTEXITCODE) { throw 'Cannot identify package inputs' }
    $meta=cargo metadata --locked --format-version 1 --no-deps | ConvertFrom-Json
    if ($LASTEXITCODE){throw 'Cargo metadata failed'}
    $version=($meta.packages | Where-Object name -ceq 'lexift-next').version
    $env:CARGO_ENCODED_RUSTFLAGS=Get-LexiftReleaseFlags $root
    if($Previous) {
        if ([semver]$Previous -ge [semver]$version) {throw 'Previous version must precede the current release'}
        $earlier=Invoke-ProductBuild (New-EarlierSource $version) $Previous 'previous'
    }
    $current=Invoke-ProductBuild (Join-Path $root 'Cargo.toml') $version 'current'
    if($Previous){ New-Installer $earlier }
    New-Installer $current
    if ($LanguageProof) {
        New-Installer $current -Language zh
        New-Installer $current -Language en
    }
    $proof=python -I -B scripts/distribution/source.py seal $stamp
    if ($LASTEXITCODE -or $proof -cnotmatch '^[0-9A-F]{64}$') { throw 'Build input or setup identity changed' }
    Write-Host "Source record $proof"
    if ($PublishLocal) {
        Add-Type -Path (Join-Path $root 'scripts/installation/Native.cs'), (Join-Path $root 'scripts/distribution/LocalPublish.cs')
        $expected=[string[]]@($current.metadata,$current.checksum,$proof,$current.setup)
        [Lexift.Installation.Native]::PublishSetup($current.dir, (Join-Path $root 'dist'), $current.name, $expected)
        Write-Host "Local setup dist/$($current.name)"
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS=$original
    Pop-Location
}

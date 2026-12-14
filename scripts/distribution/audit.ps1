#Requires -Version 7.4
#Requires -PSEdition Core
<#
.SYNOPSIS
Check an existing Windows x64 release and assemble its third-party notices.
.DESCRIPTION
Read-only audit of the application, Cargo tree, PE imports and license evidence.
Run after cargo build from the original target release directory. No rebuild,
application launch, network access or registry updates are performed.
#>
[CmdletBinding()]
param(
    [string]$Binary = 'target/release/lexift-next.exe',
    [Parameter(Mandatory)][ValidatePattern('\A[0-9A-Fa-f]{64}\z')][string]$ExpectedSha256,
    [string]$DeployBinary,
    [ValidatePattern('\A[0-9A-Fa-f]{64}\z')][string]$DeploySha256
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if (-not $IsWindows) { throw 'The PE version resource check requires Windows.' }
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
function Get-DistributionVersion([string]$Path, [string]$Digest) {
    if (-not [IO.File]::Exists($Path)) { throw 'The specified release executable was not found.' }
    if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ne $Digest) {
        throw 'The executable does not match the expected SHA256.'
    }
    [Diagnostics.FileVersionInfo]::GetVersionInfo($Path) |
        Select-Object FileDescription,ProductName,OriginalFilename,InternalName,FileVersion,ProductVersion,IsDebug,
            FileMajorPart,FileMinorPart,FileBuildPart,FilePrivatePart |
        ConvertTo-Json -Compress
}
$path = [IO.Path]::GetFullPath($Binary, $root)
$version = Get-DistributionVersion $path $ExpectedSha256
$scriptFile = Join-Path $PSScriptRoot 'audit.py'
$options = @('--binary',$path,'--expected',$ExpectedSha256,'--version',$version)
if ([bool]$DeployBinary -ne [bool]$DeploySha256) { throw 'Both helper parameters are required.' }
if ($DeployBinary) {
    $deploy = [IO.Path]::GetFullPath($DeployBinary,$root)
    $deployVersion = Get-DistributionVersion $deploy $DeploySha256
    $options += @('--helper',$deploy,'--helper-sha',$DeploySha256,'--helper-version',$deployVersion)
}
python -I -B -X utf8 $scriptFile @options
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Output 'Release audit passed.'

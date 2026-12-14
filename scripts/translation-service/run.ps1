#Requires -Version 7.4
<#
.SYNOPSIS
    Runs the isolated translation protocol, TLS and recovery checks.
.DESCRIPTION
    Uses only synthetic secrets and local ephemeral loopback listeners.
    Produces no packet dumps, raw errors or service bodies.
#>
[CmdletBinding()]
param([ValidateRange(1,8)][int]$Jobs=4,[switch]$Release)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$script:checks=0
function Invoke-CargoCheck {
    param([string[]]$CommandLine)
    & cargo @CommandLine
    if ($LASTEXITCODE -ne 0) { throw 'Translation verification failed' }
    ++$script:checks
}
Push-Location -LiteralPath $root
try {
    Invoke-CargoCheck @('fmt','-p','lexift-translation','--','--check')
    Invoke-CargoCheck @('clippy','--locked','-p','lexift-translation','--all-targets','-j',"$Jobs",'--','-D','warnings')
    $test=@('test','--locked','-p','lexift-translation','-j',"$Jobs")
    Invoke-CargoCheck $test
    if ($Release) { Invoke-CargoCheck ($test+'--release') }
    [ordered]@{
        status='passed'; command_count=$checks; release=$Release.IsPresent
        local_http=$true; windows_tls=$IsWindows; external_services=$false
        real_credentials=$false; desktop_interaction=$false
    } | ConvertTo-Json
} finally {
    Pop-Location
}

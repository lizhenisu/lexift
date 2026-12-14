#Requires -Version 7.4
using namespace System.Management.Automation.Language
using namespace Lexift.Installation

# Offline only. Compile the helper, inspect this source file and validate
# synthetic in-memory databases. No setup, profile, registry or UI access.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
foreach ($file in Get-ChildItem -LiteralPath $PSScriptRoot -File -Filter '*.ps1') {
    $tokens = $null
    $errors = $null
    [void][Parser]::ParseFile($file.FullName,[ref]$tokens,[ref]$errors)
    if ($errors.Count -gt 0) { throw 'PowerShell syntax error' }
}
. (Join-Path $PSScriptRoot 'load.ps1')
$sourceFile = Join-Path $PSScriptRoot 'Native.cs'
if ([Native]::Hash($sourceFile) -cne (Get-FileHash -LiteralPath $sourceFile).Hash) { throw 'hash mismatch' }
foreach ($candidate in 'Native.cs',("$sourceFile" + ':unexpected'),"$PSScriptRoot\.\Native.cs",
    "$PSScriptRoot\..\installation\Native.cs",("$sourceFile" + '.')) {
    $rejected = $false
    try { [void][Native]::Inspect($candidate,$false) }
    catch [IO.IOException] { $rejected = $true }
    if (-not $rejected) { throw 'unsafe path accepted' }
}
python -I -B (Join-Path $PSScriptRoot 'verify-profile.py') --check
if ($LASTEXITCODE) { throw 'SQLite control failed' }
Write-Host 'Passed helper compilation, source identity, path rejection and in-memory history checks'

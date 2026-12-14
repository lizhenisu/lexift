#Requires -Version 7.4
[CmdletBinding()]
param(
    [string]$Binary,
    [switch]$SourcesOnly
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
foreach ($entry in Get-ChildItem -LiteralPath $PSScriptRoot -Filter '*.ps1' -File) {
    $tokens = $null
    $problems = $null
    [void][Management.Automation.Language.Parser]::ParseFile($entry.FullName,[ref]$tokens,[ref]$problems)
    if ($problems.Count -gt 0) { throw "PowerShell syntax in $($entry.Name), $($problems[0].Message)" }
}
$parse = @'
from pathlib import Path
import sys
for file in Path(sys.argv[1]).glob("*.py"):
    compile(file.read_text(encoding="utf-8"), file.name, "exec")
'@
& python -I -B -c $parse $PSScriptRoot
if ($LASTEXITCODE -ne 0) { throw 'Python syntax check failed' }
. (Join-Path $PSScriptRoot 'load.ps1')
$controls = @('Alt+A','Alt+Space','Ctrl+F9') | ForEach-Object { Get-KeyDefinition $_ }
if ($controls.Count -ne 3 -or $controls[0].vk -ne 65 -or $controls[1].vk -ne 32 -or
    $controls[2].vk -ne 120 -or $controls[2].modifier -ne 17) { throw 'wrong key definitions' }
$blocked = $false
try { Assert-LocalArtifact (Join-Path $root 'Cargo.toml') } catch { $blocked = $true }
if (-not $blocked) { throw 'fixture path guard failed' }
Assert-LocalArtifact (Join-Path $base 'runs/unused/permit')
if ($Binary) {
    $executable = [IO.Path]::GetFullPath($Binary,$root)
    $digest = Confirm-NextBuild
    Write-Host "Verified Next native test SHA256 $digest"
}
if (-not $SourcesOnly) {
    $stamp = Confirm-PairBuild
    Write-Host "Verified private rc.18 SHA256 $($stamp.legacy_sha256)"
}
Write-Host 'PS7, Python, C# and guard checks passed. No desktop input or application launch.'

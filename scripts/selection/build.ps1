#Requires -Version 7.4
[CmdletBinding()]
param([switch]$DebugBuild)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$configuration = if ($DebugBuild) { 'debug' } else { 'release' }
$target = Join-Path $root "target/m5/selection-$configuration"
[void][IO.Directory]::CreateDirectory($target)
$arguments = @('build','--locked','--offline','-p','lexift-platform','--features','native-tests',
    '--manifest-path',(Join-Path $root 'Cargo.toml'),'--message-format=json-render-diagnostics')
if (-not $DebugBuild) { $arguments += '--release' }
$artifacts = cargo @arguments | ConvertFrom-Json | Where-Object reason -eq 'compiler-artifact'
if ($LASTEXITCODE -ne 0) { throw 'platform build failed' }
$arguments = @('--edition=2024','-C','strip=debuginfo','-C','opt-level=2','-D','warnings')
$directories = $artifacts.filenames | Where-Object { $_ -match '\.(rlib|dll)$' } |
    ForEach-Object { [IO.Path]::GetDirectoryName($_) } | Sort-Object -Unique
foreach ($path in $directories) { $arguments += @('-L',"dependency=$path") }
foreach ($name in 'lexift_platform','windows_sys','windows','raw_window_handle') {
    $package = @($artifacts | Where-Object {
        $_.target.name -eq $name -and ($name -ne 'windows' -or
            ($_.package_id.EndsWith('windows@0.62.2') -and $_.features -contains 'Win32_UI_Accessibility')) -and
            ($name -ne 'windows_sys' -or $_.features -contains 'Win32_System_JobObjects')
    })
    $libraries = @($package.filenames | Where-Object { $_ -like '*.rlib' })
    if ($libraries.Count -ne 1) { throw "ambiguous library $name" }
    $arguments += @('--extern',"$name=$($libraries[0])")
}
$controls = Join-Path $target 'selection-controls.exe'
rustc @arguments --test -o $controls (Join-Path $PSScriptRoot 'driver.rs')
if ($LASTEXITCODE -ne 0) { throw 'fixture check build failed' }
& $controls
if ($LASTEXITCODE -ne 0) { throw 'fixture checks failed' }
$executable = Join-Path $target 'selection-fixture.exe'
rustc @arguments -o $executable (Join-Path $PSScriptRoot 'driver.rs')
if ($LASTEXITCODE -ne 0) { throw 'fixture build failed' }
Write-Host "Selection $configuration fixture ready"

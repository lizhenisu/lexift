#Requires -Version 7.4
# Synthetic content under target only. No setup, user profile or registry access.
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if (!$IsWindows -or [IntPtr]::Size -ne 8) { throw 'Windows x64 required' }
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$parseErrors=$null
[void][Management.Automation.Language.Parser]::ParseFile((Join-Path $root 'scripts/package-windows.ps1'),[ref]$null,[ref]$parseErrors)
if ($parseErrors.Count) { throw 'package script syntax' }
Add-Type -Path (Join-Path $root 'scripts/installation/Native.cs'),(Join-Path $PSScriptRoot 'LocalPublish.cs'),(Join-Path $PSScriptRoot 'PublicationChecks.cs')
$base=Join-Path $root 'target/m7/local-publication'
if (![Lexift.Installation.Native]::Inspect($base,$true)) { [void][IO.Directory]::CreateDirectory($base) }
if (![Lexift.Installation.Native]::Inspect($base,$true)) { throw 'test directory' }
$id=[Guid]::NewGuid().ToString('N')
$trial=Join-Path $base $id
[void](New-Item -ItemType Directory -Path $trial)
Write-Output "local-publication/$id"
$count=[Lexift.Installation.PublicationChecks]::Run($trial)
if ($count -ne 16) { throw 'incomplete publication controls' }
Write-Output "Passed $count local publication checks"

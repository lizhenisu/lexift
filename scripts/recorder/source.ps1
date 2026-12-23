#Requires -Version 7.4
param([switch]$HostFixture,[switch]$Minimum,[switch]$FineLines,[switch]$Dense)
$ErrorActionPreference='Stop'
if ($env:LEXIFT_RECORDING_FIXTURE -ne 'controlled') {throw 'missing fixture guard'}
Add-Type -Path (Join-Path $PSScriptRoot 'Surface.cs') -CompilerOptions '/unsafe'
[Lexift.Recording.Surface]::Run([bool]$HostFixture,[bool]$Minimum,[bool]$FineLines,[bool]$Dense)

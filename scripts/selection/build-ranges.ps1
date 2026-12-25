#Requires -Version 7.4
# Build only the non-shipping, in-process Rich Edit controller from an x64
# Visual Studio Developer PowerShell with the Windows SDK.
[CmdletBinding()]
param()
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if (!$IsWindows -or [IntPtr]::Size -ne 8) {throw 'x64 Windows required'}
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$source=Join-Path $PSScriptRoot 'Ranges.cpp'
$build=Join-Path $root 'target/m5/selection-release'
if (![Lexift.Installation.Native]::Inspect($build,$true)) {throw 'build the selection driver first'}
$compiler=(Get-Command cl.exe -CommandType Application | Select-Object -First 1).Source
$dir=Join-Path $build ("ranges-"+[Guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $dir)
$hash=[Lexift.Installation.Native]::Hash($source)
Push-Location -LiteralPath $dir
try {
    & $compiler /nologo /std:c++20 /EHsc /permissive- /O2 /MT /utf-8 /LD /W4 /WX /external:anglebrackets /external:W0 /FoRanges.obj /FeRanges.dll $source /link /INCREMENTAL:NO user32.lib ole32.lib uuid.lib
    if ($LASTEXITCODE -or [Lexift.Installation.Native]::Hash($source) -cne $hash) {throw 'range helper build'}
    $product=Join-Path $dir 'Ranges.dll'
    $digest=[Lexift.Installation.Native]::Hash($product)
    $destination=Join-Path $build "ranges-$digest.dll"
    if (![Lexift.Installation.Native]::Inspect($destination,$false)) {[IO.File]::Copy($product,$destination,$false)}
    if ([Lexift.Installation.Native]::Hash($destination) -cne $digest) {throw 'unexpected controller'}
    [ordered]@{code=$hash;controller=$digest}|ConvertTo-Json -Compress
} finally {Pop-Location}

#Requires -Version 7.4
# Build an isolated copy so Cargo never writes a lockfile to third_party.
# The upstream focus test needs a permitted foreground transition.
using namespace Lexift.Appearance
[CmdletBinding()]
param()
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if (-not $IsWindows -or [IntPtr]::Size -ne 8) { throw 'Windows x64 required' }
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$kit = Join-Path $root 'third_party/accesskit_windows'
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$output = Join-Path $root "target/adapter/$run"
$build = Join-Path $root 'target/adapter/build'
New-Item -ItemType Directory $output | Out-Null
Write-Host "Evidence target/adapter/$run"
Copy-Item -LiteralPath (Join-Path $kit 'src') -Destination $output -Recurse
Copy-Item -LiteralPath (Join-Path $kit 'README.md') -Destination $output
$manifest = Join-Path $output 'Cargo.toml'
[IO.File]::WriteAllText($manifest, (Get-Content -Raw (Join-Path $kit 'Cargo.toml')) + "`n[workspace]`n")
$artifacts = cargo test --manifest-path $manifest --target-dir $build --lib --no-run --features retirement-stats --message-format=json -j 5 2> (Join-Path $output 'build.log')
if ($LASTEXITCODE -ne 0) { throw 'adapter test compilation failed' }
$binaries = @($artifacts | ConvertFrom-Json | Where-Object {
    $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.target.name -eq 'accesskit_windows' -and $_.executable
})
if ($binaries.Count -ne 1) { throw 'expected a single adapter test binary' }
$test = [Diagnostics.Process]::new()
$test.StartInfo.FileName = $binaries[0].executable
$test.StartInfo.ArgumentList.Add('--test-threads=1')
$test.StartInfo.UseShellExecute = $false
$test.StartInfo.CreateNoWindow = $true
$test.StartInfo.WorkingDirectory = $output
$test.StartInfo.RedirectStandardOutput = $true
$test.StartInfo.RedirectStandardError = $true
Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Desktop.cs')
$previous = [Desktop]::UsePhysicalCoordinates()
$cursor = [Desktop]::Cursor()
$started = $false
try {
    [Desktop]::Move(350,300)
    $launch=[Desktop]::PrepareLaunch()
    try {
        $started=$test.Start()
        if (-not $started) { throw 'failed to launch adapter suite' }
        [void][Desktop]::AllowSetForegroundWindow($test.Id)
    } finally { [Desktop]::Release($launch) }
    $stdout=$test.StandardOutput.ReadToEndAsync()
    $stderr=$test.StandardError.ReadToEndAsync()
    if (-not $test.WaitForExit(45000)) { throw 'adapter suite timeout' }
    $text=$stdout.GetAwaiter().GetResult()+$stderr.GetAwaiter().GetResult()
    $text.Replace($root,'<workspace>').Replace($env:USERPROFILE,'%USERPROFILE%') |
        Tee-Object -FilePath (Join-Path $output 'tests.log')
    if ($test.ExitCode -ne 0 -or $text -notmatch 'test result: ok. 11 passed') { throw 'adapter suite failed' }
} finally {
    if ($started -and -not $test.HasExited) { $test.Kill(); [void]$test.WaitForExit(3000) }
    $test.Dispose()
    [Desktop]::Move($cursor.X,$cursor.Y)
    [Desktop]::RestoreCoordinates($previous)
}

#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Windows.Automation

# Native tests only. The loopback peer accepts a known fixture credential.
# No text goes into diagnostics and the copy sink is a profile-local digest.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [ValidateSet('Manual','Panel','Source','Ime','Languages','All')][string]$Suite='All',
    [ValidateSet('zh','en')][string[]]$Languages=@('zh','en'),
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120)
)
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../context/fixture.ps1')
. (Join-Path $PSScriptRoot '../context/selection.ps1')
. (Join-Path $PSScriptRoot 'checks.ps1')
. (Join-Path $PSScriptRoot 'manual.ps1')
if ($Suite -in 'Source','All') { . (Join-Path $PSScriptRoot 'source.ps1') }
if ($Suite -in 'Ime','Languages','All') {
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -Path (Join-Path $PSScriptRoot '../native/ShellProbe.cs')
    . (Join-Path $PSScriptRoot '../appearance/edit.ps1')
    . (Join-Path $PSScriptRoot '../context/preview.ps1')
    . (Join-Path $PSScriptRoot 'input.ps1')
}
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable = [IO.Path]::GetFullPath($Binary,$root)
if (-not [IO.File]::Exists($executable) -or [IO.Path]::GetExtension($executable) -ine '.exe' -or
    -not $executable.StartsWith((Join-Path $root 'target/'),[StringComparison]::OrdinalIgnoreCase)) {
    throw 'use the isolated release under this worktree target directory'
}
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence = Join-Path $root "target/translator/$run"
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/translator/$run"
$stage = 'setup'
$lastTree = @{}
$uiaCache = New-Cache
$known = @()
$source = $null
$app = $null
$child = $null
$server = $null
$origin = $null
$previous = [Desktop]::UsePhysicalCoordinates()
$cursor = [Desktop]::Cursor()
$requests = Join-Path $evidence 'requests.jsonl'
$ownerRunning = $false
$signal = $null
try {
    $displays = @([Desktop]::Displays())
    if (-not [Lexift.Background.Source]::Free(1,32)) {throw 'Alt+Space occupied'}
    foreach ($scale in $Dpi) {if ($scale -notin $displays.Dpi) {throw 'missing display'}}
    $source = [Lexift.Background.Source]::new()
    $digest = (Get-FileHash -LiteralPath $executable).Hash
    Write-Record 'session.json' @{sha256=$digest; suite=$Suite; monitor=$Dpi; locale=$Languages; clipboard='digest'; endpoint='loopback'}
    $server = [Diagnostics.Process]::new()
    $info = $server.StartInfo
    $info.FileName=(Get-Command python -CommandType Application | Select-Object -First 1).Source
    $info.WorkingDirectory=$evidence
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.RedirectStandardInput=$true
    $info.RedirectStandardOutput=$true
    $info.RedirectStandardError=$true
    foreach ($option in '-B','-I',(Join-Path $PSScriptRoot 'fixture.py')) { $info.ArgumentList.Add($option) }
    if (-not $server.Start()) {throw 'loopback service failed'}
    $portLine = $server.StandardOutput.ReadLineAsync()
    if (-not $portLine.Wait(4000) -or $portLine.Result -notmatch '^[1-9][0-9]{2,4}$') {throw 'loopback unavailable'}
    $port = [int]$portLine.Result
    foreach ($locale in $Languages) {
        $title = if ($locale -eq 'zh') {'Lexift Next · 翻译'} else {'Lexift Next · Translation'}
        $settingsTitle = if ($locale -eq 'zh') {'Lexift Next · 设置'} else {'Lexift Next · Settings'}
        foreach ($scale in $Dpi) {
            $origin = $displays | Where-Object Dpi -eq $scale | Select-Object -First 1
            $theme = if (($scale -eq 96) -eq ($locale -eq 'zh')) {'light'} else {'dark'}
            $tag = "$locale-$scale"
            if ($Suite -in 'Manual','All') { Test-Manual }
            if ($Suite -in 'Panel','All') { Test-TranslatorPanel }
            if ($Suite -in 'Source','All') { Test-TranslatorSource }
            if ($Suite -in 'Languages','All') { Test-TranslatorLanguages }
            if ($Suite -in 'Ime','All' -and $locale -eq 'zh') { Test-TranslatorIme }
            Write-Host "Passed $tag $Suite"
        }
    }
    Write-Record 'result.json' @{status='passed'; count=(Get-RequestCount)}
} catch {
    $trace = @($_.ScriptStackTrace -split "`n" | ForEach-Object {if ($_ -match '([a-z0-9_-]+\.ps1): line (\d+)') { "$($Matches[1])@$($Matches[2])" }})
    $failure = @{stage=$stage; sites=$trace; status='failed'; controls=@($lastTree.Keys); error=$_.Exception.GetBaseException().GetType().Name}
    if ($null -ne $app) {
        if ($app.HasExited) {
            $failure.code = $app.ExitCode
            if ($app.FixtureError.Result -match '([a-z_0-9]+\.rs:\d+:\d+)') { $failure.panic = $Matches[1] }
        } else {
            try {
                $front=[Desktop]::GetForegroundWindow()
                if ([Desktop]::Owned($app.Id,$front) -and [Desktop]::Find($app.Id,$title) -eq $front) {
                    Save-Client $front 'failure' | Out-Null
                }
            } catch {}
        }
    }
    Write-Record 'result.json' $failure
    throw "Translation test failed at $stage ($trace)"
} finally {
    try {
        if ($null -ne $app) {
            if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(3000) }
            $app.Dispose()
        }
        if ($null -ne $signal) { [void]$signal.Set(); $signal.Dispose() }
        if ($null -ne $child) {
            if ($ownerRunning -and -not $child.WaitForExit(2500)) { $child.Kill(); [void]$child.WaitForExit(1500) }
            $child.Dispose()
        }
        if ($null -ne $server) {
            if (-not $server.HasExited) {
                $server.StandardInput.Close()
                if (-not $server.WaitForExit(2000)) { $server.Kill(); [void]$server.WaitForExit(1500) }
            }
            $server.Dispose()
        }
    } finally {
        if ($null -ne $source) { $source.Dispose() }
        [Desktop]::Move($cursor.X,$cursor.Y)
        [Desktop]::RestoreCoordinates($previous)
    }
}

#Requires -Version 7.4
using namespace System.Windows.Automation

[CmdletBinding()]
param(
    [string]$Binary='target/m8/lexift-next-native.exe',
    [ValidateSet('en','zh')][string[]]$Languages=@('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../context/preview.ps1')
. (Join-Path $PSScriptRoot 'interaction.ps1')
. (Join-Path $PSScriptRoot 'scenario.ps1')
. (Join-Path $PSScriptRoot '../translator/checks.ps1')
. (Join-Path $PSScriptRoot 'translate.ps1')
$fixture=Join-Path $PSScriptRoot 'fixture.py'
python -I -B $fixture --check
if ($LASTEXITCODE) { throw 'fixture negative controls failed' }
if ($Check) { Write-Host 'Offline helper and probe contract checks passed'; return }

$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable=[IO.Path]::GetFullPath($Binary,$root)
if (-not [IO.File]::Exists($executable) -or [IO.Path]::GetExtension($executable) -ine '.exe' -or
    -not $executable.StartsWith((Join-Path $root 'target/'),[StringComparison]::OrdinalIgnoreCase)) {
    throw 'native-tests binary under target required'
}
$run=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $root "target/m8/services/$run"
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/m8/services/$run"
$hash=(Get-FileHash -LiteralPath $executable).Hash
$probeKey='controlled-key-'+[Guid]::NewGuid().ToString('N')
$probeHeader='controlled-header-'+[Guid]::NewGuid().ToString('N')
$observed=@()
$stage='preflight'
$cursor=$null
$app=$null
$source=$null
$server=$null
$profiles=0
$uiaCache=New-Cache
$serviceCache=New-Cache
foreach ($prop in [System.Windows.Automation.AutomationElement]::HelpTextProperty,
    [System.Windows.Automation.AutomationElement]::ItemStatusProperty,[System.Windows.Automation.ValuePattern]::ValueProperty) {
    $serviceCache.Add($prop)
}
$previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
try {
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    foreach ($requestedDpi in $Dpi) {
        if ($displays.Dpi -notcontains $requestedDpi) { throw 'display unavailable' }
    }
    if (-not [Lexift.Background.Source]::Free(1,32)) { throw 'Alt+Space unavailable' }
    $source=[Lexift.Background.Source]::new()
    $server=[Diagnostics.Process]::new()
    $server.StartInfo.FileName=(Get-Command python -CommandType Application | Select-Object -First 1).Source
    foreach ($arg in '-I','-B',$fixture,'--serve') { $server.StartInfo.ArgumentList.Add($arg) }
    $server.StartInfo.UseShellExecute=$false
    $server.StartInfo.CreateNoWindow=$true
    $server.StartInfo.WindowStyle='Hidden'
    $server.StartInfo.RedirectStandardInput=$true
    $server.StartInfo.RedirectStandardOutput=$true
    $server.StartInfo.RedirectStandardError=$true
    if (-not $server.Start()) { throw 'fixture start' }
    $line=$server.StandardOutput.ReadLineAsync()
    if (-not $line.Wait(3000) -or $line.Result -notmatch '^\d{1,5}$') { throw 'loopback port' }
    $port=[int]$line.Result
    if ($port -lt 1 -or $port -gt 65535) { throw 'invalid port' }
    Write-Record 'session.json' @{
        release_sha256=$hash; locales=$Languages; dpi=$Dpi; isolated=$true; network='loopback'
        system_clipboard=$false; actual_credentials=$false
    }
    foreach ($locale in $Languages) {
        foreach ($requestedDpi in $Dpi) {
            Set-TestProfile "services$locale$requestedDpi"
            if (Test-Path -LiteralPath $directory) { throw 'profile collision' }
            if ((Get-FileHash -LiteralPath $executable).Hash -cne $hash) { throw 'binary changed' }
            Test-ServicePage
            ++$profiles
            Write-Host "Passed $locale $requestedDpi DPI"
        }
    }
    $stats=Invoke-Fixture stats
    Write-Record 'result.json' @{status='passed'; profiles=$profiles; counts=$stats}
} catch {
    $sites=@($_.ScriptStackTrace -split '\r?\n' | ForEach-Object {
        if ($_ -match '([a-zA-Z0-9_-]+\.ps1): line (\d+)') { "$($Matches[1])@$($Matches[2])" }
    })
    Write-Record 'result.json' @{
        status='failed'; stage=$stage; controls=$observed; sites=$sites; line=$_.InvocationInfo.ScriptLineNumber
        error=$_.Exception.GetBaseException().GetType().Name
    }
    throw "Service test failed at $stage"
} finally {
    try {
        if ($null -ne $app) {
            if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(3000) }
            $app.Dispose()
        }
        if ($null -ne $server) {
            if (-not $server.HasExited) {
                $server.StandardInput.WriteLine('quit')
                $server.StandardInput.Close()
                if (-not $server.WaitForExit(3200)) { $server.Kill(); [void]$server.WaitForExit(1500) }
            }
            $server.Dispose()
        }
    } finally {
        if ($null -ne $source) { $source.Dispose() }
        if ($null -ne $cursor) { [Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y) }
        [Lexift.Appearance.Desktop]::RestoreCoordinates($previous)
    }
}

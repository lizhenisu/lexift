#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.TrayTest

[CmdletBinding()]
param(
    [string]$Binary = 'target/release/lexift-next.exe',
    [ValidateSet('en','zh')][string[]]$Languages = @('en','zh'),
    [ValidateRange(1,100)][int]$Rounds = 1,
    [switch]$Conflict,
    [switch]$AlternateKey,
    [switch]$ExerciseKeys,
    [ValidateRange(0,100)][int]$StressCycles=0
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or [IntPtr]::Size -ne 8) { throw '64-bit Windows required' }
if ($AlternateKey -and -not $Conflict) { throw 'AlternateKey requires Conflict' }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase, System.Drawing.Common
Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Desktop.cs'),
    (Join-Path $PSScriptRoot '../background/Entry.cs'),
    (Join-Path $PSScriptRoot '../appearance/Pixels.cs'), (Join-Path $PSScriptRoot 'TrayProbe.cs')
. (Join-Path $PSScriptRoot '../appearance/automation.ps1')
. (Join-Path $PSScriptRoot 'notification.ps1')
. (Join-Path $PSScriptRoot 'menu.ps1')
. (Join-Path $PSScriptRoot 'conflict.ps1')
. (Join-Path $PSScriptRoot 'guide.ps1')
. (Join-Path $PSScriptRoot 'scenario.ps1')
. (Join-Path $PSScriptRoot 'keys.ps1')

$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable = [IO.Path]::GetFullPath($Binary, $root)
$relative = [IO.Path]::GetRelativePath($root, $executable).Replace('\','/')
if ($relative -cnotmatch '^target/(?:release|m[3-9]|m1[0-6])/lexift-next(?:-native|-round[0-9]+)?\.exe$' -or
    -not [IO.File]::Exists($executable)) { throw 'expected a workspace native-tests release executable' }
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence = Join-Path $root "target/tray/$run"
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/tray/$run"
$uiaCache = New-Cache
$script:lastTree = @{}
$script:app = $null
$script:reserved = $false
$script:stage = 'session'
$script:tipImages = 0
$script:captureTrayMenus=$true
$script:trayOpened=[IntPtr]::Zero
$script:guideImages = 0
$completed = 0
$previous = [Desktop]::UsePhysicalCoordinates()
$cursor = [Desktop]::Cursor()
$source = $null
try {
    $source = [Lexift.Background.Source]::new()
    Write-Record 'session.json' ([ordered]@{
        release_sha256 = (Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash
        os = [Environment]::OSVersion.Version.Build
        languages = $Languages
        rounds = $Rounds
        conflict = $Conflict.IsPresent
        alternate_key = $AlternateKey.IsPresent
    })
    foreach ($locale in $Languages) {
        $script:stage = 'profile'
        $round = 0
        $profileId = 'tray' + [Guid]::NewGuid().ToString('N')
        $profileDir = Join-Path $root "target/m3/profiles/$profileId"
        if (Test-Path -LiteralPath $profileDir) { throw 'test profile already exists' }
        $settingsTitle = if ($locale -eq 'zh') { 'Lexift Next · 设置' } else { 'Lexift Next · Settings' }
        $script:shortcut = 'Alt+Space'
        $script:hotkeyActive = $false
        $script:trayHost = [IntPtr]::Zero
        $clock = [Diagnostics.Stopwatch]::StartNew()
        if ($Conflict) { Start-Conflict }
        if(!$Conflict){
            New-Item -ItemType Directory -Path $profileDir|Out-Null
            $preference=if($locale -eq 'en'){'dark'}else{'light'}
            $config=(New-ConflictConfig $locale $shortcut).Replace('theme = "system"',('theme = "'+$preference+'"'))
            [IO.File]::WriteAllText((Join-Path $profileDir 'config.toml'),$config)
            [IO.File]::WriteAllText((Join-Path $profileDir 'context'),'empty')
        }
        Start-Background
        foreach ($round in 1..$Rounds) {
            Test-TrayRound
            $completed++
        }
        if($ExerciseKeys){Test-TrayKeys}
        if($StressCycles -gt 0){Test-TrayStress $StressCycles}
        Stop-Background
        Close-TrayOverflow $trayOpened
        $script:trayOpened=[IntPtr]::Zero
        $app.Dispose()
        $script:app = $null
    }
    $result = [ordered]@{
        status = 'passed'
        conflict = $Conflict.IsPresent
        languages = $Languages
        completed = $completed
        tip_images = $tipImages
        guide_images = $guideImages
        visual_review = 'separate'
    }
    Write-Record 'result.json' $result
    $result | ConvertTo-Json
} catch {
    $failure = $_.Exception.GetBaseException()
    $reason = $failure.Message
    if ($reason -notmatch '^[a-zA-Z0-9 _-]{1,90}$') { $reason = $failure.GetType().Name }
    Write-Record 'failure.json' ([ordered]@{
        stage = $stage
        line = $_.InvocationInfo.ScriptLineNumber
        reason = $reason
        completed = $completed
    })
    throw "Tray test failed at $stage, $reason"
} finally {
    try {
        Stop-Conflict
    } finally {
        try {
            if ($null -ne $app) {
                # Only this script's own failed test process is eligible for forced cleanup.
                if (-not $app.HasExited) {
                    $app.Kill()
                    [void]$app.WaitForExit(3000)
                }
                $app.Dispose()
            }
        } finally {
            try { Close-TrayOverflow $trayOpened }
            finally {
                if ($null -ne $source) { $source.Dispose() }
                [Desktop]::Move($cursor.X, $cursor.Y)
                [Desktop]::RestoreCoordinates($previous)
            }
        }
    }
}

#Requires -Version 7.4
#Requires -PSEdition Core
<#
.SYNOPSIS
Run bounded clipboard checks. Controlled is the offline default.
.DESCRIPTION
Controlled runs parser, in-process store, and private Win32 resource tests.
Preflight creates an isolated station and verifies the child attachment only.
Isolated runs the real clipboard suite only in a freshly verified station.
Only Live opens the interactive clipboard. Run once only with express
authorization and exclusive use of the desktop for the entire session.
#>
[CmdletBinding()]
param(
    [ValidateSet('Controlled','Preflight','Isolated','Live')][string]$Mode='Controlled',
    [string]$Binary='target/m6/lexift-next-native.exe'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if (-not $IsWindows) { throw 'This suite requires Windows.' }
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
if ($Mode -eq 'Live') {
    $Binary = [IO.Path]::GetFullPath($Binary, $root)
    $action = Join-Path $root 'scripts/context/live.ps1'
    if (-not [IO.File]::Exists($Binary) -or -not [IO.File]::Exists($action)) {
        throw 'A native test binary and the live panel fixture are required before backup.'
    }
    . (Join-Path $PSScriptRoot 'live.ps1')
    Assert-LexiftLiveBinary $Binary
    . $action
    if (-not (Get-Command Invoke-LivePanel -CommandType Function -ErrorAction SilentlyContinue)) {
        throw 'Live panel fixture was not loaded.'
    }
    Invoke-LexiftLiveClipboard -Action {
        param($guard)
        Invoke-LivePanel $guard $Binary
        $completed = (Get-LexiftLiveState $guard).Report.completed
        foreach ($case in @('verify image','verify text','verify-restored','verify-write text',
            'verify-write trim','verify-write selection')) {
            if ($case -cnotin $completed) { throw 'Missing live panel verification.' }
        }
    }
    return
}
$stamp = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence = Join-Path $root "target/m5/clipboard-$stamp"
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/m5/clipboard-$stamp"

function Invoke-ClipboardCase {
    param([ValidateSet('Controlled','Preflight','Isolated')][string]$Case)
    $path = Join-Path $evidence "$Case.log"
    $flags = @('test','--locked','--release','-p','lexift-platform','--features','native-tests',
        '--target-dir','target/platform-check','--lib')
    if ($Case -eq 'Controlled') {
        $flags += @('clipboard::','--','--test-threads=1')
    } else {
        $test = if ($Case -eq 'Preflight') { 'isolated_station_preflight' } else { 'isolated_station_clipboard' }
        $flags += @("clipboard::windows::native::$test",'--','--ignored','--exact','--test-threads=1','--nocapture')
    }
    cargo @flags 2>&1 | ForEach-Object {
        $_.ToString().Replace($root,'<workspace>').Replace($env:USERPROFILE,'%USERPROFILE%')
    } | Tee-Object -FilePath $path | Out-Host
    $code = $LASTEXITCODE
    $log = Get-Content -LiteralPath $path -Raw
    if ($code -ne 0) {
        if ($Case -eq 'Preflight' -and $log -match 'fresh generated station refused: Some\((5|183|1314)\)|named station refused: Some\(183\)' -and
            $log -notmatch 'clipboard-station [a-f0-9]{32}') {
            $script:status = 'environment-unavailable'
            throw 'Windows refused a fresh private window station. No clipboard calls were made.'
        }
        throw "Clipboard suite failed in $Case"
    }
    if ($Case -eq 'Controlled') {
        $counts = [ordered]@{}
        $minimum = [ordered]@{'image::tests::'=5; 'windows::tests::fake_'=13; 'windows::tests::native_'=3;
            'windows::live::witness::native_'=1; 'windows::live::shared::native_'=1}
        foreach ($group in $minimum.Keys) {
            $count = [regex]::Matches($log,('test clipboard::' + $group + '[a-z0-9_]+ \.\.\. ok')).Count
            if ($count -lt $minimum[$group]) { throw "Insufficient passing tests for $group" }
            $counts[$group] = $count
        }
        if ($log -match 'test clipboard::windows::(native::[a-z0-9_]+|live::guardian::authorized_live) \.\.\. ok') {
            throw 'Unexpected interactive API test in the controlled suite.'
        }
        $script:report.controlled = $counts
        return
    }
    if ($log -notmatch 'test result: ok\. 1 passed; 0 failed;' -or
        $log -notmatch 'clipboard-station ([a-f0-9]{32})') { throw 'Missing station transcript' }
    $nonce = $Matches[1]
    $source = Join-Path $root "target/m5/clipboard-$nonce.jsonl"
    $events = @(Get-Content -LiteralPath $source | ConvertFrom-Json | ForEach-Object { $_.step })
    $required = @('fresh-private-station','verified-attachment')
    if ($Case -eq 'Isolated') {
        $required += @('real-busy-and-read-retry','real-edit-copy-restore-and-paste','empty-restored',
            'unicode-file-list-restored','png-and-v5-pixels-restored','unknown-and-sensitive-preserved','delayed-backup-rejected',
            'competing-process-copied','competing-process-preserved','native-cases-complete')
    }
    $required += 'worker-exit'
    if (($events -join '|') -cne ($required -join '|')) { throw 'Incomplete or out-of-order stage evidence' }
    $script:report[$Case] = $events
}

$script:status = 'failed'
$script:report = [ordered]@{requested=$Mode; interactive_clipboard=$false; isolated_attempted=$false; real_clipboard_verified=$false}
Push-Location -LiteralPath $root
try {
    if ($Mode -eq 'Controlled') {
        Invoke-ClipboardCase Controlled
        & (Join-Path $PSScriptRoot 'protocol.ps1') | Out-Host
        $script:report.in_memory_protocol = 'passed'
    } else {
        Invoke-ClipboardCase Preflight
        if ($Mode -eq 'Isolated') {
            $script:report.isolated_attempted = $true
            Invoke-ClipboardCase Isolated
            $script:report.real_clipboard_verified = $true
        }
    }
    $script:status = 'passed'
} finally {
    Pop-Location
    $script:report.status = $status
    $script:report | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $evidence 'result.json')
}
Write-Output "Clipboard $Mode passed."

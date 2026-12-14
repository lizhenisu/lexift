#Requires -Version 7.4
<#
.SYNOPSIS
    Rechecks a completed native run, its PNGs and private SQLite schema offline.
.EXAMPLE
    pwsh -NoProfile -File scripts/export/check.ps1 -Run 20261214T000000.0000000Z
#>
[CmdletBinding()]
param([Parameter(Mandatory)][ValidatePattern('^\d{8}T\d{6}\.\d{7}Z$')][string]$Run)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$folder = Join-Path $root "target/m6/verification/$Run"
$session = Get-Content -LiteralPath (Join-Path $folder 'session.json') -Raw | ConvertFrom-Json
$result = Get-Content -LiteralPath (Join-Path $folder 'result.json') -Raw | ConvertFrom-Json
$profiles = @(Get-Content -LiteralPath (Join-Path $folder 'profiles.jsonl') | ConvertFrom-Json)
$checks = @(Get-Content -LiteralPath (Join-Path $folder 'checks.jsonl') | ConvertFrom-Json)
if ($result.status -ne 'passed' -or -not $result.released -or $result.profiles -ne $profiles.Count -or
    $profiles.Count -ne $session.languages.Count * $session.dpis.Count -or -not $session.synthetic -or
    $session.system_clipboard -or $session.quick -ne $result.quick) { throw 'incomplete suite' }
$files = @('Lexift.png')
$required = @('image/cancelled','default/decode')
$dialogs = 2
$commands = @('context.preview','image.save-png','app.quit')
$late = $session.PSObject.Properties['late'] -and $session.late
$pending = $session.PSObject.Properties['pending'] -and $session.pending
if ($late) {
    $dialogs = 1
    $commands = @('image.save-png','app.quit')
    $required = @('late-image/only-image','late-image/selected-before-text','late-image/selected-after-text',
        'late-image/decode','database/late-image')
} elseif ($pending) {
    $dialogs = 3
    $required = @('default/decode','overwrite/dismiss/buttons','image/recent-preview','image/reopened')
    if ($session.PSObject.Properties['pending_external'] -and $session.pending_external) {
        $dialogs = 4
        $required += 'overwrite/external/buttons'
    }
} elseif (-not $result.quick) {
    $dialogs = 12
    $files += @('图片 示例.PNG','未命名 图片.png')
    $required += @('image/extension/cancelled','image/scope/cancelled','image/declined',
        'image/conflict','image/locked','retry/decode','unicode/decode',
        'suffix/decode','dismiss/hotkey','image/recent-preview','external/cancel')
}
foreach ($profile in $profiles) {
    if ($profile.id -cnotmatch '^exp(en|zh)(96|120)-[a-f0-9]{32}$') { throw 'invalid profile id' }
    $language = $Matches[1]
    $dpi = [int]$Matches[2]
    $cases = @($checks | Where-Object {
        $_.PSObject.Properties['locale'] -and $_.PSObject.Properties['dpi'] -and
        $_.locale -ceq $language -and $_.dpi -eq $dpi
    })
    foreach ($case in $required) {
        if (@($cases | Where-Object test -ceq $case).Count -ne 1) { throw 'missing evidence' }
    }
    if ($late) {
        $before = $cases | Where-Object test -ceq 'late-image/selected-before-text'
        $after = $cases | Where-Object test -ceq 'late-image/selected-after-text'
        if ($before.from_hotkey_ms -ge 700 -or $after.from_hotkey_ms -lt 700 -or
            $before.verified.rows -contains 'selection-context.preview' -or
            $after.verified.rows -notcontains 'selection-context.preview' -or
            $before.verified.selected -join ',' -cne 'clipboard-image.save-png' -or
            $after.verified.selected -join ',' -cne 'clipboard-image.save-png') { throw 'late selection' }
    }
    if ($pending) {
        foreach ($cancel in ($cases | Where-Object test -clike 'overwrite/*/buttons')) {
            if (-not $cancel.nested -or -not $cancel.cancelled -or $cancel.closed_ms -gt 1800) {
                throw 'nested cancellation'
            }
        }
    }
    if (-not $late -and -not $pending -and -not $result.quick -and
        -not [IO.File]::Exists((Join-Path $folder "$language-$dpi-locked.png"))) { throw 'missing screenshot' }
    $windows = @($cases | Where-Object { $_.test.EndsWith('/default') })
    if ($windows.Count -ne $dialogs) { throw 'incorrect dialog count' }
    foreach ($window in $windows) {
        if ($window.dialog_dpi -ne $dpi -or -not $window.modal -or -not $window.owned -or
            -not $window.default_png) { throw 'native dialog ownership or display' }
    }
    foreach ($case in ($cases | Where-Object { $_.test.EndsWith('/decode') })) {
        if (-not $case.tip -or -not $case.source_focus -or
            $case.decoded.rgba_sha256 -cne 'eb110ece983a4e86a61858e227376ccefcc01705abf0353f5d9c5627061fa227') {
            throw 'missing decode evidence'
        }
    }
    foreach ($name in $files) {
        $null = python -I -B (Join-Path $PSScriptRoot 'verify.py') $profile.id $name
        if ($LASTEXITCODE) { throw 'output no longer matches the fixture' }
    }
    $database = Join-Path $root "target/m3/profiles/$($profile.id)/recent.sqlite3"
    $history = Join-Path $PSScriptRoot '../background/check-history.py'
    $null = python -I -B $history $database @commands 2>&1
    if ($LASTEXITCODE) { throw 'recent command schema or timestamps' }
    Write-Host "Verified $language $dpi DPI, $dialogs owned dialogs, original RGBA and private history"
}

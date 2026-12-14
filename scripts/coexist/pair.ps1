using namespace Lexift.Appearance

function Compare-Configuration {
    param([string]$Marker,[switch]$BeforeChange,[switch]$AfterChange)
    $script:stage = 'check-config'
    $old = Get-PairHash $oldConfiguration
    $next = Get-PairHash $configuration
    if ($old -ne $oldInitial -or $next -eq $old) { throw 'legacy settings modified or shared' }
    if ($BeforeChange -and $next -ne $nextInitial) { throw 'next settings changed before edit' }
    if ($AfterChange -and $next -eq $nextInitial) { throw 'missing next settings edit' }
    if (-not [IO.File]::Exists((Join-Path $directory 'context')) -or
        [IO.File]::ReadAllText((Join-Path $directory 'context')) -cne 'empty') {
        throw 'unexpected next test profile'
    }
    if ([IO.File]::Exists((Join-Path $oldDirectory 'recent.sqlite3')) -or
        [IO.File]::Exists((Join-Path $oldDirectory 'ready')) -or
        [IO.File]::Exists((Join-Path $directory 'permit'))) { throw 'unexpected shared product files' }
    Write-Step $Marker @{legacy_sha256=$old; next_sha256=$next; distinct=$true}
}

function Get-NextSnapshot {
    $script:stage = 'next-snapshot'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ([IO.File]::Exists($nextHistory) -and -not [IO.File]::Exists("$nextHistory-journal")) {
            $history = Get-PairHash $nextHistory
            [Threading.Thread]::Sleep(120)
            if ($history -eq (Get-PairHash $nextHistory) -and -not [IO.File]::Exists("$nextHistory-journal")) {
                return @{preferences=(Get-PairHash $configuration); history=$history}
            }
        }
        [Threading.Thread]::Sleep(50)
    } while ($timer.ElapsedMilliseconds -lt 3600)
    throw 'next history unavailable'
}

function Assert-Snapshot {
    param([hashtable]$Before,[string]$Marker)
    $after = Get-NextSnapshot
    if ($after.history -ne $Before.history -or $after.preferences -ne $Before.preferences) {
        throw 'unexpected change to next history or settings'
    }
    Write-Step $Marker @{next_unchanged=$true; settings_sha256=$after.preferences; history_sha256=$after.history}
}

function Test-SharedDesktop {
    Assert-BothBackground
    Compare-Configuration 'independent-start' -BeforeChange
    if ($order -eq 'old-first') {
        Test-Duplicate legacy
        Test-Duplicate next
        # The old key must still work during the next registration failure.
        Test-LegacyKey
        Set-NextKey 'Ctrl+F9' -Collision
    } else {
        Test-Duplicate next
        Test-Duplicate legacy
    }
    Test-NextPanel -Mouse
    Test-NextPanel -ChangeTheme
    Compare-Configuration 'next-preferences-changed' -AfterChange
    $before = Get-NextSnapshot
    Test-LegacyWindows
    Test-LegacyKey
    Assert-Snapshot $before 'legacy-operations'
    Compare-Configuration 'legacy-preferences-stable' -AfterChange
    Assert-BothBackground
}

function Invoke-OldFirst {
    Start-OldProcess
    $oldInitial = Get-PairHash $oldConfiguration
    Wait-KeyState 65 $false
    Start-NextProcess -Collision
    Test-SharedDesktop
    Stop-NextProcess
    $before = Get-NextSnapshot
    Test-LegacyKey
    Assert-Snapshot $before 'old-survived-next-exit'
    Start-NextProcess
    Test-NextPanel
    Test-LegacyKey
    Assert-Snapshot $before 'next-restart'
    Wait-TestValue 'hotkey = "Ctrl\+F9"'
    Assert-BothBackground
    Stop-NextProcess
    Stop-OldProcess
    Compare-Configuration 'normal-exit' -AfterChange
}

function Invoke-NextFirst {
    Start-NextProcess
    Wait-KeyState 32 $false
    Start-OldProcess
    $oldInitial = Get-PairHash $oldConfiguration
    Test-SharedDesktop
    $before = Get-NextSnapshot
    Stop-OldProcess
    Test-NextPanel
    Assert-Snapshot $before 'next-survived-old-exit'
    # Reverse the ownership. The same legacy binary now has its key denied.
    Set-NextKey 'Alt+A'
    $before = Get-NextSnapshot
    Start-OldProcess -Collision
    Test-NextPanel
    Invoke-LegacyMenu Settings
    $settings = Wait-LegacyWindow Settings
    Close-PairOverflow
    $bounds = [Desktop]::Client($legacy.Id,$settings)
    $other = [Desktop]::Displays() | Where-Object { -not $_.Work.Overlaps($bounds) } | Select-Object -First 1
    if ($null -ne $other) {
        [Desktop]::Place($legacy.Id,$settings,$other,870,730)
        [Threading.Thread]::Sleep(300)
        Write-Step 'legacy-cross-display' @{dpi=[Desktop]::GetDpiForWindow($settings)}
    }
    Save-LegacyClient $settings 'Settings'
    [Desktop]::Close($legacy.Id,$settings)
    Wait-LegacyWindow Settings -Closed
    Close-PairOverflow
    Assert-Snapshot $before 'legacy-conflict-tray'
    Assert-BothBackground
    Stop-NextProcess
    $before = Get-NextSnapshot
    Stop-OldProcess
    Start-OldProcess
    Test-LegacyKey
    Stop-OldProcess
    Assert-Snapshot $before 'legacy-registration-restored'
    Compare-Configuration 'reverse-normal-exit' -AfterChange
    Wait-TestValue 'hotkey = "Alt\+A"'
}

function Test-Pair {
    foreach ($name in 'Alt+A','Ctrl+F9','Alt+Space') { Assert-KeyFree $name }
    Initialize-Pair
    $client = [Desktop]::Client($PID,$source.Window)
    [Desktop]::Move(($client.Left+35),($client.Top+25))
    if ($order -eq 'old-first') { Invoke-OldFirst } else { Invoke-NextFirst }
    foreach ($name in 'Alt+A','Ctrl+F9','Alt+Space') { Assert-KeyFree $name }
    $script:stage = 'after-exit-database'
    $previous = $env:TEMP
    $previousTmp = $env:TMP
    try {
        $env:TEMP = $oldDirectory
        $env:TMP = $oldDirectory
        $report = & python -I -B (Join-Path $PSScriptRoot 'assertions.py') $pairId $shortcut
        if ($LASTEXITCODE -ne 0) { throw 'isolated configuration verification failed' }
        Write-Step 'offline-check' ($report | ConvertFrom-Json -AsHashtable)
    } finally {
        $env:TEMP = $previous
        $env:TMP = $previousTmp
    }
    Write-Step 'completed' @{all_keys_released=$true; native=$true; formal_install=$false}
}

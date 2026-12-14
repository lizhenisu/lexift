using namespace Lexift.TrayTest

function Get-TestKeys {
    [pscustomobject]@{ Name = 'Alt+Space'; Modifiers = 1; Key = 0x20 }
    foreach ($number in 24..20) {
        [pscustomobject]@{ Name = "Ctrl+Alt+Shift+F$number"; Modifiers = 7; Key = 0x6f + $number }
    }
}

function New-ConflictConfig {
    param([string]$Locale, [string]$Key)
    $lang = if ($Locale -eq 'zh') { 'zh-CN' } else { 'en' }
    return @"
version = 1
language = "$lang"
theme = "system"
accent = "lavender"
hotkey = "$Key"
first_tip_shown = false
show_recent = true
recent_limit = 5
"@
}

function Start-Conflict {
    $script:stage = 'reserve-hotkey'
    foreach ($key in Get-TestKeys) {
        if ($AlternateKey -and $key.Name -ceq 'Alt+Space') { continue }
        if (-not [TrayProbe]::TryReserve($key.Modifiers, $key.Key)) { continue }
        $script:reserved = $true
        $script:binding = $key
        $script:shortcut = $key.Name
        if ($key.Name -cne 'Alt+Space') {
            # Use only a fresh isolated config and an unclaimed alternative.
            New-Item -ItemType Directory -Path $profileDir | Out-Null
            $content = New-ConflictConfig $locale $key.Name
            [IO.File]::WriteAllText((Join-Path $profileDir 'config.toml'), $content)
        }
        Write-Step 'reserved' @{ shortcut = $key.Name }
        return
    }
    throw 'no available conflict fixture'
}

function Stop-Conflict {
    if ($reserved) {
        [TrayProbe]::ReleaseReservation()
        $script:reserved = $false
    }
}

function Test-Recovery {
    param([IntPtr]$Window)
    $script:stage = 'open-shortcuts'
    Invoke-Control $Window 'nav-shortcuts'
    $script:stage = 'conflict-status'
    $tree = Wait-Controls $Window @('shortcut-current', 'shortcut-error', 'shortcut-retry')
    $expected = if ($locale -eq 'zh') { '快捷键已被占用。请录制其他组合，或释放后重试。' }
        else { 'Shortcut in use. Record another one or free it and try again.' }
    if ($tree['shortcut-error'].name -cne $expected -or $tree.ContainsKey('tray-error')) {
        throw 'incorrect conflict state'
    }
    Write-Step 'shortcut-error' @{ conflict = $true; retry = $tree['shortcut-retry'].enabled }
    $script:stage = 'retry'
    Stop-Conflict
    Invoke-Control $Window 'shortcut-retry'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $active = if ($locale -eq 'zh') { '当前快捷键' } else { 'Current shortcut' }
    do {
        $tree = Wait-Controls $Window @('shortcut-current', 'shortcut-record')
        if ($tree['shortcut-current'].name -ceq $active -and $tree['shortcut-record'].enabled -and
            -not $tree.ContainsKey('shortcut-error') -and -not $tree.ContainsKey('tray-error') -and
            -not $tree.ContainsKey('shortcut-retry')) {
            $script:stage = 'check-native-binding'
            if ([TrayProbe]::TryReserve($binding.Modifiers, $binding.Key)) {
                [TrayProbe]::ReleaseReservation()
                throw 'active shortcut not registered'
            }
            $script:hotkeyActive = $true
            Write-Step 'recovered' @{ shortcut = $shortcut; retryMs = $timer.ElapsedMilliseconds }
            return
        }
        [Threading.Thread]::Sleep(35)
    } while ($timer.ElapsedMilliseconds -lt 5000)
    throw 'shortcut did not recover'
}

function Test-Released {
    $script:stage = 'check-hotkey-release'
    if (-not [TrayProbe]::TryReserve($binding.Modifiers, $binding.Key)) { throw 'shortcut not released' }
    [TrayProbe]::ReleaseReservation()
    Write-Step 'released' @{ shortcut = $shortcut }
}

using namespace Lexift.Appearance
using namespace Lexift.Background

# The ambient conflict case never sends Alt+1 or Alt+A. A dedicated
# temporary profile remaps only the configurable annotation shortcut.
function New-TestBindings([switch]$BusyBindings,[switch]$BusyAnnotation) {
    if ($BusyAnnotation) {
        if ($BusyBindings) {throw 'one external key set is required'}
        return [pscustomobject]@{annotation=118;chord='Alt+F7';external=@(65);required=@(32,49,83,84,88,118)}
    }
    if ($BusyBindings) {
        return [pscustomobject]@{annotation=118;chord='Alt+F7';external=@(49,65);required=@(32,83,84,88,118)}
    }
    return [pscustomobject]@{annotation=65;chord='Alt+A';external=@();required=@(32,49,65,83,84,88)}
}

function Assert-ExternalBindings($Bindings) {
    foreach ($code in $Bindings.external) {
        if ([Source]::Free(1,$code)) {throw 'external shortcut changed'}
    }
}

function Assert-TestBindings($Bindings) {
    Assert-ExternalBindings $Bindings
    foreach ($code in $Bindings.required) {
        if (![Source]::Free(1,$code)) {throw "required shortcut unavailable ($code)"}
    }
}

function Set-TestProfile {
    param([string]$Label)
    $script:identity = "$Label-$([Guid]::NewGuid().ToString('N'))"
    $script:directory = Join-Path $root "target/m3/profiles/$identity"
    $script:configuration = Join-Path $directory 'config.toml'
    Write-Record 'profiles.jsonl' @{name=$Label; id=$identity}
}

function Set-TestFocus {
    $launch = [Desktop]::PrepareLaunch()
    try {
        if (-not $source.Active()) { throw 'source did not activate' }
    } finally { [Desktop]::Release($launch) }
    Wait-TestFocus
}

function Wait-TestFocus {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::GetForegroundWindow() -ne $source.Window) {
        if ($timer.ElapsedMilliseconds -ge 1600) { throw 'controlled source lost focus' }
        [Threading.Thread]::Sleep(15)
    }
}

function New-Launch {
    param([string[]]$Options)
    $proc = [Diagnostics.Process]::new()
    $start = $proc.StartInfo
    $start.FileName = $executable
    $start.WorkingDirectory = $evidence
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $start.RedirectStandardError = $true
    $start.ArgumentList.Add('--test-profile')
    $start.ArgumentList.Add($identity)
    foreach ($option in $Options) { $start.ArgumentList.Add($option) }
    if (-not $proc.Start()) { throw 'test launch failed' }
    $stderr = $proc.StandardError.ReadToEndAsync()
    Add-Member -InputObject $proc -NotePropertyName FixtureError -NotePropertyValue $stderr
    [void][Desktop]::AllowSetForegroundWindow($proc.Id)
    return $proc
}

function Start-Background {
    param([string]$Language='zh', [switch]$NoTray, [switch]$Settings, [switch]$NoHost)
    if ($null -ne $script:app) { throw 'previous process still owned' }
    Set-TestFocus
    $script:settingsTitle = if ($Language -eq 'zh') { 'Lexift Next · 设置' } else { 'Lexift Next · Settings' }
    $options = @("--$Language")
    if ($Settings) { $options += '--settings' }
    if ($NoTray) { $options += '--test-fail-tray' }
    if ($NoHost) { $options += '--test-fail-host' }
    $script:startTimer = [Diagnostics.Stopwatch]::StartNew()
    $script:app = New-Launch $options
}

function Confirm-Exit {
    if (-not $app.WaitForExit(5000)) { throw 'shutdown did not finish' }
    if ($app.ExitCode -ne 0) { throw "shutdown code $($app.ExitCode)" }
    $app.Dispose()
    $script:app = $null
}

function Assert-Independent {
    param([IntPtr]$Expected)
    $duplicate = New-Launch @('--settings')
    try {
        if (-not $duplicate.WaitForExit(3000) -or $duplicate.ExitCode -ne 0) { throw 'duplicate launch did not exit quietly' }
        if ($app.HasExited -or [Desktop]::GetForegroundWindow() -ne $Expected) { throw 'second process interrupted original' }
    } finally {
        if (-not $duplicate.HasExited) { $duplicate.Kill(); [void]$duplicate.WaitForExit(2500) }
        $duplicate.Dispose()
    }
}

function Wait-KeyState {
    param([int]$Key, [bool]$Free, [int]$Modifier=1)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($null -ne $app -and $app.HasExited) { throw "unexpected process exit $($app.ExitCode)" }
        if ([Source]::Free($Modifier,$Key) -eq $Free) { return }
        [Threading.Thread]::Sleep(32)
    } while ($timer.ElapsedMilliseconds -lt 4000)
    throw "registration state mismatch for key $Key"
}

function Wait-TestValue {
    param([string]$Pattern)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (Test-Path -LiteralPath $configuration) {
            $content = Get-Content -LiteralPath $configuration -Raw
            if ($content -match $Pattern) { return }
        }
        [Threading.Thread]::Sleep(24)
    } while ($timer.ElapsedMilliseconds -lt 3000)
    throw "test preference not persisted $Pattern"
}

function Wait-Absent {
    param([IntPtr]$Window, [string[]]$Ids)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        try {
            $script:lastTree = Read-Controls $Window
        } catch [Windows.Automation.ElementNotAvailableException] {
            # The previous UIA provider can disappear while traversing a
            # filtered list. Require a fresh, complete tree from the same HWND.
            if (-not [Desktop]::Owned($app.Id,$Window)) { throw }
            [Threading.Thread]::Sleep(15)
            continue
        }
        if (@($Ids | Where-Object { $lastTree.ContainsKey($_) }).Count -eq 0) { return }
        [Threading.Thread]::Sleep(40)
    } while ($timer.ElapsedMilliseconds -lt 3500)
    throw 'control did not retire'
}

function Test-Tip {
    param([string]$Name, [switch]$CheckDuration, [string]$Expected)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw "startup failed $($app.ExitCode)" }
        Wait-TestFocus
        $tip = [Desktop]::Find($app.Id,'Lexift Next')
        if ($tip -ne [IntPtr]::Zero) { break }
        [Threading.Thread]::Sleep(15)
    } while ($timer.ElapsedMilliseconds -lt 5000)
    if ($tip -eq [IntPtr]::Zero) { throw 'first launch tip missing' }
    $start = $startTimer.ElapsedMilliseconds
    $style = [Source]::GetWindowLongW($tip, -20)
    if (($style -band 0x080000A0) -ne 0x080000A0) { throw 'hint can activate or block clicks' }
    $tree = Wait-Controls $tip @('tip-status')
    if ($tree['tip-status'].name -ne $Expected) { throw 'incorrect tip copy for current entry state' }
    Wait-TestValue 'first_tip_shown = true'
    $bounds = [Desktop]::Client($app.Id,$tip)
    $screen = @($displays | Where-Object { $_.Work.Contains($bounds) })
    if ($screen.Count -ne 1 -or $screen[0].Dpi -ne [Desktop]::GetDpiForWindow($tip)) { throw 'incorrect tip display' }
    if ([Math]::Abs($screen[0].Work.Right - $bounds.Right - $screen[0].Scale(16)) -gt 1 -or
        [Math]::Abs($screen[0].Work.Bottom - $bounds.Bottom - $screen[0].Scale(16)) -gt 1) { throw 'incorrect tip position' }
    Save-Client $tip $Name | Out-Null
    Wait-TestFocus
    if ($CheckDuration) {
        Assert-Independent $source.Window
        while ([Desktop]::Owned($app.Id, $tip)) {
            if ($startTimer.ElapsedMilliseconds - $start -gt 6000) { throw 'tip remained visible' }
            Wait-TestFocus
            [Threading.Thread]::Sleep(32)
        }
        $duration = $startTimer.ElapsedMilliseconds - $start
        if ($duration -lt 4650 -or $duration -gt 5600) { throw 'tip duration outside five-second tolerance' }
        Wait-TestFocus
        Write-Record 'checks.jsonl' @{test='tip'; name=$Name; dpi=$screen[0].Dpi; start_ms=$start; visible_ms=$duration; duplicate_silent=$true; source_focus=$true}
    } else {
        Write-Record 'checks.jsonl' @{test='tip'; name=$Name; dpi=$screen[0].Dpi; start_ms=$start; source_focus=$true}
    }
}

function Open-HotPanel {
    param([int]$Key=32, [IntPtr]$Owner=$source.Window)
    if ($app.HasExited -or [Source]::Free(1,$Key)) { throw 'app key not registered' }
    if ($Owner -eq $source.Window) {
        Wait-TestFocus
        [Desktop]::Key($PID,$Owner,$Key,18)
    } else {
        [Desktop]::Key($app.Id,$Owner,$Key,18)
    }
    $panel = Wait-Window 'Lexift Next'
    $controls = Wait-Controls $panel @('panel-search','app.settings')
    if (-not $controls['panel-search'].focused) { throw 'panel does not accept search input' }
    return $panel
}

function Invoke-PanelCommand {
    param([IntPtr]$Window, [string]$Query, [string]$Id)
    [Desktop]::Unicode($app.Id,$Window,$Query)
    Wait-Controls $Window @($Id) | Out-Null
    [Threading.Thread]::Sleep(75)
    Send-Key $Window 13
}

function Quit-FromPanel {
    param([int]$Key=32)
    Set-TestFocus
    $panel = Open-HotPanel $Key
    Invoke-PanelCommand $panel 'quit' 'app.quit'
    Confirm-Exit
    Wait-KeyState $Key $true
}

function New-Candidate {
    param([IntPtr]$Window, [int]$Key=119)
    if (-not [Source]::Free(1,$Key)) { throw 'candidate belongs to another app' }
    Invoke-Control $Window 'shortcut-record'
    Wait-Controls $Window @('shortcut-listening') | Out-Null
    Send-Key $Window $Key 18
    Wait-Controls $Window @('shortcut-apply','shortcut-cancel','shortcut-candidate') | Out-Null
}

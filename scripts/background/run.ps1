#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
[CmdletBinding()]
param(
    [string]$Binary='target/m3/lexift-next-native.exe',
    [ValidateSet('all','normal','recovery','tray','config','rapid','host','held')][string]$Case='all',
    [ValidateRange(1,100)][int]$Rounds=10
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Drawing.Common
Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Desktop.cs'), (Join-Path $PSScriptRoot '../appearance/Pixels.cs'), (Join-Path $PSScriptRoot 'Entry.cs')
. (Join-Path $PSScriptRoot '../appearance/automation.ps1')
. (Join-Path $PSScriptRoot 'fixture.ps1')
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable = (Resolve-Path -LiteralPath (Join-Path $root $Binary)).Path
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence = Join-Path $root "target/background/$run"
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/background/$run"
$app = $null
$source = $null
$stage = 'setup'
$lastTree = @{}
$previous = [Desktop]::UsePhysicalCoordinates()
$cursor = [Desktop]::Cursor()
$uiaCache = New-Cache
$displays = @([Desktop]::Displays() | Sort-Object Primary -Descending)

function Test-Normal {
    $script:stage = 'normal first launch'
    Set-TestProfile 'normal'
    [Desktop]::Move(($displays[0].Work.Left+500),350)
    Start-Background
    Test-Tip 'ready-zh' -CheckDuration -Expected 'Lexift Next 已就绪'
    $script:stage = 'real activation, toggle, focus restoration'
    $panel = Open-HotPanel
    Send-Key $panel 32 18
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    $panel = Open-HotPanel
    Invoke-PanelCommand $panel 'settings' 'app.settings'
    $settings = Wait-Window $settingsTitle
    $script:stage = 'appearance and language'
    Wait-Controls $settings @('theme-light','accent-lake') | Out-Null
    Invoke-Control $settings 'theme-light'
    Invoke-Control $settings 'accent-lake'
    Wait-TestValue 'theme = "light"'
    Wait-TestValue 'accent = "lake"'
    Invoke-Control $settings 'nav-general'
    Invoke-Control $settings 'en'
    $script:settingsTitle = 'Lexift Next · Settings'
    if ((Wait-Window $settingsTitle) -ne $settings) { throw 'language replaced the window' }
    Wait-TestValue 'language = "en"'
    Invoke-Control $settings 'nav-shortcuts'
    Wait-Controls $settings @('shortcut-current','shortcut-record') | Out-Null
    Save-Client $settings 'initial-en' | Out-Null
    $script:stage = 'cancelled recording'
    Invoke-Control $settings 'shortcut-record'
    Wait-Controls $settings @('shortcut-listening') | Out-Null
    Save-Client $settings 'recording-en' | Out-Null
    Send-Key $settings 27
    Wait-Absent $settings @('shortcut-listening','shortcut-apply')
    New-Candidate $settings
    Invoke-Control $settings 'shortcut-cancel'
    Wait-Absent $settings @('shortcut-apply','shortcut-candidate')
    $script:stage = 'register conflict, old key retained'
    New-Candidate $settings
    $other = [Source]::new(1,119)
    try {
        Invoke-Control $settings 'shortcut-apply'
        $tree = Wait-Controls $settings @('shortcut-error','shortcut-apply','shortcut-candidate')
        if ($tree['shortcut-error'].name -notmatch 'in use') { throw 'registration not reported as a conflict' }
        Save-Client $settings 'conflict-en' | Out-Null
        Wait-TestValue 'hotkey = "Alt\+Space"'
        $panel = Open-HotPanel 32 $settings
        Send-Key $panel 27
        Wait-Window 'Lexift Next' -Closed
        if ((Wait-Window $settingsTitle) -ne $settings) { throw 'settings focus not restored' }
    } finally { $other.Dispose() }
    $script:stage = 'failed settings write, rollback and retry'
    $lock = [IO.File]::Open($configuration,'Open','Read','Read')
    try {
        Invoke-Control $settings 'shortcut-apply'
        $elapsed = [Diagnostics.Stopwatch]::StartNew()
        do {
            $tree = Wait-Controls $settings @('shortcut-error','shortcut-apply','shortcut-candidate')
            if ($tree['shortcut-error'].name -notmatch 'in use') { break }
            [Threading.Thread]::Sleep(30)
        } while ($elapsed.ElapsedMilliseconds -lt 2300)
        if ($tree['shortcut-error'].name -notmatch 'sav') { throw 'write failure feedback missing' }
        Wait-KeyState 119 $true
        Wait-TestValue 'hotkey = "Alt\+Space"'
        $panel = Open-HotPanel 32 $settings
        Send-Key $panel 27
        Wait-Window 'Lexift Next' -Closed
        Wait-Window $settingsTitle | Out-Null
        Save-Client $settings 'failed-save-en' | Out-Null
    } finally { $lock.Dispose() }
    Invoke-Control $settings 'shortcut-apply'
    Wait-TestValue 'hotkey = "Alt\+F8"'
    Wait-KeyState 32 $true
    Wait-KeyState 119 $false
    Wait-Absent $settings @('shortcut-error','shortcut-apply','shortcut-candidate')
    Save-Client $settings 'rebound-en' | Out-Null
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Quit-FromPanel 119
    Write-Record 'checks.jsonl' @{test='rebind'; cancel=$true; conflict=$true; write_rollback=$true; retry=$true; quit=$true}
    $script:stage = 'restart quiet, effective key, saved preferences'
    [Desktop]::Move(($displays[1].Work.Left+370),360)
    Start-Background
    Wait-KeyState 119 $false
    [Threading.Thread]::Sleep(880)
    if ([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero) { throw 'first use tip replayed' }
    Wait-TestFocus
    $panel = Open-HotPanel 119
    if ([Desktop]::GetDpiForWindow($panel) -ne $displays[1].Dpi) { throw 'hotkey ignored pointer display' }
    Invoke-PanelCommand $panel 'settings' 'app.settings'
    $script:settingsTitle = 'Lexift Next · Settings'
    $settings = Wait-Window $settingsTitle
    Wait-Controls $settings @('theme-light','accent-lake') @('theme-light','accent-lake') | Out-Null
    Invoke-Control $settings 'nav-shortcuts'
    Wait-Controls $settings @('shortcut-current','shortcut-record') | Out-Null
    [Desktop]::Place($app.Id,$settings,$displays[1],680,490)
    [Threading.Thread]::Sleep(200)
    Save-Client $settings 'restart-en-narrow' | Out-Null
    $panel = Open-HotPanel 119 $settings
    Invoke-PanelCommand $panel 'toggle' 'app.toggle-theme'
    Wait-TestValue 'theme = "dark"'
    Send-Key $panel 27
    Wait-Controls $panel @('app.settings','app.quit') | Out-Null
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    Wait-Window $settingsTitle | Out-Null
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Quit-FromPanel 119
    python -I -B (Join-Path $PSScriptRoot 'check-history.py') (Join-Path $directory 'recent.sqlite3') app.settings app.quit app.toggle-theme
    if ($LASTEXITCODE -ne 0) { throw 'unexpected recent command data' }
    Write-Record 'checks.jsonl' @{test='restart'; quiet=$true; settings_retained=$true; hotkey='Alt+F8'; sqlite_verified=$true}
}

function Test-Recovery {
    $script:stage = 'double failure first launch'
    Set-TestProfile 'both'
    [Desktop]::Move(($displays[0].Work.Left+540),380)
    $blocker = [Source]::new(1,32)
    try {
        Start-Background -Language en -NoTray
        $settings = Wait-Window $settingsTitle
        $required = @('shortcut-error','tray-error','shortcut-recovery','shortcut-retry','shortcut-quit','shortcut-record')
        Wait-Controls $settings $required | Out-Null
        Save-Client $settings 'double-en' | Out-Null
        Assert-Independent $settings
        New-Candidate $settings
        $extra = [Source]::new(1,119)
        try {
            Invoke-Control $settings 'shortcut-apply'
            [Threading.Thread]::Sleep(150)
            Wait-Controls $settings ($required + 'shortcut-candidate') | Out-Null
            if ((Wait-Window $settingsTitle) -ne $settings) { throw 'failed edit duplicated recovery window' }
        } finally { $extra.Dispose() }
        Invoke-Control $settings 'shortcut-quit'
        $dialog = Wait-Controls $settings @('dialog-ok','dialog-cancel')
        if ($dialog['dialog-ok'].name -cne 'Discard and quit') { throw 'quit did not guard draft' }
        [Threading.Thread]::Sleep(220)
        Invoke-Control $settings 'dialog-cancel'
        Wait-Absent $settings @('dialog-cancel')
        $restored = Wait-Controls $settings ($required + 'shortcut-candidate' + 'shortcut-apply')
        if (-not $restored['shortcut-apply'].enabled) { throw 'cancel left the editor locked' }
        Invoke-Control $settings 'shortcut-quit'
        Wait-Controls $settings @('dialog-ok') | Out-Null
        [Threading.Thread]::Sleep(220)
        Invoke-Control $settings 'dialog-ok'
        Confirm-Exit
        $script:stage = 'double failure restart, then one restored'
        [Desktop]::Move(($displays[1].Work.Left+370),375)
        Start-Background -NoTray
        $settings = Wait-Window $settingsTitle
        Wait-Controls $settings $required | Out-Null
        [Desktop]::Place($app.Id,$settings,$displays[1],688,510)
        [Threading.Thread]::Sleep(160)
        Save-Client $settings 'double-zh' | Out-Null
        Invoke-Control $settings 'shortcut-retry'
        Wait-Absent $settings @('tray-error','shortcut-recovery','shortcut-quit')
        Wait-Controls $settings @('shortcut-retry','shortcut-error') | Out-Null
        Save-Client $settings 'conflict-zh' | Out-Null
    } finally { $blocker.Dispose() }
    $script:stage = 'retry after key release'
    Invoke-Control $settings 'shortcut-retry'
    Wait-Absent $settings @('shortcut-error','shortcut-retry')
    Wait-KeyState 32 $false
    $panel = Open-HotPanel 32 $settings
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    Wait-Window $settingsTitle | Out-Null
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Quit-FromPanel
    Write-Record 'checks.jsonl' @{test='double-failure'; repeat=$true; single_window=$true; retry=$true; recovery_quit=$true}
}

function Test-TrayFailure {
    $script:stage = 'tray failure'
    Set-TestProfile 'tray'
    [Desktop]::Move(($displays[1].Work.Left+410),300)
    Start-Background -Language en -NoTray
    Test-Tip 'key-only-en' -Expected 'Lexift Next is ready'
    $panel = Open-HotPanel
    Invoke-PanelCommand $panel 'settings' 'app.settings'
    $settings = Wait-Window $settingsTitle
    Wait-Controls $settings @('tray-error','shortcut-retry') | Out-Null
    Wait-Absent $settings @('shortcut-error','shortcut-quit')
    Save-Client $settings 'key-only-settings' | Out-Null
    Invoke-Control $settings 'shortcut-retry'
    Wait-Absent $settings @('tray-error','shortcut-retry')
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Quit-FromPanel
    Write-Record 'checks.jsonl' @{test='tray-failure'; key_available=$true; retry=$true}
}

function Test-HostFailure {
    $script:stage = 'message host unavailable'
    Set-TestProfile 'host'
    Start-Background -NoHost -Language en
    $settings = Wait-Window $settingsTitle
    Wait-Controls $settings @('shortcut-error','tray-error','shortcut-quit','shortcut-retry') | Out-Null
    Wait-KeyState 32 $true
    Save-Client $settings 'unavailable-host' | Out-Null
    Invoke-Control $settings 'shortcut-retry'
    Wait-Absent $settings @('shortcut-error','tray-error','shortcut-quit','shortcut-retry')
    Wait-KeyState 32 $false
    $panel = Open-HotPanel 32 $settings
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    if ((Wait-Window $settingsTitle) -ne $settings) { throw 'host retry replaced settings' }
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Quit-FromPanel
    Write-Record 'checks.jsonl' @{test='host'; retry=$true; effective_key=$true; released=$true}
}

function Test-HeldSettings {
    $script:stage = 'two live accessibility windows'
    Set-TestProfile 'held'
    Start-Background -Settings -Language en
    $settings = Wait-Window $settingsTitle
    $condition = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::AutomationIdProperty,'open-panel')
    Wait-Controls $settings @('open-panel') | Out-Null
    $rootElement = [Windows.Automation.AutomationElement]::FromHandle($settings)
    $control = $rootElement.FindFirst([Windows.Automation.TreeScope]::Descendants,$condition)
    $label = $control.Current.Name
    for ($i=1; $i -le $Rounds; $i++) {
        $script:stage = "retire panel alongside settings $i"
        $panel = Open-HotPanel 32 $settings
        $panelElement = [Windows.Automation.AutomationElement]::FromHandle($panel)
        $searchId = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::AutomationIdProperty,'panel-search')
        $oldField = $panelElement.FindFirst([Windows.Automation.TreeScope]::Descendants,$searchId)
        if (-not $oldField.Current.HasKeyboardFocus) { throw 'old field not active before close' }
        if ($i % 5 -eq 0) {
            # Retire and reintroduce the same command via a filtered query.
            [Desktop]::Unicode($app.Id,$panel,'theme')
            Wait-Absent $panel @('app.settings')
            Wait-Controls $panel @('app.toggle-theme') | Out-Null
            Send-Key $panel 27
            Wait-Controls $panel @('app.settings','app.toggle-theme') | Out-Null
        }
        Send-Key $panel 27
        Wait-Window 'Lexift Next' -Closed
        if ((Wait-Window $settingsTitle) -ne $settings) { throw 'settings replaced during test' }
        [Threading.Thread]::Sleep(36)
        try {
            if ($oldField.Current.IsEnabled -or $oldField.Current.HasKeyboardFocus) {
                throw 'retired panel control remains accessible'
            }
        } catch [Windows.Automation.ElementNotAvailableException] {
            # The expected result for a retired provider.
        }
        if ($control.Current.Name -cne $label -or -not $control.Current.IsEnabled) {
            throw 'live settings accessibility reference lost'
        }
    }
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    [Threading.Thread]::Sleep(230)
    # Cached UIA clients must continue to work on new windows after retirement.
    Set-TestFocus
    for ($i=1; $i -le 25; $i++) {
        $script:stage = "retire panel alone $i"
        $panel = Open-HotPanel
        Send-Key $panel 27
        Wait-Window 'Lexift Next' -Closed
        Wait-TestFocus
        [Threading.Thread]::Sleep(40)
    }
    Quit-FromPanel
    Write-Record 'checks.jsonl' @{test='held'; rounds=$Rounds; reference_retained=$true; independent_reopens=25}
}

function Test-Rapid {
    $script:stage = 'rapid interactions'
    Set-TestProfile 'rapid'
    [Desktop]::Move(($displays[0].Work.Left+530),300)
    Start-Background -Settings
    $settings = Wait-Window $settingsTitle
    Wait-Controls $settings @('theme-light','accent-lake') | Out-Null
    for ($i=0; $i -lt $Rounds; $i++) {
        $theme = @('light','dark')[$i%2]
        $accent = @('lake','teal','amber','rose','graphite','lavender')[$i%6]
        $script:stage = "pair $i $theme $accent"
        $timer = [Diagnostics.Stopwatch]::StartNew()
        Invoke-Control $settings "theme-$theme"
        $interval = $timer.ElapsedMilliseconds
        Invoke-Control $settings "accent-$accent"
        Wait-Controls $settings @("theme-$theme","accent-$accent") @("theme-$theme","accent-$accent") | Out-Null
        Wait-TestValue "theme = `"$theme`""
        Wait-TestValue "accent = `"$accent`""
        Write-Record 'rapid.jsonl' @{theme=$theme; accent=$accent; first_ms=$interval; saved_ms=$timer.ElapsedMilliseconds}
    }
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Quit-FromPanel
    Write-Record 'checks.jsonl' @{test='rapid'; pairs=$Rounds}
}

function Test-BadConfig {
    $script:stage = 'future configuration preservation'
    Set-TestProfile 'future'
    New-Item -ItemType Directory -Path $directory | Out-Null
    [IO.File]::WriteAllText($configuration,"version = 9000")
    $hash = (Get-FileHash $configuration).Hash
    Start-Background -Settings
    $settings = Wait-Window $settingsTitle
    Wait-Controls $settings @('theme-dark','accent-lake') | Out-Null
    Invoke-Control $settings 'accent-lake'
    [Threading.Thread]::Sleep(300)
    Wait-Controls $settings @('accent-lavender') @('accent-lavender') | Out-Null
    Save-Client $settings 'invalid-preferences' | Out-Null
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Quit-FromPanel
    if ((Get-FileHash $configuration).Hash -ne $hash) { throw 'future version overwritten' }
    Write-Record 'checks.jsonl' @{test='config'; future_unchanged=$true; field_rollback=$true}
}

try {
    if ($displays.Count -lt 2 -or $displays.Dpi -notcontains 96 -or $displays.Dpi -notcontains 120) { throw 'two DPI levels required' }
    foreach ($key in 32,119) { if (-not [Source]::Free(1,$key)) { throw 'preexisting hotkey prevents controlled test' } }
    $source = [Source]::new()
    Write-Record 'session.json' @{case=$Case; release_sha256=(Get-FileHash $executable).Hash}
    if ($Case -in 'normal','all') { Test-Normal }
    if ($Case -in 'recovery','all') { Test-Recovery }
    if ($Case -in 'tray','all') { Test-TrayFailure }
    if ($Case -in 'config','all') { Test-BadConfig }
    if ($Case -eq 'held') { Test-HeldSettings }
    if ($Case -in 'host','all') { Test-HostFailure }
    if ($Case -in 'rapid','all') { Test-Rapid }
    Write-Record 'result.json' @{status='passed'; case=$Case}
    Write-Output "Background suite $Case passed."
} catch {
    if ($null -ne $app -and -not $app.HasExited) {
        try {
            $window = [Desktop]::GetForegroundWindow()
            if ([Desktop]::Owned($app.Id,$window)) {
                Save-Client $window 'failure' | Out-Null
                $lastTree = Read-Controls $window
            }
        } catch { Write-Host 'No unobscured test window for failure capture' }
    }
    $details = [ordered]@{stage=$stage; line=$_.InvocationInfo.ScriptLineNumber; trace=$_.ScriptStackTrace -replace [regex]::Escape($root),'.'; error=$_.Exception.GetBaseException().GetType().Name; controls=$lastTree}
    Write-Record 'failure.json' $details
    Write-Host "Failed at $stage"
    throw
} finally {
    if ($null -ne $app) {
        if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(3000) }
        $app.Dispose()
    }
    if ($null -ne $source) { $source.Dispose() }
    [Desktop]::Move($cursor.X,$cursor.Y)
    [Desktop]::RestoreCoordinates($previous)
}

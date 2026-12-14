using namespace Lexift.Appearance
using namespace Lexift.TrayTest
using namespace Lexift.Coexist

function Invoke-NextNotification {
    param([ValidateSet(0,2,4)][int]$Item)
    if ([TrayProbe]::Shell($true) -ne [IntPtr]::Zero) { throw 'unexpected open notification overflow' }
    try {
        if ($Item -eq 0) { Invoke-Notification left }
        else { Select-Command (Open-Popup right) $Item }
    } finally {
        # The shell can delay hiding this flyout until the selected popup
        # closes. Remember only an overflow expanded by this UIA interaction.
        $script:pairOverflow = [TrayProbe]::Shell($true)
    }
}

function Save-NextSettings {
    param([IntPtr]$Window,[string]$Stem)
    # A UIA state transition can precede the closing tooltip/animation.
    # Retry only occluded frames. Save-Client always checks the rectangle
    # both before and after copying the synthetic Next client.
    $timer = [Diagnostics.Stopwatch]::StartNew()
    [Threading.Thread]::Sleep(350)
    do {
        try {
            Save-Client $Window $Stem | Out-Null
            return
        } catch {
            if ($_.Exception.GetBaseException().Message -cne 'another window obscures the capture') { throw }
            [Threading.Thread]::Sleep(120)
        }
    } while ($timer.ElapsedMilliseconds -lt 2500)
    throw 'settings client remained obscured'
}

function Get-KeyDefinition {
    param([ValidateSet('Alt+A','Alt+Space','Ctrl+F9')][string]$Name)
    switch ($Name) {
        'Alt+A'     { return @{vk=65; modifier=18; flag=1} }
        'Alt+Space' { return @{vk=32; modifier=18; flag=1} }
        'Ctrl+F9'   { return @{vk=120; modifier=17; flag=2} }
    }
}

function Assert-KeyFree {
    param([string]$Name)
    $script:stage = "key-free-$Name"
    $key = Get-KeyDefinition $Name
    if (-not [Lexift.Background.Source]::Free($key.flag,$key.vk)) {
        throw 'requested key already owned'
    }
}

function Set-NextKey {
    param([ValidateSet('Alt+A','Ctrl+F9')][string]$Candidate,[switch]$Collision)
    $script:stage = 'next-settings'
    Invoke-NextNotification 2
    $window = Wait-Window $settingsTitle
    Close-PairOverflow
    if ($order -eq 'next-first') {
        # Exercise the reverse path on the second monitor if present.
        # This also avoids capturing through a primary-display overlay.
        $bounds = [Desktop]::Client($app.Id,$window)
        $other = [Desktop]::Displays() | Where-Object { -not $_.Work.Overlaps($bounds) } | Select-Object -First 1
        if ($null -ne $other) {
            [Desktop]::Place($app.Id,$window,$other,880,620)
            [Threading.Thread]::Sleep(300)
            Write-Step 'next-cross-display' @{dpi=[Desktop]::GetDpiForWindow($window)}
        }
    }
    Invoke-Control $window 'nav-shortcuts'
    $script:stage = 'next-shortcut-status'
    $tree = Wait-Controls $window @('shortcut-current','shortcut-record')
    if ($Collision) {
        $tree = Wait-Controls $window @('shortcut-error','shortcut-retry')
        if ($tree['shortcut-error'].name -cne 'Shortcut in use. Record another one or free it and try again.' -or
            -not $tree['shortcut-retry'].enabled -or $tree.ContainsKey('tray-error')) {
            throw 'incorrect next conflict feedback'
        }
        Write-Step 'next-collision' @{registered=$false; key=$shortcut; retry=$true; tray=$true}
        Save-NextSettings $window "$order-next-conflict"
    } elseif ($tree.ContainsKey('shortcut-error') -or $tree.ContainsKey('tray-error')) {
        throw 'unexpected shortcut state'
    }

    Assert-KeyFree $Candidate
    $key = Get-KeyDefinition $Candidate
    $script:stage = 'record-shortcut'
    Invoke-Control $window 'shortcut-record'
    Wait-Controls $window @('shortcut-listening') | Out-Null
    Send-Key $window $key.vk $key.modifier
    Wait-Controls $window @('shortcut-candidate','shortcut-apply','shortcut-cancel') | Out-Null
    Invoke-Control $window 'shortcut-apply'
    Wait-TestValue ([regex]::Escape('hotkey = "' + $Candidate + '"'))
    Wait-KeyState $key.vk $false $key.flag
    Wait-Absent $window @('shortcut-candidate','shortcut-apply','shortcut-error','shortcut-retry','tray-error')
    if (-not $Collision) { Assert-KeyFree $shortcut }
    $script:shortcut = $Candidate
    $script:hotkeyActive = $true
    $script:stage = 'next-new-shortcut'
    Invoke-Control $window 'nav-guide'
    $tree = Wait-Controls $window @('guide-key')
    if ($tree['guide-key'].name -cne $Candidate) { throw 'guide does not show active binding' }
    Save-NextSettings $window "$order-next-guide"
    [Desktop]::Close($app.Id,$window)
    Wait-Window $settingsTitle -Closed
    Close-PairOverflow
    Write-Step 'next-rebound' @{key=$shortcut; via='settings'; guide_matches=$true}
}

function Test-NextPanel {
    param([switch]$Mouse,[switch]$ChangeTheme)
    if ($Mouse) {
        Invoke-NextNotification 0
    } else {
        $script:stage = 'next-global-key'
        $key = Get-KeyDefinition $shortcut
        if (-not $hotkeyActive -or $app.HasExited -or [Lexift.Background.Source]::Free($key.flag,$key.vk)) {
            throw 'no verified next hotkey'
        }
        Set-TestFocus
        [Desktop]::Key($PID,$source.Window,$key.vk,$key.modifier)
    }
    $script:stage = 'next-panel'
    $panel = Wait-Window 'Lexift Next'
    $tree = Wait-Controls $panel @('panel-search','app.settings','app.toggle-theme','app.guide','app.quit')
    if (-not $tree['panel-search'].focused -or
        @($tree.Keys | Where-Object { $_ -match '^(selection-|clipboard-|context\.|source-|panel-preview)' }).Count) {
        throw 'unexpected panel context or missing focus'
    }
    if ($null -ne $legacy -and [Desktop]::Find($legacy.Id,'Lexift Annotation Preview') -ne [IntPtr]::Zero) {
        throw 'old app responded to the next shortcut'
    }
    if ($ChangeTheme) {
        $script:stage = 'next-theme'
        Wait-TestValue 'theme = "light"'
        Invoke-Control $panel 'app.toggle-theme'
        Wait-TestValue 'theme = "dark"'
        Wait-Controls $panel @('recent-app.toggle-theme') | Out-Null
    }
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    if ($Mouse) { Close-PairOverflow }
    if (-not $Mouse) { Wait-TestFocus }
    Write-Step 'next-panel' @{key=$shortcut; via_tray=$Mouse.IsPresent; theme_changed=$ChangeTheme.IsPresent; empty_context=$true}
}

function Stop-NextProcess {
    $script:stage = 'exit-next'
    $key = Get-KeyDefinition $shortcut
    Invoke-NextNotification 4
    Confirm-Exit
    Close-PairOverflow
    if ($hotkeyActive) { Wait-KeyState $key.vk $true $key.flag }
    $script:hotkeyActive = $false
    $script:trayHost = [IntPtr]::Zero
    Write-Step 'next-quit' @{normal_exit=$true; key_released=$true}
}

function Stop-OldProcess {
    Invoke-LegacyMenu Quit
    $script:stage = 'exit-legacy'
    if (-not $legacy.WaitForExit(6000) -or $legacy.ExitCode -ne 0) { throw 'legacy exit failed' }
    $legacy.Dispose()
    $script:legacy = $null
    $script:legacyHost = [IntPtr]::Zero
    Close-PairOverflow
    if ($legacyKey) { Wait-KeyState 65 $true }
    Write-Step 'legacy-quit' @{normal_exit=$true; released_registered_key=$legacyKey}
    $script:legacyKey = $false
}

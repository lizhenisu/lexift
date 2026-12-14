#Requires -Version 7.4
using namespace Lexift.Appearance
[CmdletBinding()]
param([string]$Binary='target/m4/lexift-next-native.exe')

. (Join-Path $PSScriptRoot 'bootstrap.ps1')
. (Join-Path $PSScriptRoot 'startup-fixture.ps1')

function Wait-Startup {
    param([IntPtr]$Window,[bool]$Enabled,[string]$Label,[ValidateSet('zh','en')][string]$Language='en')
    $name = if ($Language -eq 'en') { 'Start Lexift Next at sign-in' } else { '登录时启动 Lexift Next' }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $tree = Wait-Controls $Window @('startup')
        $control = $tree['startup']
        if ($control.name -cne $name) { throw 'incorrect accessible name on startup switch' }
        $registered = Read-RunFixture
        if ($control.enabled -and $control.selected -is [bool] -and $control.selected -eq $Enabled -and $registered -eq $Enabled) {
            [Threading.Thread]::Sleep(200)
            $tree = Wait-Controls $Window @('startup')
            if ($tree['startup'].selected -ne $Enabled -or -not $tree['startup'].enabled -or (Read-RunFixture) -ne $Enabled) {
                throw 'startup state reverted after confirmation'
            }
            Write-Record 'checks.jsonl' @{test=$Label; registered=$registered; selected=$control.selected; role=$control.role; language=$Language; dpi=[Desktop]::GetDpiForWindow($Window)}
            return
        }
        [Threading.Thread]::Sleep(25)
    } while ($timer.ElapsedMilliseconds -lt 3500)
    throw "switch or registration did not converge ($Label)"
}

function Test-StartupPixels {
    param([IntPtr]$Window,[string]$Stem,[bool]$On,[switch]$Dark)
    $tree = Wait-Controls $Window @('startup')
    $bounds = $tree.startup
    $primary = if ($Dark) { 'BCA6FF' } else { '7154BF' }
    $thumb = if ($Dark) { '181722' } else { 'FFFFFF' }
    $image = Save-Client $Window $Stem
    $colored = $image.CountRegion($primary,3,$bounds.x,$bounds.y,$bounds.width,$bounds.height)
    $ratio = $colored / ($bounds.width * $bounds.height)
    $half = [int][Math]::Floor($bounds.width / 2)
    $left = $image.CountRegion($thumb,2,$bounds.x,$bounds.y,$half,$bounds.height)
    $right = $image.CountRegion($thumb,2,($bounds.x+$bounds.width-$half),$bounds.y,$half,$bounds.height)
    Write-Record 'checks.jsonl' @{test='switch-pixels'; capture=$Stem; on=$On; primary_ratio=$ratio; thumb_left=$left; thumb_right=$right}
    if (($On -and ($ratio -lt 0.25 -or $right -le $left)) -or
        (-not $On -and ($ratio -gt 0.12 -or $left -le $right))) {
        throw 'startup switch track or thumb does not match the registered state'
    }
}

function Test-StartupReadRetry {
    param([bool]$Initial,[ValidateSet('en','zh')][string]$Language)
    $script:stage = "startup read failure $Language"
    $window = Start-PreferenceProcess -Language $Language -Fault startup-read
    if ($Language -eq 'zh') { Set-PreferenceLayout $window 96 dark }
    else { Set-PreferenceLayout $window 120 light }
    Invoke-Control $window 'nav-general'
    $tree = Wait-Controls $window @('startup','startup-retry')
    $label = if ($Language -eq 'zh') { '重试' } else { 'Retry' }
    if ($tree.startup.enabled -or -not $tree['startup-retry'].enabled -or $tree['startup-retry'].name -cne $label) {
        throw 'missing recoverable startup read error'
    }
    if ((Read-RunFixture) -ne $Initial) { throw 'read failure changed native state' }
    Save-Client $window "read-failed-$Language" | Out-Null
    if ($Language -eq 'zh') { Invoke-PreferenceKey $window 'startup-retry' 13 }
    else { Invoke-Control $window 'startup-retry' }
    Wait-Absent $window @('startup-retry')
    Wait-Startup $window $Initial "read-retry-$Language" $Language
    Save-Client $window "read-recovered-$Language" | Out-Null
    Close-PreferenceProcess $window
    if ((Read-RunFixture) -ne $Initial) { throw 'read retry changed native state' }
}

function Test-StartupFailure {
    param([bool]$Initial)
    $stem = if ($Initial) { 'failed-disable' } else { 'failed-enable' }
    $script:stage = $stem
    $window = Start-PreferenceProcess -Fault startup
    Set-PreferenceLayout $window 120 light
    Invoke-Control $window 'nav-general'
    Wait-Startup $window $Initial "$stem-initial"
    Invoke-Control $window 'startup'
    Wait-PreferenceMessage $window startup $stem
    Wait-Startup $window $Initial "$stem-rollback"
    Close-PreferenceProcess $window
    if ((Read-RunFixture) -ne $Initial) { throw 'failed change modified the stored value after exit' }
}

function Test-LastingRegistration {
    $script:stage = 'first background launch'
    Start-PreferenceProcess -Background
    Test-Tip 'initial-background' -CheckDuration -Expected 'Lexift Next is ready'
    Close-PreferenceProcess
    if (-not (Read-RunFixture)) { throw 'background launch removed startup value' }

    $script:stage = 'subsequent background launch without visible windows'
    Start-PreferenceProcess -Background
    $quiet = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw 'background mode quit unexpectedly' }
        Wait-TestFocus
        foreach ($title in 'Lexift Next',$settingsTitle) {
            if ([Desktop]::Find($app.Id,$title) -ne [IntPtr]::Zero) { throw 'background window appeared again' }
        }
        [Threading.Thread]::Sleep(32)
    } while ($quiet.ElapsedMilliseconds -lt 1100)
    $quiet.Stop()
    Close-PreferenceProcess
    if (-not (Read-RunFixture)) { throw 'second background launch removed startup value' }
    Write-Record 'checks.jsonl' @{test='explicit-background-mode'; first_tip=$true; quiet_ms=$quiet.ElapsedMilliseconds; hotkey=$true; real_sign_in=$false}
}

function Test-StartupPage {
    $script:stage = 'validate isolated startup scope'
    Initialize-RunFixture

    Test-StartupFailure $false
    $script:stage = 'enable with pointer'
    $window = Start-PreferenceProcess
    Set-PreferenceLayout $window 120 light
    Invoke-Control $window 'nav-general'
    Wait-Startup $window $false 'initial-off'
    Test-StartupPixels $window 'general-en-off' $false
    Invoke-Control $window 'startup'
    Wait-Startup $window $true 'enabled'
    Test-StartupPixels $window 'general-en-on' $true
    Close-PreferenceProcess $window
    if (-not (Read-RunFixture)) { throw 'quit removed the requested startup value' }

    Test-LastingRegistration
    Test-StartupReadRetry $true en
    Test-StartupFailure $true
    $script:stage = 'restart then disable using keyboard'
    $window = Start-PreferenceProcess
    Set-PreferenceLayout $window 96 dark
    Invoke-Control $window 'nav-general'
    Wait-Startup $window $true 'restart-on'
    Invoke-Control $window 'zh-CN'
    $script:settingsTitle = 'Lexift Next · 设置'
    if ((Wait-Window $settingsTitle) -ne $window) { throw 'language replaced settings' }
    Wait-TestValue 'language = "zh-CN"'
    Wait-Startup $window $true 'localized-on' zh
    Test-StartupPixels $window 'general-zh-on' $true -Dark
    Invoke-PreferenceKey $window startup 32
    Wait-Startup $window $false 'keyboard-disabled' zh
    Test-StartupPixels $window 'general-zh-off' $false -Dark
    Close-PreferenceProcess $window
    Test-StartupReadRetry $false zh

    $script:stage = 'restart after disable'
    $window = Start-PreferenceProcess -Language zh
    Invoke-Control $window 'nav-general'
    Wait-Startup $window $false 'restart-off' zh
    Close-PreferenceProcess $window
    if (Read-RunFixture) { throw 'disabled startup value reappeared' }
    if ((Get-Content -LiteralPath $configuration -Raw) -match '(?m)^\s*(startup|autostart)\s*=') {
        throw 'duplicated Windows state in TOML'
    }
}

Invoke-PreferenceSuite startup $Binary ${function:Test-StartupPage} ${function:Clear-RunFixture}

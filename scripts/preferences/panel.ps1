#Requires -Version 7.4
using namespace Lexift.Appearance
[CmdletBinding()]
param([string]$Binary = 'target/m4/lexift-next-native.exe', [switch]$ButtonOnly)

. (Join-Path $PSScriptRoot 'bootstrap.ps1')
. (Join-Path $PSScriptRoot 'panel-fixture.ps1')

function Test-CountEditing {
    param([IntPtr]$Window)
    $script:stage = 'empty and invalid drafts'
    $hash = (Get-FileHash -LiteralPath $configuration).Hash
    foreach ($text in @('', '0', '21', '1.5')) {
        Set-CountDraft $Window $text
        Wait-Absent $Window @('panel-limit-error')
        Send-Key $Window 13
        $tree = Wait-Controls $Window @('panel-limit-error')
        if ($tree['panel-limit-error'].name -cne 'Enter a whole number from 1 to 20.' -or
            $tree.ContainsKey('panel-retry')) { throw 'missing range validation or spurious retry' }
        Wait-CountText $Window $text -Focused
        if ($text -eq '21') { Save-Client $Window 'count-invalid-en' | Out-Null }
        Send-Key $Window 27
        Wait-Absent $Window @('panel-limit-error')
        Wait-CountText $Window '5' -Focused
        if ((Get-FileHash -LiteralPath $configuration).Hash -ne $hash) { throw 'invalid draft changed TOML' }
    }
    Write-Record 'checks.jsonl' @{test='invalid-and-escaped'; cases=4; unchanged=$true}

    $script:stage = 'localized draft across page and language changes'
    Set-CountDraft $Window '99'
    Send-Key $Window 9
    Wait-Controls $Window @('panel-limit-error') | Out-Null
    Set-PanelLanguage $Window zh
    Wait-CountText $Window '99'
    $tree = Wait-Controls $Window @('panel-limit-error')
    if ($tree['panel-limit-error'].name -cne '请输入 1 到 20 之间的整数。') {
        throw 'invalid draft did not follow the language change'
    }
    Wait-PanelConfig $true 5
    Save-Client $Window 'count-invalid-zh' | Out-Null
    Invoke-Control $Window 'panel-recent-limit'
    Wait-CountText $Window '99' -Focused
    Send-Key $Window 27
    Assert-PanelPreferences $Window $true 5 'draft-restored-zh'
    Set-PanelLanguage $Window en

    $script:stage = 'no write while typing, full-width digits and boundaries'
    Assert-PanelPreferences $Window $true 5 'restored-en'
    $hash = (Get-FileHash -LiteralPath $configuration).Hash
    Set-CountDraft $Window '１'
    [Threading.Thread]::Sleep(140)
    if ((Get-FileHash -LiteralPath $configuration).Hash -ne $hash) { throw 'first digit committed early' }
    [Desktop]::Unicode($app.Id, $Window, '２')
    Wait-CountText $Window '１２' -Focused
    [Threading.Thread]::Sleep(140)
    if ((Get-FileHash -LiteralPath $configuration).Hash -ne $hash) { throw 'draft committed before Enter' }
    Send-Key $Window 13
    Assert-PanelPreferences $Window $true 12 'full-width-enter'
    Set-CountDraft $Window '1'
    Send-Key $Window 9
    Assert-PanelPreferences $Window $true 1 'minimum-on-blur'
    Set-CountDraft $Window '20'
    Send-Key $Window 13
    Assert-PanelPreferences $Window $true 20 'maximum-on-enter'
    Set-CountDraft $Window '13'
    Send-Key $Window 27
    Assert-PanelPreferences $Window $true 20 'cancel-valid-draft'
}

function Test-PanelWriteFaults {
    param([IntPtr]$Window)
    $script:stage = 'count save denied, original text retained'
    Set-CountDraft $Window '０３'
    $hash = (Get-FileHash -LiteralPath $configuration).Hash
    $lock = [IO.File]::Open($configuration, 'Open', 'Read', 'Read')
    try {
        Send-Key $Window 13
        $tree = Wait-Controls $Window @('panel-limit-error','panel-retry')
        if ($tree['panel-limit-error'].name -cne "Couldn’t save the number of commands." -or
            $tree['panel-retry'].name -cne 'Retry') { throw 'wrong count save feedback' }
        Wait-CountText $Window '０３'
        if ((Get-FileHash -LiteralPath $configuration).Hash -ne $hash) { throw 'failed count write touched TOML' }
        Save-Client $Window 'count-failed' | Out-Null
    } finally { $lock.Dispose() }
    Invoke-Control $Window 'panel-retry'
    Assert-PanelPreferences $Window $true 3 'count-retried'

    $script:stage = 'switch save denied, previous setting restored'
    $hash = (Get-FileHash -LiteralPath $configuration).Hash
    $lock = [IO.File]::Open($configuration, 'Open', 'Read', 'Read')
    try {
        Invoke-Control $Window 'panel-show-recent'
        $tree = Wait-Controls $Window @('panel-show-error','panel-retry','panel-recent-limit') @('panel-show-recent')
        if ($tree['panel-show-error'].name -cne "Couldn’t save visibility. The previous setting was restored.") {
            throw 'wrong switch save feedback'
        }
        Wait-CountText $Window '3'
        if ((Get-FileHash -LiteralPath $configuration).Hash -ne $hash) { throw 'failed toggle touched TOML' }
        [Threading.Thread]::Sleep(200)
        Save-Client $Window 'switch-failed' | Out-Null
    } finally { $lock.Dispose() }
    Invoke-PreferenceKey $Window 'panel-retry' 13
    Assert-PanelPreferences $Window $false 3 'switch-retried-by-keyboard'
    if (-not $ButtonOnly) {
        $tree = Wait-Controls $Window @('panel-show-recent')
        if (-not $tree['panel-show-recent'].focused) { throw 'retry removed the keyboard focus target' }
    }
    [Threading.Thread]::Sleep(200)
    Save-Client $Window 'recent-hidden-en' | Out-Null
}

function Test-PanelHistoryVisibility {
    param([IntPtr]$Window)
    $script:stage = 'real commands record activity while recent labels are hidden'
    $panel = Open-PreferencePanel $Window @() 'hidden-before-activity'
    Invoke-Control $panel 'app.toggle-theme'
    Wait-TestValue 'theme = "dark"'
    Assert-RecentRows $panel @() 'hidden-after-command'
    Invoke-Control $panel 'app.guide'
    Wait-PreferenceReturn $Window
    Wait-Controls $Window @('guide-shortcuts') | Out-Null
    Invoke-Control $Window 'nav-panel'
    Assert-PanelPreferences $Window $false 3 'hidden-after-navigation'
    $panel = Open-PreferencePanel $Window @() 'hidden-after-guide'
    Send-Key $panel 13
    Wait-PreferenceReturn $Window
    Wait-Controls $Window @('panel-show-recent') | Out-Null
    $recorded = @('app.settings','app.guide','app.toggle-theme')
    Assert-PanelHistory $recorded

    $script:stage = 'show three real recent commands and reduce to most recent'
    Invoke-PreferenceKey $Window 'panel-show-recent' 32
    Assert-PanelPreferences $Window $true 3 'enable-recent-space'
    $panel = Open-PreferencePanel $Window $recorded 'three-recent-markers'
    Save-Client $panel 'recent-three-en' | Out-Null
    Close-PreferencePanel $Window $panel
    Set-CountDraft $Window '1'
    Send-Key $Window 9
    Assert-PanelPreferences $Window $true 1 'limit-one'
    $panel = Open-PreferencePanel $Window @('app.settings') 'one-recent-marker'
    Save-Client $panel 'recent-one-en' | Out-Null
    Close-PreferencePanel $Window $panel

    $script:stage = 'blur and toggle must persist both edits'
    Set-CountDraft $Window '2'
    Invoke-Control $Window 'panel-show-recent'
    Assert-PanelPreferences $Window $false 2 'rapid-edits'
    $panel = Open-PreferencePanel $Window @() 'hidden-again'
    Close-PreferencePanel $Window $panel
    Close-PreferenceProcess $Window
    Assert-PanelHistory ($recorded + 'app.quit')
}

function Test-PanelPage {
    $script:stage = 'initial panel settings'
    $script:locale = 'en'
    $window = Start-PreferenceProcess -Language en
    Set-PreferenceLayout $window 120 light
    Invoke-Control $window 'accent-lake'
    Wait-TestValue 'accent = "lake"'
    Invoke-Control $window 'nav-panel'
    Assert-PanelPreferences $window $true 5 'defaults'
    Save-Client $window 'preferences-en' | Out-Null
    $panel = Open-PreferencePanel $window @() 'no-artificial-history'
    Close-PreferencePanel $window $panel
    Test-CountEditing $window
    Test-PanelWriteFaults $window
    Test-PanelHistoryVisibility $window

    $script:stage = 'restart hidden, restore recent labels in Chinese on narrow display'
    $window = Start-PreferenceProcess -Language en
    Wait-Controls $window @('theme-dark','accent-lake') @('theme-dark','accent-lake') | Out-Null
    Set-PreferenceLayout $window 96 dark
    Invoke-Control $window 'nav-panel'
    Assert-PanelPreferences $window $false 2 'restart-hidden'
    $panel = Open-PreferencePanel $window @() 'restart-hidden-markers'
    Close-PreferencePanel $window $panel
    Set-PanelLanguage $window zh
    Invoke-Control $window 'panel-show-recent'
    Assert-PanelPreferences $window $true 2 'restore-saved-limit'
    Save-Client $window 'preferences-narrow-zh' | Out-Null
    $panel = Open-PreferencePanel $window @('app.quit','app.settings') 'latest-two-after-restart'
    Save-Client $panel 'recent-two-zh' | Out-Null
    Close-PreferencePanel $window $panel
    Set-CountDraft $window '20'
    Send-Key $window 13
    Assert-PanelPreferences $window $true 20 'maximum-zh'
    $all = @('app.quit','app.settings','app.guide','app.toggle-theme')
    $panel = Open-PreferencePanel $window $all 'maximum-shows-only-existing-commands'
    Save-Client $panel 'recent-four-zh' | Out-Null
    Close-PreferencePanel $window $panel
    Close-PreferenceProcess $window

    $script:stage = 'restart in Chinese and verify saved visible limit'
    $window = Start-PreferenceProcess -Language zh
    Set-PreferenceLayout $window 120 light
    Invoke-Control $window 'nav-panel'
    Assert-PanelPreferences $window $true 20 'restart-shown'
    $panel = Open-PreferencePanel $window $all 'restart-four-markers'
    Close-PreferencePanel $window $panel
    Close-PreferenceProcess $window
    Assert-PanelHistory $all
}

$case = if ($ButtonOnly) { 'pbutton' } else { 'panel' }
Invoke-PreferenceSuite $case $Binary ${function:Test-PanelPage}

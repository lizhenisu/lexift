#Requires -Version 7.4
using namespace Lexift.Appearance
[CmdletBinding()]
param([string]$Binary='target/m4/lexift-next-native.exe')

. (Join-Path $PSScriptRoot 'bootstrap.ps1')
. (Join-Path $PSScriptRoot 'confirm.ps1')

function Test-Menu {
    param([IntPtr]$Window)
    $script:stage = 'keyboard menu'
    Send-Key $Window 9
    Send-Key $Window 36
    Save-Client $Window 'keyboard-home' | Out-Null
    Send-Key $Window 13
    Wait-Controls $Window @('startup') @('nav-general') | Out-Null
    Send-Key $Window 35
    Send-Key $Window 32
    Wait-Controls $Window @('about-license') @('nav-about') | Out-Null
    Send-Key $Window 38
    Send-Key $Window 13
    Wait-Controls $Window @('guide-key') @('nav-guide') | Out-Null
    Send-Key $Window 40
    Send-Key $Window 13
    Wait-Controls $Window @('about-license') @('nav-about') | Out-Null
    Send-Key $Window 9
    Wait-Controls $Window @('open-panel') | Out-Null
    Send-Key $Window 9 16
    Send-Key $Window 36
    Send-Key $Window 13
    Wait-Controls $Window @('startup') @('nav-general') | Out-Null
    Write-Record 'checks.jsonl' @{test='keyboard'; arrows=$true; home=$true; end=$true; enter=$true; space=$true; reverse_tab=$true}
}

function Test-Drafts {
    $window = Start-PreferenceProcess
    Test-Menu $window
    Invoke-Control $window nav-appearance
    Set-PreferenceLayout $window 96 dark
    $script:stage = 'recording escape without draft'
    Invoke-Control $window nav-shortcuts
    Invoke-Control $window shortcut-record
    Wait-Controls $window @('shortcut-listening') | Out-Null
    Send-Key $window 27
    Wait-Absent $window @('shortcut-listening','shortcut-apply')
    $script:stage = 'keep review through language and page changes'
    New-Candidate $window
    Invoke-Control $window nav-general
    Invoke-Control $window zh-CN
    $script:settingsTitle = 'Lexift Next · 设置'
    Wait-TestValue 'language = "zh-CN"'
    Assert-MainWindow $window
    Invoke-Control $window nav-guide
    Wait-Text $window guide-key 'Alt+Space'
    Invoke-Control $window guide-shortcuts
    Wait-Controls $window @('shortcut-candidate','shortcut-apply') | Out-Null
    Save-Client $window draft-zh | Out-Null
    $script:stage = 'cancel close then reject panel quit'
    Send-Key $window 115 18
    Wait-Dialog $window '放弃更改'
    Save-Client $window dialog-close-zh | Out-Null
    Invoke-Control $window dialog-cancel
    Wait-Absent $window @('dialog-ok')
    Wait-Controls $window @('shortcut-candidate') | Out-Null
    $panel = Open-HotPanel 32 $window
    Invoke-PanelCommand $panel quit app.quit
    Assert-MainWindow $window
    Wait-Dialog $window '放弃并退出'
    Save-Client $window dialog-quit-zh | Out-Null
    Send-Key $window 27
    Wait-Absent $window @('dialog-ok')
    Wait-Controls $window @('shortcut-candidate') | Out-Null
    Wait-KeyState 119 $true
    Wait-TestValue 'hotkey = "Alt\+Space"'
    if (Test-Path (Join-Path $directory 'recent.sqlite3')) { Assert-History }
    $script:stage = 'discard draft on close and reopen'
    [Desktop]::Close($app.Id,$window)
    Wait-Dialog $window '放弃更改'
    Invoke-Control $window dialog-ok
    Wait-Window $settingsTitle -Closed
    Set-TestFocus
    $panel = Open-HotPanel
    Invoke-PanelCommand $panel settings app.settings
    $window = Wait-Window $settingsTitle
    Invoke-Control $window nav-shortcuts
    Wait-Controls $window @('shortcut-record') | Out-Null
    Wait-Absent $window @('shortcut-candidate')
    Write-Record 'checks.jsonl' @{test='draft'; language=$true; close_cancelled=$true; quit_cancelled=$true; unchanged=$true; discard_on_close=$true}
    $script:stage = 'explicit reset discards draft and restores the launch language'
    New-Candidate $window
    Invoke-Control $window nav-privacy
    Submit-Dialog $window preferences-reset '恢复默认'
    $script:settingsTitle = 'Lexift Next · Settings'
    Assert-MainWindow $window
    Wait-TestValue 'language = "en"'
    Wait-Text $window app-feedback 'Default settings restored.'
    Invoke-Control $window nav-shortcuts
    Wait-Controls $window @('shortcut-record') | Out-Null
    Wait-Absent $window @('shortcut-candidate')
    $script:stage = 'explicit discard and quit'
    New-Candidate $window
    $panel = Open-HotPanel 32 $window
    Invoke-PanelCommand $panel quit app.quit
    Assert-MainWindow $window
    Wait-Dialog $window 'Discard and quit'
    Save-Client $window dialog-quit-en | Out-Null
    Invoke-Control $window dialog-ok
    Confirm-Exit
    Wait-KeyState 32 $true
    Wait-KeyState 119 $true
    Assert-History @('app.settings','app.quit')
    Write-Record 'checks.jsonl' @{test='reset_and_quit'; draft_reset=$true; language_reset=$true; explicit_quit=$true; hotkeys_released=$true}
}

Invoke-PreferenceSuite drafts $Binary ${function:Test-Drafts}

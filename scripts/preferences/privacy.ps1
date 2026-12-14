#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
[CmdletBinding()]
param([string]$Binary='target/m4/lexift-next-native.exe')

. (Join-Path $PSScriptRoot 'bootstrap.ps1')
. (Join-Path $PSScriptRoot 'confirm.ps1')
. (Join-Path $PSScriptRoot 'startup-fixture.ps1')

function Test-HistoryLock {
    param([IntPtr]$Window)
    $writer = [Diagnostics.Process]::new()
    $start = $writer.StartInfo
    $start.FileName = (Get-Command python -CommandType Application | Select-Object -First 1).Source
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardInput = $true
    foreach ($arg in '-I','-B',(Join-Path $PSScriptRoot 'history.py'),(Join-Path $directory 'recent.sqlite3'),'lock') {
        $start.ArgumentList.Add($arg)
    }
    try {
        if (-not $writer.Start()) { throw 'cannot start test writer' }
        try {
            $ready = $writer.StandardOutput.ReadLineAsync()
            if (-not $ready.Wait(5000) -or $ready.Result -cne 'locked') { throw 'database was not locked' }
            Submit-Dialog $Window history-clear 'Clear history'
            Wait-Text $Window app-feedback "Couldn’t clear recent commands. Try again shortly."
            Wait-Text $Window history-count '1 recorded command'
            Save-Client $Window locked-db | Out-Null
            Assert-History @('app.guide')
        } finally {
            if (-not $writer.HasExited) {
                $writer.StandardInput.WriteLine('release')
                $writer.StandardInput.Close()
                if (-not $writer.WaitForExit(2500)) { $writer.Kill(); throw 'test writer failed to exit' }
            }
        }
        if ($writer.ExitCode -ne 0) { throw 'test writer failed' }
    } finally { $writer.Dispose() }
}

function Test-Privacy {
    Initialize-RunFixture
    $script:stage = 'seed an independent profile'
    $window = Start-PreferenceProcess
    Set-PreferenceLayout $window 120 light
    Invoke-Control $window accent-lake
    Wait-TestValue 'accent = "lake"'
    Invoke-Control $window nav-general
    Invoke-Control $window startup
    Wait-Controls $window @('startup') @('startup') | Out-Null
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while (-not (Read-RunFixture)) {
        if ($timer.ElapsedMilliseconds -gt 1500) { throw 'fixture registration absent' }
        [Threading.Thread]::Sleep(24)
    }
    Invoke-Control $window nav-panel
    Invoke-Control $window panel-show-recent
    Wait-TestValue 'show_recent = false'
    Invoke-Control $window nav-shortcuts
    New-Candidate $window
    Invoke-Control $window shortcut-apply
    Wait-KeyState 119 $false
    Wait-KeyState 32 $true
    Wait-TestValue 'hotkey = "Alt\+F8"'
    $panel = Open-HotPanel 119 $window
    Invoke-PanelCommand $panel guide app.guide
    Assert-MainWindow $window
    Wait-Text $window guide-key 'Alt+F8'
    Invoke-Control $window nav-privacy
    Wait-Text $window history-count '1 recorded command'
    Assert-History @('app.guide')
    $digest = (Get-FileHash -LiteralPath $configuration).Hash
    $script:stage = 'cancel the two independent confirmations'
    foreach ($id in 'preferences-reset','history-clear') {
        $action = if ($id -eq 'history-clear') { 'Clear history' } else { 'Restore defaults' }
        Invoke-Control $window $id
        Wait-Dialog $window $action
        Save-Client $window "$id-dialog" | Out-Null
        Send-Key $window 75 17
        if ([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero) { throw 'Ctrl+K bypassed confirmation' }
        Send-Key $window 27
        Wait-Absent $window @('dialog-cancel','dialog-ok')
        Submit-Dialog $window $id $action -Cancel
        Wait-Text $window history-count '1 recorded command'
        if ($digest -cne (Get-FileHash -LiteralPath $configuration).Hash -or -not (Read-RunFixture)) { throw 'cancel changed preferences' }
        Assert-History @('app.guide')
    }
    Write-Record 'checks.jsonl' @{test='cancel'; escape=2; mouse=2; modal=$true}
    $script:stage = 'default key blocked while resetting'
    $blocker = [Source]::new(1,32)
    try {
        if (-not [Desktop]::Owned($app.Id,$window)) { throw 'window is gone' }
        Submit-Dialog $window preferences-reset 'Restore defaults'
        Wait-Text $window app-feedback 'Alt+Space is in use. Your settings were kept.'
        Save-Client $window occupied | Out-Null
        if ($digest -cne (Get-FileHash -LiteralPath $configuration).Hash -or -not (Read-RunFixture)) { throw 'conflict changed preferences' }
        Test-ActualKey $window 119
    } finally { $blocker.Dispose() }
    Wait-KeyState 32 $true
    $script:stage = 'restore startup and hotkey after a sharing violation'
    $lock = [IO.File]::Open($configuration,'Open','Read','Read')
    try {
        Submit-Dialog $window preferences-reset 'Restore defaults'
        Wait-Text $window app-feedback "Couldn’t reset settings. Check write permissions and retry."
        Save-Client $window locked-config | Out-Null
        if ($digest -cne (Get-FileHash -LiteralPath $configuration).Hash -or -not (Read-RunFixture)) { throw 'failed reset changed preferences' }
        Wait-KeyState 32 $true
        Test-ActualKey $window 119
    } finally { $lock.Dispose() }
    Write-Record 'checks.jsonl' @{test='rollback'; conflict=$true; sharing_violation=$true; startup_preserved=$true; old_hotkey=$true}
    $script:stage = 'retry reset and preserve history'
    $marker = Join-Path $directory 'delay-reset'
    [IO.File]::WriteAllText($marker,'test')
    Submit-Dialog $window preferences-reset 'Restore defaults'
    Wait-Text $window reset-progress 'Restoring defaults…'
    Wait-Absent $window @('nav-appearance','open-panel','preferences-reset')
    Send-Key $window 75 17
    [Desktop]::Close($app.Id,$window)
    Wait-Text $window reset-progress 'Restoring defaults…'
    Assert-MainWindow $window
    Wait-Absent $window @('app-feedback')
    Save-Client $window resetting | Out-Null
    Remove-Item -LiteralPath $marker
    Wait-Text $window app-feedback 'Default settings restored.'
    Wait-Text $window history-count '1 recorded command'
    Wait-KeyState 32 $false
    Wait-KeyState 119 $true
    foreach ($pattern in 'language = "en"','theme = "system"','hotkey = "Alt\+Space"','accent = "lavender"','recent_limit = 5','show_recent = true') {
        Wait-TestValue $pattern
    }
    if (Read-RunFixture) { throw 'startup persisted despite reset' }
    Assert-History @('app.guide')
    $panel = Open-HotPanel 32 $window
    Wait-Controls $panel @('recent-app.guide') | Out-Null
    Send-Key $panel 27
    Assert-MainWindow $window
    Invoke-Control $window nav-guide
    Wait-Text $window guide-key 'Alt+Space'
    Invoke-Control $window nav-privacy
    Write-Record 'checks.jsonl' @{test='reset'; defaults=$true; guide=$true; history_preserved=$true; startup_cleared=$true}
    $resetDigest = (Get-FileHash $configuration).Hash
    $script:stage = 'clear with busy database'
    Test-HistoryLock $window
    $script:stage = 'retry clear and check on-disk state'
    Submit-Dialog $window history-clear 'Clear history'
    Wait-Text $window app-feedback 'Recent commands cleared.'
    Wait-Text $window history-count 'No recent commands'
    if ((Wait-Controls $window @('history-clear'))['history-clear'].enabled) { throw 'empty clear is enabled' }
    Assert-History
    if ($resetDigest -cne (Get-FileHash $configuration).Hash) { throw 'history clear changed preferences' }
    Save-Client $window cleared | Out-Null
    $panel = Open-HotPanel 32 $window
    Wait-Absent $panel @('recent-app.guide')
    Send-Key $panel 27
    Assert-MainWindow $window
    Close-PreferenceProcess $window
    Assert-History @('app.quit')
    $script:stage = 'a retired command is still visible to privacy controls'
    python -I -B (Join-Path $PSScriptRoot 'history.py') (Join-Path $directory 'recent.sqlite3') retire
    if ($LASTEXITCODE) { throw 'could not seed retired command' }
    Assert-History @('test.retired')
    $window = Start-PreferenceProcess
    Invoke-Control $window nav-privacy
    Wait-Text $window history-count '1 recorded command'
    Submit-Dialog $window history-clear 'Clear history'
    Wait-Text $window history-count 'No recent commands'
    Assert-History
    Close-PreferenceProcess $window
    Assert-History @('app.quit')
    Write-Record 'checks.jsonl' @{test='clear'; busy_db=$true; retry=$true; empty=$true; config_preserved=$true; restart=$true; quit_recorded=$true}
}

Invoke-PreferenceSuite privacy $Binary ${function:Test-Privacy} ${function:Clear-RunFixture}

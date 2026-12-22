using namespace Lexift.Appearance
using namespace Lexift.Background

function Start-OcrSettings {
    $script:stage='launch'
    if ($null -ne $script:app -or -not [Source]::Free(1,32)) { throw 'controlled launch unavailable' }
    Set-TestFocus
    $script:settingsTitle=if ($locale -eq 'zh') { 'Lexift Next · 设置' } else { 'Lexift Next · Settings' }
    $script:app=New-Launch @("--$locale",'--ocr-settings','--test-ocr-archives',$archiveRoot)
    $ready=Join-Path $directory 'ready'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -ge 5500) { throw 'isolated launch failed' }
        [Threading.Thread]::Sleep(20)
    } until ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    Assert-OcrProfile
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    Wait-KeyState 32 $false
    $script:window=Wait-Window $settingsTitle
    Wait-OcrIdle @('ocr-enabled','ocr-base-status','ocr-korean-status') | Out-Null
    Click-Ocr 'nav-appearance'
    $theme=if (($requestedDpi -eq 96) -eq ($locale -eq 'en')) { 'light' } else { 'dark' }
    Set-PreferenceLayout $window $requestedDpi $theme
    Click-Ocr 'nav-ocr'
    Wait-OcrIdle @('ocr-enabled','ocr-language','ocr-base-status','ocr-korean-status') | Out-Null
}

function Set-TestLanguage {
    param([int]$Steps,[string]$Expected)
    Click-Ocr 'ocr-language'
    for ($i=0;$i -lt [Math]::Abs($Steps);++$i) {
        $key=if ($Steps -gt 0) {40} else {38}
        Send-Key $window $key
    }
    Send-Key $window 13
    $script:stage="language/$Expected"
    Wait-TestValue ('(?m)^ocr_language\s*=\s*"'+$Expected+'"\s*$')
    Wait-OcrControls @('ocr-language') -Enabled @('ocr-language') | Out-Null
}

function Test-OcrInitial {
    $script:stage='fresh-profile'
    $tree=Wait-OcrIdle @('ocr-base-download','ocr-korean-download','ocr-korean-auto')
    if (-not $tree['ocr-enabled'].checked -or $tree['ocr-korean-auto'].checked -or
        $tree['ocr-korean-auto'].enabled -or $tree['ocr-korean-download'].enabled -or
        -not $tree['ocr-base-download'].enabled) {throw 'initial state'}
    Assert-OcrPackages
    Save-OcrView 'initial'
    Click-Ocr 'ocr-base-details'
    Save-OcrView 'contents'
    Click-Ocr 'ocr-base-details'
    Set-TestLanguage 1 'interface'
    Set-TestLanguage 6 'ko'
    Assert-OcrPackages
    Click-Ocr 'ocr-base-download'
    Wait-OcrControls @('ocr-dialog-cancel','ocr-dialog-approve') | Out-Null
    Save-OcrView 'confirm-install'
    Send-Key $window 13
    Wait-OcrControls @('ocr-base-download') -Absent @('ocr-dialog-approve','ocr-base-cancel') | Out-Null
    Assert-OcrPackages
    Write-Record 'checks.jsonl' @{test='local-only'; defaults=$true; language_only=$true; enter_dismissed=$true}
}

function Test-OcrCancellation {
    Confirm-Ocr 'ocr-base-download'
    Wait-OcrControls @('ocr-base-cancel') | Out-Null
    Save-OcrView 'progress'
    Click-Ocr 'ocr-base-cancel'
    Wait-OcrIdle @('ocr-base-download') | Out-Null
    Assert-OcrPackages
    Write-Record 'checks.jsonl' @{test='cancel'; staging_removed=$true}
}

function Test-OcrInstall {
    Confirm-Ocr 'ocr-base-download'
    Wait-OcrControls @('ocr-base-cancel') | Out-Null
    Click-Ocr 'nav-appearance'
    Wait-OcrControls @('theme-light') | Out-Null
    Click-Ocr 'nav-ocr'
    Wait-OcrIdle @('ocr-base-remove','ocr-korean-download') | Out-Null
    Assert-OcrPackages -Base
    Save-OcrView 'base-only'
    Confirm-Ocr 'ocr-korean-download'
    Wait-OcrIdle @('ocr-korean-remove') | Out-Null
    Assert-OcrPackages -Base -Korean
    Click-Ocr 'ocr-korean-auto'
    Wait-TestValue '(?m)^ocr_korean_auto\s*=\s*true\s*$'
    Save-OcrView 'installed'
    Click-Ocr 'ocr-enabled'
    Wait-TestValue '(?m)^ocr_enabled\s*=\s*false\s*$'
    Assert-OcrPackages -Base -Korean
    Close-PreferenceProcess $window
    Start-OcrSettings
    $tree=Wait-OcrIdle @('ocr-base-remove','ocr-korean-remove')
    if ($tree['ocr-enabled'].checked -ne $false -or $tree['ocr-korean-auto'].checked -ne $true) {
        throw 'switches not persisted'
    }
    Wait-TestValue '(?m)^ocr_language\s*=\s*"ko"\s*$'
    Click-Ocr 'ocr-enabled'
    $tree=Wait-OcrControls @('ocr-enabled') -Enabled @('ocr-enabled')
    if ($tree['ocr-enabled'].checked -ne $true) {throw 'recognition not reenabled'}
    Assert-OcrPackages -Base -Korean
    Write-Record 'checks.jsonl' @{test='installed'; hashes_checked=11; restart=$true; selection_persisted=$true}
}

function Test-OcrRepair {
    $script:stage='test-damage'
    Set-OcrTestDamage
    Click-Ocr 'ocr-refresh'
    $tree=Wait-OcrIdle @('ocr-korean-download','ocr-korean-remove')
    $name=$tree['ocr-korean-status'].name
    if ($name -cnotin '韩文扩展 · 已损坏','Korean extension · Damaged') { throw 'damaged resource not flagged' }
    Save-OcrView 'damaged'
    Confirm-Ocr 'ocr-korean-download'
    Wait-OcrIdle @('ocr-korean-remove') | Out-Null
    Assert-OcrPackages -Base -Korean
    Write-Record 'checks.jsonl' @{test='repair'; invalid_hash=$true; full_digests_checked=$true}
}

function Test-OcrRetirement {
    Click-Ocr 'ocr-base-remove'
    Wait-OcrControls @('ocr-dialog-approve') | Out-Null
    Save-OcrView 'confirm-remove'
    Send-Key $window 27
    Wait-OcrControls @('ocr-base-remove') -Absent @('ocr-dialog-approve') | Out-Null
    Assert-OcrPackages -Base -Korean
    Confirm-Ocr 'ocr-korean-remove'
    $tree=Wait-OcrIdle @('ocr-korean-download')
    Assert-OcrPackages -Base
    if (-not $tree['ocr-korean-auto'].enabled -or $tree['ocr-korean-auto'].checked -ne $true) {
        throw 'active preference cannot be corrected'
    }
    Click-Ocr 'ocr-korean-auto'
    Wait-OcrIdle @('ocr-korean-download') | Out-Null
    Confirm-Ocr 'ocr-korean-download'
    Wait-OcrIdle @('ocr-korean-remove') | Out-Null
    Assert-OcrPackages -Base -Korean
    Confirm-Ocr 'ocr-base-remove'
    Wait-OcrIdle @('ocr-base-download','ocr-korean-download') | Out-Null
    Assert-OcrPackages
    Write-Record 'checks.jsonl' @{test='removal'; escape_preserves=$true; separate_and_cascade=$true}
    Confirm-Ocr 'ocr-base-download'
    Wait-OcrControls @('ocr-base-cancel') | Out-Null
    $script:stage='close-staging'
    [Desktop]::Close($app.Id,$window)
    Wait-Window $settingsTitle -Closed
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while ([IO.Directory]::GetFileSystemEntries($ocrRoot,'.incoming-*').Length -gt 0) {
        if ($timer.ElapsedMilliseconds -gt 3200) { throw 'staging survived settings window' }
        [Threading.Thread]::Sleep(25)
    }
    Assert-OcrPackages
    Quit-FromPanel
    Assert-OcrPackages
    Write-Record 'checks.jsonl' @{test='closed'; language=$locale; dpi=$requestedDpi; staging_removed=$true}
}

# Exercise application shutdown with an acquisition in progress. The
# transfer pause belongs to the local archives fixture only.
function Test-OcrQuitActive {
    $script:stage='quit-prepare'
    Assert-OcrPackages
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Confirm-Ocr 'ocr-base-download'
    [void](Wait-OcrControls @('ocr-base-cancel'))
    $script:stage='quit-staging'
    do {
        Assert-OcrProfile
        if ([IO.Directory]::Exists($ocrRoot) -and [IO.Directory]::GetDirectories($ocrRoot,'.incoming-*').Length -eq 1) {break}
        if ($timer.ElapsedMilliseconds -gt 2200) {throw 'local transfer did not stage'}
        [Threading.Thread]::Sleep(15)
    } while ($true)
    $panel=Open-HotPanel 32 $window
    [Desktop]::Unicode($app.Id,$panel,'quit')
    [void](Wait-Controls $panel @('app.quit'))
    $app.Refresh()
    $workers=$app.Threads.Count
    $handles=$app.HandleCount
    $processId=$app.Id
    if ($workers -lt 1 -or $handles -lt 1 -or ![Desktop]::Owned($processId,$window) -or
        [IO.Directory]::GetDirectories($ocrRoot,'.incoming-*').Length -ne 1) {
        throw 'not an active settings transfer'
    }
    Write-Record 'checks.jsonl' @{test='quit-staging';threads=$workers;handles=$handles;
        before_ms=$timer.ElapsedMilliseconds;staging=1;settings_open=$true}
    $script:stage='quit-exit'
    $timer.Restart()
    Send-Key $panel 13
    Confirm-Exit
    $duration=$timer.ElapsedMilliseconds
    Wait-KeyState 32 $true
    if ([Desktop]::Alive($processId,$panel) -or [Desktop]::Alive($processId,$window)) {throw 'owned window remained'}
    $script:stage='quit-retirement'
    $staging=if ([IO.Directory]::Exists($ocrRoot)) {
        [IO.Directory]::GetDirectories($ocrRoot,'.incoming-*').Length
    } else { 0 }
    Write-Record 'checks.jsonl' @{test='quit-exit';elapsed_ms=$duration;exit_code=0;staging=$staging;
        windows=0;hotkey_released=$true}
    Assert-OcrPackages
    # Use the same profile for a new process to check exclusivity and recovery.
    $script:stage='quit-reopen'
    Start-OcrSettings
    [void](Wait-OcrIdle @('ocr-base-download'))
    Assert-OcrPackages
    Close-PreferenceProcess $window
    Assert-OcrPackages
    Write-Record 'checks.jsonl' @{test='quit-restart';reopened=$true;released=$true}
}

using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation
using namespace Lexift.HistoryTests

function Wait-EscapeRegistration([bool]$Free) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        [Threading.Thread]::Sleep(68)
        Wait-TestFocus
        if ([Lexift.Background.Source]::Free(0,27) -eq $Free) {return}
    } while ($timer.ElapsedMilliseconds -lt 1600)
    throw 'Escape scope changed'
}

function Test-PassiveDismissal {
    $script:stage="$tag/dismissal"
    $owner=[Lexift.Appearance.Desktop]::Client($PID,$source.Window)
    $x=$owner.Left+[int]($owner.Width/2)
    $y=$owner.Top+[int]($owner.Height/2)
    [Lexift.Appearance.Desktop]::Move($x,$y)
    Wait-EscapeRegistration $true
    $frame=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
    [Lexift.Appearance.Desktop]::Move(($frame.Left+60),($frame.Top+25))
    Wait-EscapeRegistration $false
    [Lexift.Appearance.Desktop]::Move($x,$y)
    Wait-EscapeRegistration $true
    Click-History 'clipboard-pin'
    Wait-EscapeRegistration $true
    [Lexift.Appearance.Desktop]::Click($PID,$source.Window,$x,$y)
    [Threading.Thread]::Sleep(190)
    Wait-Count 0
    Click-History 'clipboard-pin'
    $script:stage="$tag/dismissal"
    [Lexift.Appearance.Desktop]::Move(($frame.Left+82),($frame.Top+25))
    Wait-EscapeRegistration $false
    if ($requestedDpi -eq 120) {
        [Lexift.HistoryTests.Passive]::EscapeMessage($app.Id,$window,$source.Window)
    } else {
        [Lexift.Appearance.Desktop]::Click($PID,$source.Window,$x,$y)
    }
    Wait-Window $title -Closed
    Wait-EscapeRegistration $true
    Write-Record 'checks.jsonl' @{
        test=$stage; actual_outside_click=($requestedDpi -eq 96); synthetic_escape_message=($requestedDpi -eq 120)
        pinned_preserved=$true; scoped_hotkey=$true
    }
}

function Wait-Count {
    param([int]$Expected)
    $script:stage="$tag/count-$Expected"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-HistoryTree @('clipboard-title')
        if ($tree['clipboard-title'].name.EndsWith(" · $Expected",[StringComparison]::Ordinal)) {return}
        [Threading.Thread]::Sleep(32)
    } while ($timer.ElapsedMilliseconds -lt 3800)
    throw 'unexpected row count'
}
function Assert-Transfer {
    param([ValidateSet('copy','paste')][string]$Action)
    $script:stage="$tag/proof-$Action"
    $file=Join-Path $directory "history-$Action.sha256"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ([IO.File]::Exists($file)) {
            Assert-HistoryRoot
            if (-not [Lexift.Installation.Native]::Inspect($file,$false)) {throw 'receipt changed'}
            $expected=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($sample)))
            if ([Convert]::ToHexString((Read-HistoryEvidence "history-$Action.sha256")) -cne $expected) {throw 'wrong synthetic output'}
            Write-Record 'checks.jsonl' @{test=$stage; confirmed=$true; simulated_target=$true}
            return
        }
        [Threading.Thread]::Sleep(30)
    } while ($timer.ElapsedMilliseconds -lt 3500)
    throw 'missing receipt'
}

function Assert-HistoryDisclosure([string]$Location,[switch]$Recording) {
    $script:stage="$tag/disclosure-$Location"
    $row=(Wait-HistoryTree @('history-detail'))['history-detail']
    $label=if ($Recording) {
        if ($locale -eq 'zh') {'暂停后保留已有记录，不再读取新内容。'}
        else {'Pausing keeps saved entries and stops reading new copies.'}
    } elseif ($locale -eq 'zh') {'启用后在本机加密保存当前和之后复制的文字。可在设置中暂停记录。'} else {'Save current and future clipboard text encrypted on this device. Pause recording in Settings.'}
    $client=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
    $area=$row.bounds
    if ($row.name -cne $label -or $row.focused -or $area.Left -lt $client.Left-1 -or
        $area.Top -lt $client.Top-1 -or $area.Right -gt $client.Right+1 -or $area.Bottom -gt $client.Bottom+1) {
        throw 'history disclosure clipped or inaccessible'
    }
    Write-Record 'checks.jsonl' @{test=$stage;visible=$true;recording=$Recording.IsPresent}
}

function Test-HistoryPreference {
    $script:stage="$tag/settings"
    $script:passive=$false
    $tree=Wait-HistoryTree @('history-record','history-limit','history-clear')
    if (-not $tree['history-record'].checked -or -not $tree['history-clear'].enabled) {throw 'settings initial'}
    Assert-HistoryDisclosure 'recording' -Recording
    Save-HistoryView 'settings'
    Click-History 'history-limit'
    Send-Key $window 65 17
    [Lexift.Appearance.Desktop]::Unicode($app.Id,$window,'201')
    Send-Key $window 13
    Wait-HistoryTree @('history-limit-error') | Out-Null
    Send-Key $window 27
    Wait-HistoryTree @('history-limit') @('history-limit-error') | Out-Null
    Send-Key $window 65 17
    [Lexift.Appearance.Desktop]::Unicode($app.Id,$window,'１０')
    Send-Key $window 13
    $configuration=$prefs
    Wait-TestValue '(?m)^limit\s*=\s*10\s*$'
    Wait-HistoryTree @('history-apply') -Enabled @('history-record') | Out-Null
    Click-History 'history-record'
    Wait-TestValue '(?m)^enabled\s*=\s*false\s*$'
    $tree=Wait-HistoryTree @('history-record') -Enabled @('history-clear')
    if ($tree['history-record'].checked) {throw 'pause failed'}
    Assert-HistoryDisclosure 'paused'
    Save-HistoryView 'paused'
    Click-History 'history-clear'
    Wait-HistoryTree @('clipboard-clear-cancel','clipboard-clear-confirm') | Out-Null
    Send-Key $window 13
    Wait-HistoryTree @('history-clear') @('clipboard-clear-confirm') @('history-clear') | Out-Null
    Close-HistoryWindow
}

function Test-HistoryCorruption {
    $archive=Join-Path $directory 'history/clipboard-history.dat'
    $prefs=Join-Path $directory 'clipboard.toml'
    Assert-HistoryRoot
    if ([IO.Path]::Exists($prefs) -or [IO.Path]::Exists($archive)){throw 'fixture not empty'}
    Start-HistoryWindow 'text'
    Click-History 'clipboard-enable'
    Wait-Count 12
    Close-HistoryWindow
    $script:stage="$tag/checked-corruption"
    Assert-HistoryRoot
    $file=[Lexift.Installation.Native]::Inspect($archive,$false)
    $settings=[Lexift.Installation.Native]::Hash($prefs)
    $sealed=[Lexift.Installation.Native]::Hash($archive)
    $stream=[IO.File]::Open($archive,'Open','ReadWrite','None')
    try {
        if (!$file -or [Lexift.Installation.Native]::FileIdentity($stream.SafeFileHandle) -cne $file -or
            $stream.Length -lt 64 -or $stream.Length -gt 65536 -or
            [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)) -cne $sealed){
            throw 'archive substitution'
        }
        if ($locale -eq 'zh' -and $requestedDpi -eq 96) {
            $damage='extra'
            $stream.Position=$stream.Length
            $stream.WriteByte(0x7e)
        } elseif ($requestedDpi -eq 96) {
            $damage='truncated'
            $stream.SetLength($stream.Length-1)
        } else {
            $damage=if ($locale -eq 'zh'){'header'}else{'sealed'}
            $position=if ($damage -eq 'header'){0}else{$stream.Length-1}
            $stream.Position=$position
            $byte=$stream.ReadByte()
            $stream.Position=$position
            $stream.WriteByte(($byte -bxor 1))
        }
        $stream.Flush($true)
    } finally {$stream.Dispose()}
    $bad=[Lexift.Installation.Native]::Hash($archive)
    if ($bad -ceq $sealed){throw 'negative control unchanged'}
    foreach ($attempt in 'cancel','clear') {
        Start-HistoryWindow 'settings'
        $script:stage="$tag/corrupt-$attempt"
        $tree=Wait-HistoryTree @('history-preferences-error','history-record') -Enabled @('history-clear')
        if (!$tree['history-record'].checked -or [Lexift.Installation.Native]::Hash($archive) -cne $bad){throw 'early recovery changed data'}
        if ($attempt -eq 'cancel') {Save-HistoryView 'corrupt'}
        Click-History 'history-clear'
        [void](Wait-HistoryTree @('clipboard-clear-cancel','clipboard-clear-confirm'))
        if ($attempt -eq 'cancel'){
            Send-Key $window 27
            [void](Wait-HistoryTree @('history-preferences-error') @('clipboard-clear-confirm') @('history-clear'))
            if ([Lexift.Installation.Native]::Hash($archive) -cne $bad) {throw 'Escape modified data'}
        }else{
            Click-History 'clipboard-clear-confirm'
            $tree=Wait-HistoryTree @('history-clear') @('history-preferences-error','clipboard-clear-confirm') @('history-record')
            if ($tree['history-clear'].enabled -or !$tree['history-record'].checked -or [Lexift.Installation.Native]::Hash($archive) -ceq $bad){throw 'explicit recovery failed'}
        }
        Close-HistoryWindow
        if ([Lexift.Installation.Native]::Hash($prefs) -cne $settings){throw 'recovery changed preferences'}
    }
    Start-HistoryWindow 'text'
    Wait-Count 0
    Close-HistoryWindow
    Write-Record 'checks.jsonl' @{test="$tag/corruption";damage=$damage;cancel_preserved=$true;recovered_empty=$true;preferences_unchanged=$true}
}

function Test-TextHistory {
    $prefs=Join-Path $directory 'clipboard.toml'
    $archive=Join-Path $directory 'history/clipboard-history.dat'
    $sample="  Morning light"+[char]13+[char]10+"早上好，世界。"+[char]13+[char]10+"아침 햇살  "
    Start-HistoryWindow 'text'
    Wait-HistoryTree @('clipboard-enable','clipboard-settings','clipboard-pin') | Out-Null
    if ([IO.Path]::Exists($prefs) -or [IO.Path]::Exists($archive)) {throw 'implicit consent'}
    Assert-HistoryDisclosure 'first'
    Save-HistoryView 'first'
    if ($GeometryOnly) {
        Test-PassiveGeometry
        Test-PassiveDismissal
        Close-HistoryWindow
        return
    }
    [Lexift.Appearance.Desktop]::Place($app.Id,$window,$display,340,300)
    Assert-HistoryDisclosure 'compact'
    Save-HistoryView 'compact'
    Click-History 'clipboard-enable'
    Wait-TestFocus
    Wait-Count 12
    if (-not [Lexift.Installation.Native]::Inspect($archive,$false) -or -not [Lexift.Installation.Native]::Inspect($prefs,$false)) {throw 'history storage'}
    foreach ($path in $archive,$prefs) {
        if ([Text.Encoding]::UTF8.GetString([IO.File]::ReadAllBytes($path)).Contains('Morning light')) {throw 'unprotected payload'}
    }
    [Lexift.Appearance.Desktop]::Place($app.Id,$window,$display,420,420)
    Wait-HistoryTree @('clipboard-copy-12','clipboard-delete-11','clipboard-paste-12') | Out-Null
    Save-HistoryView 'records'
    Test-PassiveGeometry
    Click-History 'clipboard-copy-12'
    Wait-TestFocus
    Assert-Transfer 'copy'
    Save-HistoryView 'copied'
    [Threading.Thread]::Sleep(1560)
    $tree=Wait-HistoryTree @('clipboard-copy-12')
    if ($tree['clipboard-copy-12'].name -cnotin '复制','Copy') {throw 'receipt timer'}
    Click-History 'clipboard-paste-12'
    Wait-HistoryTree @('clipboard-error','clipboard-dismiss')|Out-Null
    if ([IO.Path]::Exists((Join-Path $directory 'history-paste.sha256'))) {throw 'unwritable target accepted'}
    Save-HistoryView 'readonly'
    Click-History 'clipboard-dismiss'
    Wait-HistoryTree @('clipboard-delete-11') @('clipboard-error')|Out-Null
    Click-History 'clipboard-delete-11'
    Wait-Count 12
    Save-HistoryView 'confirm-delete'
    Click-History 'clipboard-delete-11'
    Wait-Count 11
    Wait-TestFocus
    New-HistoryData 'history-target' 'writable'
    if ($requestedDpi -eq 120) {
        Click-History 'clipboard-pin'
        Click-History 'clipboard-paste-12'
        Assert-Transfer 'paste'
        Wait-Count 11
        Wait-TestFocus
        $previousWindow=$window
        Click-History 'clipboard-settings'
        $script:window=Wait-Window $settingsTitle
        if (-not [Lexift.Appearance.Desktop]::Owned($app.Id,$previousWindow)) {throw 'pinned retired'}
        [Lexift.Appearance.Desktop]::Close($app.Id,$previousWindow)
        Wait-Window $title -Closed
        $script:title=$settingsTitle
    } else {
        Click-History 'clipboard-paste-12'
        Assert-Transfer 'paste'
        Wait-Window $title -Closed
        Wait-TestFocus
        Stop-HistorySession
        Start-HistoryWindow 'settings'
    }
    Test-HistoryPreference
    Start-HistoryWindow 'text'
    Wait-Count 10
    Save-HistoryView 'reopened'
    Close-HistoryWindow
    Start-HistoryWindow 'settings'
    $tree=Wait-HistoryTree @('history-record','history-clear') -Enabled @('history-clear')
    if ($tree['history-record'].checked) {throw 'pause not retained'}
    $hashBefore=[Lexift.Installation.Native]::Hash($archive)
    $lock=[IO.File]::Open($archive,'Open','Read','Read')
    try {
        Click-History 'history-clear'
        Click-History 'clipboard-clear-confirm'
        $tree=Wait-HistoryTree @('history-preferences-error') @('history-retry') @('history-clear')
        $expected=if($locale -ceq 'zh'){'未能清空历史，请再次确认。'}else{"Couldn’t clear history. Confirm again to retry."}
        if ($tree['history-preferences-error'].name -cne $expected){throw 'clear must prompt for a fresh decision'}
        Save-HistoryView 'locked-clear'
        if ([Lexift.Installation.Native]::Hash($archive) -cne $hashBefore) { throw 'locked file changed' }
    } finally { $lock.Dispose() }
    Click-History 'history-clear'
    Save-HistoryView 'confirm-clear'
    Click-History 'clipboard-clear-confirm'
    $tree=Wait-HistoryTree @('history-clear') @('history-preferences-error','clipboard-clear-confirm') @('history-record')
    if ($tree['history-clear'].enabled -or $tree['history-record'].checked) {throw 'clear changed preference'}
    Close-HistoryWindow
    Start-HistoryWindow 'text'
    Wait-Count 0
    Test-PassiveDismissal
    Close-HistoryWindow
    Write-Record 'checks.jsonl' @{test="$tag/preferences"; paused=$true; persisted_count=10; clear_guard=$true; lock_denied=$true}
}

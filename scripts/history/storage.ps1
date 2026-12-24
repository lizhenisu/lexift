using namespace Lexift.Appearance
using namespace Lexift.HistoryTests
using namespace Lexift.Installation

function Test-ArchivePermissions {
    # Exercise the attribute guard without starting the foreground host.
    $stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
    $test=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot "../../target/m11/history/checks/$stamp"))
    if ([Lexift.Installation.Native]::Inspect($test,$true)){throw 'archive control collision'}
    [void][IO.Directory]::CreateDirectory((Join-Path $test 'history'))
    $owner=[Lexift.Installation.Native]::Inspect($test,$true)
    $file=Join-Path $test 'history/clipboard-history.dat'
    $stream=[IO.File]::Open($file,'CreateNew','Write','None')
    try {
        $stream.Write([byte[]](1,2,3,4,5,6))
        $id=[Lexift.Installation.Native]::FileIdentity($stream.SafeFileHandle)
    }finally{$stream.Dispose()}
    $before=[Lexift.Installation.Native]::Hash($file)
    $rejected=$false
    try{[Lexift.HistoryTests.Archive]::ChangeReadOnly($test,$owner,"$id-X",$true)}
    catch [System.Management.Automation.MethodInvocationException]{$rejected=$true}
    if (!$rejected){throw 'unmatched file accepted'}
    [Lexift.HistoryTests.Archive]::ChangeReadOnly($test,$owner,$id,$true)
    try {
        if (!([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReadOnly)){throw 'attribute injection failed'}
    }finally{[Lexift.HistoryTests.Archive]::ChangeReadOnly($test,$owner,$id,$false)}
    if (([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReadOnly) -or
        [Lexift.Installation.Native]::Hash($file) -cne $before){throw 'archive control changed'}
}

function Assert-StorageArchive {
    Assert-HistoryRoot
    if ($kind -cne 'text' -or $archive -cne (Join-Path $directory 'history/clipboard-history.dat') -or
        ![Lexift.Installation.Native]::Inspect($archive,$false)){throw 'unverified archive'}
    $items=@([IO.Directory]::GetFileSystemEntries((Join-Path $directory 'history')))
    if ($items.Count -ne 1 -or $items[0] -cne $archive){throw 'unsettled archive publication'}
    $bytes=[IO.File]::ReadAllBytes($archive)
    $prefix='LexiftNext:history'+[char]1
    if ($bytes.Length -lt 64 -or $bytes.Length -gt 65536 -or
        [Text.Encoding]::ASCII.GetString($bytes,0,$prefix.Length) -cne $prefix -or
        [BitConverter]::ToUInt32($bytes,$prefix.Length) -ne $bytes.Length-$prefix.Length-4){
        throw 'missing encrypted history envelope'
    }
    foreach($encoding in [Text.Encoding]::UTF8,[Text.Encoding]::Unicode,[Text.Encoding]::BigEndianUnicode){
        foreach ($start in 0,1){
            $contents=$encoding.GetString($bytes,$start,($bytes.Length-$start))
            if ($contents.Contains('Morning light') -or $contents.Contains('Fixture pending')){
                throw 'plaintext present in archive'
            }
        }
    }
    return [Lexift.Installation.Native]::Hash($archive)
}

function Assert-HistoryRetryVisible([string]$Id) {
    $tree=Wait-HistoryTree @('clipboard-error','clipboard-settings',$Id) -Enabled @($Id)
    $control=$tree[$Id].bounds
    $errorBox=$tree['clipboard-error'].bounds
    $settingsBox=$tree['clipboard-settings'].bounds
    if ($control.Bottom -gt $errorBox.Top+1 -or $errorBox.Bottom -gt $settingsBox.Top+1) {
        throw 'error blocked the retry or settings control'
    }
    if ($Id -ceq 'clipboard-delete-12' -and $errorBox.Height -gt 28*$requestedDpi/96) {
        throw 'compact delete warning wrapped to a second line'
    }
    Write-Record 'checks.jsonl' @{test="$tag/inline";primary=$Id;
        message_height=[int]$errorBox.Height;gap=[int]($errorBox.Top-$control.Bottom);footer_gap=[int]($settingsBox.Top-$errorBox.Bottom)}
}

function Start-StorageQuit([switch]$WhilePending) {
    $script:stage="$tag/prepare-quit"
    if ([Desktop]::Owned($app.Id,$window)){
        [Desktop]::Close($app.Id,$window)
        Wait-Window $title -Closed
    }
    Set-TestFocus
    [Desktop]::Move(($display.Work.Left+213),($display.Work.Top+160))
    $panel=Open-HotPanel
    [Desktop]::Unicode($app.Id,$panel,'quit')
    [void](Wait-Controls $panel @('app.quit'))
    [Threading.Thread]::Sleep(75)
    Assert-HistoryRoot
    if ($WhilePending -and [IO.Path]::Exists($archive)){throw 'writer was already finished'}
    $script:stage="$tag/requested-quit"
    $script:quitTime=[Diagnostics.Stopwatch]::StartNew()
    Send-Key $panel 13
}

function Test-StorageFailure([bool]$Discard){
    New-HistoryData 'history-target' 'exit-failure'
    Start-HistoryWindow 'text'
    Click-History 'clipboard-enable'
    Wait-Count 12
    Close-HistoryWindow
    $original=Assert-StorageArchive
    Start-HistoryWindow 'settings'
    $configuration=$prefs
    Click-History 'history-record'
    Wait-TestValue '(?m)^enabled\s*=\s*false\s*$'
    [void](Wait-HistoryTree @('history-record') -Enabled @('history-record'))
    $file=[Lexift.Installation.Native]::Inspect($archive,$false)
    $lock=[IO.File]::Open($archive,'Open','Read','Read')
    try {
        if (!$file -or [Lexift.Installation.Native]::FileIdentity($lock.SafeFileHandle) -cne $file){
            throw 'archive changed'
        }
        Click-History 'history-record'
        Wait-TestValue '(?m)^enabled\s*=\s*true\s*$'
        [void](Wait-HistoryTree @('history-preferences-error') -Enabled @('history-retry'))
        if ((Assert-StorageArchive) -cne $original){throw 'early write replaced archive'}
        Start-StorageQuit
        $script:window=Wait-Window $settingsTitle
        $script:title=$settingsTitle
        $script:passive=$false
        $script:stage="$tag/await-confirmation"
        $actions=@('history-exit-cancel','history-exit-confirm')
        [void](Wait-HistoryTree $actions -Enabled $actions)
        [Threading.Thread]::Sleep(285)
        Save-HistoryView 'confirm-exit'
        $script:stage="$tag/decide-quit"
        if ((Assert-StorageArchive) -cne $original){throw 'unapproved publication'}
        if ($Discard){
            Click-History 'history-exit-confirm'
            Confirm-Exit
            Wait-KeyState 32 $true
            Wait-KeyState 65 (!$BusyAnnotation)
        } else {
            Send-Key $window $(if ($requestedDpi -eq 96){13}else{27})
            [void](Wait-HistoryTree @('history-retry') $actions @('history-retry'))
            if ($app.HasExited){throw 'dismissal quit the process'}
        }
        if ((Assert-StorageArchive) -cne $original){throw 'failed exit changed archive'}
    } finally { $lock.Dispose() }
    if (!$Discard) {
        Click-History 'history-retry'
        [void](Wait-HistoryTree @('history-record') @('history-preferences-error','history-retry') @('history-record'))
        if ((Assert-StorageArchive) -ceq $original){throw 'retry did not publish'}
        Close-HistoryWindow
    }
    $count=if($Discard){12}else{13}
    Start-HistoryWindow 'text'
    Wait-Count $count
    $sample=if($Discard){"  Morning light"+[char]13+[char]10+"早上好，世界。"+[char]13+[char]10+"아침 햇살  "}else{'Fixture pending'}
    Click-History "clipboard-copy-$count"
    Assert-Transfer 'copy'
    Close-HistoryWindow
    Write-Record 'checks.jsonl' @{test="$tag/reopen";first_preserved=$true;discard_approved=$Discard;retry=(!$Discard);count=$count}
}

function Test-HistorySettingsWrite {
    Start-HistoryWindow 'text'
    Click-History 'clipboard-enable'
    Wait-Count 12
    Close-HistoryWindow
    $saved=Assert-StorageArchive
    $configuration=$prefs
    Start-HistoryWindow 'settings'
    foreach ($operation in 'pause','limit','enable') {
        $script:stage="$tag/$operation"
        $oldEnabled=$operation -ceq 'pause'
        $tree=Wait-HistoryTree @('history-record','history-limit') @('history-retry') @('history-record')
        if ($tree['history-record'].checked -ne $oldEnabled){throw 'wrong initial recording state'}
        if ($operation -ceq 'limit'){
            Click-History 'history-limit'
            Send-Key $window 65 17
            [Desktop]::Unicode($app.Id,$window,'91')
            [void](Wait-HistoryTree @('history-apply') -Enabled @('history-apply'))
        }
        $control=if ($operation -ceq 'limit'){'history-apply'}else{'history-record'}
        $expected=switch ($operation) {
            pause {if ($locale -ceq 'zh'){'未能暂停记录，请重试。'}else{"Couldn’t pause recording. Try again."}}
            limit {if ($locale -ceq 'zh'){'保留条数未保存，请重新应用。'}else{"Couldn’t save the limit. Select Apply to try again."}}
            enable {if ($locale -ceq 'zh'){'未能启用记录，请重试。'}else{"Couldn’t start recording. Try again."}}
        }
        Assert-HistoryRoot
        $id=[Lexift.Installation.Native]::Inspect($prefs,$false)
        $initial=[Lexift.Installation.Native]::Hash($prefs)
        $lock=[IO.File]::Open($prefs,'Open','Read','Read')
        try {
            if (!$id -or [Lexift.Installation.Native]::FileIdentity($lock.SafeFileHandle) -cne $id){
                throw 'preference lock target changed'
            }
            Click-History $control
            $script:stage="$tag/$operation-denied"
            $tree=Wait-HistoryTree @('history-record','history-preferences-error') @('history-retry') @($control)
            if ($tree['history-record'].checked -ne $oldEnabled -or $tree['history-preferences-error'].name -cne $expected -or
                [Lexift.Installation.Native]::Hash($prefs) -cne $initial -or (Assert-StorageArchive) -cne $saved){
                throw 'failed preference was misreported or persisted'
            }
            Save-HistoryView "$operation-denied"
        } finally {$lock.Dispose()}
        Click-History $control
        $script:stage="$tag/$operation-recovered"
        $pattern=switch ($operation) {
            pause {'(?m)^enabled\s*=\s*false\s*$'}
            limit {'(?m)^limit\s*=\s*91\s*$'}
            enable {'(?m)^enabled\s*=\s*true\s*$'}
        }
        Wait-TestValue $pattern
        $tree=Wait-HistoryTree @('history-record') @('history-retry','history-preferences-error') @('history-record')
        if ($tree['history-record'].checked -ne ($operation -ceq 'enable') -or
            [Lexift.Installation.Native]::Hash($prefs) -ceq $initial){throw 'preference retry was not committed'}
        Write-Record 'checks.jsonl' @{test=$stage;original_control=$control;retry_saved=$true;archive_unchanged_on_error=$true}
    }
    Close-HistoryWindow
    Start-HistoryWindow 'text'
    Wait-Count 12
    Wait-TestValue '(?m)^limit\s*=\s*91\s*$'
    Wait-TestValue '(?m)^enabled\s*=\s*true\s*$'
    Close-HistoryWindow
    Write-Record 'checks.jsonl' @{test="$tag/restarted";count=12;limit=91;enabled=$true}
}

function Test-HistoryStorage([string]$Case) {
    Assert-HistoryRoot
    $archive=Join-Path $directory 'history/clipboard-history.dat'
    $prefs=Join-Path $directory 'clipboard.toml'
    if ($Case -in 'retry','discard'){Test-StorageFailure ($Case -eq 'discard');return}
    if ($Case -eq 'preferences'){Test-HistorySettingsWrite;return}
    if ($Case.StartsWith('review-')){Test-QueuedClear $Case;return}
    if ($Case -eq 'consent'){
        New-HistoryData 'clipboard.toml' "version = 1`nenabled = false`nlimit = 50`n"
    }
    if ($Case -eq 'slow'){New-HistoryData 'history-target' 'slow-write'}
    Start-HistoryWindow 'text'
    [void](Wait-HistoryTree @('clipboard-enable'))
    if ($Case -in 'consent','readonly'){
        [Desktop]::Place($app.Id,$window,$display,340,300)
        [Threading.Thread]::Sleep(170)
    }
    if ($Case -eq 'consent') {
        $original=[Lexift.Installation.Native]::Hash($prefs)
        $lock=[IO.File]::Open($prefs,'Open','Read','Read')
        try {
            Click-History 'clipboard-enable'
            $tree=Wait-HistoryTree @('clipboard-error') -Enabled @('clipboard-enable')
            $message=if($locale -ceq 'zh'){'未能启用记录，请重试。'}else{"Couldn’t start recording. Try again."}
            if ($tree['clipboard-error'].name -cne $message){throw 'wrong error on first consent'}
            Wait-Count 0
            if ([Lexift.Installation.Native]::Hash($prefs) -cne $original -or [IO.Path]::Exists($archive)){
                throw 'uncommitted permission recorded data'
            }
            Save-HistoryView 'consent-denied'
            Assert-HistoryRetryVisible 'clipboard-enable'
        }finally{$lock.Dispose()}
    }
    Click-History 'clipboard-enable'
    if ($Case -eq 'slow'){
        $script:stage="$tag/slow-writer"
        $ready=Join-Path $directory 'history-samples-ready'
        $timer=[Diagnostics.Stopwatch]::StartNew()
        do {
            Assert-HistoryRoot
            if ($timer.ElapsedMilliseconds -gt 1500 -or $app.HasExited){throw 'no admitted samples'}
            [Threading.Thread]::Sleep(12)
        }until([Lexift.Installation.Native]::Inspect($ready,$false))
        if ((Read-HistoryEvidence 'history-samples-ready')[0] -ne 12){throw 'wrong pending sample count'}
        Start-StorageQuit -WhilePending
        Confirm-Exit
        $elapsed=$quitTime.ElapsedMilliseconds
        Wait-KeyState 32 $true
        Wait-KeyState 65 (!$BusyAnnotation)
        if ($elapsed -lt 200 -or $elapsed -gt 5000){throw 'unmeasurable writer wait'}
        [void](Assert-StorageArchive)
        Start-HistoryWindow 'text'
        Wait-Count 12
        $sample="  Morning light"+[char]13+[char]10+"早上好，世界。"+[char]13+[char]10+"아침 햇살  "
        Click-History 'clipboard-copy-12'
        Assert-Transfer 'copy'
        Close-HistoryWindow
        Write-Record 'checks.jsonl' @{test="$tag/drained";admitted=12;restored=12;delay_ms=1800;quit_ms=$elapsed}
        return
    }
    Wait-Count 12
    [void](Wait-HistoryTree @('clipboard-delete-12') @('clipboard-error') @('clipboard-delete-12'))
    $original=Assert-StorageArchive
    if ($Case -eq 'readonly'){
        $file=[Lexift.Installation.Native]::Inspect($archive,$false)
        [Lexift.HistoryTests.Archive]::ChangeReadOnly($directory,$dirKey,$file,$true)
        try {
            Click-History 'clipboard-delete-12'
            Click-History 'clipboard-delete-12'
            $tree=Wait-HistoryTree @('clipboard-error') -Enabled @('clipboard-delete-12')
            $message=if($locale -ceq 'zh'){'未能删除记录，请再次确认。'}else{"Couldn’t delete this entry. Confirm again to retry."}
            if ($tree['clipboard-error'].name -cne $message){throw 'delete must prompt for a fresh decision'}
            Wait-Count 12
            if ((Assert-StorageArchive) -cne $original){throw 'readonly archive changed'}
            Save-HistoryView 'readonly-archive'
            Assert-HistoryRetryVisible 'clipboard-delete-12'
        } finally {
            [Lexift.HistoryTests.Archive]::ChangeReadOnly($directory,$dirKey,$file,$false)
        }
        Click-History 'clipboard-delete-12'
        Click-History 'clipboard-delete-12'
        Wait-Count 11
        if ((Assert-StorageArchive) -ceq $original){throw 'removal did not persist'}
    }
    Close-HistoryWindow
    Start-HistoryWindow 'text'
    $expected=if($Case -eq 'readonly'){11}else{12}
    Wait-Count $expected
    Close-HistoryWindow
    Write-Record 'checks.jsonl' @{test="$tag/retry";failed_without_change=$true;retried=$true;count=$expected}
}

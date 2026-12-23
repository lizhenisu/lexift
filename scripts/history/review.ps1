using namespace Lexift.Appearance

function Wait-HistoryReview([string]$Phase,[int]$Expected){
    $name="history-review-$Phase"
    $file=Join-Path $directory $name
    $script:stage="$tag/$Phase"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-HistoryRoot
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 6200){throw 'clear decision missing'}
        [Threading.Thread]::Sleep(22)
    }until([Lexift.Installation.Native]::Inspect($file,$false))
    if ((Read-HistoryEvidence $name)[0] -ne $Expected){throw 'wrong clear decision'}
}

function Test-QueuedClear([ValidateSet('review-new','review-page','review-close')][string]$Case){
    $new=$Case -ceq 'review-new'
    New-HistoryData 'history-target' $(if($new){'review-new'}else{'review-hold'})
    Start-HistoryWindow 'text'
    Click-History 'clipboard-enable'
    Wait-Count 12
    Close-HistoryWindow
    $before=Assert-StorageArchive
    $settings=[Lexift.Installation.Native]::Hash($prefs)
    Start-HistoryWindow 'settings'
    Click-History 'history-clear'
    Click-History 'clipboard-clear-confirm'
    Wait-HistoryReview 'ready' 1
    [void](Wait-HistoryTree @('history-record') @('clipboard-clear-confirm') @('history-clear'))
    if ((Assert-StorageArchive) -cne $before){throw 'clear ran before the command was released'}
    if ($Case -ceq 'review-page'){
        Invoke-Control $window 'nav-general'
        [void](Wait-Controls $window @('nav-general','nav-history','startup') @('nav-general'))
        Invoke-Control $window 'nav-history'
        [void](Wait-Controls $window @('nav-history','history-limit') @('nav-history'))
    }elseif ($Case -ceq 'review-close'){
        [Desktop]::Close($app.Id,$window)
        Wait-Window $title -Closed
        Wait-HistoryWindowRelease $window
    }
    New-HistoryData 'history-release' 'continue'
    Wait-HistoryReview 'done' $(if($new){1}else{2})
    if ($new){
        $tree=Wait-HistoryTree @('history-preferences-error') -Enabled @('history-clear')
        $expected=if($locale -ceq 'zh'){'内容已更改，请重试。'}else{'The contents changed. Try again.'}
        if ($tree['history-preferences-error'].name -cne $expected){throw 'stale clear was not reported'}
        Save-HistoryView 'new-record'
    }
    if (((Assert-StorageArchive) -cne $before) -ne $new){throw 'unreviewed clear changed the file'}
    Close-HistoryWindow
    $expectedCount=if($new){13}else{12}
    Start-HistoryWindow 'text'
    Wait-Count $expectedCount
    if ($new){
        $sample='Fixture pending'
        Click-History 'clipboard-copy-13'
        Assert-Transfer 'copy'
    }
    Close-HistoryWindow
    Start-HistoryWindow 'settings'
    Click-History 'history-clear'
    Click-History 'clipboard-clear-confirm'
    $tree=Wait-HistoryTree @('history-clear') @('history-preferences-error','clipboard-clear-confirm') @('history-record')
    if ($tree['history-clear'].enabled -or !$tree['history-record'].checked){throw 'new confirmation failed'}
    Close-HistoryWindow
    Start-HistoryWindow 'text'
    Wait-Count 0
    Close-HistoryWindow
    if ([Lexift.Installation.Native]::Hash($prefs) -cne $settings){throw 'clear changed recording consent'}
    Write-Record 'checks.jsonl' @{test="$tag/review";confirmed_again=$true;preserved=$expectedCount;
        unchanged_settings=$true;final_count=0;dispatched=$new}
}

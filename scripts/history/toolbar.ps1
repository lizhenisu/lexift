using namespace Lexift.Appearance
using namespace Lexift.Background

function Invoke-HistorySelection([string]$Step) {
    $script:stage="$tag/select-$Step"
    Assert-HistoryRoot
    $source.VerifyFocus()
    $field=[Desktop]::Client($PID,$source.Field)
    if (!$display.Work.Contains($field) -or $field.Width -lt 280 -or $field.Height -lt 16){
        throw 'selection field outside controlled display'
    }
    $first=[int]($field.Left+4)
    $last=[int]($field.Left+260)
    $y=[int]($field.Top+$field.Height/2)
    if ($Step -ceq 'pinned'){[Desktop]::Drag($PID,$source.Field,$last,$y,($first-$last),0)}
    else{[Desktop]::Drag($PID,$source.Field,$first,$y,($last-$first),0)}
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Wait-TestFocus
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 4600){throw 'selection toolbar missing'}
        [Threading.Thread]::Sleep(25)
        $bar=[Desktop]::Find($app.Id,'Lexift Next')
    }while ($bar -eq [IntPtr]::Zero)
    $buttons=Wait-Controls $bar @('selection-translate','selection-copy','selection-history')
    $expected=if($locale -eq 'zh'){'剪贴板历史'}else{'Clipboard history'}
    if ($buttons['selection-history'].name -cne $expected -or
        $buttons['selection-translate'].x -ge $buttons['selection-copy'].x -or
        $buttons['selection-copy'].x -ge $buttons['selection-history'].x -or
        [Desktop]::GetDpiForWindow($bar) -ne $requestedDpi){
        throw 'third toolbar action unavailable'
    }
    if ($Step -ceq 'pinned') {
        if (![Desktop]::Owned($app.Id,$window)){throw 'new selection retired the pinned window'}
    } elseif ($Step -ceq 'again') {
        Wait-Window $title -Closed
        Wait-HistoryWindowRelease $window
    }
    [Threading.Thread]::Sleep(130)
    $source.VerifyFocus()
    [void](Save-Client $bar "$tag-$Step")
    Invoke-Control $bar 'selection-history'
    Wait-HistoryWindowRelease $bar
    $timer.Restart()
    do {
        Wait-TestFocus
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 4500){throw 'passive history did not appear'}
        [Threading.Thread]::Sleep(22)
        $created=[Desktop]::Find($app.Id,$title)
    }while ($created -eq [IntPtr]::Zero)
    if ($Step -ceq 'pinned' -and $created -ne $window){throw 'pinned window not reused'}
    $style=[Lexift.Background.Source]::GetWindowLongW($created,-20)
    if (($style -band 0x08040080) -ne 0x08000080 -or [Desktop]::GetDpiForWindow($created) -ne $requestedDpi){
        throw 'incorrect passive history policy'
    }
    $script:window=$created
    $source.VerifyFocus()
    Write-Record 'checks.jsonl' @{test=$stage;position=3;passive=$true;toolbar_destroyed=$true;focus_retained=$true}
}

function Test-HistoryToolbar {
    Assert-HistoryRoot
    $source.Choose('toolbar')
    $source.Place(($display.Work.Left+36),($display.Work.Top+74))
    Start-HistoryWindow 'background'
    $script:title=if ($locale -eq 'zh'){'Lexift Next · 剪贴板历史'}else{'Lexift Next · Clipboard history'}
    $script:passive=$true
    [Threading.Thread]::Sleep(240)
    Invoke-HistorySelection 'first'
    Wait-Count 0
    [void](Wait-HistoryTree @('clipboard-enable','clipboard-pin'))
    Save-HistoryView 'before-consent'
    if ([IO.Path]::Exists((Join-Path $directory 'clipboard.toml')) -or
        [IO.Path]::Exists((Join-Path $directory 'history/clipboard-history.dat'))){throw 'unrequested recording'}
    Click-History 'clipboard-pin'
    $tree=Wait-HistoryTree @('clipboard-pin')
    if (!$tree['clipboard-pin'].checked){throw 'pin state missing'}
    $prior=[Desktop]::Client($app.Id,$window)
    Invoke-HistorySelection 'pinned'
    if (![Desktop]::Client($app.Id,$window).Equals($prior)){throw 'pinned history moved on reuse'}
    Click-History 'clipboard-enable'
    Wait-Count 12
    Click-History 'clipboard-pin'
    $tree=Wait-HistoryTree @('clipboard-pin')
    if ($tree['clipboard-pin'].checked){throw 'unpin failed'}
    Invoke-HistorySelection 'again'
    Wait-Count 12
    Save-HistoryView 'same-records'
    Click-History 'clipboard-close'
    Wait-Window $title -Closed
    Wait-HistoryWindowRelease $window
    [Threading.Thread]::Sleep(230)
    $source.VerifyFocus()
    if ([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero){throw 'toolbar returned after dismissal'}
    Stop-HistorySession
    Write-Record 'checks.jsonl' @{test="$tag/toolbar";original_released=$true;pinned_reused=$true;no_implicit_enable=$true;
        no_restored_toolbar=$true;reopened=12}
}

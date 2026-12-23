using namespace Lexift.Appearance

function Test-HistoryFeedback {
    Assert-HistoryRoot
    New-HistoryData 'history-target' 'writable'
    Start-HistoryWindow 'text'
    Click-History 'clipboard-enable'
    Wait-Count 12
    [Desktop]::Place($app.Id,$window,$display,340,300)
    $sample="  Morning light"+[char]13+[char]10+"早上好，世界。"+[char]13+[char]10+"아침 햇살  "
    $copy=Join-Path $directory 'history-copy.sha256'
    $paste=Join-Path $directory 'history-paste.sha256'
    Assert-HistoryRoot
    # Only an empty file created here is deleted by the closing handle.
    # A failed proof is reported to the UI, not a real clipboard outage.
    $reservation=[IO.FileStream]::new($copy,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,
        [IO.FileShare]::None,1,[IO.FileOptions]::DeleteOnClose)
    try {
        Click-History 'clipboard-copy-12'
        $script:stage="$tag/rejection-shield"
        $tree=Wait-HistoryTree @('clipboard-error','clipboard-dismiss') -Enabled @('clipboard-copy-12')
        Save-HistoryView 'failed-copy'
        $banner=$tree['clipboard-error'].bounds
        $hit=$false
        foreach($id in $tree.Keys){
            if ($id -cnotmatch '^clipboard-paste-\d+$'){continue}
            $row=$tree[$id].bounds
            $left=[Math]::Max($banner.Left,$row.Left)
            $right=[Math]::Min($banner.Right,$row.Right)
            $top=[Math]::Max($banner.Top,$row.Top)
            $bottom=[Math]::Min($banner.Bottom,$row.Bottom)
            if ($bottom-$top -lt 5 -or $right-$left -lt 24){continue}
            $x=[int](($left+$right)/2)
            $y=[int](($top+$bottom)/2)
            $client=[Desktop]::Client($app.Id,$window)
            if ($x -le $client.Left -or $x -ge $client.Right -or $y -le $client.Top -or $y -ge $client.Bottom){
                throw 'unsafe notification bounds'
            }
            Wait-TestFocus
            [Desktop]::Click($app.Id,$window,$x,$y)
            $hit=$true
            break
        }
        if (!$hit){throw 'failure notification did not overlap a valid row'}
        [Threading.Thread]::Sleep(200)
        [void](Wait-HistoryTree @('clipboard-error','clipboard-dismiss'))
        if ([IO.Path]::Exists($paste)){throw 'failure passed a click through to the row'}
        Click-History 'clipboard-dismiss'
        [void](Wait-HistoryTree @('clipboard-copy-12') @('clipboard-error'))
    } finally { $reservation.Dispose() }
    if ([IO.Path]::Exists($copy)){throw 'occupied proof was not released'}
    Click-History 'clipboard-copy-12'
    Assert-Transfer 'copy'
    $script:stage="$tag/receipt-duration"
    $reference=[Lexift.Installation.Native]::Hash($copy)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $other=if ($locale -eq 'zh'){'复制'}else{'Copy'}
    $first=Wait-HistoryTree @('clipboard-copy-12','clipboard-copy-11')
    if ($first['clipboard-copy-12'].name -ceq $other -or $first['clipboard-copy-11'].name -cne $other){
        throw 'success not scoped to original row'
    }
    do {
        $state=Wait-HistoryTree @('clipboard-copy-12')
        if ($state['clipboard-copy-12'].name -ceq $other){break}
        if ($timer.ElapsedMilliseconds -gt 2050){throw 'success never retired'}
        [Threading.Thread]::Sleep(30)
    }while($true)
    $duration=$timer.ElapsedMilliseconds
    if ($duration -lt 1030 -or $duration -gt 2100){throw 'unexpected success duration'}
    Click-History 'clipboard-delete-11'
    Wait-Count 12
    Click-History 'clipboard-delete-12'
    Wait-Count 12
    Click-History 'clipboard-delete-11'
    Wait-Count 12
    Click-History 'clipboard-delete-11'
    Wait-Count 11
    [void](Wait-HistoryTree @('clipboard-copy-12') @('clipboard-delete-11'))
    Wait-TestFocus
    if ([Lexift.Installation.Native]::Hash($copy) -cne $reference -or [IO.Path]::Exists($paste)){
        throw 'unrelated transfer changed'
    }
    Close-HistoryWindow
    Start-HistoryWindow 'text'
    Wait-Count 11
    [void](Wait-HistoryTree @('clipboard-copy-12') @('clipboard-delete-11','clipboard-error'))
    Close-HistoryWindow
    Write-Record 'checks.jsonl' @{test="$tag/feedback";failure_injected='receipt';press_consumed=$true
        receipt_remaining_ms=$duration;retry_verified=$true;removed=11;survivors=11}
}

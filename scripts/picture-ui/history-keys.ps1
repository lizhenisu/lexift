#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests
using namespace System.Windows.Automation

function Read-PictureHistoryFocus([IntPtr]$Window) {
    Confirm-PictureFixture
    if (![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window) {
        throw 'history keyboard target lost'
    }
    $hostElement=[AutomationElement]::FromHandle($Window)
    if ($hostElement.Current.ProcessId -ne $app.Id) {throw 'history keyboard target lost'}
    $condition=[PropertyCondition]::new([AutomationElement]::HasKeyboardFocusProperty,$true)
    $focused=$hostElement.FindFirst([TreeScope]::Descendants,$condition)
    if ($null -ne $focused) {
        $id=$focused.Current.AutomationId
        if ($id -cmatch '^images-(clear|close|edit|pin|copy|delete|save|row-\d+)$'){return $id}
    }
    return 'other'
}

function Enable-PictureHistoryReceipt {
    Confirm-PictureFixture
    # The history window has already been opened without a seed marker.
    # Enable only the file receiver for a real imported image in this session.
    if ($identity -cnotmatch '^p(en|zh)(96|120)-[a-f0-9]{32}$' -or
        $directory -cne (Join-Path $root "target/m3/profiles/$identity")) {throw 'history fixture scope'}
    $marker=Join-Path $directory 'history-fixture'
    $stream=[IO.File]::Open($marker,'CreateNew','ReadWrite','Read')
    try {
        $bytes=[Text.Encoding]::ASCII.GetBytes('images')
        $stream.Write($bytes,0,$bytes.Length)
        $stream.Flush($true)
        $token=[Native]::FileIdentity($stream.SafeFileHandle)
    } finally {$stream.Dispose()}
    if (!$token -or [Native]::Inspect($marker,$false) -cne $token) {throw 'history fixture scope'}
}

function Assert-PictureHistoryRow($Tree,[string]$Row) {
    $entries=@($Tree.Keys | Where-Object {$_ -cmatch '^images-row-\d+$'})
    if ($entries.Count -ne 1 -or $entries[0] -cne $Row -or !$Tree[$Row].selected -or
        $Tree[$Row].name -notmatch '400 × 240') {throw 'history copy changed selection'}
}

function Test-ImageHistoryKeyboard {
    $script:stage="$tag/import"
    $title=if ($zh){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $path=Join-Path $directory 'history-copy.png'
    if ([Native]::Inspect((Join-Path $directory 'history-fixture'),$false) -or
        [Native]::Inspect($path,$false)) {throw 'history fixture scope'}
    $initial=Wait-Window $editorTitle
    [void](Wait-PictureReady $initial '400 × 240 px')
    Send-Key $initial 67 17
    Assert-FixturePixels 'copied' 'source'
    Wait-Window 'Lexift Next' -Closed
    Send-Key $initial 27
    Wait-Window $editorTitle -Closed
    Invoke-PictureAction 'history.images' 'tpls'
    $history=Wait-Window $title
    $tree=Wait-Controls $history @('images-copy','images-edit','images-preview')
    $row=@($tree.Keys | Where-Object {$_ -cmatch '^images-row-\d+$'})
    if ($row.Count -ne 1){throw 'history copy changed selection'}
    $row=$row[0]
    Assert-PictureHistoryRow $tree $row
    if ($suite -eq 'historyFault') {
        # Missing receiver fails inside the test sink after painting the PNG.
        # A retry must work from the same row, without opening a new browser.
        $script:stage="$tag/unavailable"
        Invoke-Control $history 'images-copy'
        $tree=Wait-Controls $history @('images-error','images-copy',$row)
        Assert-PictureHistoryRow $tree $row
        if (!$tree['images-copy'].enabled -or !$tree['images-error'].name -or
            [Native]::Inspect($path,$false)) {throw 'history receipt did not settle'}
        [void](Save-Client $history "$tag-error")
        Write-Record 'checks.jsonl' @{test=$stage;retained=$true;published=$false}
    }
    Enable-PictureHistoryReceipt
    $script:stage="$tag/keyboard"
    $focus=Read-PictureHistoryFocus $history
    if ($suite -eq 'historyTab') {
        $stops=@()
        for ($step=0;$step -lt 14 -and $focus -cne 'images-delete';++$step) {
            Send-Key $history 9
            $focus=Read-PictureHistoryFocus $history
            $stops+=$focus
        }
        Write-Record 'checks.jsonl' @{test=$stage;stops=$stops}
        if ($focus -cne 'images-delete') {throw 'history tab stop missing'}
    }
    $script:stage="$tag/direct-copy"
    Invoke-Control $history 'images-copy'
    Assert-FixturePixels 'history-copy' 'source'
    $receipt=[Native]::Inspect($path,$false)
    $hash=[Native]::Hash($path)
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $history @('images-copy','images-edit',$row)
        Assert-PictureHistoryRow $tree $row
        if ($tree['images-edit'].enabled -and $tree['images-copy'].enabled -and
            !$tree.ContainsKey('images-error')) {break}
        if ($watch.ElapsedMilliseconds -gt 2800) {throw 'history retry did not clear the error'}
        [Threading.Thread]::Sleep(25)
    } while ($true)
    $script:stage="$tag/enter"
    [void](Save-Client $history "$tag-copy")
    $after=Read-PictureHistoryFocus $history
    Write-Record 'checks.jsonl' @{test=$stage;before=$focus;after=$after;origin=$row}
    # No extra clicks or activation between the copy action and this Enter.
    Send-Key $history 13
    $watch.Restart()
    do {
        $editor=[Desktop]::Find($app.Id,$editorTitle)
        if ($editor -ne [IntPtr]::Zero) {break}
        # The editor can become the foreground window between the Find and
        # the check. Do not issue input until its owner and title match.
        if ([Desktop]::GetForegroundWindow() -ne $history) {
            if ($watch.ElapsedMilliseconds -gt 4200) {throw 'history Enter did not open editor'}
            [Threading.Thread]::Sleep(25)
            continue
        }
        $tree=Read-Controls $history
        if ($tree.ContainsKey('images-error')) {
            [void](Save-Client $history "$tag-repeat-error")
            throw 'history Enter repeated copy'
        }
        if ($tree.ContainsKey('images-close') -and !$tree.ContainsKey($row)) {
            [void](Save-Client $history "$tag-row-lost")
            throw 'history Enter changed selection'
        }
        if ($watch.ElapsedMilliseconds -gt 4200) {
            [void](Save-Client $history "$tag-no-activation")
            throw 'history Enter did not open editor'
        }
        [Threading.Thread]::Sleep(30)
    } while ($true)
    if ((Wait-Window $editorTitle) -ne $editor -or ![Pin]::Editor($app.Id,$editor)){
        throw 'history Enter opened an unexpected editor'
    }
    $ready=Wait-PictureReady $editor '400 × 240 px'
    if ($ready['picture-undo'].enabled -or $ready['picture-redo'].enabled) {throw 'history Enter opened an unexpected editor'}
    Save-PictureFrame $editor 'reopened' -Colors
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    if ((Wait-Window $title) -ne $history){throw 'history keyboard target lost'}
    $tree=Wait-Controls $history @('images-copy','images-edit',$row)
    Assert-PictureHistoryRow $tree $row
    if ($tree.ContainsKey('images-error') -or [Native]::Inspect($path,$false) -cne $receipt -or
        [Native]::Hash($path) -cne $hash) {throw 'history Enter repeated copy'}
    Write-Record 'checks.jsonl' @{test=$stage;editor=$true;retained=$true;receipt_unchanged=$true;clipboard=$false}
    Send-Key $history 27
    Wait-Window $title -Closed
}

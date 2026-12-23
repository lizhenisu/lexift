#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Open-OriginHistory([int]$Count,[string]$Size) {
    Confirm-PictureFixture
    $title=if ($zh){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $label=if ($zh){'导入图片'}else{'Imported image'}
    Invoke-PictureAction 'history.images' 'tpls'
    $window=Wait-Window $title
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $seen=-1
    do {
        $tree=Wait-Controls $window @('images-title','images-close')
        $rows=@($tree.Keys | Where-Object {$_ -cmatch '^images-row-\d+$'} | Sort-Object {$tree[$_].y})
        if ($seen -lt 0) {$seen=$rows.Count}
        if ($rows.Count -ge $Count -or $watch.ElapsedMilliseconds -gt 2200){break}
        [Threading.Thread]::Sleep(60)
    } while ($true)
    $selected=@($rows | Where-Object {$tree[$_].selected})
    Write-Record 'checks.jsonl' @{test=$stage;expected=$Count;initial=$seen;rows=$rows.Count;selected=$selected.Count;
        duration_ms=$watch.ElapsedMilliseconds;
        empty=!$tree.ContainsKey('images-preview');no_error=!$tree.ContainsKey('images-error')}
    if ($Count -eq 0 -and $rows.Count) {throw 'history recorded without output'}
    if ($Count -and $rows.Count -eq 0 -and $suite -eq 'historyClipboard') {
        # A passive pin is intentionally topmost. Preserve an unobstructed
        # failure image on the other controlled display after recording the
        # original count, without closing or interacting with that pin.
        $other=@($displays | Where-Object Dpi -ne ([Desktop]::GetDpiForWindow($pin)))
        if ($other.Count -eq 1) {
            [Desktop]::Place($app.Id,$window,$other[0],800,600)
            [void](Wait-Controls $window @('images-title','images-close'))
            [void](Save-Client $window "$tag-missing")
        }
    }
    if ($rows.Count -ne $Count -or $tree.ContainsKey('images-error')) {throw 'unexpected image history count'}
    if ($Count -and ($selected.Count -ne 1 -or $selected[0] -cne $rows[0] -or
        !$tree[$rows[0]].name.StartsWith("$label · $Size · ",[StringComparison]::Ordinal))) {
        throw 'wrong imported dimensions'
    }
    return @{window=$window;title=$title;rows=$rows;tree=$tree}
}

function Close-OriginHistory($History) {
    Confirm-PictureFixture
    Send-Key $History.window 27
    Wait-Window $History.title -Closed
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::Alive($app.Id,$History.window)) {
        if ($watch.ElapsedMilliseconds -gt 2400) {throw 'history keyboard target lost'}
        [Threading.Thread]::Sleep(20)
    }
}

function Test-ClipboardPinHistory {
    $script:stage="$tag/passive"
    if ($zh){Invoke-PictureAction 'pin.image' 'pin image'}
    $pin=Wait-ImagePin 400 240
    Wait-TestFocus
    [void](Wait-Controls $pin @('picture-stage'))
    [void][Desktop]::DwmFlush()
    Save-PictureFrame $pin 'first-frame' -Colors
    foreach ($file in 'history-fixture','copied.png','history-copy.png','output.png') {
        if ([Native]::Inspect((Join-Path $directory $file),$false)){throw 'clipboard import wrote output'}
    }
    $script:stage="$tag/accepted"
    $gallery=Open-OriginHistory 1 '400 × 240'
    $row=$gallery.rows[0]
    Close-OriginHistory $gallery
    Set-TestFocus
    $script:stage="$tag/no-new-output"
    Invoke-PinChoice @('direction','right')
    if ((Wait-ImagePin 240 400) -ne $pin){throw 'clipboard image origin lost'}
    $gallery=Open-OriginHistory 1 '400 × 240'
    if ($gallery.rows[0] -cne $row) {throw 'unpublished change altered history'}
    Close-OriginHistory $gallery
    Set-TestFocus
    $script:stage="$tag/record-output"
    Invoke-PinChoice @('copy')
    Assert-FixturePixels 'copied' 'rotate'
    Wait-Window 'Lexift Next' -Closed
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    $gallery=Open-OriginHistory 1 '240 × 400'
    if ($gallery.rows[0] -cne $row){throw 'clipboard image origin lost'}
    [void](Save-Client $gallery.window "$tag-updated")
    Enable-PictureHistoryReceipt
    Invoke-Control $gallery.window 'images-copy'
    Assert-FixturePixels 'history-copy' 'rotate'
    Close-OriginHistory $gallery
    Assert-FixturePixels 'fixture' 'source'
    Write-Record 'checks.jsonl' @{test=$stage;origin_preserved=$true;source='isolated-png';clipboard=$false}
}

function Test-RepeatedImageHistory {
    $script:stage="$tag/no-publish"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    Close-OriginHistory (Open-OriginHistory 0 '')
    $script:stage="$tag/first"
    Invoke-PictureAction 'image.open' 'dktp'
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    Send-Key $editor 67 17
    Assert-FixturePixels 'copied' 'source'
    Wait-Window 'Lexift Next' -Closed
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    $gallery=Open-OriginHistory 1 '400 × 240'
    $first=$gallery.rows[0]
    Close-OriginHistory $gallery
    $script:stage="$tag/fresh-origin"
    Invoke-PictureAction 'image.open' 'dktp'
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    Invoke-Control $editor 'picture-rotate-right'
    [void](Wait-PictureReady $editor '240 × 400 px')
    [Pin]::SaveAs($app.Id,$editor)
    $dialog=Wait-Window $saveTitle
    Wait-SavedDimensions $dialog '240 × 400 px'
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    Assert-FixturePixels 'output' 'rotate'
    [void](Wait-Window $editorTitle)
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    $gallery=Open-OriginHistory 2 '240 × 400'
    $second=$gallery.rows[0]
    if ($second -ceq $first -or $gallery.rows[1] -cne $first -or
        $gallery.tree[$first].name -notmatch '400 × 240') {throw 'other import replaced the first'}
    $script:stage="$tag/reorder"
    [void](Save-Client $gallery.window "$tag-fresh")
    Send-Key $gallery.window 40
    $tree=Wait-Controls $gallery.window @('images-copy',$first,$second) @($first)
    if (!$tree['images-copy'].enabled -or $tree[$first].y -le $tree[$second].y) {throw 'history origin action unavailable'}
    Enable-PictureHistoryReceipt
    Invoke-Control $gallery.window 'images-copy'
    Assert-FixturePixels 'history-copy' 'source'
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $gallery.window @('images-copy',$first,$second) @($first)
        if ($tree['images-copy'].enabled -and $tree[$first].y -lt $tree[$second].y){break}
        if ($watch.ElapsedMilliseconds -gt 3200) {throw 'successful origin did not move first'}
        [Threading.Thread]::Sleep(25)
    } while ($true)
    if ($tree[$first].name -notmatch '400 × 240' -or $tree[$second].name -notmatch '240 × 400' -or
        $tree.ContainsKey('images-error') -or @($tree.Keys | Where-Object {$_ -cmatch '^images-row-\d+$'}).Count -ne 2) {
        throw 'other import replaced the first'
    }
    [void](Save-Client $gallery.window "$tag-reordered")
    Close-OriginHistory $gallery
    Assert-FixturePixels 'fixture' 'source'
    Write-Record 'checks.jsonl' @{test=$stage;distinct=$true;moved_first=$true;same_file=$true;clipboard=$false}
}

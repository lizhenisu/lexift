#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

# The reference fixture and this suite independently render the same
# alpha-bearing source. Never let a prior file stand in for new delivery.
function Test-SourceCopy {
    $script:stage="$tag/source"
    $pinned=$suite -in 'sourcePin','turnPin'
    $operation='source'
    $expectedWidth=400
    $expectedHeight=240
    if ($pinned) {
        $owner=Wait-ImagePin 400 240
        Wait-TestFocus
        [void](Wait-Controls $owner @('picture-stage'))
    } else {
        $owner=Wait-Window $editorTitle
        $controls=Wait-PictureReady $owner '400 × 240 px'
        if (![Pin]::Editor($app.Id,$owner) -or $controls['picture-undo'].enabled -or
            $controls['picture-redo'].enabled) {throw 'new document history'}
    }
    $area=[Desktop]::Client($app.Id,$owner)
    if ([Desktop]::GetDpiForWindow($owner) -ne $dpiValue -or !$display.Work.Contains($area)) {
        throw 'initial monitor'
    }
    $before=if ($pinned){$source.Window}else{$owner}
    if ([Desktop]::GetForegroundWindow() -ne $before){throw 'source copy focus'}
    Write-Record 'checks.jsonl' @{test=$stage;profile=$identity;pinned=$pinned;source_focused=$pinned;
        width=$area.Width;height=$area.Height;dpi=$dpiValue}
    Save-PictureFrame $owner 'before' -Colors
    if ($suite -eq 'turnPin') {
        $pin=$owner
        $operation='rotate'
        foreach ($action in 'half','right') {
            $script:stage="$tag/$action"
            if ($action -eq 'half') {
                Invoke-PinChoice @('zoom','zoom-50')
                $expectedWidth=200
                $expectedHeight=120
            } else {
                Invoke-PinChoice @('direction','right')
                $expectedWidth=120
                $expectedHeight=200
            }
            if ((Wait-ImagePin $expectedWidth $expectedHeight) -ne $owner){throw 'pin replacement'}
            Wait-TestFocus
            $bounds=[Desktop]::Client($app.Id,$owner)
            if ([Desktop]::GetDpiForWindow($owner) -ne $dpiValue -or !$display.Work.Contains($bounds)) {
                throw 'pin transform monitor'
            }
            Write-Record 'checks.jsonl' @{test=$stage;width=$bounds.Width;height=$bounds.Height;
                dpi=$dpiValue;passive=$true;source_focused=$true}
            Save-PictureFrame $owner $action
        }
    }
    $script:stage="$tag/copy"
    if ([Native]::Inspect((Join-Path $directory 'copied.png'),$false)){throw 'source copy repeated'}
    if ($pinned) {
        $pin=$owner
        $menu=Open-ImageMenu
        [void](Wait-Controls $menu @('picture-menu-edit','picture-menu-copy'))
        Save-PictureFrame $menu 'copy-menu'
        Send-Key $menu 36
        Send-Key $menu 40
        Send-Key $menu 13
        Wait-Window $popupTitle -Closed
    } else {
        Send-Key $owner 67 17
    }
    Assert-FixturePixels 'copied' $operation
    Wait-Window 'Lexift Next' -Closed
    if ($pinned) {
        Wait-TestFocus
        if ((Wait-ImagePin $expectedWidth $expectedHeight) -ne $owner) {throw 'source copy changed owner'}
        Invoke-PinChoice @('close')
        Wait-Window $pinTitle -Closed
    } else {
        $controls=Wait-PictureReady $owner '400 × 240 px'
        if ([Desktop]::GetForegroundWindow() -ne $owner -or $controls['picture-undo'].enabled -or
            $controls['picture-redo'].enabled){throw 'source copy changed owner'}
        [Desktop]::Close($app.Id,$owner)
        Wait-Window $editorTitle -Closed
    }
    $script:stage="$tag/retired"
    # Visibility can end before the window procedure finishes destroying the HWND.
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $pending=[Desktop]::Alive($app.Id,$owner)
    while ([Desktop]::Alive($app.Id,$owner)) {
        if ([Desktop]::Owned($app.Id,$owner) -or $watch.ElapsedMilliseconds -gt 2400) {
            throw 'source copy retirement'
        }
        [Threading.Thread]::Sleep(10)
    }
    Confirm-PictureFixture
    Write-Record 'checks.jsonl' @{test=$stage;pending_at_hide=$pending;destroyed=$true;
        retired_after_hide_ms=$watch.Elapsed.TotalMilliseconds}
    Assert-FixturePixels 'fixture' 'source'
}

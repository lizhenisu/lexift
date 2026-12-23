#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests
using namespace System.Windows.Automation

function Wait-SavedDimensions([IntPtr]$Window,[string]$Text) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $form=Wait-Controls $Window @('picture-save-dimensions','picture-save-submit')
        if ($form['picture-save-dimensions'].name -ceq $Text -and $form['picture-save-submit'].enabled){return}
        [Threading.Thread]::Sleep(30)
    }while($clock.ElapsedMilliseconds -lt 4200)
    throw 'export dimensions'
}

function Set-PictureField([IntPtr]$Window,[string]$Id,[string]$Value) {
    Invoke-Control $Window $Id
    Send-Key $Window 65 17
    [Desktop]::Unicode($app.Id,$Window,$Value)
    [Threading.Thread]::Sleep(135)
}

function Invoke-ImageEntry([IntPtr]$Window,[ValidateSet('images-pin','images-edit')][string]$Action) {
    Confirm-PictureFixture
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if (![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window){throw 'history focus'}
        $element=[AutomationElement]::FromHandle($Window)
        if ($element.Current.ProcessId -ne $app.Id){throw 'history identity'}
        $active=$uiaCache.Activate()
        try {$nodes=$element.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition)}
        finally {$active.Dispose()}
        $rows=0
        $match=$null
        foreach ($node in $nodes){
            $item=$node.Cached
            if ($item.AutomationId -cmatch '^images-row-\d+$') {++$rows}
            if ($item.AutomationId -ceq $Action -and !$item.IsOffscreen -and $item.IsEnabled) {
                if($null -ne $match){throw 'duplicate image action'}
                $match=$item.BoundingRectangle
            }
        }
        if ($rows -gt 1){throw 'duplicate history origin'}
        if ($rows -eq 1 -and $null -ne $match -and !$match.IsEmpty){
            [Desktop]::Click($app.Id,$Window,($match.Left+$match.Width/2),($match.Top+$match.Height/2))
            return
        }
        [Threading.Thread]::Sleep(25)
    }while($clock.ElapsedMilliseconds -lt 5100)
    throw 'image history item unavailable'
}

function Test-HistoryPin {
    $script:stage="$tag/open"
    $title=if($zh){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    if([Native]::Inspect((Join-Path $directory 'history-fixture'),$false)){throw 'must begin with no seeded history'}
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    [Pin]::SaveAs($app.Id,$editor)
    $dialog=Wait-Window $saveTitle
    Wait-SavedDimensions $dialog '400 × 240 px'
    $script:stage="$tag/export-only"
    Set-PictureField $dialog 'picture-save-name' 'resized.png'
    Set-PictureField $dialog 'picture-save-width' '200'
    Wait-SavedDimensions $dialog '200 × 120 px'
    Invoke-Control $dialog 'picture-save-ratio'
    Set-PictureField $dialog 'picture-save-height' '60'
    Wait-SavedDimensions $dialog '200 × 60 px'
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    Assert-FixturePixels 'resized' 'unlocked'
    [void](Wait-Window $editorTitle)
    [void](Wait-PictureReady $editor '400 × 240 px')
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    $script:stage="$tag/history-edit"
    Invoke-PictureAction 'history.images' 'tpls'
    $history=Wait-Window $title
    [void](Save-Client $history "$tag-history")
    Invoke-ImageEntry $history 'images-edit'
    $editor=Wait-Window $editorTitle
    $state=Wait-PictureReady $editor '400 × 240 px'
    if($state['picture-undo'].enabled -or $state['picture-redo'].enabled){throw 'edit replay retained old undo'}
    Save-PictureFrame $editor 'original' -Colors
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    if((Wait-Window $title) -ne $history){throw 'changed history owner'}
    $script:stage="$tag/history-pin"
    Invoke-ImageEntry $history 'images-pin'
    $pin=Wait-ImagePin 200 60
    if([Desktop]::GetForegroundWindow() -ne $history){throw 'pin took focus'}
    Send-Key $history 27
    Wait-Window $title -Closed
    Set-TestFocus
    Save-PictureFrame $pin 'saved-raster'
    $script:stage="$tag/passive-save"
    $popup=Open-ImageMenu
    Invoke-Control $popup 'picture-menu-save'
    Wait-Window $popupTitle -Closed
    $dialog=Wait-Window $saveTitle
    Wait-SavedDimensions $dialog '200 × 60 px'
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    Assert-FixturePixels 'output' 'unlocked'
    $script:stage="$tag/pin-edit"
    $popup=Open-ImageMenu
    Invoke-Control $popup 'picture-menu-edit'
    Wait-Window $popupTitle -Closed
    if((Wait-Window $pinTitle) -ne $pin){throw 'pin identity changed'}
    [void](Wait-PictureReady $pin '400 × 240 px')
    Invoke-Control $pin 'picture-rotate-right'
    [void](Wait-PictureReady $pin '240 × 400 px')
    Invoke-Control $pin 'picture-done'
    if((Wait-ImagePin 240 400) -ne $pin){throw 'edit changed native owner'}
    Set-TestFocus
    Invoke-PinChoice @('copy')
    Assert-FixturePixels 'copied' 'rotate'
    Wait-Window 'Lexift Next' -Closed
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
}

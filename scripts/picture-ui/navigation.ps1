using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Get-EditorMenuItem([string]$Name,[switch]$Absent) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $test=[AndCondition]::new([Condition[]]@(
        [PropertyCondition]::new([AutomationElement]::ControlTypeProperty,[ControlType]::MenuItem),
        [PropertyCondition]::new([AutomationElement]::NameProperty,$Name)
    ))
    do {
        Confirm-PictureFixture
        if(![Desktop]::Owned($app.Id,$editor) -or [Desktop]::GetForegroundWindow() -ne $editor){throw 'menu owner changed'}
        try {
            $item=[AutomationElement]::FromHandle($editor).FindFirst([TreeScope]::Descendants,$test)
            if($Absent -and !$item){return}
            if(!$Absent -and $item -and $item.Current.IsEnabled -and !$item.Current.IsOffscreen){
                $box=$item.Current.BoundingRectangle
                if($box.Width -gt 10 -and $box.Height -gt 6){
                    $x=[int]($box.Left+$box.Width/2)
                    $y=[int]($box.Top+$box.Height/2)
                    $client=[Desktop]::Client($app.Id,$editor)
                    if($x -lt $client.Left -or $x -ge $client.Right -or $y -lt $client.Top -or $y -ge $client.Bottom){
                        throw 'menu item outside owner'
                    }
                    return @{x=$x;y=$y}
                }
            }
        } catch [ElementNotAvailableException] {}
        [Threading.Thread]::Sleep(27)
    }while($clock.ElapsedMilliseconds -lt 1950)
    Save-PictureFrame $editor 'menu-failure'
    throw 'editor context action unavailable'
}

function Wait-EditorScale([string]$Value) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $editor @('picture-zoom-in','picture-zoom-out','picture-zoom-reset','picture-undo')
        if($tree['picture-zoom-reset'].name -ceq $Value){return $tree}
        [Threading.Thread]::Sleep(23)
    }while($clock.ElapsedMilliseconds -lt 1600)
    $observed=$tree['picture-zoom-reset'].name
    if($observed -match '^\d{1,4}(?:\.\d)?%$'){
        Write-Record 'checks.jsonl' @{test=$stage;expected=$Value;actual=$observed}
    }
    throw 'editor scale mismatch'
}

function Test-EditorNavigation {
    $script:stage="$tag/keyboard"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    $adjust=if($zh){'调整颜色'}else{'Adjust colors'}
    $invert=if($zh){'反色'}else{'Invert colors'}
    foreach($shortcut in @(@(121,16),@(93,0))){
        Send-Key $editor $shortcut[0] $shortcut[1]
        [void](Get-EditorMenuItem $adjust)
        Save-PictureFrame $editor "key-$($shortcut[0])"
        Send-Key $editor 27
        Get-EditorMenuItem $adjust -Absent
        [void](Wait-Window $editorTitle)
    }
    Write-Record 'checks.jsonl' @{test=$stage;menu=$true;shift_f10=$true;escape_closed_menu_only=$true}
    $script:stage="$tag/step"
    $panel=Wait-PictureReady $editor '400 × 240 px'
    $box=[Desktop]::Client($app.Id,$editor)
    $canvas=$panel['picture-stage']
    $x=[int]($box.Left+$canvas.x+$canvas.width/2)
    $y=[int]($box.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Wheel($app.Id,$editor,$x,$y,1)
    [void](Wait-EditorScale '115%')
    $other=@($displays|Where-Object Dpi -ne $dpiValue)
    if($other.Count -ne 1){throw 'second display unavailable'}
    foreach($target in $other[0],$display){
        [Desktop]::Place($app.Id,$editor,$target,856,622)
        [Threading.Thread]::Sleep(110)
        [void](Wait-EditorScale '115%')
        if([Desktop]::GetDpiForWindow($editor) -ne $target.Dpi){throw 'DPI migration failed'}
        Save-PictureFrame $editor "scaled-$($target.Dpi)" -Colors
    }
    Write-Record 'checks.jsonl' @{test=$stage;zoom=115;cross_dpi=$true}
    $script:stage="$tag/range"
    $panel=Wait-PictureReady $editor '400 × 240 px'
    $box=[Desktop]::Client($app.Id,$editor)
    $canvas=$panel['picture-stage']
    $x=[int]($box.Left+$canvas.x+$canvas.width/2)
    $y=[int]($box.Top+$canvas.y+$canvas.height/2)
    foreach($s in 8,8,8){[Desktop]::Wheel($app.Id,$editor,$x,$y,$s)}
    $tree=Wait-EditorScale '1000%'
    if($tree['picture-zoom-in'].enabled -or $tree['picture-undo'].enabled){throw 'editor zoom upper boundary'}
    Save-PictureFrame $editor 'largest'
    foreach($s in 1..10){[Desktop]::Wheel($app.Id,$editor,$x,$y,-8)}
    $tree=Wait-EditorScale '0.1%'
    if($tree['picture-zoom-out'].enabled -or $tree['picture-undo'].enabled){throw 'editor zoom lower boundary'}
    Save-PictureFrame $editor 'smallest'
    Send-Key $editor 48 17
    [void](Wait-EditorScale '100%')
    Save-PictureFrame $editor 'fit' -Colors
    Write-Record 'checks.jsonl' @{test=$stage;min_percent=0.1;max_percent=1000;refit=100;history_unchanged=$true}
    $script:stage="$tag/context-color"
    [Desktop]::RightClick($app.Id,$editor,($box.Left+$canvas.x+$display.Scale(43)),($box.Top+$canvas.y+$display.Scale(103)))
    $row=Get-EditorMenuItem $adjust
    [Desktop]::Move($row.x,$row.y)
    $item=Get-EditorMenuItem $invert
    Save-PictureFrame $editor 'invert-menu'
    [Desktop]::Click($app.Id,$editor,$item.x,$item.y)
    Get-EditorMenuItem $adjust -Absent
    [Threading.Thread]::Sleep(175)
    Save-PictureFrame $editor 'inverted'
    Send-Key $editor 67 17
    Assert-FixturePixels 'copied' 'invert'
    Wait-Window 'Lexift Next' -Closed
    Send-Key $editor 90 17
    Save-PictureFrame $editor 'reset' -Colors
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
}

function Test-EditorEnlarge {
    $script:stage="$tag/resize"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    Invoke-Control $editor 'picture-resize'
    [void](Wait-Controls $editor @('picture-width','picture-height','picture-size-apply'))
    Send-Key $editor 65 17
    [Desktop]::Unicode($app.Id,$editor,'560')
    [Threading.Thread]::Sleep(160)
    Invoke-Control $editor 'picture-size-apply'
    [void](Wait-PictureReady $editor '560 × 336 px')
    Save-PictureFrame $editor 'linear' -Colors
    $script:stage="$tag/readback"
    Send-Key $editor 67 17
    Assert-FixturePixels 'copied' 'enlarge'
    Wait-Window 'Lexift Next' -Closed
    Send-Key $editor 90 17
    [void](Wait-PictureReady $editor '400 × 240 px')
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
}

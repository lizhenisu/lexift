using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace System.Windows.Automation

# Read only the selected pair of fields in a verified synthetic editor.
# Return a comparison, never a field value, so malformed input stays local.
function Confirm-SizeText([IntPtr]$Window,[string]$Id,[string]$Expected) {
    Confirm-PictureFixture
    if(![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window){throw 'controlled focus'}
    $condition=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,$Id)
    $field=[AutomationElement]::FromHandle($Window).FindFirst([TreeScope]::Descendants,$condition)
    if(!$field){return $false}
    $raw=$field.GetCurrentPropertyValue([ValuePattern]::ValueProperty,$true)
    if($raw -isnot [string]){
        $text=$field.GetCurrentPattern([TextPattern]::Pattern)
        $raw=$text.DocumentRange.GetText(65)
    }
    return $raw -ceq $Expected
}

function Wait-SizeState {
    param([string]$Width,[string]$Height,[switch]$Invalid,[string]$Focus='')
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $controls=Wait-Controls $editor @('picture-modal','picture-size-title','picture-width','picture-height','picture-size-apply','picture-scale-reset')
        $widthOk=Confirm-SizeText $editor 'picture-width' $Width
        $heightOk=Confirm-SizeText $editor 'picture-height' $Height
        $focused=(!$Focus -or $controls["picture-$Focus"].focused)
        $enabled=$controls['picture-size-apply'].enabled
        $errorShown=($controls.ContainsKey('picture-size-error') -and !!$controls['picture-size-error'].name)
        if ($widthOk -and $heightOk -and $focused -and $enabled -eq !$Invalid -and $errorShown -eq [bool]$Invalid){break}
        [Threading.Thread]::Sleep(24)
    }while($clock.ElapsedMilliseconds -lt 2900)
    $same=$widthOk -and $heightOk -and $focused -and $enabled -eq !$Invalid -and $errorShown -eq [bool]$Invalid
    Write-Record 'checks.jsonl' @{test=$stage;width_ok=$widthOk;height_ok=$heightOk;focus_ok=$focused;error_shown=$errorShown;apply=$enabled;matched=$same}
    if(!$same){throw 'dimension controls did not match the synthetic input'}
    return $controls
}

function Write-SizeField([string]$Text){
    Confirm-PictureFixture
    $fields=Wait-Controls $editor @('picture-width','picture-height','picture-size-apply')
    if(!$fields['picture-width'].focused -and !$fields['picture-height'].focused){throw 'dimension focus lost'}
    Send-Key $editor 65 17
    [Desktop]::Unicode($app.Id,$editor,$Text)
    [Threading.Thread]::Sleep(95)
}

function Test-SizeDrag {
    $script:stage="$tag/title"
    $controls=Wait-SizeState '400' '240'
    $anchor=$controls['picture-size-title']
    $client=[Desktop]::Client($app.Id,$editor)
    $x=[int]($client.Left+$anchor.x+$anchor.width/2)
    $y=[int]($client.Top+$anchor.y+$anchor.height/2)
    [Desktop]::Drag($app.Id,$editor,$x,$y,43,27)
    [Threading.Thread]::Sleep(100)
    $moved=(Wait-SizeState '400' '240')['picture-size-title']
    $dx=$moved.x-$anchor.x
    $dy=$moved.y-$anchor.y
    Write-Record 'checks.jsonl' @{test=$stage;dx=$dx;dy=$dy}
    if([Math]::Abs($dx-43) -gt 2 -or [Math]::Abs($dy-27) -gt 2){throw 'dragging the dimension title failed'}
    Save-PictureFrame $editor 'dimensions-moved'
    $script:stage="$tag/drag-escape"
    [Desktop]::DragWithCheck($app.Id,$editor,($x+$dx),($y+$dy),-66,34,[Action]{
        [Desktop]::AbortCapturedDrag($app.Id,$editor)
        [Threading.Thread]::Sleep(90)
    })
    $after=(Wait-SizeState '400' '240')['picture-size-title']
    if($after.x -ne $moved.x -or $after.y -ne $moved.y){throw 'drag escape did not restore the initial position'}
    $script:stage="$tag/refocus"
    Set-TestFocus
    Wait-TestFocus
    [Threading.Thread]::Sleep(120)
    Invoke-Control $editor 'picture-width'
    [void](Wait-Window $editorTitle)
    [void](Wait-SizeState '400' '240' -Focus 'width')
}

function Test-Dimensions {
    $script:stage="$tag/open"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    Invoke-Control $editor 'picture-resize'
    [void](Wait-SizeState '400' '240' -Focus 'width')
    $samples=[ordered]@{zero='0';negative='-17';decimal='1.25';fullwidth='１．２５';overflow='4294967296';limit='40000001'}
    foreach($item in $samples.GetEnumerator()){
        $script:stage="$tag/"+$item.Key
        Write-SizeField $item.Value
        # The other field deliberately stays at the last valid ratio, which
        # can reflect an intermediate digit while typing a multi-digit input.
        $controls=Wait-Controls $editor @('picture-width','picture-size-error','picture-size-apply')
        if($controls['picture-size-apply'].enabled -or !$controls['picture-size-error'].name -or
           !(Confirm-SizeText $editor 'picture-width' $item.Value)){throw 'invalid size was silently accepted'}
        Send-Key $editor 13
        [void](Wait-Controls $editor @('picture-size-error','picture-modal'))
        if($item.Key -in 'negative','limit'){Save-PictureFrame $editor $item.Key}
        Write-Record 'checks.jsonl' @{test=$stage;denied=$true;unchanged_input=$true}
    }
    $script:stage="$tag/reset"
    Invoke-Control $editor 'picture-scale-reset'
    [void](Wait-SizeState '400' '240')
    Test-SizeDrag
    $script:stage="$tag/height"
    Send-Key $editor 9
    [void](Wait-SizeState '400' '240' -Focus 'height')
    [Desktop]::Unicode($app.Id,$editor,'１３７')
    [void](Wait-SizeState '228' '１３７' -Focus 'height')
    Send-Key $editor 9 16
    [void](Wait-SizeState '228' '１３７' -Focus 'width')
    Save-PictureFrame $editor 'dimensions-height'
    Send-Key $editor 13
    Wait-Absent $editor @('picture-modal')
    [void](Wait-PictureReady $editor '228 × 137 px')
    $script:stage="$tag/unchanged"
    Invoke-Control $editor 'picture-resize'
    [void](Wait-SizeState '228' '137' -Focus 'width')
    Send-Key $editor 13
    Wait-Absent $editor @('picture-modal')
    Send-Key $editor 90 17
    [void](Wait-PictureReady $editor '400 × 240 px')
    Invoke-Control $editor 'picture-resize'
    [void](Wait-SizeState '400' '240' -Focus 'width')
    Write-SizeField '1'
    [void](Wait-SizeState '1' '1')
    Send-Key $editor 27
    Wait-Absent $editor @('picture-modal')
    $state=Wait-PictureReady $editor '400 × 240 px'
    if(!$state['picture-redo'].enabled -or $state['picture-undo'].enabled){throw 'size cancellation changed history'}
    Send-Key $editor 89 17
    [void](Wait-PictureReady $editor '228 × 137 px')
    $script:stage="$tag/one-pixel"
    Invoke-Control $editor 'picture-resize'
    [void](Wait-SizeState '228' '137' -Focus 'width')
    Write-SizeField '1'
    [void](Wait-SizeState '1' '1')
    Invoke-Control $editor 'picture-size-apply'
    Wait-Absent $editor @('picture-modal')
    [void](Wait-PictureReady $editor '1 × 1 px')
    Send-Key $editor 67 17
    Assert-FixturePixels 'copied' 'one'
    Wait-Window 'Lexift Next' -Closed
    Send-Key $editor 90 17
    [void](Wait-PictureReady $editor '228 × 137 px')
    Send-Key $editor 90 17
    [void](Wait-PictureReady $editor '400 × 240 px')
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
}

function Request-SizePaste([ValidateSet('decimal','lines','changed','delay','wide')][string]$Token){
    Confirm-PictureFixture
    $file=Join-Path $directory 'dimension-paste'
    if([IO.File]::Exists($file) -and ![Native]::Inspect($file,$false)){throw 'changed input marker'}
    [IO.File]::WriteAllText($file,$Token)
    Invoke-Control $editor 'picture-width'
    Send-Key $editor 65 17
    $state=Wait-Controls $editor @('picture-width','picture-size-apply')
    if(!$state['picture-width'].focused -or ![Desktop]::Owned($app.Id,$editor) -or
        [Desktop]::GetForegroundWindow() -ne $editor -or [Native]::Hash($executable) -cne $digest){throw 'controlled focus'}
    Send-Key $editor 86 17
}
function Test-DimensionPaste {
    $script:stage="$tag/open"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    Invoke-Control $editor 'picture-resize'
    [void](Wait-SizeState '400' '240' -Focus 'width')
    foreach($marker in 'lines','decimal','changed'){
        $script:stage="$tag/$marker"
        Request-SizePaste $marker
        $expectedWidth=if($marker -eq 'decimal'){'１．５'}else{'400'}
        [void](Wait-SizeState $expectedWidth '240' -Invalid -Focus 'width')
        Send-Key $editor 13
        [void](Wait-Controls $editor @('picture-modal','picture-size-error'))
        if($marker -eq 'lines'){Save-PictureFrame $editor 'unreadable'}
        Invoke-Control $editor 'picture-scale-reset'
        [void](Wait-SizeState '400' '240')
    }
    $script:stage="$tag/old-read"
    Request-SizePaste 'delay'
    $state=Wait-Controls $editor @('picture-size-apply','picture-size-progress')
    if($state['picture-size-apply'].enabled -or
        (!$state.ContainsKey('dialog-cancel') -and !$state.ContainsKey('picture-size-cancel'))){throw 'paste did not hold its transaction'}
    Write-Record 'checks.jsonl' @{test=$stage;progress=$true;apply_enabled=$false}
    Send-Key $editor 27
    Wait-Absent $editor @('picture-modal')
    Invoke-Control $editor 'picture-resize'
    [void](Wait-SizeState '400' '240' -Focus 'width')
    Write-SizeField '315'
    [void](Wait-SizeState '315' '189' -Focus 'width')
    [Threading.Thread]::Sleep(1100)
    [void](Wait-SizeState '315' '189' -Focus 'width')
    $script:stage="$tag/valid-paste"
    Request-SizePaste 'wide'
    [void](Wait-SizeState '２７４' '164' -Focus 'width')
    Send-Key $editor 13
    Wait-Absent $editor @('picture-modal')
    [void](Wait-PictureReady $editor '274 × 164 px')
    Send-Key $editor 67 17
    Assert-FixturePixels 'copied' 'shrink'
    Wait-Window 'Lexift Next' -Closed
    Send-Key $editor 90 17
    [void](Wait-PictureReady $editor '400 × 240 px')
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
}

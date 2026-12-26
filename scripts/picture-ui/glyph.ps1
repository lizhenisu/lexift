using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace System.Windows.Automation

function Read-GlyphBounds([Drawing.Bitmap]$Image) {
    Confirm-PictureFixture
    $plain=Join-Path $directory 'copied.png'
    if(-not [Native]::Inspect($plain,$false) -or [IO.FileInfo]::new($plain).Length -gt 2000000){throw 'missing glyph baseline'}
    $baseline=[Drawing.Bitmap]::new($plain)
    try {
        if($baseline.Width -ne $wide -or $baseline.Height -ne $high -or $Image.Width -ne $wide -or $Image.Height -ne $high){
            throw 'glyph image changed dimensions'
        }
        $left=$wide
        $top=$high
        $right=$bottom=$count=$red=0
        $coverage=0.0
        $peak=0
        $errorPeak=0.0
        for ($x=0;$x -lt $wide;++$x){
            for ($y=0;$y -lt $high;++$y){
                $pixel=$Image.GetPixel($x,$y)
                $source=$baseline.GetPixel($x,$y)
                if ($pixel.ToArgb() -eq $source.ToArgb()){continue}
                ++$count
                if(Test-RedSample $pixel){++$red}
                # Both texts are entirely within the solid blue tile. The
                # area filter spreads thinner glyph edges over more samples.
                # Infer fractional coverage from red and independently check
                # both other channels against the original and pen colors.
                if($source.A -ne 255 -or $source.R -ne 59 -or $source.G -ne 107 -or $source.B -ne 216 -or
                    $pixel.A -ne 255 -or $pixel.R -lt 59 -or $pixel.R -gt 217){throw 'glyph color or placement'}
                $amount=($pixel.R-59)/158.0
                $coverage+=$amount
                $peak=[Math]::Max($peak,[int]$pixel.R)
                $errorPeak=[Math]::Max($errorPeak,[Math]::Max(
                    [Math]::Abs($pixel.G-107+36*$amount),[Math]::Abs($pixel.B-216+173*$amount)))
                $left=[Math]::Min($left,$x)
                $top=[Math]::Min($top,$y)
                $right=[Math]::Max($right,$x)
                $bottom=[Math]::Max($bottom,$y)
            }
        }
        $span=$right-$left+1
        $height=$bottom-$top+1
        Write-Record 'checks.jsonl' @{test=$stage;pixels=$wide*$high;changed=$count;red=$red;left=$left;top=$top;width=$span;height=$height;
            coverage=$coverage;peak=$peak;max_channel_error=$errorPeak}
        # Whole-pixel area baselines of the matching unscaled 96 DPI exports.
        $expected=if($ime){292.0}elseif($fontUsed -ceq 'Segoe UI'){251.6329113924049}else{274.0}
        if ($peak -lt 210 -or $errorPeak -gt 2.1 -or [Math]::Abs($coverage-$expected) -gt $expected*0.05 -or
            (!$ime -and $red -lt 110) -or $count -gt 2600 -or $span -lt 64 -or $span -gt 132 -or
            $height -lt 16 -or $height -gt 31 -or [Math]::Abs($left-29) -gt 9 -or [Math]::Abs($top-38) -gt 9){
            throw 'unexpected glyph position or output size'
        }
        return @{x=[int](($left+$right)/2);y=[int](($top+$bottom)/2)}
    } finally {$baseline.Dispose()}
}

function Confirm-PictureTextField([IntPtr]$Window,[string]$Target) {
    Confirm-PictureFixture
    if(![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window){throw 'controlled focus'}
    $condition=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'picture-text-input')
    $field=[AutomationElement]::FromHandle($Window).FindFirst([TreeScope]::Descendants,$condition)
    if(!$field -or !$field.Current.HasKeyboardFocus){throw 'controlled focus'}
    $raw=$field.GetCurrentPropertyValue([ValuePattern]::ValueProperty,$true)
    if($raw -isnot [string]){
        $text=$field.GetCurrentPattern([TextPattern]::Pattern)
        $raw=$text.DocumentRange.GetText(32)
    }
    return $raw -ceq $Target
}

function Send-PicturePinyin([IntPtr]$Window) {
    $script:stage="$tag/ime-environment"
    if(!(Confirm-PictureTextField $Window '')){throw 'non-empty controlled input'}
    $layout=[ShellProbe]::Language($Window) -eq 0x804
    Write-Record 'checks.jsonl' @{test=$stage;chinese_layout=$layout}
    if(!$layout){throw 'Chinese keyboard layout unavailable'}
    $script:stage="$tag/ime-space"
    foreach($code in 'SHEZHI'.ToCharArray()){
        if([ShellProbe]::Language($Window) -ne 0x804){throw 'layout changed'}
        Send-Key $Window ([int]$code)
    }
    [Threading.Thread]::Sleep(270)
    Send-Key $Window 32
    [Threading.Thread]::Sleep(240)
    $committed=Confirm-PictureTextField $Window '设置'
    Write-Record 'checks.jsonl' @{test=$stage;ime_committed=$committed}
    if(!$committed){throw 'unexpected composition'}
    # Keep the ASCII tail on real keys too. No screenshot is taken until the
    # exact owned UIA value matches the fixture and the candidate is gone.
    Send-Key $Window 32
    foreach($code in '123'.ToCharArray()){Send-Key $Window ([int]$code)}
    [Threading.Thread]::Sleep(110)
    if(!(Confirm-PictureTextField $Window '设置 123')){throw 'unexpected suffix'}
}

# Exercise the actual field in an ordinary editor or an active image pin.
# Nothing is pasted or read from the system clipboard.
function Set-PictureTextLimit {
    param([IntPtr]$Window, [switch]$Exceed)
    $value=('文'*21845)+'a'
    $count=65536
    if ($Exceed){$value+='b'; $count++}
    if ([Text.Encoding]::UTF8.GetByteCount($value) -ne $count){throw 'synthetic input size'}
    Confirm-PictureFixture
    $condition=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'picture-text-input')
    $fields=[AutomationElement]::FromHandle($Window).FindAll([TreeScope]::Descendants,$condition)
    if ($fields.Count -ne 1){throw 'unexpected field count'}
    $field=$fields[0]
    $provider=$null
    if (!$field.TryGetCurrentPattern([ValuePattern]::Pattern,[ref]$provider) -or $provider.Current.IsReadOnly -or
        $field.Current.ProcessId -ne $app.Id -or !$field.Current.HasKeyboardFocus -or $field.Current.IsPassword -or
        ![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window) {throw 'controlled focus'}
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $provider.SetValue($value)
    while (!(Confirm-PictureTextField $Window $value)){
        if ($watch.ElapsedMilliseconds -gt 3800){throw 'boundary value rejected'}
        [Threading.Thread]::Sleep(22)
    }
    $ack=$watch.ElapsedMilliseconds
    $ids=@('picture-text-input','picture-text-editor','picture-text-apply','picture-text-cancel')
    if ($Exceed){$ids+='picture-text-error'}
    $form=Wait-Controls $Window $ids
    $inputField=$form['picture-text-input']
    $apply=$form['picture-text-apply']
    $cancel=$form['picture-text-cancel']
    if (!$inputField.focused -or !$cancel.enabled -or $apply.enabled -eq $Exceed.IsPresent -or
        $form.ContainsKey('picture-text-error') -ne $Exceed.IsPresent) {throw 'boundary controls'}
    $receipt=@{test=$stage;limit=$count;focus=$true;apply=$apply.enabled;ack_ms=$ack;pin=$pinned}
    if ($Exceed){
        $notice=$form['picture-text-error']
        $message=if ($zh){'文字超过 64 KiB，请缩短后重试。'}else{'Text exceeds 64 KiB. Shorten it to continue.'}
        $before=$notice.y-$inputField.y-$inputField.height
        $after=[Math]::Min($cancel.y,$apply.y)-$notice.y-$notice.height
        if ($notice.name -cne $message -or $before -lt 0 -or $after -lt 0){throw 'boundary placement'}
        $receipt.gaps=@($before,$after)
        Send-Key $Window 13 17
        [Threading.Thread]::Sleep(155)
        if (!(Confirm-PictureTextField $Window $value)){throw 'lost invalid draft'}
        if ($pinned -and [Lexift.PictureTests.Pin]::Passive($app.Id,$Window)){throw 'lost edit role'}
        $receipt.preserved=$true
    }
    Write-Record 'checks.jsonl' $receipt
}

function Assert-PictureFont([IntPtr]$Window,[string]$Expected) {
    [void](Wait-Controls $Window @('anno-prop-font'))
    Invoke-Control $Window 'anno-prop-font'
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        $items=Wait-Controls $Window @('anno-value')
        $chosen=@($items.Keys | Where-Object {
            $_ -cmatch '^anno-option-[0-9]+$' -and $items[$_].selected -eq $true -and !$items[$_].offscreen
        })
        if ($chosen.Count -eq 1 -and $items[$chosen[0]].name -ceq $Expected){return}
        [Threading.Thread]::Sleep(30)
    } while ($watch.ElapsedMilliseconds -lt 2700)
    throw 'unexpected default or selected family'
}

function Set-PictureGlyphFont([IntPtr]$Window) {
    $default=if ($zh){'微软雅黑'}else{'Segoe UI'}
    Assert-PictureFont $Window $default
    $selected=$default
    if (!$zh -and $suite -notin 'glyphDefault','glyphPinDefault'){
        # The original physical ink bounds were measured with Microsoft YaHei.
        # Verify the locale default first, then make this particular comparison
        # with the same face and the original thresholds on both locales.
        $selected='微软雅黑'
        $field=Wait-Controls $Window @('anno-value')
        if (!$field['anno-value'].focused){Invoke-Control $Window 'anno-value'}
        if (!(Wait-Controls $Window @('anno-value'))['anno-value'].focused){throw 'font search focus'}
        Send-Key $Window 65 17
        [Desktop]::Unicode($app.Id,$Window,$selected)
        $watch=[Diagnostics.Stopwatch]::StartNew()
        do {
            $options=Wait-Controls $Window @('anno-value')
            $matchesByName=@($options.Keys|Where-Object {
                $_ -cmatch '^anno-option-[0-9]+$' -and $options[$_].name -ceq $selected -and !$options[$_].offscreen
            })
            if ($matchesByName.Count -eq 1){break}
            if ($watch.ElapsedMilliseconds -gt 2600){throw 'reference family unavailable'}
            [Threading.Thread]::Sleep(28)
        } while ($true)
        Invoke-Control $Window $matchesByName[0]
        Wait-Absent $Window @('anno-value')
        Assert-PictureFont $Window $selected
    }
    Send-Key $Window 27
    Wait-Absent $Window @('anno-value')
    Write-Record 'checks.jsonl' @{test="$tag/font";initial=$default;selected=$selected}
    return $selected
}

function Measure-GlyphOrigin([Pixels]$Frame,$StageBox,[int]$Width,[int]$Height) {
    # Coordinates in a UIA rectangle are rounded independently. The image
    # snaps its origin in local physical pixels, before window translation.
    # Locate the bottom-right corner of the opaque green block in the
    # visible fixture. Both the original and rotated source end in green.
    $x=$StageBox.x+[int][Math]::Ceiling(($StageBox.width+$Width)/2)
    $y=$StageBox.y+[int][Math]::Ceiling(($StageBox.height+$Height)/2)
    $edgeX=@()
    $edgeY=@()
    foreach($n in -3..3) {
        $edgeX+=($Frame.CountRegion('1FA688',5,($x+$n),($y-8),1,4) -eq 4)
        $edgeY+=($Frame.CountRegion('1FA688',5,($x-20),($y+$n),16,1) -eq 16)
    }
    $dx=@($edgeX -eq $true).Count
    $dy=@($edgeY -eq $true).Count
    foreach($i in 0..6){
        if($edgeX[$i] -ne ($i -lt $dx) -or $edgeY[$i] -ne ($i -lt $dy)){throw 'ambiguous fixture edge'}
    }
    if($dx -lt 2 -or $dx -gt 4 -or $dy -lt 2 -or $dy -gt 4){throw 'missing physical corner'}
    return @{left=$x+$dx-3-$Width;top=$y+$dy-3-$Height}
}

function Assert-InkStripClear([IntPtr]$Window,[Pixels]$Sample,[int]$ImageHeight) {
    Confirm-PictureFixture
    $tree=Wait-Controls $Window @('picture-stage','annotation-toolbar','picture-annotate','anno-text')
    $stageBox=$tree['picture-stage']
    $bar=$tree['annotation-toolbar']
    $pencil=$tree['picture-annotate']
    $tool=$tree['anno-text']
    $primary=if($theme -ceq 'dark'){'BCA6FF'}else{'7154BF'}
    $selected=if($theme -ceq 'dark'){'37334A'}else{'EEEBF8'}
    $pad=[int][Math]::Round(5*$dpiValue/96)
    $counts=@(@($pencil,$tool)|ForEach-Object {
        $Sample.StrokePixels($selected,$primary,($_.x+$pad),($_.y+$pad),($_.width-2*$pad),($_.height-2*$pad))
    })
    # The three text fixtures start centered at 1:1. Measure the actual
    # client and accessibility rectangles, including the rotated case.
    $bottom=$stageBox.y+[int][Math]::Ceiling(($stageBox.height+$ImageHeight)/2)
    $gap=$bar.y-$bottom
    $foot=$stageBox.y+$stageBox.height-$bar.y-$bar.height
    # A solid green band reaches the bottom of both original fixtures
    # and the rotated image. Verify real pixels, not just layout metadata.
    $column=$stageBox.x+[int]($stageBox.width/2)+16
    $green=$Sample.CountRegion('1FA688',5,$column,($bottom-3),32,2)
    $past=$Sample.CountRegion('1FA688',5,$column,($bottom+2),32,2)
    Write-Record 'checks.jsonl' @{test="$tag/ink-strip";gap=$gap;footer_gap=$foot;
        mark_pixels=$counts[0];tool_pixels=$counts[1];height=$ImageHeight;dpi=$dpiValue
        pencil_on=$pencil.selected;text_on=$tool.selected;band=$green;past=$past}
    if($bar.x -lt $stageBox.x -or $bar.x+$bar.width -gt $stageBox.x+$stageBox.width+1 -or
        $gap -lt 0 -or $foot -lt 0 -or $green -ne 64 -or $past -ne 0){throw 'ink strip covers image'}
    if($pencil.selected -ne $true -or $tool.selected -ne $true){throw 'ink strip selection'}
    $minimum=20*($dpiValue/96)*($dpiValue/96)
    if($counts[0] -lt $minimum -or $counts[1] -lt $minimum){throw 'ink strip active color'}
}

function Test-PictureGlyph {
    $script:stage="$tag/open"
    $pinned=$suite -in 'glyphPin','glyphPinIme','glyphPinLimit','glyphPinDefault'
    $repair=$suite -in 'glyphLimit','glyphLimitTurn','glyphPinLimit'
    if ($pinned){
        $pin=Wait-ImagePin 400 240
        Wait-TestFocus
        Open-PinEditor
        $editor=$pin
    }else{
        $editor=Wait-Window $editorTitle
    }
    [void](Wait-PictureReady $editor '400 × 240 px')
    $reference='source'
    $wide=400
    $high=240
    if($suite -in 'glyphTurn','glyphImeTurn','glyphLimitTurn'){
        $script:stage="$tag/prepare"
        Invoke-Control $editor 'picture-resize'
        [void](Wait-Controls $editor @('picture-size-apply','picture-width','picture-height'))
        Send-Key $editor 65 17
        [Desktop]::Unicode($app.Id,$editor,'274')
        [Threading.Thread]::Sleep(170)
        Invoke-Control $editor 'picture-size-apply'
        [void](Wait-PictureReady $editor '274 × 164 px')
        Invoke-Control $editor 'picture-rotate-right'
        $reference='shrink-turn'
        $wide=164
        $high=274
    }
    $dims="$wide × $high px"
    [void](Wait-PictureReady $editor $dims)
    Send-Key $editor 67 17
    Assert-FixturePixels 'copied' $reference
    Wait-Window 'Lexift Next' -Closed
    $script:stage="$tag/input"
    if (!$pinned){Invoke-Control $editor 'picture-annotate'}
    Invoke-Control $editor 'anno-text'
    $script:stage="$tag/font-choice"
    $fontUsed=Set-PictureGlyphFont $editor
    $script:stage="$tag/input"
    $tree=Wait-Controls $editor @('anno-text','picture-stage')
    $canvas=$tree['picture-stage']
    $box=[Desktop]::Client($app.Id,$editor)
    [Threading.Thread]::Sleep(550)
    Confirm-PictureFixture
    $frame=Save-Client $editor "$tag-source"
    $origin=Measure-GlyphOrigin $frame $canvas $wide $high
    $left=$box.Left+$origin.left
    $top=$box.Top+$origin.top
    $dx=$left-[int]($box.Left+$canvas.x+($canvas.width-$wide)/2)
    $dy=$top-[int]($box.Top+$canvas.y+($canvas.height-$high)/2)
    Write-Record 'checks.jsonl' @{test="$tag/origin";dx=$dx;dy=$dy;width=$wide;height=$high;
        x=$origin.left;y=$origin.top;dpi=$dpiValue
        client_sha256=[Native]::Hash((Join-Path $evidence "$tag-source.png"))}
    if([Math]::Abs($dx) -gt 1 -or [Math]::Abs($dy) -gt 1){throw 'missing physical corner'}
    [Desktop]::Click($app.Id,$editor,($left+26),($top+32))
    $form=Wait-Controls $editor @('picture-text-input','picture-text-apply')
    $field=$form['picture-text-input']
    if(!$field.focused){throw 'text input not focused'}
    if ($repair){
        $script:stage="$tag/boundary-cancel"
        Set-PictureTextLimit $editor
        Set-PictureTextLimit $editor -Exceed
        Save-PictureFrame $editor 'boundary'
        Send-Key $editor 27
        Wait-Absent $editor @('picture-text-input','picture-text-error')
        $tree=Wait-PictureReady $editor $dims
        if ($reference -eq 'source' -and $tree['picture-undo'].enabled){throw 'cancel added history'}
        $script:stage="$tag/boundary-repair"
        [Desktop]::Click($app.Id,$editor,($left+26),($top+32))
        [void](Wait-Controls $editor @('picture-text-input','picture-text-apply'))
        Set-PictureTextLimit $editor -Exceed
        Send-Key $editor 65 17
    }
    $ime=$suite -in 'glyphIme','glyphImeTurn','glyphPinIme'
    if($ime){
        Send-PicturePinyin $editor
    }else{
        [Desktop]::Unicode($app.Id,$editor,'示例 A13')
    }
    if ($repair){
        Wait-Absent $editor @('picture-text-error')
        if (!(Confirm-PictureTextField $editor '示例 A13')){throw 'invalid repaired text'}
    }
    Save-PictureFrame $editor 'input'
    if ($repair){Invoke-Control $editor 'picture-text-apply'}else{Send-Key $editor 13 17}
    Wait-Absent $editor @('picture-text-input')
    [void](Wait-PictureReady $editor $dims)
    Save-PictureFrame $editor 'glyph' -GlyphHeight $high
    $script:stage="$tag/measure"
    $image=Save-SyntheticOutput $editor 'ink' -PinWindow:$pinned
    try {$center=Read-GlyphBounds $image}finally{$image.Dispose()}
    [void](Wait-PictureReady $editor $dims)
    $script:stage="$tag/reedit"
    foreach($i in 1..2){
        [Desktop]::Click($app.Id,$editor,($left+$center.x),($top+$center.y))
        [Threading.Thread]::Sleep(62)
    }
    $form=Wait-Controls $editor @('picture-text-input','picture-text-apply')
    $again=$form['picture-text-input']
    $dx=$again.x-$field.x
    $dy=$again.y-$field.y
    Write-Record 'checks.jsonl' @{test=$stage;input_dx=$dx;input_dy=$dy;unicode=(!$ime);ime=$ime}
    Save-PictureFrame $editor 'reedit'
    if(!$again.focused -or [Math]::Abs($dx) -gt 2 -or [Math]::Abs($dy) -gt 2){throw 'text field lost its original anchor'}
    Send-Key $editor 27
    Wait-Absent $editor @('picture-text-input')
    Send-Key $editor 90 17
    [Threading.Thread]::Sleep(190)
    Send-Key $editor 89 17
    [void](Wait-PictureReady $editor $dims)
    [Threading.Thread]::Sleep(170)
    $script:stage="$tag/replay"
    $image=Save-SyntheticOutput $editor 'crop' -PinWindow:$pinned
    try{
        $original=[Drawing.Bitmap]::new((Join-Path $directory 'ink.png'))
        try {
            for($x=0;$x -lt $wide;++$x){
                for($y=0;$y -lt $high;++$y){
                    if($original.GetPixel($x,$y).ToArgb() -ne $image.GetPixel($x,$y).ToArgb()){throw 'text outcome changed after redo'}
                }
            }
        }finally{$original.Dispose()}
    }finally{$image.Dispose()}
    Write-Record 'checks.jsonl' @{test=$stage;rgba_equal=$true;pixels=$wide*$high}
    if ($pinned){
        if ([Lexift.PictureTests.Pin]::Passive($app.Id,$editor)){throw 'lost edit role'}
        Invoke-Control $editor 'picture-done'
        if ((Wait-ImagePin 400 240) -ne $editor){throw 'pin replaced during drawing'}
        Wait-TestFocus
        Invoke-PinChoice @('close')
        Wait-Window $pinTitle -Closed
        Write-Record 'checks.jsonl' @{test="$tag/pin-return";same_window=$true;passive=$true}
    }else{
        [Desktop]::Close($app.Id,$editor)
        Wait-Window $editorTitle -Closed
    }
    Assert-FixturePixels 'fixture' 'source'
    Confirm-PictureFixture
    $hashes=[ordered]@{}
    foreach ($name in 'fixture','copied','ink','crop'){
        $file=Join-Path $directory "$name.png"
        $id=[Native]::Inspect($file,$false)
        if (!$id -or [IO.FileInfo]::new($file).Length -gt 2000000){throw 'glyph file identity'}
        $hashes[$name]=[Native]::Hash($file)
        if ([Native]::Inspect($file,$false) -cne $id){throw 'glyph file identity'}
    }
    Write-Record 'glyph.jsonl' @{case=$tag;profile=$identity;sha256=$hashes;pin=$pinned;repair=$repair;ime=$ime;font=$fontUsed}
}

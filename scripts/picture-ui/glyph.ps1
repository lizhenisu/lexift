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
        $expected=if($ime){292.0}else{274.0}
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

function Test-PictureGlyph {
    $script:stage="$tag/open"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    $reference='source'
    $wide=400
    $high=240
    if($suite -in 'glyphTurn','glyphImeTurn'){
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
    Invoke-Control $editor 'picture-annotate'
    Invoke-Control $editor 'anno-text'
    $tree=Wait-Controls $editor @('anno-text','picture-stage')
    $canvas=$tree['picture-stage']
    $box=[Desktop]::Client($app.Id,$editor)
    $left=[int]($box.Left+$canvas.x+($canvas.width-$wide)/2)
    $top=[int]($box.Top+$canvas.y+($canvas.height-$high)/2)
    [Threading.Thread]::Sleep(550)
    [Desktop]::Click($app.Id,$editor,($left+26),($top+32))
    $form=Wait-Controls $editor @('picture-text-input','picture-text-apply')
    $field=$form['picture-text-input']
    if(!$field.focused){throw 'text input not focused'}
    $ime=$suite -in 'glyphIme','glyphImeTurn'
    if($ime){
        Send-PicturePinyin $editor
    }else{
        [Desktop]::Unicode($app.Id,$editor,'示例 A13')
    }
    Save-PictureFrame $editor 'input'
    Send-Key $editor 13 17
    Wait-Absent $editor @('picture-text-input')
    [void](Wait-PictureReady $editor $dims)
    Save-PictureFrame $editor 'glyph'
    $script:stage="$tag/measure"
    $image=Save-SyntheticOutput $editor 'ink'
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
    $image=Save-SyntheticOutput $editor 'crop'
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
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
}

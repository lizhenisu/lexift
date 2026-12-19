using namespace Lexift.Appearance
using namespace System.Drawing

# Only the paired desktop_probe HWNDs are eligible. Read their registered
# client rectangles, never choose a target by a title or an ambient process.
function Open-TargetSource {
    $fixture=Start-CaptureSource -Dpi 120
    try {
        for($n=0;$n -lt 2;$n++){
            $screen=$fixture.Displays[$n]
            $b=[Desktop]::Client($fixture.Pid,[IntPtr]$screen.Hwnd)
            if($b.Width -lt 1100 -or $b.Height -lt 760){throw 'probe too small'}
            $screen|Add-Member -NotePropertyMembers @{
                X=$b.Left;Y=$b.Top;Width=$b.Width;Height=$b.Height
                Color=@('#29485F','#55416E')[$n]
            }
        }
        return $fixture
    }catch{Stop-OcrSource $fixture;throw}
}

function Wait-Target([IntPtr]$Window,[string]$Wanted){
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $size=''
    do {
        $tree=Read-Controls $Window
        $size=if($tree.ContainsKey('capture-size')){$tree['capture-size'].name}else{''}
        if($size -ceq $Wanted){
            Write-Record 'candidate.jsonl' @{stage=$stage;wanted=$Wanted;time_ms=$clock.Elapsed.TotalMilliseconds}
            return
        }
        if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 3000) {
            $actual=if ($size -match '^\d+ × \d+$'){$size}else{'missing'}
            Write-Record 'candidate.jsonl' @{stage=$stage;wanted=$Wanted;actual=$actual}
            throw 'unexpected highlighted target'
        }
        [Threading.Thread]::Sleep(28)
    }while($true)
}

function Test-Targets([int]$Scale){
    $script:stage="$Scale-query"
    Set-OcrSourceForeground $desktopSource -Dpi $Scale
    $c=$desktopSource.Current
    $x=$c.X+164
    $y=$c.Y+152
    $bounds=[Desktop]::Client($desktopSource.Pid,$desktopSource.Foreground)
    [Desktop]::Move($x,$y)
    [Threading.Thread]::Sleep(420)
    [void][Desktop]::DwmFlush()
    # The group begins at 44,52. Its border adds one pixel, then the
    # synthetic button occupies (48,54)..(328,144) in group coordinates.
    $original=[Bitmap]::new(280,90,[Imaging.PixelFormat]::Format32bppRgb)
    try{
        $graphics=[Graphics]::FromImage($original)
        try{
            [Desktop]::EnsureClear($desktopSource.Pid,$desktopSource.Foreground,$bounds)
            $graphics.CopyFromScreen(($c.X+93),($c.Y+107),0,0,$original.Size)
            [Desktop]::EnsureClear($desktopSource.Pid,$desktopSource.Foreground,$bounds)
        }finally{$graphics.Dispose()}
        [Desktop]::Key($desktopSource.Pid,$desktopSource.Foreground,83,18)
        $pair=Wait-Region $Scale ([Diagnostics.Stopwatch]::StartNew())
        $w=$pair.main
        Wait-Target $w '280 × 90'
        Save-Client $w "$stage-button"|Out-Null
        $script:stage="$Scale-query-parent"
        [Desktop]::Wheel($app.Id,$w,$x,$y,1)
        Wait-Target $w '500 × 250'
        [Desktop]::Move(($x+27),($y+9))
        [Threading.Thread]::Sleep(200)
        Wait-Target $w '500 × 250'
        Save-Client $w "$stage-panel"|Out-Null
        [Desktop]::Wheel($app.Id,$w,($x+27),($y+9),-1)
        Wait-Target $w '280 × 90'
        $script:stage="$Scale-query-window"
        Send-Key $w 9
        Wait-Target $w "$($c.Width) × $($c.Height)"
        Send-Key $w 9
        Wait-Target $w '280 × 90'
        $script:stage="$Scale-query-stale"
        for ($i=0;$i -lt 6;$i++) {
            [Desktop]::Move(($c.X+670),($c.Y+640))
            [Threading.Thread]::Sleep(14)
            [Desktop]::Move(($x+$i),$y)
            [Threading.Thread]::Sleep(14)
        }
        Wait-Target $w '280 × 90'
        $script:stage="$Scale-query-confirm"
        [Desktop]::Click($app.Id,$w,($x+5),$y)
        [void](Wait-Controls $w @('anno-copy','capture-size'))
        [Desktop]::Move(($c.X+670),($c.Y+640))
        [Threading.Thread]::Sleep(180)
        Wait-Target $w '280 × 90'
        Send-Key $w 13
        Wait-RegionClosed $pair
        $shot=Read-Frame 'capture-copy.png' 280 90
        try{
            $different=0
            $inside=0
            $outside=0
            $fill=$original.GetPixel(16,16).ToArgb()
            $colors=[Collections.Generic.HashSet[int]]::new()
            for($r=0;$r -lt 90;$r++){
                for($col=0;$col -lt 280;$col++){
                    $sample=$shot.GetPixel($col,$r)
                    [void]$colors.Add($sample.ToArgb())
                    if($sample.ToArgb() -ne $original.GetPixel($col,$r).ToArgb()){$different++}
                    if($sample.ToArgb() -ne $fill){
                        if($r -ge 19 -and $r -lt 71 -and $col -ge 65 -and $col -lt 215){$inside++}
                        if($r -lt 5 -or $r -ge 85 -or $col -lt 5 -or $col -ge 275){$outside++}
                    }
                }
            }
            # An unthemed Win32 button can render in six colors with no
            # subpixel text. Compare every pixel and require both the label
            # and the raised frame, independent of the font rasterizer.
            Write-Record 'outputs.jsonl' @{stage=$stage;pixels=25200;different=$different;colors=$colors.Count;label=$inside;frame=$outside}
            if($different -or $inside -lt 100 -or $outside -lt 240){throw 'selected control pixels differ'}
        }finally{$shot.Dispose()}
    }finally{$original.Dispose()}
}
function Test-WindowMode([int]$Scale) {
    $script:stage="$Scale-window-mode"
    $pair=Open-Screen $Scale
    $w=$pair.main
    $c=$desktopSource.Current
    foreach($selected in 'capture-freehand','capture-polygon','capture-windows','capture-rectangle') {
        Send-Key $w 9 17
        [void](Wait-Controls $w @($selected) @($selected))
    }
    Invoke-Control $w 'capture-windows'
    [void](Wait-Controls $w @('capture-windows') @('capture-windows'))
    $script:stage="$Scale-window-confirm"
    [Desktop]::Click($app.Id,$w,($c.X+733),($c.Y+280))
    [void](Wait-Controls $w @('anno-copy','capture-size','capture-remove'))
    Wait-Target $w "$($c.Width) × $($c.Height)"
    Invoke-Control $w 'capture-remove'
    [Threading.Thread]::Sleep(170)
    [Desktop]::Drag($app.Id,$w,($c.X+729),($c.Y+231),119,89)
    [void](Wait-Controls $w @('anno-copy','capture-size','capture-add'))
    Wait-Target $w "$($c.Width) × $($c.Height)"
    Save-Client $w "$stage-panel"|Out-Null
    Send-Key $w 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' $c.Width $c.Height
    try {
        $color=[ColorTranslator]::FromHtml($c.Color).ToArgb()
        $cleared=0
        for ($y=230;$y -le 321;$y++){
            for ($x=728;$x -le 849;$x++){
                $p=$image.GetPixel($x,$y)
                if($x -in 728,849 -or $y -in 230,321){
                    if($p.ToArgb() -ne $color){throw 'outside exclusion changed'}
                }elseif($p.A -eq 0){$cleared++}
            }
        }
        if($cleared -ne 10800){throw 'window subtraction coverage'}
        Write-Record 'outputs.jsonl' @{stage=$stage;clear=$cleared;width=$image.Width;height=$image.Height}
    }finally{$image.Dispose()}
}

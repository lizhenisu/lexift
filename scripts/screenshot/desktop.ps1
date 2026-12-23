using namespace Lexift.Appearance
using namespace System.Drawing

function Wait-InkWindow([string]$Title) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do{
        $h=[Desktop]::Find($app.Id,$Title)
        if($h -ne [IntPtr]::Zero){return $h}
        if($app.HasExited -or $clock.ElapsedMilliseconds -gt 4800){throw 'missing passive window'}
        [Threading.Thread]::Sleep(24)
    }while($true)
}
function Assert-ToolbarScene([IntPtr]$Bar,[string]$Name,[string]$Stem) {
    if(!$SceneProof){return}
    Assert-OcrProfile
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $number=if($script:inkScale -eq 120){1}else{2}
    $file=Join-Path $directory "ink-$number-$Name.png"
    do{
        if($timer.ElapsedMilliseconds -gt 3800){throw 'missing toolbar GPU frame'}
        [Threading.Thread]::Sleep(36)
    }until([IO.File]::Exists($file))
    Assert-OcrPath $file $directory
    $bounds=[Desktop]::Client($app.Id,$Bar)
    [Desktop]::EnsureClear($app.Id,$Bar,$bounds)
    $image=[Bitmap]::new($file)
    try {
        if($image.Width -ne $bounds.Width -or $image.Height -ne $bounds.Height){throw 'toolbar client differs from rendered size'}
        $colors=[Collections.Generic.HashSet[int]]::new()
        for($y=0;$y -lt $image.Height;$y+=2){
            for($x=0;$x -lt $image.Width;$x+=3){[void]$colors.Add($image.GetPixel($x,$y).ToArgb())}
        }
        Write-Record 'toolbar.jsonl' @{dpi=$script:inkScale;name=$Name;colors=$colors.Count;width=$image.Width;height=$image.Height}
        if($colors.Count -lt 12){throw 'blank toolbar'}
        $image.Save((Join-Path $evidence "$Stem.png"),[Imaging.ImageFormat]::Png)
    }finally{$image.Dispose()}
}
function Get-CardEvents {
    $desktopSource.Process.StandardInput.WriteLine('counts')
    $state=Read-OcrSourceReply $desktopSource.Process
    if(!$state.Ok){throw 'missing event counts'}
    Write-Record 'source-events.jsonl' @{stage=$stage;press=$state.Down;release=$state.Up;move=$state.Drag;wheel=$state.Wheel}
    return $state
}
function Open-DesktopInk([int]$Scale, [ValidateSet(65,118)][int]$AnnotationKey=65) {
    $script:stage="$Scale-ink-open"
    $script:inkScale=$Scale
    Set-OcrSourceForeground $desktopSource -Dpi $Scale
    $c=$desktopSource.Current
    [Desktop]::Move(($c.X+150),($c.Y+188))
    if([Lexift.Background.Source]::Free(1,$AnnotationKey)){throw 'annotation binding missing'}
    [Desktop]::Key($desktopSource.Pid,$desktopSource.Foreground,$AnnotationKey,18)
    $title=if($Language -eq 'zh'){'Lexift Next · 标注工具'}else{'Lexift Next · Annotation tools'}
    $name=if($Language -eq 'zh'){'Lexift Next · 屏幕标注'}else{'Lexift Next · Screen annotations'}
    $bar=Wait-InkWindow $title
    $a=[Desktop]::FindAtDpi($app.Id,$name,$Scale,[IntPtr]::Zero)
    $b=[Desktop]::FindExcept($app.Id,$name,$a)
    if([Desktop]::GetDpiForWindow($a) -ne $Scale){$a,$b=$b,$a}
    if($b -eq [IntPtr]::Zero -or [Desktop]::GetDpiForWindow($a) -ne $Scale -or [Desktop]::GetDpiForWindow($bar) -ne $Scale){throw 'owner scale'}
    $rect=[Desktop]::Client($app.Id,$a)
    if($rect.Left -ne $c.X -or $rect.Top -ne $c.Y -or $rect.Width -ne $c.Width -or $rect.Height -ne $c.Height){throw 'full-screen layer mismatch'}
    $tree=Wait-Controls $bar @('anno-pointer','anno-collapse','anno-rectangle','anno-capture','anno-capture-options','anno-save','anno-close')
    if($tree['anno-undo'].enabled -or [Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'toolbar stole focus or retained history'}
    Assert-ToolbarScene $bar initial "$stage-bar"
    return @{bar=$bar;main=$a;second=$b;title=$title;plane=$name;annotationKey=$AnnotationKey}
}
function Close-DesktopInk($Pair,[switch]$ByKey){
    if ($ByKey){
        if([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'close foreground changed'}
        if ([Lexift.Background.Source]::Free(1,$Pair.annotationKey)){throw 'annotation binding missing'}
        [Desktop]::Key($desktopSource.Pid,$desktopSource.Foreground,$Pair.annotationKey,18)
    }else{Invoke-Control $Pair.bar 'anno-close'}
    Wait-Window $Pair.title -Closed
    if([Desktop]::FindAtDpi($app.Id,$Pair.plane,120,[IntPtr]::Zero) -ne [IntPtr]::Zero -or [Desktop]::FindAtDpi($app.Id,$Pair.plane,96,[IntPtr]::Zero) -ne [IntPtr]::Zero){throw 'layers still visible'}
    [Threading.Thread]::Sleep(140)
    foreach($w in $Pair.bar,$Pair.main,$Pair.second){
        if([Desktop]::Alive($app.Id,$w)){throw 'annotation window leaked'}
    }
    if([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'annotation close failed to restore'}
}
function Add-DesktopInk($Pair) {
    $c=$desktopSource.Current
    $before=Get-CardEvents
    Invoke-Control $Pair.bar 'anno-rectangle'
    [Threading.Thread]::Sleep(240)
    Assert-ToolbarScene $Pair.bar rectangle "$stage-rectangle"
    [Desktop]::Click($app.Id,$Pair.main,($c.X+128),($c.Y+310))
    [Threading.Thread]::Sleep(160)
    [Desktop]::Drag($app.Id,$Pair.main,($c.X+160),($c.Y+315),245,126)
    $tree=Wait-Controls $Pair.bar @('anno-undo','anno-redo')
    if(!$tree['anno-undo'].enabled){throw 'no ink'}
    [Desktop]::Wheel($app.Id,$Pair.main,($c.X+295),($c.Y+375),1)
    [Threading.Thread]::Sleep(150)
    $after=Get-CardEvents
    foreach($k in 'Down','Up','Drag','Wheel'){if($after.$k -ne $before.$k){throw "input leaked $k"}}
}
function Test-ThroughInk($Pair){
    $c=$desktopSource.Current
    $before=Get-CardEvents
    $owner=$desktopSource.Pid
    $window=$desktopSource.Foreground
    [Desktop]::Click($owner,$window,($c.X+160),($c.Y+348))
    [Threading.Thread]::Sleep(115)
    [Desktop]::Drag($owner,$window,($c.X+300),($c.Y+315),63,64)
    [Desktop]::Wheel($owner,$window,($c.X+210),($c.Y+441),-1)
    [Threading.Thread]::Sleep(160)
    $after=Get-CardEvents
    if($after.Down -ne $before.Down+2 -or $after.Up -ne $before.Up+2 -or $after.Wheel -ne $before.Wheel+1 -or $after.Drag -le $before.Drag){throw 'underlying card did not receive all gestures'}
}
function Test-InkDesktop([int]$Scale){
    $pair=Open-DesktopInk $Scale
    $script:stage="$Scale-ink-stroke"
    Add-DesktopInk $pair
    Invoke-Control $pair.bar 'anno-pointer'
    [Threading.Thread]::Sleep(175)
    $script:stage="$Scale-ink-passthrough"
    Test-ThroughInk $pair
    Invoke-Control $pair.bar 'anno-collapse'
    [Threading.Thread]::Sleep(140)
    $tree=Wait-Controls $pair.bar @('anno-move','anno-collapse')
    if($tree.ContainsKey('anno-rectangle')){throw 'tools did not collapse'}
    Assert-ToolbarScene $pair.bar compact "$stage-compact"
    $script:stage="$Scale-ink-pause"
    $front=[Desktop]::GetForegroundWindow()
    if($front -eq $pair.bar){Send-Key $front 83 18}
    else{[Desktop]::Key($desktopSource.Pid,$desktopSource.Foreground,83,18)}
    $capture=Wait-Region $Scale ([Diagnostics.Stopwatch]::StartNew())
    if([Desktop]::Find($app.Id,$pair.title) -ne [IntPtr]::Zero){throw 'tools visible over frozen frame'}
    Select-Block $capture 80 240 605 335
    $tree=Read-Controls $capture.main
    if($tree['anno-undo'].enabled){throw 'desktop history shared with screenshot'}
    Save-Client $capture.main "$stage-frozen"|Out-Null
    Send-Key $capture.main 13
    Wait-RegionClosed $capture
    $image=Read-Frame 'capture-copy.png' 605 335
    try{Assert-Frame $image $desktopSource.Current.Color -Ink}finally{$image.Dispose()}
    $original=(Get-FileHash -LiteralPath (Join-Path $evidence "$stage.png")).Hash
    $script:stage="$Scale-ink-resume"
    if((Wait-InkWindow $pair.title) -ne $pair.bar){throw 'original session was replaced'}
    $tree=Wait-Controls $pair.bar @('anno-collapse')
    if($tree.ContainsKey('anno-undo')){throw 'did not restore collapsed state'}
    Invoke-Control $pair.bar 'anno-collapse'
    [Threading.Thread]::Sleep(140)
    $tree=Wait-Controls $pair.bar @('anno-undo','anno-redo')
    if(!$tree['anno-undo'].enabled -or $tree['anno-redo'].enabled){throw 'desktop history lost'}
    Invoke-Control $pair.bar 'anno-capture'
    $capture=Wait-Region $Scale ([Diagnostics.Stopwatch]::StartNew())
    Select-Block $capture 80 240 605 335
    Send-Key $capture.main 116
    Wait-Switch $capture '605 × 335'
    Send-Key $capture.main 13
    Wait-RegionClosed $capture
    $image=Read-Frame 'capture-copy.png' 605 335
    try{Assert-Frame $image $desktopSource.Current.Color -Ink}finally{$image.Dispose()}
    if($original -ne (Get-FileHash -LiteralPath (Join-Path $evidence "$stage.png")).Hash){throw 'refresh changed frozen marks'}
    $script:stage="$Scale-ink-undo"
    Invoke-Control $pair.bar 'anno-undo'
    [Threading.Thread]::Sleep(120)
    $tree=Wait-Controls $pair.bar @('anno-undo','anno-redo')
    if(!$tree['anno-redo'].enabled){throw 'missing redo'}
    Invoke-Control $pair.bar 'anno-capture'
    $capture=Wait-Region $Scale ([Diagnostics.Stopwatch]::StartNew())
    Select-Block $capture 80 240 605 335
    Send-Key $capture.main 13
    Wait-RegionClosed $capture
    $image=Read-Frame 'capture-copy.png' 605 335
    try{Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
    $tree=Wait-Controls $pair.bar @('anno-redo')
    if(!$tree['anno-redo'].enabled){throw 'redo lost after output'}
    Close-DesktopInk $pair -ByKey
}
function Test-InkDelays([int]$Scale) {
    $pair=Open-DesktopInk $Scale
    foreach($seconds in 0,3,5,10) {
        $script:stage="$Scale-ink-delay-$seconds"
        Invoke-Control $pair.bar 'anno-capture-options'
        [void](Wait-Controls $pair.bar @('anno-delay-3','anno-delay-5','anno-delay-10','anno-regions','anno-multiple','anno-custom'))
        if($seconds -eq 0){Assert-ToolbarScene $pair.bar menu "$stage-options"}
        $timer=[Diagnostics.Stopwatch]::StartNew()
        Invoke-Control $pair.bar "anno-delay-$([Math]::Max(3,$seconds))"
        $clock=Wait-InkWindow 'Lexift Next'
        if([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'timer took focus'}
        if($seconds -eq 0){
            Invoke-Control $clock 'capture-stop-delay'
            Wait-Window 'Lexift Next' -Closed
            [Threading.Thread]::Sleep(3270)
            if((Wait-InkWindow $pair.title) -ne $pair.bar -or [Desktop]::Find($app.Id,$overlayTitle) -ne [IntPtr]::Zero){throw 'cancelled timer captured'}
            continue
        }
        Set-SourcePalette 1
        [Threading.Thread]::Sleep(($seconds*1000-550))
        $capture=Wait-Region $Scale ([Diagnostics.Stopwatch]::StartNew())
        if($timer.Elapsed.TotalSeconds -lt $seconds){throw 'timer fired early'}
        Select-Block $capture 80 240 605 335
        Send-Key $capture.main 13
        Wait-RegionClosed $capture
        $image=Read-Frame 'capture-copy.png' 605 335
        try{Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
        Set-SourcePalette 0
    }
    Close-DesktopInk $pair
}
function Test-InkSave([int]$Scale){
    $pair=Open-DesktopInk $Scale
    $script:stage="$Scale-ink-save"
    Add-DesktopInk $pair
    $title=if($Language -eq 'zh'){'Lexift Next · 保存图片'}else{'Lexift Next · Save image'}
    $c=$desktopSource.Current
    foreach($op in 'cancel','save'){
        Invoke-Control $pair.bar 'anno-save'
        $save=Wait-Window $title
        [void](Wait-Controls $save @('picture-save-submit','picture-save-name'))
        Save-Client $save "$stage-$op"|Out-Null
        if($op -eq 'cancel'){Send-Key $save 27}
        else{
            Set-SourcePalette 1
            Invoke-Control $save 'picture-save-submit'
        }
        Wait-Window $title -Closed
        $tree=Wait-Controls $pair.bar @('anno-undo')
        if(!$tree['anno-undo'].enabled){throw 'desktop save modified history'}
    }
    $image=Read-Frame 'output.png' $c.Width $c.Height
    try {
        $tile=$image.Clone([Rectangle]::new(80,240,605,335),[Imaging.PixelFormat]::Format32bppArgb)
        try{Assert-Frame $tile $c.Color -Ink}finally{$tile.Dispose()}
        $src=[ColorTranslator]::FromHtml($c.Color).ToArgb()
        for ($x=0;$x -lt $c.Width;$x++){
            foreach($y in 0,49,88,($c.Height-1)){
                if($image.GetPixel($x,$y).ToArgb() -ne $src){throw 'toolbar or desktop edge found in export'}
            }
        }
    }finally{$image.Dispose()}
    Set-SourcePalette 0
    Close-DesktopInk $pair
    $path=Join-Path $directory 'output.png'
    Assert-OcrPath $path $directory
    Move-Item -LiteralPath $path -Destination (Join-Path $directory "saved-$Scale.png")
}

function Test-InkSeam([int]$Scale){
    $pair=Open-DesktopInk $Scale
    $script:stage="$Scale-ink-seam"
    $c=$desktopSource.Current
    $left,$right=@($desktopSource.Displays|Sort-Object X)
    $x=$right.X
    $top=[Math]::Max([int]$left.Y,[int]$right.Y)+300
    $fromLeft=$c.X -eq $left.X
    Invoke-Control $pair.bar 'anno-rectangle'
    [Threading.Thread]::Sleep(220)
    [Desktop]::Click($app.Id,$pair.main,($c.X+140),($c.Y+290))
    [Threading.Thread]::Sleep(180)
    if($fromLeft){[Desktop]::Drag($app.Id,$pair.main,($x-117),($top+30),234,90)}
    else{[Desktop]::Drag($app.Id,$pair.main,($x+117),($top+120),-234,-90)}
    $tree=Wait-Controls $pair.bar @('anno-undo')
    if(!$tree['anno-undo'].enabled){throw 'seam stroke missing'}
    $script:stage="$Scale-ink-cross-capture"
    Invoke-Control $pair.bar 'anno-capture'
    $capture=Wait-Region $Scale ([Diagnostics.Stopwatch]::StartNew())
    if($fromLeft){[Desktop]::Drag($app.Id,$capture.main,($x-180),$top,379,149)}
    else{[Desktop]::Drag($app.Id,$capture.main,($x+199),($top+149),-379,-149)}
    $tree=Wait-Controls $capture.second @('anno-copy','capture-size')
    if($tree['capture-size'].name -cne '380 × 150'){throw 'wrong seam area'}
    Send-Key $capture.second 13
    Wait-RegionClosed $capture
    $image=Read-Frame 'capture-copy.png' 380 150
    try {
        $a=[ColorTranslator]::FromHtml($left.Color).ToArgb()
        $b=[ColorTranslator]::FromHtml($right.Color).ToArgb()
        $sides=@(0,0)
        $cross=0
        $wrong=0
        for($y=0;$y -lt 150;$y++){
            for($col=0;$col -lt 380;$col++){
                $src=if($col -lt 180){$a}else{$b}
                $p=$image.GetPixel($col,$y)
                if($p.ToArgb() -eq $src){continue}
                if($p.A -ne 255 -or $col -lt 58 -or $col -gt 302 -or $y -lt 25 -or $y -gt 125){$wrong++}
                if($col -lt 180){$sides[0]++}else{$sides[1]++}
                if($col -in 179,180){$cross++}
            }
        }
        Write-Record 'outputs.jsonl' @{stage=$stage;left=$sides[0];right=$sides[1];seam=$cross;outside=$wrong}
        if($sides[0] -lt 850 -or $sides[1] -lt 850 -or $cross -lt 12 -or $wrong){throw 'mixed DPI stroke shifted'}
    }finally{$image.Dispose()}
    Close-DesktopInk $pair -ByKey
}

function Test-InkText([int]$Scale){
    $pair=Open-DesktopInk $Scale
    $script:stage="$Scale-ink-text"
    $c=$desktopSource.Current
    Invoke-Control $pair.bar 'anno-text'
    [Threading.Thread]::Sleep(500)
    [Desktop]::Click($app.Id,$pair.main,($c.X+160),($c.Y+315))
    $tree=Wait-Controls $pair.main @('anno-text-editor','anno-text-input')
    if(!$tree['anno-text-input'].focused){throw 'missing editor focus'}
    [Desktop]::Unicode($app.Id,$pair.main,'桌面 A13')
    [Threading.Thread]::Sleep(140)
    $script:stage="$Scale-ink-draft"
    $title=if($Language -eq 'zh'){'Lexift Next · 保存图片'}else{'Lexift Next · Save image'}
    Invoke-Control $pair.bar 'anno-save'
    $save=Wait-Window $title
    [void](Wait-Controls $save @('picture-save-submit'))
    Invoke-Control $save 'picture-save-submit'
    Wait-Window $title -Closed
    $tree=Wait-Controls $pair.main @('anno-text-editor','anno-text-input')
    $image=Read-Frame 'output.png' $c.Width $c.Height
    try{
        $saved=$image.Clone([Rectangle]::new(80,240,605,335),[Imaging.PixelFormat]::Format32bppArgb)
    }finally{$image.Dispose()}
    try{
        $source=[ColorTranslator]::FromHtml($c.Color).ToArgb()
        $ink=0
        for($x=0;$x -lt $saved.Width;$x++){
            for($y=0;$y -lt $saved.Height;$y++){
                if($saved.GetPixel($x,$y).ToArgb() -ne $source){$ink++}
            }
        }
        if($ink -lt 100 -or $ink -gt 19000){throw 'text missing or input frame included'}
        $script:stage="$Scale-ink-text-capture"
        Invoke-Control $pair.bar 'anno-capture'
        $capture=Wait-Region $Scale ([Diagnostics.Stopwatch]::StartNew())
        Select-Block $capture 80 240 605 335
        Send-Key $capture.main 13
        Wait-RegionClosed $capture
        $image=Read-Frame 'capture-copy.png' 605 335
        try {
            $mismatch=0
            for($x=0;$x -lt $saved.Width;$x++){
                for($y=0;$y -lt $saved.Height;$y++){
                    if($saved.GetPixel($x,$y).ToArgb() -ne $image.GetPixel($x,$y).ToArgb()){$mismatch++}
                }
            }
            Write-Record 'outputs.jsonl' @{stage=$stage;glyphs=$ink;different=$mismatch;pixels=202675}
            if($mismatch){throw 'desktop draft and committed text differ'}
        }finally{$image.Dispose()}
    }finally{$saved.Dispose()}
    $tree=Wait-Controls $pair.bar @('anno-undo')
    if(!$tree['anno-undo'].enabled){throw 'text was not committed on capture'}
    Invoke-Control $pair.bar 'anno-undo'
    [Threading.Thread]::Sleep(180)
    $tree=Wait-Controls $pair.bar @('anno-undo','anno-redo')
    if($tree['anno-undo'].enabled -or !$tree['anno-redo'].enabled){throw 'draft added an extra history item'}
    Close-DesktopInk $pair
    $path=Join-Path $directory 'output.png'
    Assert-OcrPath $path $directory
    Move-Item -LiteralPath $path -Destination (Join-Path $directory "text-$Scale.png")
}

function Wait-InkHistoryLayer([IntPtr]$Window,[bool]$Raised) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if (![Desktop]::Owned($app.Id,$Window)) {throw 'history retired during layer transition'}
        $style=[Lexift.Background.Source]::GetWindowLongW($Window,-20)
        if ((($style -band 8) -ne 0) -eq $Raised) {return}
        [Threading.Thread]::Sleep(30)
    } while($timer.ElapsedMilliseconds -lt 1800)
    throw 'wrong history layer'
}

function Test-InkHistory([int]$Scale) {
    $pair=Open-DesktopInk $Scale
    $script:stage="$Scale-ink-document"
    Add-DesktopInk $pair
    $script:stage="$Scale-ink-history"
    Invoke-Control $pair.bar 'anno-capture-options'
    $menu=Wait-Controls $pair.bar @('anno-history','anno-multiple','anno-regions')
    if(!$menu['anno-history'].enabled -or !$menu['anno-history'].name){throw 'history entry not accessible'}
    Invoke-Control $pair.bar 'anno-history'
    $title=if($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $history=Wait-Window $title
    $tree=Wait-Controls $history @('images-close','images-title')
    if($tree.ContainsKey('images-clear') -or $tree.ContainsKey('images-error') -or
        [Desktop]::GetDpiForWindow($history) -ne $Scale){throw 'expected new, empty local history'}
    Wait-InkHistoryLayer $history $true
    Save-Client $history "$stage-empty"|Out-Null
    $script:stage="$Scale-ink-history-blur"
    $c=$desktopSource.Current
    [Desktop]::Click($desktopSource.Pid,$desktopSource.Foreground,($c.X+86),($c.Y+436))
    Wait-InkHistoryLayer $history $false
    if ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'history pulled focus back'}
    $script:stage="$Scale-ink-history-reuse"
    Invoke-Control $pair.bar 'anno-capture-options'
    Invoke-Control $pair.bar 'anno-history'
    if((Wait-Window $title) -ne $history){throw 'duplicate history window'}
    Wait-InkHistoryLayer $history $true
    [Desktop]::EnsureClear($app.Id,$history,[Desktop]::Client($app.Id,$history))
    Send-Key $history 27
    Wait-Window $title -Closed
    $script:stage="$Scale-ink-history-resume"
    if((Wait-InkWindow $pair.title) -ne $pair.bar){throw 'document was replaced'}
    $tree=Wait-Controls $pair.bar @('anno-pointer','anno-undo') @('anno-pointer')
    if(!$tree['anno-undo'].enabled -or $tree.ContainsKey('anno-history')){throw 'lost stroke or menu remained open'}
    Invoke-Control $pair.bar 'anno-undo'
    [Threading.Thread]::Sleep(180)
    $tree=Wait-Controls $pair.bar @('anno-redo','anno-undo')
    if(!$tree['anno-redo'].enabled -or $tree['anno-undo'].enabled){throw 'ink history corrupted'}
    Close-DesktopInk $pair
    Write-Record 'checks.jsonl' @{stage=$stage;history='empty';sameDocument=$true;undo=$true}
}

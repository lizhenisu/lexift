using namespace Lexift.Installation
using namespace Lexift.Appearance

function Assert-FittedImage($Tree,$Sample) {
    $panel=$Tree['picture-stage']
    $displayed=$Tree['picture-zoom-reset'].name
    if($displayed -notmatch '^(\d+(?:\.\d+)?)%$'){throw 'invalid zoom display'}
    $percent=[double]$Matches[1]
    $margin=24.0*$dpiValue/96
    $factor=[Math]::Min(1.0,[Math]::Min(($panel.width-2*$margin)/$wide,($panel.height-2*$margin)/$tall))
    $expectedWidth=$factor*$wide
    $expectedHeight=$factor*$tall
    $minimum=[Math]::Max(1.0,$expectedWidth/2-3)*[Math]::Max(1.0,$expectedHeight/2-3)
    $maximum=($expectedWidth/2+3)*($expectedHeight/2+3)
    $tones=@('3B6BD8','1FA688','F4B245','D64967')
    $counts=@(foreach($tone in $tones){$Sample.Count($tone,3)})
    # Verify that the colors occupy their expected quadrants inside the
    # image stage. Merely finding a tone elsewhere on the client can also
    # succeed on a clipped or stale 100% view.
    $halfWidth=[int][Math]::Floor($panel.width/2)
    $halfHeight=[int][Math]::Floor($panel.height/2)
    $inside=@(foreach($index in 0..3) {
        $x=[int]$panel.x+($index%2)*$halfWidth
        $y=[int]$panel.y+[int]($index -ge 2)*$halfHeight
        $Sample.CountRegion($tones[$index],3,$x,$y,$halfWidth,$halfHeight)
    })
    Write-Record 'checks.jsonl' @{test=$stage;canvas_width=$panel.width;canvas_height=$panel.height;
        expected_scale=$factor;shown_percent=$percent;covered=$counts;quadrants=$inside;minimum=$minimum;maximum=$maximum}
    if([Math]::Abs($percent/100-$factor) -gt 0.005+2/[Math]::Max($wide,$tall)){
        throw 'initial zoom mismatch'
    }
    foreach($area in ($counts+$inside)){
        if($area -lt $minimum -or $area -gt $maximum){throw 'initial image does not fit'}
    }
}

function Read-RenderingTimes {
    Confirm-PictureFixture
    $path=Join-Path $directory 'picture-times.tsv'
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while(![Native]::Inspect($path,$false)){
        if($watch.ElapsedMilliseconds -gt 4000){throw 'render references did not retire'}
        [Threading.Thread]::Sleep(20)
    }
    if([IO.FileInfo]::new($path).Length -gt 65536){throw 'render sample outside limit'}
    $groups=@{}
    $prior=-1L
    $allowed='scene','viewport','change','drawing','compute','computed','cancel','cancelled','delay','superseded','failed','install','render','next_frame','closing','released'
    foreach($line in [IO.File]::ReadAllLines($path)){
        if($line -cnotmatch '^(\d{1,10})\t([a-z_]+)\t(\d{1,14})$'){throw 'malformed timing observation'}
        $serial=[long]$Matches[1]
        $kind=$Matches[2]
        $us=[long]$Matches[3]
        if($kind -cnotin $allowed -or $us -lt $prior){throw 'invalid timing sequence'}
        $prior=$us
        if(!$groups.ContainsKey($serial)){$groups[$serial]=@{}}
        $r=$groups[$serial]
        if($r.ContainsKey($kind)){throw 'duplicate render observation'}
        $r[$kind]=$us
        if($kind -in 'scene','change','drawing','viewport'){
            $r['operation']=$kind
            $r['queued']=$us
        }
    }
    if(!$groups.ContainsKey(0L) -or !$groups[0L].ContainsKey('released') -or !$groups[0L].ContainsKey('closing') -or $groups[0L].released -ne $prior){throw 'missing retirement signal'}
    $painted=0
    $cancelled=$false
    $views=0
    $drawnViews=0
    $computations=0
    foreach($epoch in @($groups.Keys|Sort-Object)){
        if($epoch -eq 0){continue}
        $r=$groups[$epoch]
        $item=@{test=$stage;epoch=$epoch;operation=$r.operation;times_us=$r}
        if($r.operation -eq 'viewport'){++$views}
        $order='queued','compute','computed','install','render','next_frame'
        for($k=1;$k -lt $order.Length;$k++){
            if($r.ContainsKey($order[$k]) -and !$r.ContainsKey($order[$k-1])){throw 'invalid timing sequence'}
        }
        if(($r.ContainsKey('cancelled') -and $r.ContainsKey('install')) -or
           ($r.ContainsKey('superseded') -and $r.ContainsKey('compute'))){throw 'invalid timing sequence'}
        if($r.ContainsKey('compute')){++$computations; $item.queue_us=$r.compute-$r.queued}
        if($r.ContainsKey('computed')){$item.calculate_us=$r.computed-$r.compute}
        if($r.ContainsKey('install')){$item.install_us=$r.install-$r.computed}
        if($r.ContainsKey('render')){$item.draw_us=$r.render-$r.install}
        if($r.ContainsKey('next_frame')){
            ++$painted
            if($r.operation -eq 'viewport'){++$drawnViews}
            $item.next_frame_us=$r.next_frame-$r.render
            $item.through_gpui_us=$r.next_frame-$r.queued
        }
        if($r.ContainsKey('cancel') -and $r.ContainsKey('cancelled')){$item.cancel_us=$r.cancelled-$r.cancel}
        if($r.ContainsKey('delay')) {
            if(!$item.ContainsKey('cancel_us') -or $r.ContainsKey('install') -or $r.cancel -lt $r.delay){throw 'cancelled computation leaked'}
            $cancelled=$true
        }
        if($r.ContainsKey('failed')){throw 'image calculation failed'}
        Write-Record 'timings.jsonl' $item
    }
    if($suite -eq 'renderCancel' -and !$cancelled){throw 'no in-flight cancellation observed'}
    if(!$painted){throw 'missing first presentation'}
    if($suite -eq 'large' -and ($wide*$tall -gt 8388608 -or $wide -gt 8192 -or $tall -gt 8192) -and !$drawnViews){
        throw 'sampled viewport not presented'
    }
    Write-Record 'checks.jsonl' @{test=$stage;requests=$groups.Count-1;painted=$painted;sampled_requests=$views;
        sampled_presentations=$drawnViews;computations=$computations;cancelled=$cancelled;
        retired_us=$groups[0L].released-$groups[0L].closing;bounded=$true}
}

function Test-RenderPressure([IntPtr]$Editor,[string]$Fit) {
    $script:stage="$tag/pressure"
    Confirm-PictureFixture
    $tree=Wait-Controls $Editor @('picture-stage','picture-zoom-reset','picture-undo')
    if($tree['picture-zoom-reset'].name -cne '100%'){throw 'expected physical pixel view'}
    $canvas=$tree['picture-stage']
    $rect=[Desktop]::Client($app.Id,$Editor)
    $x=[int]($rect.Left+$canvas.x+$canvas.width/2)
    $y=[int]($rect.Top+$canvas.y+$canvas.height/2)
    $watch=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Wheel($app.Id,$Editor,$x,$y,1)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $Editor @('picture-zoom-reset')
        if($tree['picture-zoom-reset'].name -ceq '115%'){break}
        if($timer.ElapsedMilliseconds -gt 3000){throw 'first wheel did not advance'}
    }while($true)
    $first=$timer.Elapsed.TotalMilliseconds
    [Desktop]::Drag($app.Id,$Editor,$x,$y,56,-31)
    # The helper validates foreground ownership and all held modifiers
    # before each individual key. A lost window aborts the run.
    foreach($step in 1..4){
        foreach($vk in 187,187,187,189,189,189){
            [Desktop]::Key($app.Id,$Editor,$vk,17)
            [Threading.Thread]::Sleep(5)
        }
    }
    [Desktop]::Key($app.Id,$Editor,48,17)
    $timer.Restart()
    do {
        $tree=Wait-Controls $Editor @('picture-stage','picture-zoom-reset','picture-undo','picture-redo')
        if($tree['picture-zoom-reset'].name -ceq $Fit){break}
        if($timer.ElapsedMilliseconds -gt 4000){
            $seen=$tree['picture-zoom-reset'].name
            if($seen -match '^\d+(\.\d+)?%$' -and $Fit -match '^\d+(\.\d+)?%$'){
                Write-Record 'checks.jsonl' @{test=$stage;opened=$Fit;fit=$seen}
                Save-PictureFrame $Editor 'fit-failure'
            }
            throw 'unable to present latest viewport'
        }
        [Threading.Thread]::Sleep(14)
    }while($true)
    $ack=$timer.Elapsed.TotalMilliseconds
    if($tree['picture-undo'].enabled -or $tree['picture-redo'].enabled){throw 'browsing changed history'}
    [void][Desktop]::DwmFlush()
    $screen=Save-Client $Editor "$tag-restored"
    $readback=$timer.Elapsed.TotalMilliseconds
    Assert-FittedImage $tree $screen
    foreach($tone in '3B6BD8','1FA688','F4B245','D64967'){
        if($screen.Count($tone,3) -lt 240){throw 'final image missing a quadrant'}
    }
    Write-Record 'checks.jsonl' @{test=$stage;first_wheel_uia_ms=$first;zoom_inputs=24;
        reset_uia_ms=$ack;reset_readback_ms=$readback;elapsed_ms=$watch.Elapsed.TotalMilliseconds}
}

function Test-RenderCancellation {
    $script:stage="$tag/cancel"
    $editor=Wait-Window $editorTitle
    $dimensions="$wide × $tall px"
    [void](Wait-PictureReady $editor $dimensions)
    Invoke-Control $editor 'picture-rotate-right'
    $tree=Wait-Controls $editor @('picture-feedback','picture-rotate-right','picture-undo')
    if($tree['picture-rotate-right'].enabled -or $tree['picture-undo'].enabled){throw 'busy operation accepted another edit'}
    Save-PictureFrame $editor 'calculating'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    $hidden=$timer.Elapsed.TotalMilliseconds
    while([Desktop]::Alive($app.Id,$editor)){
        if($timer.ElapsedMilliseconds -gt 3200){throw 'hidden renderer retained'}
        [Threading.Thread]::Sleep(12)
    }
    $destroyed=$timer.Elapsed.TotalMilliseconds
    Read-RenderingTimes
    Write-Record 'checks.jsonl' @{test=$stage;hidden_ms=$hidden;destroyed_ms=$destroyed;retirement_file_ms=$timer.Elapsed.TotalMilliseconds;injected_delay=$true}
    if([Native]::Hash((Join-Path $directory 'fixture.png')) -ine $seed.sha){throw 'source changed'}
}

function Assert-ActualCenter {
    param($Tree,$Sample,[int]$Dx=0,[int]$Dy=0)
    $panel=$Tree['picture-stage']
    if($Tree['picture-zoom-reset'].name -cne '100%'){throw 'expected physical pixel view'}
    $cx=$panel.x+$panel.width/2+$Dx
    $cy=$panel.y+$panel.height/2+$Dy
    $x=[int]$cx
    $y=[int]$cy
    $column=$row=-1
    foreach($px in ($x-46)..($x+46)){
        if($Sample.CountRegion('1FA688',3,$px,($y-46),1,1)){$column=$px;break}
    }
    foreach($py in ($y-46)..($y+46)){
        if($Sample.CountRegion('F4B245',3,($x-46),$py,1,1)){$row=$py;break}
    }
    if($column -lt 0 -or $row -lt 0 -or !$Sample.CountRegion('3B6BD8',3,($column-4),($row-4),1,1) -or
        !$Sample.CountRegion('D64967',3,($column+4),($row+4),1,1)){throw 'missing center transition'}
    $errorX=$column-$cx
    $errorY=$row-$cy
    Write-Record 'checks.jsonl' @{test=$stage;offset_x=$Dx;offset_y=$Dy;expected=@($cx,$cy);
        received=@($column,$row);error_x=$errorX;error_y=$errorY}
    if([Math]::Abs($errorX) -gt 1 -or [Math]::Abs($errorY) -gt 1){throw 'incorrect 1:1 anchor'}
}

function Test-CenterAnchor {
    $script:stage="$tag/center"
    $editor=Wait-Window $editorTitle
    $dimensions="$wide × $tall px"
    [void](Wait-PictureReady $editor $dimensions)
    [Threading.Thread]::Sleep(190)
    Invoke-Control $editor 'picture-zoom-reset'
    [void](Wait-EditorScale '100%')
    [Threading.Thread]::Sleep(130)
    $tree=Wait-PictureReady $editor $dimensions
    $frame=Save-Client $editor "$tag-center"
    Assert-ActualCenter $tree $frame
    $panel=$tree['picture-stage']
    $bounds=[Desktop]::Client($app.Id,$editor)
    [Desktop]::Drag($app.Id,$editor,($bounds.Left+$panel.x+$panel.width/2),($bounds.Top+$panel.y+$panel.height/2),53,-31)
    $script:stage="$tag/pan"
    $tree=Wait-PictureReady $editor $dimensions
    $frame=Save-Client $editor "$tag-moved"
    Assert-ActualCenter $tree $frame 53 -31
    $other=@($displays|Where-Object Dpi -ne $dpiValue)
    if($other.Count -ne 1){throw 'second display unavailable'}
    $index=0
    foreach($target in $display,$other[0],$display){
        ++$index
        $script:stage="$tag/place-$index"
        [Desktop]::Place($app.Id,$editor,$target,($index*47+623),($index*31+419))
        [Threading.Thread]::Sleep(170)
        if([Desktop]::GetDpiForWindow($editor) -ne $target.Dpi){throw 'DPI migration failed'}
        $tree=Wait-PictureReady $editor $dimensions
        if($tree['picture-undo'].enabled -or $tree['picture-redo'].enabled){throw 'unexpected center history'}
        $frame=Save-Client $editor "$tag-position-$index"
        Assert-ActualCenter $tree $frame 53 -31
    }
    $script:stage="$tag/refit"
    Send-Key $editor 48 17
    [Threading.Thread]::Sleep(172)
    $tree=Wait-PictureReady $editor $dimensions
    $frame=Save-Client $editor "$tag-refit"
    Assert-FittedImage $tree $frame
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    if([Native]::Hash((Join-Path $directory 'fixture.png')) -ine $seed.sha){throw 'source changed'}
}

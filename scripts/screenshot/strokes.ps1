using namespace Lexift.Appearance
using namespace Lexift.Strokes

function Confirm-InkPointer([IntPtr]$Window,[int]$X,[int]$Y,[string]$Expected,[switch]$Held){
    $c=$desktopSource.Current
    $x0=$c.X+80+$X
    $y0=$c.Y+240+$Y
    if(!$Held){
        if(![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window){
            throw 'lost pointer fixture'
        }
        [Desktop]::Move($x0,$y0)
    }
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $stable=0
    do{
        [Threading.Thread]::Sleep(22)
        $style=[Probe]::Cursor($app.Id,$Window,$x0,$y0,$Held.IsPresent)
        if($style -ceq $Expected){$stable++}else{$stable=0}
    }while($stable -lt 3 -and $clock.ElapsedMilliseconds -lt 1100)
    Write-Record 'cursors.jsonl' @{stage=$stage; x=$X; y=$Y; held=$Held.IsPresent; expected=$Expected; observed=$style; stable=$stable}
    if($stable -ne 3){throw 'actual system cursor did not match operation'}
}

function Save-InkOriginal {
    Assert-OcrProfile
    $path=Join-Path $directory 'capture-copy.png'
    Assert-OcrPath $path $directory
    [IO.File]::Copy($path,(Join-Path $evidence "$stage-raw.png"),$false)
}

function Test-InkPointer([int]$Scale){
    $script:stage="$Scale-cursor-create"
    $pair=New-InkSheet $Scale
    $w=$pair.main
    $c=$desktopSource.Current
    Invoke-Control $w 'anno-rectangle'
    if(!(Wait-Controls $w @('anno-prop-fill'))['anno-prop-fill'].selected){
        Invoke-Control $w 'anno-prop-fill'
    }
    Wait-Absent $w @('anno-prop-width','anno-prop-dash')
    Set-InkSwatch $w '256FE3'
    # This trial asserts every interior pixel of a square-cornered box.
    # The default rounded rectangle intentionally leaves its corners empty.
    Set-InkNumber $w radius 0
    Confirm-InkPointer $w 108 124 'cross'
    Draw-Ink $pair 140 70 300 190
    $script:stage="$Scale-cursor-handles"
    foreach($test in @(@(140,70,'down'),@(290,70,'vertical'),@(440,70,'up'),
        @(140,165,'horizontal'),@(440,165,'horizontal'),@(140,260,'up'),
        @(290,260,'vertical'),@(440,260,'down'),@(290,165,'move'),@(480,195,'cross'))){
        Confirm-InkPointer $w $test[0] $test[1] $test[2]
    }
    foreach($test in @(@(290,165,202,92,'move'),@(140,70,27,190,'down'))){
        $script:stage="$Scale-cursor-held-$($test[4])"
        [Desktop]::DragWithCheck($app.Id,$w,($c.X+80+$test[0]),($c.Y+240+$test[1]),$test[2],$test[3],{
            Confirm-InkPointer $w ($test[0]+$test[2]) ($test[1]+$test[3]) $test[4] -Held
            [Desktop]::AbortCapturedDrag($app.Id,$w)
            [Threading.Thread]::Sleep(115)
        })
        Confirm-InkPointer $w 290 165 'move'
        Confirm-InkPointer $w 140 70 'down'
    }
    $script:stage="$Scale-cursor-output"
    $image=Complete-Ink $pair
    try{
        Save-InkOriginal
        $data=Get-InkPixels $image
        if($data.CountRegion('256FE3',2,145,75,290,180) -ne 52200 -or
           $data.CountRegion('256FE3',2,460,30,90,255) -ne 0){throw 'late release modified cancelled geometry'}
    }finally{$image.Dispose()}
}

function Test-InkCadence([int]$Scale){
    $script:stage="$Scale-cadence-create"
    $pair=New-InkSheet $Scale
    $w=$pair.main
    $c=$desktopSource.Current
    Invoke-Control $w 'anno-pencil'
    [void](Wait-Controls $w @('anno-prop-width') @('anno-pencil'))
    Set-InkSwatch $w '256FE3'
    Set-InkNumber $w width 6
    $client=[Desktop]::Client($app.Id,$w)
    $rows=@(62,132,202,272)
    foreach($row in $rows){
        $script:stage="$Scale-cadence-$row"
        [Desktop]::EnsureClear($app.Id,$w,$client)
        $left=$c.X+80+42
        $top=$c.Y+240+$row
        $script:inkTrace=$null
        [Desktop]::DragWithCheck($app.Id,$w,$left,$top,40,0,{
            [Desktop]::EnsureClear($app.Id,$w,$client)
            $script:inkTrace=[Probe]::Measure($app.Id,$w,($left+40),$top)
        })
        [Desktop]::EnsureClear($app.Id,$w,$client)
        $trace=$script:inkTrace
        $script:inkTrace=$null
        Write-Record 'cadence.jsonl' @{stage=$stage; dpi=$Scale; row=$row; input=$trace.Input; seen=$trace.Seen; samples=$trace.Samples; visible_at=$trace.Sample; distinct=$trace.Frames; missing=$trace.Missing; backwards=$trace.Backwards}
        if($trace.Missing -or $trace.Backwards -or $trace.Frames -lt 2){throw 'stale, missing or static stroke'}
    }
    $script:stage="$Scale-cadence-output"
    $image=Complete-Ink $pair
    try{
        $data=Get-InkPixels $image
        Save-InkOriginal
        foreach($row in $rows){
            $blue=$data.CountRegion('256FE3',2,50,($row-1),496,2)
            $outside=$data.CountRegion('256FE3',2,0,($row+12),605,14)
            Write-Record 'strokes.jsonl' @{dpi=$Scale; row=$row; blue=$blue; outside=$outside}
            if($blue -ne 992 -or $outside -ne 0){throw 'missing or misplaced stroke pixels'}
        }
    }finally{$image.Dispose()}
}

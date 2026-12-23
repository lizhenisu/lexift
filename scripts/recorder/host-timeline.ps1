using namespace Lexift.Appearance

function Test-LostEditorCapture([IntPtr]$Preview,[ValidateSet('seek','crop')]$Part) {
    $before=[Lexift.Recording.Host]::DragState($app.Id,$Preview)
    Write-Record 'review.jsonl' @{step='capture-held';part=$Part;state=$before}
    $after=[Lexift.Recording.Host]::CancelPreviewPointer($app.Id,$Preview)
    Write-Record 'review.jsonl' @{step='capture-lost';part=$Part;state=$after}
    if ($before -ne 1 -or $after -ne 0){throw 'client capture did not release'}
    [Threading.Thread]::Sleep(135)
}

# Only run on the original, unscaled recording prior to any permanent edit.
# Every position comes from UIA and a corresponding independent client image.
function Read-ClockIndex([string]$Text){
    if ($Text -cnotmatch '(?<!\d)(\d{2}):([0-5]\d)\.(\d{3})'){throw 'invalid playback clock'}
    $ms=[int]$Matches[1]*60000+[int]$Matches[2]*1000+[int]$Matches[3]
    $index=[int][Math]::Round($ms*$FrameRate/1000.0)
    if ([int][Math]::Floor($index*1000.0/$FrameRate) -ne $ms){throw 'clock not aligned to source PTS'}
    return $index
}

function Save-SeekFrame([IntPtr]$Preview,[string]$Name,[int]$Minimum,[int]$Maximum) {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $before=-1
    do {
        $controls=Read-RecordControls $Preview
        if ($controls.ContainsKey('video-issue') -or $controls.ContainsKey('video-discard')){
            throw 'unexpected alert while seeking'
        }
        if ($controls.ContainsKey('video-position') -and $controls.ContainsKey('video-play') -and
            $controls['video-play'].enabled -and $controls['video-play'].name -match '^(播放|Play)$'){
            $index=Read-ClockIndex $controls['video-position'].name
            if ($index -eq $before -and $index -ge $Minimum -and $index -le $Maximum){
                [void][Desktop]::DwmFlush()
                Save-Client $Preview "seek-$Name"|Out-Null
                Write-Record 'review.jsonl' @{step='seek';kind=$Name;index=$index}
                return $index
            }
            $before=$index
        }
        [Threading.Thread]::Sleep(60)
    }while ($watch.ElapsedMilliseconds -lt 3200)
    Write-Record 'seek-failure.json' @{step=$Name;last=$before;earliest=$Minimum;latest=$Maximum}
    throw 'seek timed out'
}

function Test-SeekGestures([IntPtr]$Preview,[int]$Frames) {
    $track=Wait-RecordControl $Preview 'video-timeline'
    $unit=[Desktop]::GetDpiForWindow($Preview)/96.0
    $y=$track.ycenter
    $mid=$track.xcenter
    $dx=[int]($track.width*0.23)
    $script:stage='seek-rapid'
    foreach($x in ($mid+$dx),($mid-$dx),$mid){
        [Desktop]::Click($app.Id,$Preview,$x,$y)
    }
    $center=Save-SeekFrame $Preview 'center' ([int]($Frames/2)-1) ([int]($Frames/2)+1)
    [Desktop]::Click($app.Id,$Preview,$mid,$y)
    [void](Save-SeekFrame $Preview 'repeat' $center $center)
    Send-Key $Preview 39
    [void](Save-SeekFrame $Preview 'advance' ($center+1) ($center+1))

    $script:stage='seek-escape'
    [Desktop]::DragWithCheck($app.Id,$Preview,$mid,$y,$dx,0,[Action]{
        Wait-RecordControl $Preview 'video-save' -Disabled -Timeout 1000|Out-Null
        [Lexift.Recording.Host]::EscapeDuringDrag($app.Id,$Preview)
        [Threading.Thread]::Sleep(100)
    })
    [void](Save-SeekFrame $Preview 'escape' ($center+1) ($center+1))
    if ($CaptureLoss) {
        $script:stage='seek-capture'
        [Desktop]::DragWithCheck($app.Id,$Preview,$mid,$y,$dx,0,[Action]{
            Wait-RecordControl $Preview 'video-save' -Disabled -Timeout 1000|Out-Null
            Test-LostEditorCapture $Preview 'seek'
        })
        [void](Save-SeekFrame $Preview 'capture' ($center+1) ($center+1))
    }

    $script:stage='seek-playing'
    Invoke-RecordControl $Preview 'video-play'
    Wait-RecordControl $Preview 'video-play' '^(暂停|Pause)$' |Out-Null
    [Desktop]::DragWithCheck($app.Id,$Preview,$mid,$y,(-$dx),0,[Action]{
        Wait-RecordControl $Preview 'video-play' '^(播放|Play)$' -Disabled -Timeout 1000|Out-Null
    })
    Wait-RecordControl $Preview 'video-play' '^(暂停|Pause)$' |Out-Null
    Invoke-RecordControl $Preview 'video-play'
    [void](Save-SeekFrame $Preview 'resumed' ([int]($Frames*.27)) ($Frames-1))

    # Pull the left tab into the clip, then move the right beyond it.
    # A valid selection clamps to exactly one source frame.
    $script:stage='seek-handles'
    $left=$track.x+[int](6*$unit)
    $right=$track.x+$track.width-[int](6*$unit)
    [Desktop]::Drag($app.Id,$Preview,$left,$y,([int]($track.width*.28)),0)
    Wait-RecordControl $Preview 'video-reset'|Out-Null
    $inPoint=Read-ClockIndex (Wait-RecordControl $Preview 'video-start').name
    if ($inPoint -le 0 -or $inPoint -ge $center){throw 'in point did not move'}
    [Desktop]::Drag($app.Id,$Preview,$right,$y,([int](-$track.width*.85)),0)
    Wait-RecordControl $Preview 'video-save'|Out-Null
    $outPoint=Read-ClockIndex (Wait-RecordControl $Preview 'video-end').name
    Write-Record 'review.jsonl' @{step='one-frame';first=$inPoint;exclusive=$outPoint}
    if ($outPoint -ne ($inPoint+1)){throw 'crossed handles did not clamp'}
    [void](Save-SeekFrame $Preview 'single' $inPoint $inPoint)
    Invoke-RecordControl $Preview 'video-reset'
    Wait-RecordControl $Preview 'video-save'|Out-Null
    Wait-RecordControl $Preview 'video-reset' -Disabled|Out-Null
    [void](Save-SeekFrame $Preview 'restored' 0 0)
}

function Test-CropGestures([IntPtr]$Preview) {
    $script:stage='crop-minimum'
    $monitor=$displays|Where-Object Dpi -eq $Dpi
    [Desktop]::Place($app.Id,$Preview,$monitor,640,360)
    [void][Desktop]::DwmFlush()
    [Threading.Thread]::Sleep(260)
    Invoke-RecordControl $Preview 'video-crop'
    Wait-RecordControl $Preview 'video-crop-apply'|Out-Null
    Wait-RecordControl $Preview 'video-crop-size' '640 × 360$'|Out-Null
    $view=Wait-RecordControl $Preview 'video-stage'
    $unit=[Math]::Min(($view.width/640.0),($view.height/360.0))
    $left=[int]($view.xcenter-80*$unit)
    $top=[int]($view.ycenter+96*$unit)
    $tiny=[int](7*$unit)
    [Desktop]::Drag($app.Id,$Preview,$left,$top,$tiny,$tiny)
    Wait-RecordControl $Preview 'video-crop-size' '16 × 16$'|Out-Null
    Save-Client $Preview 'crop-small'|Out-Null
    $x=$left+[int](8*$unit)
    $y=$top+[int](8*$unit)
    $to=$x+[int](144*$unit)
    $client=[Desktop]::Client($app.Id,$Preview)
    Write-Record 'crop-points.json' @{before=$x-$client.Left;after=$to-$client.Left;y=$y-$client.Top;
        width=$client.Width;height=$client.Height}

    $script:stage='crop-move'
    [Desktop]::Drag($app.Id,$Preview,$x,$y,($to-$x),0)
    Wait-RecordControl $Preview 'video-crop-size' '16 × 16$'|Out-Null
    Save-Client $Preview 'crop-moved'|Out-Null

    $script:stage='crop-edge'
    $right=$to+[int](9*$unit)
    $expand=[int](64*$unit)
    [Desktop]::DragWithCheck($app.Id,$Preview,$right,$y,$expand,0,[Action]{
        Wait-RecordControl $Preview 'video-crop-size' '(7[468]|8[0246]) × 16$' -Timeout 1100|Out-Null
        [Lexift.Recording.Host]::EscapeDuringDrag($app.Id,$Preview)
        [Threading.Thread]::Sleep(100)
    })
    Wait-RecordControl $Preview 'video-crop-size' '16 × 16$'|Out-Null
    if ($CaptureLoss){
        $script:stage='crop-capture'
        [Desktop]::DragWithCheck($app.Id,$Preview,$right,$y,$expand,0,[Action]{
            Wait-RecordControl $Preview 'video-crop-size' '(7[468]|8[0246]) × 16$' -Timeout 1100|Out-Null
            Test-LostEditorCapture $Preview 'crop'
        })
        $size=(Wait-RecordControl $Preview 'video-crop-size').name
        if ($size -notmatch '(\d+) × (\d+)$'){throw 'missing restored crop dimensions'}
        Write-Record 'review.jsonl' @{step='crop-restored';width=[int]$Matches[1];height=[int]$Matches[2]}
        Save-Client $Preview 'crop-capture'|Out-Null
        Wait-RecordControl $Preview 'video-crop-size' '16 × 16$' -Timeout 1400|Out-Null
        $script:stage='crop-edge'
    }
    [Desktop]::Drag($app.Id,$Preview,$right,$y,$expand,0)
    Wait-RecordControl $Preview 'video-crop-size' '(7[468]|8[0246]) × 16$'|Out-Null
    Save-Client $Preview 'crop-edge'|Out-Null
    Invoke-RecordControl $Preview 'video-full'
    Wait-RecordControl $Preview 'video-crop-size' '640 × 360$'|Out-Null
    Send-Key $Preview 27
    Wait-RecordControl $Preview 'video-play'|Out-Null
    Wait-RecordControl $Preview 'video-save'|Out-Null
    [Desktop]::Place($app.Id,$Preview,$monitor,960,760)
    [void][Desktop]::DwmFlush()
    [Threading.Thread]::Sleep(280)
    Write-Record 'review.jsonl' @{step='crop-minimum';moved=$true;escape=$true;reset=$true}
}

function Test-UnsavedPlayback([IntPtr]$Preview) {
    $script:stage='close-playing'
    Wait-RecordControl $Preview 'video-play' '暂停|Pause'|Out-Null
    [Desktop]::Close($app.Id,$Preview)
    Wait-RecordControl $Preview 'video-keep'|Out-Null
    Invoke-PreviewDecision $Preview 'video-keep' $true
    Wait-RecordControl $Preview 'video-play' '^(播放|Play)$'|Out-Null
    Wait-RecordControl $Preview 'video-save'|Out-Null
    $at=Read-ClockIndex (Wait-RecordControl $Preview 'video-position').name
    [Threading.Thread]::Sleep(250)
    if ($at -le 0 -or $at -ne (Read-ClockIndex (Wait-RecordControl $Preview 'video-position').name)){
        throw 'playback continued or rewound after choosing to keep the recording'
    }
    Write-Record 'review.jsonl' @{step='kept-playing';paused=$true;position=$at}
}

function Set-SingleFrameRange([IntPtr]$Preview,[int]$Frames){
    $script:stage='select-single-frame'
    $track=Wait-RecordControl $Preview 'video-timeline'
    $unit=[Desktop]::GetDpiForWindow($Preview)/96.0
    $left=$track.x+[int](6*$unit)
    $right=$track.x+$track.width-[int](6*$unit)
    [Desktop]::Drag($app.Id,$Preview,$left,$track.ycenter,([int]($track.width*.31)),0)
    Wait-RecordControl $Preview 'video-save'|Out-Null
    $start=Read-ClockIndex (Wait-RecordControl $Preview 'video-start').name
    if ($start -le 0 -or $start -ge $Frames/2){throw 'unexpected retention point'}
    [Desktop]::Drag($app.Id,$Preview,$right,$track.ycenter,([int](-$track.width*.85)),0)
    Wait-RecordControl $Preview 'video-save'|Out-Null
    $end=Read-ClockIndex (Wait-RecordControl $Preview 'video-end').name
    if ($end -ne $start+1){throw 'wrong single frame range'}
    [void](Save-SeekFrame $Preview 'publication' $start $start)
    Write-Record 'review.jsonl' @{step='publish-one';first=$start;exclusive=$end}
}

function Test-PlaybackRate([IntPtr]$Preview,[int]$Frames){
    $script:stage='playback-rate'
    $button=Wait-RecordControl $Preview 'video-play' '^(播放|Play)$'
    Wait-RecordControl $Preview 'video-position' '^00:00\.000'|Out-Null
    $records=[Collections.Generic.List[object]]::new()
    $timer=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Click($app.Id,$Preview,$button.xcenter,$button.ycenter)
    $begun=$false
    $previous=-1
    do{
        $before=$timer.Elapsed.TotalMilliseconds
        $items=Read-RecordControls $Preview
        $after=$timer.Elapsed.TotalMilliseconds
        if ($after -gt 10000 -or $records.Count -gt $Frames){throw 'preview clock did not end'}
        if ($items.ContainsKey('video-issue')){throw 'preview playback failed'}
        if ($items.ContainsKey('video-position') -and $items.ContainsKey('video-play')){
            $index=Read-ClockIndex $items['video-position'].name
            $playing=$items['video-play'].name -match '^(暂停|Pause)$'
            if ($playing){$begun=$true}
            if ($begun -and $index -ne $previous){
                if ($index -lt $previous -or $index -ge $Frames){throw 'invalid presentation order'}
                $records.Add(@{index=$index;before_ms=$before;after_ms=$after})
                $previous=$index
            }
            if ($begun -and -not $playing -and $index -eq ($Frames-1)){break}
        }
        [Threading.Thread]::Sleep(15)
    }while($true)
    Write-Record 'playback-rate.json' @{speed=$PlaybackRate;frames=$Frames;points=$records;elapsed_ms=$after}
    [void][Desktop]::DwmFlush()
    Save-Client $Preview 'rate-ended'|Out-Null
}

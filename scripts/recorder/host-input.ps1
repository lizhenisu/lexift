using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Move-RecorderGrip([IntPtr]$Window,[IntPtr]$Other,[string]$Id) {
    $script:stage="move-$Id"
    $monitor=$displays|Where-Object Dpi -eq $Dpi
    $origin=[Desktop]::Client($app.Id,$Window)
    $still=[Desktop]::Client($app.Id,$Other)
    $grip=Wait-RecordControl $Window $Id
    $x=$grip.xcenter
    $y=$grip.ycenter
    if ($Id -ceq 'record-drag' -and $grip.name -cnotin '移动录制控制条','Move recording controls'){
        throw 'wrong recorder grip label'
    }
    if ([Desktop]::GetForegroundWindow() -ne $Window){
        [Desktop]::Click($app.Id,$Window,$x,$y)
        [Threading.Thread]::Sleep(170)
    }
    $shift=$monitor.Scale(90)
    if ($origin.Right+$shift -ge $monitor.Work.Right){$shift=-$shift}
    if ($origin.Left+$shift -lt $monitor.Work.Left){throw 'insufficient horizontal space'}
    [Desktop]::DragWithCheck($app.Id,$Window,$x,$y,$shift,0,[Action]{
        $state=[Lexift.Recording.Host]::DragState($app.Id,$Window)
        $current=[Desktop]::Client($app.Id,$Window)
        Write-Record 'moving.jsonl' @{grip=$Id;captured=[bool]($state -band 1);owner=[bool]($state -band 2);
            move_loop=[bool]($state -band 4);dx=($current.Left-$origin.Left);dy=($current.Top-$origin.Top)}
    })
    $wait=[Diagnostics.Stopwatch]::StartNew()
    do {
        $now=[Desktop]::Client($app.Id,$Window)
        if ($now.Left -ne $origin.Left){break}
        [Threading.Thread]::Sleep(25)
    }while ($wait.ElapsedMilliseconds -lt 900)
    $otherNow=[Desktop]::Client($app.Id,$Other)
    $moved=$now.Left-$origin.Left
    Write-Record 'review.jsonl' @{step='toolbar-drag';grip=$Id;labeled=($null -ne $grip);
        dx=$moved;dy=($now.Top-$origin.Top);other_dx=($otherNow.Left-$still.Left);other_dy=($otherNow.Top-$still.Top)}
    if ([Math]::Abs($moved-$shift) -gt 20 -or $now.Top -ne $origin.Top -or
        $now.Width -ne $origin.Width -or $now.Height -ne $origin.Height -or
        $otherNow.Left -ne $still.Left -or $otherNow.Top -ne $still.Top) {
        throw 'independent tool motion failed'
    }
}

function Test-RecordMoveModes([IntPtr]$Window,[IntPtr]$Tools) {
    $still=[Desktop]::Client($app.Id,$Tools)
    $source=$displays|Where-Object Dpi -eq $Dpi
    foreach ($cancel in 'escape','cancelmode'){
        $script:stage="drag-$cancel"
        $before=[Desktop]::Client($app.Id,$Window)
        $grip=Wait-RecordControl $Window 'record-drag'
        $shift=$source.Scale(62)
        if ($before.Right+$shift -ge $source.Work.Right){throw 'no room for a controlled drag'}
        [Desktop]::DragWithCheck($app.Id,$Window,$grip.xcenter,$grip.ycenter,$shift,0,[Action]{
            if ([Lexift.Recording.Host]::DragState($app.Id,$Window) -ne 7){throw 'native move loop absent'}
            if ($cancel -eq 'escape'){
                [Lexift.Recording.Host]::EscapeDuringDrag($app.Id,$Window)
            } else {
                [Lexift.Recording.Host]::CancelMoving($app.Id,$Window)
            }
            [Threading.Thread]::Sleep(150)
        })
        $after=[Desktop]::Client($app.Id,$Window)
        $state=[Lexift.Recording.Host]::DragState($app.Id,$Window)
        Write-Record 'review.jsonl' @{step='drag-cancel';mode=$cancel;state=$state;
            dx=($after.Left-$before.Left);dy=($after.Top-$before.Top)}
        if ($state -ne 0 -or ($cancel -eq 'escape' -and
            ($after.Left -ne $before.Left -or $after.Top -ne $before.Top))){throw 'drag did not cancel'}
        Wait-RecordControl $Window 'record-start'|Out-Null
    }
    $script:stage='drag-cross'
    $target=$displays|Where-Object Dpi -ne $Dpi
    $grip=Wait-RecordControl $Window 'record-drag'
    $first=[Desktop]::Client($app.Id,$Window)
    $x=$grip.xcenter
    $y=$grip.ycenter
    $travel=$source.Scale(42)
    $toX=$target.Work.Left+$target.Scale(130)
    $toY=$target.Work.Top+$target.Scale(214)
    # Leave the original client rectangle only while our HWND holds capture
    # and the system's move loop belongs to this same application thread.
    [Desktop]::DragWithCheck($app.Id,$Window,$x,$y,$travel,0,[Action]{
        for ($step=1;$step -le 24;$step++){
            if ([Lexift.Recording.Host]::DragState($app.Id,$Window) -ne 7){throw 'test no longer owns drag'}
            $t=$step/24.0
            [Desktop]::Move(($x+$travel+($toX-$x-$travel)*$t),($y+($toY-$y)*$t))
            [Threading.Thread]::Sleep(25)
        }
        if ([Lexift.Recording.Host]::DragState($app.Id,$Window) -ne 7){throw 'lost capture crossing monitor'}
    })
    [Threading.Thread]::Sleep(170)
    [void][Desktop]::DwmFlush()
    $at=[Desktop]::Client($app.Id,$Window)
    $other=[Desktop]::Client($app.Id,$Tools)
    $dpiNow=[Desktop]::GetDpiForWindow($Window)
    $state=[Lexift.Recording.Host]::DragState($app.Id,$Window)
    $affinity=[Lexift.Recording.Host]::Affinity($app.Id,$Window)
    Write-Record 'review.jsonl' @{step='drag-cross';from=$Dpi;to=$dpiNow;width=$at.Width;height=$at.Height;
        state=$state;affinity=$affinity;other_dx=($other.Left-$still.Left);other_dy=($other.Top-$still.Top)}
    if ($state -ne 0 -or $affinity -ne 17 -or $dpiNow -ne $target.Dpi -or
        [Math]::Abs($at.Width-$first.Width*$dpiNow/$Dpi) -gt 2 -or
        [Math]::Abs($at.Height-$first.Height*$dpiNow/$Dpi) -gt 2 -or
        $at.Left -lt $target.Work.Left -or $at.Right -gt $target.Work.Right -or
        $at.Top -lt $target.Work.Top -or $at.Bottom -gt $target.Work.Bottom -or
        $other.Left -ne $still.Left -or $other.Top -ne $still.Top) {throw 'invalid cross-monitor control geometry'}
    foreach($id in 'record-drag','record-drawing','record-timer','record-start','record-cancel'){
        Wait-RecordControl $Window $id|Out-Null
    }
}

function Test-PreviewChrome([IntPtr]$Preview) {
    $script:stage='title-drag'
    $before=Get-PublishState $Preview
    $monitor=$displays|Where-Object Dpi -eq $Dpi
    $origin=[Desktop]::Client($app.Id,$Preview)
    $shift=$monitor.Scale(60)
    if ($origin.Right+$shift -gt $monitor.Work.Right){$shift=-$shift}
    $x=$origin.Left+[int]($origin.Width/2)
    $y=$origin.Top+$monitor.Scale(20)
    [Desktop]::Drag($app.Id,$Preview,$x,$y,$shift,0)
    $moved=[Desktop]::Client($app.Id,$Preview)
    if ([Math]::Abs($moved.Left-$origin.Left-$shift) -gt 20 -or $moved.Width -ne $origin.Width -or
        $moved.Height -ne $origin.Height) {throw 'title drag failed'}
    $script:stage='edge-drag'
    $y=$moved.Top+[int]($moved.Height/2)
    [Desktop]::Move(($moved.Right-1),$y)
    [Threading.Thread]::Sleep(100)
    $hits=[Lexift.Recording.Host]::RightEdge($app.Id,$Preview,$moved.Right,$y)
    Write-Record 'edge-hits.json' @{offset=-12;codes=$hits}
    $index=[Array]::IndexOf($hits,11)
    if ($index -lt 0){throw 'no owned resize edge'}
    $x=$moved.Right-12+$index
    [Desktop]::Drag($app.Id,$Preview,$x,$y,(-$monitor.Scale(84)),0)
    $after=[Desktop]::Client($app.Id,$Preview)
    if ($after.Height -ne $moved.Height -or $moved.Width-$after.Width -lt $monitor.Scale(48) -or
        (Get-PublishState $Preview) -cne $before) {throw 'edge drag changed playback or did not resize'}
    Save-Client $Preview 'edge-resized'|Out-Null
    Write-Record 'review.jsonl' @{step='preview-chrome';title_delta=($moved.Left-$origin.Left);
        width_delta=($after.Width-$moved.Width);same_edit=$true}
}

# Classify the exact 11 physical points used by Desktop.DragWithCheck,
# including negative deltas. Never inspect another process's UI or pixels.
function Confirm-DrawingPath([string]$When,[int]$X,[int]$Y,[int]$Dx,[int]$Dy) {
    $panel=[Desktop]::Client($app.Id,$tools)
    $focused=[Desktop]::GetForegroundWindow() -eq $plane
    $status=@{when=$When;plane_focus=$focused;tools_height=$panel.Height;tools_bottom=$panel.Bottom-$box.Top;
        tool=$stage;dpi=$Dpi}
    for($n=0;$n -le 10;$n++){
        $px=$box.Left+$X+[int][Math]::Truncate($Dx*$n/10)
        $py=$box.Top+$Y+[int][Math]::Truncate($Dy*$n/10)
        $role=[Lexift.Recording.Host]::Target($app.Id,$tools,$plane,$Toolbar,$px,$py)
        if ($role -cne 'plane' -or ($When -ceq 'activated' -and !$focused)){
            $status.point=$n
            $status.target=$role
            Write-Record 'drawing-target.json' $status
            throw 'pointer target changed'
        }
    }
    Write-Record 'drawing-paths.jsonl' $status
}

# Draw and type only in recording-owned windows. No paste, injected
# application commands or access to a global text selection.
function Test-DrawingShortcutGuard([IntPtr]$Toolbar) {
    $script:stage='drawing-keys'
    Invoke-RecordControl $Toolbar 'record-drawing'
    Wait-RecordControl $Toolbar 'record-drawing' '操作鼠标|Use pointer'|Out-Null
    $tools=Find-InkHost 'anno-pencil'
    $plane=Find-InkHost 'record-boundary'
    $content=Confirm-RecordingLayers $Toolbar $plane $tools
    $box=[Desktop]::Client($app.Id,$plane)
    Invoke-RecordControl $tools 'anno-pencil'
    Confirm-DrawingPath 'before' 120 184 260 -4
    [Desktop]::Click($app.Id,$plane,($box.Left+120),($box.Top+184))
    [Threading.Thread]::Sleep(140)
    Confirm-DrawingPath 'activated' 120 184 260 -4
    # The expanded tools cover the top of this selection. Stay below
    # them and above the inner clock, even with a 12-DIP pencil at 125%.
    [Desktop]::DragWithCheck($app.Id,$plane,($box.Left+120),($box.Top+184),260,-4,[Action]{
        foreach ($f10 in [bool]$SwapHotkeys,(-not $SwapHotkeys)){
            [Lexift.Recording.Host]::Shortcut($app.Id,$plane,$f10)
            [Threading.Thread]::Sleep(125)
            Wait-RecordControl $Toolbar 'record-pause' '暂停|Pause' -Timeout 1100|Out-Null
        }
    })
    Wait-RecordControl $tools 'anno-undo'|Out-Null
    Wait-RecordControl $Toolbar 'record-pause' '暂停|Pause' -Timeout 1200|Out-Null
    Wait-RecorderHotkeys $false
    Invoke-RecordControl $Toolbar 'record-drawing'
    Wait-RecordControl $Toolbar 'record-drawing' '绘制标注|Draw'|Out-Null
    if ([Desktop]::GetForegroundWindow() -ne $Toolbar){throw 'lost active toolbar after stroke'}
    if ($RepeatDrawing) {
        foreach ($round in 1,2) {
            foreach ($enter in $true,$false) {
                Invoke-RecordControl $Toolbar 'record-drawing'
                $pattern=if ($enter){'操作鼠标|Use pointer'}else{'绘制标注|Draw'}
                Wait-RecordControl $Toolbar 'record-drawing' $pattern|Out-Null
                foreach ($surface in $Toolbar,$plane,$tools,$content) {
                    if (![Desktop]::Alive($app.Id,$surface) -or [Lexift.Recording.Host]::Affinity($app.Id,$surface) -ne 17) {
                        throw 'lost owned recording surface or affinity'
                    }
                }
                Write-Record 'review.jsonl' @{step='ink-switch';round=$round;drawing=$enter;affinity=17}
            }
        }
    }
    Write-Record 'review.jsonl' @{step='drawing-keys';ignored_pause=$true;ignored_finish=$true;undo=$true}
}

function Assert-RecordingText([IntPtr]$Window,[string]$Expected) {
    if (-not [Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window){
        throw 'lost controlled recording editor'
    }
    $rootNode=[AutomationElement]::FromHandle($Window)
    $condition=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'anno-text-input')
    $field=$rootNode.FindFirst([TreeScope]::Descendants,$condition)
    if ($null -eq $field -or $field.Current.ProcessId -ne $app.Id -or -not $field.Current.HasKeyboardFocus){
        throw 'annotation field focus'
    }
    $pattern=$null
    if ($field.TryGetCurrentPattern([ValuePattern]::Pattern,[ref]$pattern)){
        $matchesText=$pattern.Current.Value -ceq $Expected
    } elseif ($field.TryGetCurrentPattern([TextPattern]::Pattern,[ref]$pattern)){
        $matchesText=$pattern.DocumentRange.GetText(48).TrimEnd([char]13,[char]10) -ceq $Expected
    } else {throw 'unreadable controlled annotation value'}
    if (-not $matchesText){throw 'typed annotation differs'}
}

function Test-TextShortcutGuard([IntPtr]$Toolbar) {
    $script:stage='typing-keys'
    Invoke-RecordControl $Toolbar 'record-drawing'
    Wait-RecordControl $Toolbar 'record-drawing' '操作鼠标|Use pointer'|Out-Null
    $tools=Find-InkHost 'anno-text'
    $plane=Find-InkHost 'record-boundary'
    Invoke-RecordControl $tools 'anno-text'
    [Threading.Thread]::Sleep(310)
    $box=[Desktop]::Client($app.Id,$plane)
    $top=if ($InkProbe -eq 'None'){234}else{260}
    [Desktop]::Click($app.Id,$plane,($box.Left+182),($box.Top+$top))
    Wait-RecordControl $plane 'anno-text-editor'|Out-Null
    Invoke-RecordControl $plane 'anno-text-input'
    Assert-RecordingText $plane ''
    $sample='LX 42 受控'
    [Desktop]::Unicode($app.Id,$plane,$sample)
    [Threading.Thread]::Sleep(220)
    Assert-RecordingText $plane $sample
    [Lexift.Recording.Host]::Shortcut($app.Id,$plane,[bool]$SwapHotkeys)
    [Threading.Thread]::Sleep(300)
    $mode=if ($FinishPaused){'继续|Resume'}else{'暂停|Pause'}
    Wait-RecordControl $Toolbar 'record-pause' $mode -Timeout 1100|Out-Null
    Assert-RecordingText $plane $sample
    Write-Record 'review.jsonl' @{step='typing-keys';sample_confirmed=$true;ignored_pause=$true;paused=[bool]$FinishPaused}
    if ($InkProbe -eq 'Cancel'){Cancel-RecordTestText $Toolbar $plane}
    return $plane
}

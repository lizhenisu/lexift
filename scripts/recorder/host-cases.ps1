using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Windows.Automation

function Open-RecordToolbar {
    $script:stage='select'
    Set-CardBand show
    $card=$desktopSource.Current
    [Desktop]::Move(($card.X+152),($card.Y+142))
    [void][Desktop]::DwmFlush()
    if ($app.HasExited -or [Lexift.Background.Source]::Free(1,83)) {throw 'capture owner'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($cards.Id,$card.Hwnd,83,18)
    $script:pair=Wait-Region $Dpi $clock
    Wait-Controls $pair.main @('capture-rectangle')|Out-Null
    Set-CardBand behind
    if ($ShapedSelection) {
        Select-RecordingShape $pair.main
    } elseif ($TinyRecord){
        Select-Block $pair 328 184 16 16
        $selection=Wait-Controls $pair.main @('capture-size')
        if ($selection['capture-size'].name -cne '16 × 16'){throw 'tiny selection not confirmed'}
    } elseif ($OddSelection) {
        Select-Block $pair 8 4 639 359
        $selection=Wait-Controls $pair.main @('capture-size')
        if ($selection['capture-size'].name -cne '639 × 359'){throw 'initial odd selection not confirmed'}
    } else {
        Select-Block $pair 8 4 640 360
    }
    $script:stage='prepare'
    if ($ReadOnlyScene){Test-ScenePreparation $pair}
    if ($MediaModules -ne 'None'){Write-MediaPresence 'selected'}
    if ($MissingMedia){Test-NoMediaRecovery}
    if ($DeviceProof){$script:deviceBegan=[Diagnostics.Stopwatch]::StartNew()}
    if ($ShapedSelection -and $shapePass -eq 2) {
        Invoke-Control $pair.main 'anno-output-more'
        Invoke-RecordControl $pair.main 'record-selection'
    } else {Send-Key $pair.main 71}
    $window=Wait-HostWindow $recordTitle
    Wait-RecordControl $window 'record-start'|Out-Null
    if ($MissingMedia){Write-MediaPresence 'retry'}
    elseif ($MediaModules -ne 'None'){Write-MediaPresence 'ready'}
    Wait-RecorderHotkeys $true
    Assert-RecordReleased
    $tree=Read-RecordControls $window
    foreach ($id in 'record-video','record-audio','record-cancel','record-drawing','record-timer'){
        if (-not $tree.ContainsKey($id)){throw 'incomplete toolbar'}
    }
    Write-Record 'review.jsonl' @{step='ready';dpi=[Desktop]::GetDpiForWindow($window);controls=@($tree.Keys|Sort-Object)}
    return $window
}
function Find-InkHost([string]$Id){
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{
        foreach($h in [Lexift.Recording.Host]::Windows($app.Id,$inkTitle)){
            if((Read-RecordControls $h).ContainsKey($Id)){return $h}
        }
        [Threading.Thread]::Sleep(45)
    }while ($watch.ElapsedMilliseconds -lt 4900)
    throw 'annotation window timeout'
}

# Do not identify the content surface by zero affinity. The input plane,
# tools, control bar and displayed ink are all excluded from the clean feed.
function Confirm-RecordingLayers([IntPtr]$Toolbar,[IntPtr]$Plane,[IntPtr]$Tools) {
    $windows=@([Lexift.Recording.Host]::Windows($app.Id,$inkTitle))
    $content=@($windows|Where-Object {$_ -ne $Plane -and $_ -ne $Tools})
    if ($content.Count -ne 1 -or $Plane -notin $windows -or $Toolbar -in $windows -or
        $Toolbar -eq $Tools -or $Tools -eq $Plane -or ![Desktop]::Owned($app.Id,$Toolbar) -or
        ![Desktop]::Alive($app.Id,$Tools) -or
        !( [Desktop]::Client($app.Id,$content[0]).Equals([Desktop]::Client($app.Id,$Plane)) )){
        throw 'unexpected recording layer ownership'
    }
    foreach ($surface in $content[0],$Plane,$Tools,$Toolbar) {
        if ([Lexift.Recording.Host]::Affinity($app.Id,$surface) -ne 17) {throw 'recording layer exclusion absent'}
    }
    return $content[0]
}

function Test-RecordPointer([IntPtr]$Boundary) {
    $script:stage='ink-pointer'
    $card=$desktopSource.Current
    $target=[Lexift.Recording.Host]::Pointer($cards.Id,$card.Hwnd,$false)
    try {
        [void][Desktop]::DwmFlush()
        $surface=[Desktop]::Client($app.Id,$Boundary)
        $box=[Desktop]::Client($cards.Id,$target)
        if ($box.Left -lt $surface.Left -or $box.Top -lt $surface.Top -or
            $box.Right -gt $surface.Right -or $box.Bottom -gt $surface.Bottom -or
            $box.Width -ne 480 -or $box.Height -ne 224){throw 'wrong pointer test extent'}
        [Desktop]::Click($cards.Id,$target,($box.Left+100),($box.Top+72))
        [Threading.Thread]::Sleep(140)
        [Desktop]::Drag($cards.Id,$target,($box.Left+210),($box.Top+48),120,70)
        [Lexift.ScrollTests.Wheel]::Step($target,$cards.Id,$false)
        [Threading.Thread]::Sleep(150)
    } finally {
        $mask=[int][Lexift.Recording.Host]::Pointer($cards.Id,$card.Hwnd,$true)
    }
    Write-Record 'review.jsonl' @{step='pointer';click=($mask -band 1);drag=($mask -band 2);wheel=($mask -band 4)}
    if ($mask -ne 7 -or [Desktop]::Alive($cards.Id,$target)){throw 'pointer was intercepted'}
}
function Test-InkCancel([IntPtr]$Toolbar){
    if ($CancelWith -ne 'Button') {
        $script:stage='escape-menu'
        $choices=[ordered]@{'record-video'='record-standard';'record-audio'='record-mic';'record-timer'='delay-10'}
        foreach ($option in $choices.Keys) {
            Invoke-RecordControl $Toolbar $option
            Wait-RecordControl $Toolbar $choices[$option]|Out-Null
            Send-Key $Toolbar 27
            Wait-RecordControl $Toolbar 'record-start'|Out-Null
            Wait-RecorderHotkeys $true
            Assert-RecordReleased
            Write-Record 'review.jsonl' @{step='escape-menu';option=$option;closed=$true}
        }
    }
    $script:stage='ink-select'
    Invoke-RecordControl $Toolbar 'record-drawing'
    Wait-RecordControl $Toolbar 'record-drawing' '操作鼠标|Use pointer'|Out-Null
    $tools=Find-InkHost 'anno-rectangle'
    $plane=Find-InkHost 'record-boundary'
    if ($tools -eq $plane){throw 'annotation and input windows conflated'}
    if ($MoveBars){
        Move-RecorderGrip $tools $Toolbar 'anno-move'
        Move-RecorderGrip $Toolbar $tools 'record-drag'
        if ($CrossBar){Test-RecordMoveModes $Toolbar $tools}
    }
    Invoke-RecordControl $tools 'anno-rectangle'
    $box=[Desktop]::Client($app.Id,$plane)
    if ($box.Width -ne 640 -or $box.Height -ne 360){throw 'wrong physical drawing bounds'}
    $script:stage='ink-draw'
    [Desktop]::Click($app.Id,$plane,($box.Left+195),($box.Top+248))
    [Threading.Thread]::Sleep(120)
    [Desktop]::Drag($app.Id,$plane,($box.Left+104),($box.Top+184),312,96)
    Wait-RecordControl $tools 'anno-undo'|Out-Null
    if ($ShapedSelection) {
        $script:stage='shape-undo'
        $hit=Wait-RecordControl $tools 'anno-undo'
        $actual=[Lexift.Recording.Host]::Target($app.Id,$tools,$plane,$Toolbar,$hit.xcenter,$hit.ycenter)
        $area=[Desktop]::Client($app.Id,$tools)
        $strip=[Desktop]::Client($app.Id,$Toolbar)
        Write-Record 'review.jsonl' @{step='shape-target';hit=$actual;
            x=$hit.xcenter-$area.Left;y=$hit.ycenter-$area.Top;width=$area.Width;height=$area.Height;
            offset=$strip.Top-$area.Top;overlap=($strip.Top -lt $area.Bottom -and $strip.Bottom -gt $area.Top -and
                $strip.Left -lt $area.Right -and $strip.Right -gt $area.Left)}
        if ($actual -cne 'tools'){throw 'pointer target changed'}
        Invoke-RecordControl $tools 'anno-undo'
        Invoke-RecordControl $tools 'anno-redo'
        Wait-RecordControl $tools 'anno-undo'|Out-Null
    }
    Invoke-RecordControl $Toolbar 'record-drawing'
    $script:stage='ink-commit'
    Wait-RecordControl $Toolbar 'record-drawing' '绘制标注|Draw' |Out-Null
    if ([Desktop]::Owned($app.Id,$tools)){throw 'tools stayed visible'}
    $draw=@{step='draw';undo=$true;tools_hidden=$true;
        plane=[Lexift.Recording.Host]::Affinity($app.Id,$plane);tools=[Lexift.Recording.Host]::Affinity($app.Id,$tools);
        bar=[Lexift.Recording.Host]::Affinity($app.Id,$Toolbar)}
    if ($ReadOnlyScene) {
        $content=Confirm-RecordingLayers $Toolbar $plane $tools
        $draw.ink=[Lexift.Recording.Host]::Affinity($app.Id,$content)
    }
    Write-Record 'review.jsonl' $draw
    foreach($h in $plane,$tools,$Toolbar){
        if([Lexift.Recording.Host]::Affinity($app.Id,$h) -ne 17){throw 'recording controls lost capture exclusion'}
    }
    $script:stage='ink-cancel'
    if ($ReadOnlyScene){Assert-ScenePins 'drawing' 'Borrowed' $Toolbar}
    Invoke-RecordControl $Toolbar 'record-start'
    Wait-RecordControl $Toolbar 'record-finish'|Out-Null
    Wait-RecorderHotkeys $false
    if ($ReadOnlyScene){Assert-ScenePins 'pointer' 'Borrowed' $Toolbar}
    if ($PointerProbe) {Test-RecordPointer $plane}
    $script:stage='ink-cancel'
    switch ($CancelWith){
        'Escape' {Send-Key $Toolbar 27}
        'AltF4' {Send-Key $Toolbar 115 18}
        'Button' {Invoke-RecordControl $Toolbar 'record-cancel'}
    }
    Wait-RecorderHotkeys $true
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::GetForegroundWindow() -ne $pair.main) {
        if ($app.HasExited -or $watch.ElapsedMilliseconds -gt 6000){throw 'capture did not return'}
        [Threading.Thread]::Sleep(40)
    }
    Assert-RecordReleased
    $state=Wait-Controls $pair.main @('capture-size','anno-undo')
    $originalSize=if ($OddSelection){'639 × 359'}else{'640 × 360'}
    if ($state['capture-size'].name -cne $originalSize -or
        $state['anno-undo'].enabled -ne [bool]$ShapedSelection){throw 'drawing changed original'}
    if ($OddSelection){
        Write-Record 'review.jsonl' @{step='odd-recording';width=$box.Width;height=$box.Height;restored=$true}
    }
    Write-Record 'review.jsonl' @{step='discard';separate_ink=$true;source_unchanged=$true;via=$CancelWith}
    if ($ShapedSelection){
        Save-RecordingShape
        return (Open-RecordToolbar)
    }
    $script:stage='ink-restart'
    if ($ReadOnlyScene){Assert-ScenePins 'cancel' 'Hidden'}
    Send-Key $pair.main 71
    $next=Wait-HostWindow $recordTitle
    Wait-RecordControl $next 'record-start'|Out-Null
    return $next
}

function Test-Delay([IntPtr]$Toolbar){
    $script:stage='delay'
    $initial=[Desktop]::Client($app.Id,$Toolbar)
    if ($OptionKeys){Open-RecordingTimerWithKeys $Toolbar}
    else{Invoke-RecordControl $Toolbar 'record-timer'}
    Wait-RecordControl $Toolbar 'delay-10' |Out-Null
    Wait-RecordControl $Toolbar 'delay-5' |Out-Null
    if ($OptionKeys){Send-Key $Toolbar 32}
    else{Invoke-RecordControl $Toolbar 'delay-3'}
    $timer=Wait-HostWindow $delayTitle
    Wait-RecordControl $timer 'record-delay-cancel'|Out-Null
    if ([Desktop]::Owned($app.Id,$Toolbar) -or [Desktop]::GetForegroundWindow() -eq $timer){throw 'countdown activation'}
    Wait-RecorderHotkeys $true
    Assert-RecordReleased
    if ($ExternalFocus) {
        $target=Open-ExternalFocus
        if (-not [Desktop]::Owned($app.Id,$timer)){throw 'external Escape cancelled countdown'}
        Close-ExternalFocus $target 'countdown'
    }
    Invoke-RecordControl $timer 'record-delay-cancel'
    $back=Wait-HostWindow $recordTitle
    if ($Toolbar -ne $back){throw 'toolbar not restored'}
    $after=[Desktop]::Client($app.Id,$back)
    if ($after.Left -ne $initial.Left -or $after.Top -ne $initial.Top -or
        $after.Width -ne $initial.Width -or $after.Height -ne $initial.Height){throw 'toolbar moved after delay cancellation'}
    Wait-RecordControl $back 'record-start'|Out-Null
    Assert-RecordReleased
    Write-Record 'review.jsonl' @{step='cancelled countdown'; passive=$true; keys=$false; writer=$false}
}

function Assert-LockedRecordingOptions([IntPtr]$Toolbar,[ValidateSet('running','paused')]$Phase){
    $tree=Read-RecordControls $Toolbar
    if (-not ($tree.ContainsKey('record-pause') -and $tree.ContainsKey('record-finish') -and
        $tree['record-pause'].enabled -and $tree['record-finish'].enabled)){throw 'missing active controls'}
    $mutable=@('record-audio','record-video','record-timer','record-start','record-mic','record-mixed',
        'record-system','record-silent','record-30','record-60','record-high','record-standard' |
        Where-Object {$tree.ContainsKey($_) -and $tree[$_].enabled})
    Write-Record 'review.jsonl' @{step='recording-options';phase=$Phase;mutable=$mutable}
    if ($mutable.Count){throw 'recording choices available during recording'}
}

function Confirm-AudioAlert([IntPtr]$Window,[string]$Code,[string]$Caption,[string]$Id='record-feedback'){
    $alert=Wait-RecordControl $Window $Id ('^'+[regex]::Escape($Caption)+'$') -Timeout 8500
    $client=[Desktop]::Client($app.Id,$Window)
    if ($alert.x -lt $client.Left -or $alert.x+$alert.width -gt $client.Right+1 -or
        $alert.y -lt $client.Top -or $alert.y+$alert.height -gt $client.Bottom+1) {
        throw 'audio alert overflows'
    }
    $name=Join-Path $directory "record-1-audio-$Code.png"
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while (!(Test-Path -LiteralPath $name -PathType Leaf)){
        if ($watch.ElapsedMilliseconds -gt 3000 -or ![Desktop]::Owned($app.Id,$Window)) {
            throw 'missing rendered audio feedback'
        }
        [Threading.Thread]::Sleep(15)
    }
}

function Test-DeviceTimeout([IntPtr]$Toolbar) {
    $script:stage='device-timeout'
    Confirm-DisposableHost
    $caption=if ($Language -ceq 'zh'){'屏幕采集失败，请重试'}else{'Screen capture failed. Try again.'}
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Invoke-RecordControl $Toolbar 'record-start'
    $alert=Wait-RecordControl $Toolbar 'record-feedback' ('^'+[regex]::Escape($caption)+'$') -Timeout 8500
    $fromStart=$timer.ElapsedMilliseconds
    $total=$deviceBegan.ElapsedMilliseconds
    if ($total -lt 5000 -or $total -ge 8500 -or $fromStart -le 0) {throw 'unexpected device deadline'}
    $client=[Desktop]::Client($app.Id,$Toolbar)
    $record=Wait-RecordControl $Toolbar 'record-start' -Timeout 900
    $countdown=Wait-RecordControl $Toolbar 'record-timer' -Timeout 900
    if ($alert.name -cne $caption -or $alert.x -lt $client.Left -or $alert.y -lt $client.Top -or
        $alert.x+$alert.width -gt $countdown.x -or $alert.y+$alert.height -gt $client.Bottom+1 -or
        $countdown.x+$countdown.width -gt $record.x) {throw 'overlapping retry controls'}
    Wait-RecorderHotkeys $true
    Assert-RecordReleased
    $image=Join-Path $directory 'record-1-device-timeout.png'
    while (!(Test-Path -LiteralPath $image -PathType Leaf)) {
        if ($deviceBegan.ElapsedMilliseconds -gt 9000 -or ![Desktop]::Owned($app.Id,$Toolbar)) {
            throw 'missing device feedback image'
        }
        [Threading.Thread]::Sleep(15)
    }
    if ([IO.Directory]::GetFileSystemEntries($exports).Length -or
        [Desktop]::Find($app.Id,$previewTitle) -ne [IntPtr]::Zero) {throw 'rejected start published output'}
    Write-Record 'review.jsonl' @{step='device-rejection';prepare_ms=$total;start_ms=$fromStart;
        retry=$true;timer=$true;retired=$true;exports=0}
}

function Test-AudioFaults([IntPtr]$Toolbar){
    $script:stage='audio-access'
    Invoke-RecordControl $Toolbar 'record-audio'
    Invoke-RecordControl $Toolbar 'record-mic'
    $denied=if ($Language -ceq 'zh'){'麦克风 · 没有访问权限'}else{'Microphone · Access denied'}
    Confirm-AudioAlert $Toolbar 'denied' $denied
    Wait-RecordControl $Toolbar 'record-start'|Out-Null
    Assert-RecordReleased
    Invoke-RecordControl $Toolbar 'record-audio'
    Assert-RecordingAudioChoice $Toolbar 'record-silent'
    Invoke-RecordControl $Toolbar 'record-mic'
    Wait-RecordControl $Toolbar 'record-audio' ' (麦克风|Microphone)$'|Out-Null
    $script:stage='audio-timeout'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Invoke-RecordControl $Toolbar 'record-start'
    $unavailable=if ($Language -ceq 'zh'){'麦克风 · 未收到音频数据'}else{'Microphone · No audio received'}
    Confirm-AudioAlert $Toolbar 'timeout' $unavailable
    $elapsed=$timer.ElapsedMilliseconds
    if ($elapsed -lt 5000 -or $elapsed -gt 8500) {throw 'wrong startup deadline'}
    Wait-RecordControl $Toolbar 'record-start' -Disabled|Out-Null
    Wait-RecordControl $Toolbar 'record-timer' -Disabled|Out-Null
    Wait-RecorderHotkeys $true
    Assert-RecordReleased
    Write-Record 'review.jsonl' @{step='audio-rejection';source='Microphone';access_denied=$true;
        timeout_ms=$elapsed;retry_source_required=$true;retired=$true}
}

function Assert-InterruptedPreview([IntPtr]$Preview) {
    $script:stage='audio-interruption'
    $reason=if ($Language -ceq 'zh'){'录制已中断 · 麦克风 · 设备已断开'}else{'Recording interrupted · Microphone · Device disconnected'}
    Confirm-AudioAlert $Preview 'preview' $reason 'video-interruption'
    Wait-RecordControl $Preview 'video-save'|Out-Null
    Write-Record 'review.jsonl' @{step='audio-interruption';source='Microphone';cause='disconnected';save_enabled=$true}
}

function Start-Recording([IntPtr]$Toolbar){
    $script:stage='encoding-options'
    Wait-RecordControl $Toolbar 'record-audio' '(无声|Silent)$'|Out-Null
    Invoke-RecordControl $Toolbar 'record-video'
    Wait-RecordControl $Toolbar 'record-standard'|Out-Null
    if ($Standard){
        Assert-VideoChoice $Toolbar 30 'high'
        Invoke-RecordControl $Toolbar 'record-standard'
        Wait-RecordControl $Toolbar 'record-start'|Out-Null
        Invoke-RecordControl $Toolbar 'record-video'
        Assert-VideoChoice $Toolbar 30 'standard'
    }
    Invoke-RecordControl $Toolbar "record-$FrameRate"
    Wait-RecordControl $Toolbar 'record-start'|Out-Null
    if ($Standard){
        Invoke-RecordControl $Toolbar 'record-video'
        Assert-VideoChoice $Toolbar $FrameRate 'standard'
        Invoke-RecordControl $Toolbar "record-$FrameRate"
        Wait-RecordControl $Toolbar 'record-start'|Out-Null
    }
    if ($DeviceProof){Test-DeviceTimeout $Toolbar}
    if ($AudioProof){Test-AudioFaults $Toolbar}
    if ($Audio) {
        $script:stage='audio-options'
        Invoke-RecordControl $Toolbar 'record-audio'
        foreach ($id in 'record-mic','record-system','record-silent'){Wait-RecordControl $Toolbar $id|Out-Null}
        $option,$caption=switch ($SyntheticInput) {
            'Mixed' {'record-mixed';'(系统与麦克风|System . mic)$'}
            'System' {'record-system';'(系统声音|System audio)$'}
            'Microphone' {'record-mic';' (麦克风|Microphone)$'}
        }
        Invoke-RecordControl $Toolbar $option
        Wait-RecordControl $Toolbar 'record-start'|Out-Null
        Wait-RecordControl $Toolbar 'record-audio' $caption|Out-Null
        Write-Record 'review.jsonl' @{step='audio-selection';selected=$SyntheticInput;initial='Silent'}
        if ($OptionsProbe) {
            Invoke-RecordControl $Toolbar 'record-audio'
            Assert-RecordingAudioChoice $Toolbar $option
            Send-Key $Toolbar 27
            Wait-RecordControl $Toolbar 'record-start'|Out-Null
        }
    }
    Assert-RecordReleased
    $script:stage='start'
    $held=@()
    if($Conflict -in 'Pause','Both'){$held+=120}
    if($Conflict -in 'Finish','Both'){$held+=121}
    foreach ($key in $held){$leases.Add([Lexift.Background.Source]::new(3,$key))}
    if ($ContentMotion -eq 'Still'){Set-CardBand idle}
    $timer=[Diagnostics.Stopwatch]::StartNew()
    if ($Delay) {
        Invoke-RecordControl $Toolbar 'record-timer'
        Invoke-RecordControl $Toolbar "delay-$DelaySeconds"
        $count=Wait-HostWindow $delayTitle
        [Threading.Thread]::Sleep(1600)
        if (-not [Desktop]::Owned($app.Id,$count)){throw 'clock shorter than selected'}
        Assert-RecordReleased
        Wait-RecorderHotkeys $true
        [void](Wait-HostWindow $recordTitle ($DelaySeconds*1000+3200))
    } else {Invoke-RecordControl $Toolbar 'record-start'}
    $control=Wait-RecordControl $Toolbar 'record-pause' '暂停|Pause'
    $firstSegment=[Diagnostics.Stopwatch]::StartNew()
    $startSlack=$timer.ElapsedMilliseconds
    if ($Delay){$startSlack-=1000*$DelaySeconds}
    if ($Delay -and $timer.ElapsedMilliseconds -lt 1000*$DelaySeconds){throw 'premature start'}
    Write-Record 'review.jsonl' @{step='started';input_to_controls_ms=$timer.ElapsedMilliseconds;countdown=[bool]$Delay}
    Wait-RecorderHotkeys $false
    Assert-LockedRecordingOptions $Toolbar 'running'
    if ($DeviceProof) {
        if ((Read-RecordControls $Toolbar).ContainsKey('record-feedback')) {throw 'stale device error'}
        Write-Record 'review.jsonl' @{step='device-retry';feedback_cleared=$true}
    }
    if ($held.Count) {
        $script:stage='conflict'
        $message=switch ($Conflict) {
            'Pause' {'^(暂停快捷键不可用|Pause shortcut unavailable)$'}
            'Finish' {'^(完成快捷键不可用|Finish shortcut unavailable)$'}
            'Both' {'^(两个录制快捷键均不可用|Both shortcuts unavailable)$'}
        }
        Wait-RecordControl $Toolbar 'record-feedback' $message -Timeout 1000|Out-Null
        Wait-RecordControl $Toolbar 'record-time' '^(录制中|Recording) ' -Timeout 1000|Out-Null
        foreach ($item in $leases){$item.Dispose()}
        $leases.Clear()
        foreach ($key in 120,121){Wait-KeyState $key ($held -contains $key) 3}
        Write-Record 'review.jsonl' @{step='conflict';failed=$Conflict;controls=$true}
    }
    if ($InputProbe){Test-DrawingShortcutGuard $Toolbar}
    [Threading.Thread]::Sleep(1100)
    if ($QuitDuring -eq 'Recording'){Test-RecordingQuitGuard $Toolbar}
    if ($VisibleSeconds){
        $script:stage='continuous-capture'
        # The fixture is the only source. Wait without taking repeated UI
        # snapshots, and never direct a key to a changed or unrelated HWND.
        while(($remaining=1000*$VisibleSeconds-$firstSegment.ElapsedMilliseconds) -gt 0){
            if ($app.WaitForExit([int][Math]::Min(5000L,$remaining)) -or $cards.HasExited -or
                ![Desktop]::Owned($app.Id,$Toolbar) -or ![Desktop]::Owned($cards.Id,$desktopSource.Current.Hwnd)){
                throw 'continuous recording interrupted'
            }
        }
        Wait-RecordControl $Toolbar 'record-pause' '暂停|Pause' |Out-Null
        Write-Record 'review.jsonl' @{step='continuous';seconds=$VisibleSeconds;
            elapsed_ms=$firstSegment.ElapsedMilliseconds}
    } elseif ($VisiblePasses){
        # Guarantee at least one complete two-second flash/pulse interval
        # before the deliberate pause, regardless of initial QPC phase.
        [Threading.Thread]::Sleep(1500)
    }
    if ($OverlongGif){
        $script:stage='minute-recording'
        [Threading.Thread]::Sleep(59000)
        Wait-RecordControl $Toolbar 'record-finish'|Out-Null
    }
    $script:stage='pause'
    $keyOwner=$app.Id
    $keyWindow=$Toolbar
    if ($ExternalFocus){
        $keyWindow=Open-ExternalFocus
        $keyOwner=$cards.Id
        Wait-RecordControl $Toolbar 'record-pause' '暂停|Pause'|Out-Null
    }
    $firstActive=$firstSegment.ElapsedMilliseconds
    $pauseClock=[Diagnostics.Stopwatch]::StartNew()
    if ($Hotkeys) {[Lexift.Recording.Host]::Shortcut($keyOwner,$keyWindow,[bool]$SwapHotkeys)}
    else {Invoke-RecordControl $Toolbar 'record-pause'}
    Wait-RecordControl $Toolbar 'record-pause' '继续|Resume'|Out-Null
    $pauseAck=$pauseClock.ElapsedMilliseconds
    Assert-LockedRecordingOptions $Toolbar 'paused'
    $then=(Wait-RecordControl $Toolbar 'record-time' '^(已暂停|Paused) ' -Timeout 1000).name
    foreach ($key in 120,121){Wait-KeyState $key ($held -contains $key) 3}
    [Threading.Thread]::Sleep(1160)
    if ((Wait-RecordControl $Toolbar 'record-time').name -cne $then){throw 'paused clock changed'}
    $script:stage='resume'
    $lower=$pauseClock.ElapsedMilliseconds-$pauseAck
    $secondSegment=[Diagnostics.Stopwatch]::StartNew()
    if ($Hotkeys){[Lexift.Recording.Host]::Shortcut($keyOwner,$keyWindow,[bool]$SwapHotkeys)}
    else{Invoke-RecordControl $Toolbar 'record-pause'}
    Wait-RecordControl $Toolbar 'record-pause' '暂停|Pause'|Out-Null
    $resumeAck=$secondSegment.ElapsedMilliseconds
    Write-Record 'pause.json' @{lower_ms=$lower;upper_ms=$pauseClock.ElapsedMilliseconds}
    [Threading.Thread]::Sleep(850)
    $holdLower=$holdUpper=0
    if ($ContentMotion -eq 'Hold'){
        $hold=[Diagnostics.Stopwatch]::StartNew()
        Set-CardBand idle
        $ack=$hold.ElapsedMilliseconds
        [Threading.Thread]::Sleep(1260)
        $holdLower=$hold.ElapsedMilliseconds-$ack
        Set-CardBand behind
        $holdUpper=$hold.ElapsedMilliseconds
        [Threading.Thread]::Sleep(880)
    }
    if ($CancelGif -ne 'None'){[Threading.Thread]::Sleep(3100)}
    if ($QuitDuring -eq 'Playing'){[Threading.Thread]::Sleep(2100)}
    if ($QuitDuring -eq 'Export'){
        # Both publishing and cancellation exercise the live encoder.
        # Keep the same eight-second limit for independent verification.
        [Threading.Thread]::Sleep($(if ($Gif){4550}else{1450}))
    }
    if ($FinishPaused) {
        $script:stage='pause-tail'
        $secondActive=$secondSegment.ElapsedMilliseconds-$resumeAck
        $tailClock=[Diagnostics.Stopwatch]::StartNew()
        if ($Hotkeys){[Lexift.Recording.Host]::Shortcut($keyOwner,$keyWindow,[bool]$SwapHotkeys)}
        else{Invoke-RecordControl $Toolbar 'record-pause'}
        Wait-RecordControl $Toolbar 'record-pause' '继续|Resume'|Out-Null
        $tailAck=$tailClock.ElapsedMilliseconds
        $activeUpper=$startSlack+$firstActive+$pauseAck+$secondSegment.ElapsedMilliseconds
        $frozen=(Wait-RecordControl $Toolbar 'record-time' '^(已暂停|Paused) ').name
        [Threading.Thread]::Sleep(1210)
        if ((Wait-RecordControl $Toolbar 'record-time').name -cne $frozen){throw 'tail pause changed clock'}
        $tailLower=$tailClock.ElapsedMilliseconds-$tailAck
    }
    if ($InputProbe){
        $keyWindow=Test-TextShortcutGuard $Toolbar
    }
    $script:stage='finish'
    if ($ContentMotion -ne 'Moving'){
        $activeLower=$firstActive+$secondSegment.ElapsedMilliseconds-$resumeAck
        $activeUpper=$startSlack+$firstActive+$pauseAck+$secondSegment.ElapsedMilliseconds
    }
    if ($PreviewReadLock -ne 'None'){$candidate=Get-SyntheticSource}
    $timer.Restart()
    if ($InkProbe -ne 'None'){$trigger=[Diagnostics.Stopwatch]::GetTimestamp()}
    if ($Hotkeys){[Lexift.Recording.Host]::Shortcut($keyOwner,$keyWindow,(-not $SwapHotkeys))}
    else{Invoke-RecordControl $Toolbar 'record-finish'}
    if ($ContentMotion -ne 'Moving'){
        Write-Record 'motion.json' @{mode=$ContentMotion;hold_lower_ms=$holdLower;hold_upper_ms=$holdUpper;
            active_lower_ms=$activeLower;active_upper_ms=($activeUpper+$timer.ElapsedMilliseconds)}
    }
    if ($PreviewReadLock -ne 'None'){$preview=Test-PreviewReadLock $candidate}
    elseif ($SlowPreview){$preview=Resume-DelayedPreview $Toolbar $timer}
    else{$preview=Wait-HostWindow $previewTitle 12000}
    Wait-RecordControl $preview 'video-play' -Disabled:($PreviewReadLock -eq 'Direct')|Out-Null
    Wait-RecordControl $preview 'video-save'|Out-Null
    if ($InkProbe -ne 'None'){
        Write-Record 'review.jsonl' @{step='ink-clock';trigger=$trigger;
            preview=[Diagnostics.Stopwatch]::GetTimestamp();frequency=[Diagnostics.Stopwatch]::Frequency}
    }
    Wait-RecorderHotkeys $true
    # UIA controls can precede the compositor's first preview frame.
    # Require actual HWND destruction after presentation, including hidden windows.
    $retire=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::Alive($app.Id,$Toolbar)){
        if ($retire.ElapsedMilliseconds -gt 3000 -or -not [Desktop]::Owned($app.Id,$preview)){throw 'toolbar not retired'}
        [Threading.Thread]::Sleep(12)
    }
    if ([Desktop]::GetDpiForWindow($preview) -ne $Dpi){throw 'preview monitor'}
    Write-Record 'review.jsonl' @{step='preview';stop_to_controls_ms=$timer.ElapsedMilliseconds;hotkeys=[bool]$Hotkeys;swapped=[bool]$SwapHotkeys}
    if ($FinishPaused) {
        Write-Record 'pause-tail.json' @{active_lower_ms=$firstActive+$secondActive;active_upper_ms=$activeUpper;
            paused_lower_ms=$tailLower;paused_upper_ms=$tailClock.ElapsedMilliseconds}
    }
    if ($ExternalFocus) {
        Close-ExternalFocus $keyWindow 'preview'
        Invoke-RecordControl $preview 'video-start'
        if ([Desktop]::GetForegroundWindow() -ne $preview){throw 'preview not activated by user'}
    }
    if ($InputProbe){
        $cleanup=[Diagnostics.Stopwatch]::StartNew()
        while ([Desktop]::Alive($app.Id,$keyWindow)){
            if ($cleanup.ElapsedMilliseconds -gt 3000 -or -not [Desktop]::Owned($app.Id,$preview)){
                throw 'annotation control not retired after finish'
            }
            [Threading.Thread]::Sleep(12)
        }
        Write-Record 'review.jsonl' @{step='text-finish';retired=$true;preview_active=([Desktop]::GetForegroundWindow() -eq $preview)}
    }
    return $preview
}

function Test-Preview([IntPtr]$Preview){
    $script:stage='preview'
    $initial=Wait-RecordControl $Preview 'video-position' '^00:00.000'
    if ($initial.name -cnotmatch '^00:00\.000 / (\d{2}):([0-5]\d)\.(\d{3})$'){throw 'unexpected source duration'}
    $sourceMillis=[int]$Matches[1]*60000+[int]$Matches[2]*1000+[int]$Matches[3]
    $sourceFrames=[int][Math]::Round($sourceMillis*$FrameRate/1000.0)
    if ($OverlongGif){
        if ($sourceFrames -le (60*$FrameRate) -or $sourceFrames -gt (66*$FrameRate)){throw 'GIF limit not crossed'}
    }elseif ($VisibleSeconds){
        if ($sourceFrames -lt ($VisibleSeconds*$FrameRate) -or $sourceFrames -gt (($VisibleSeconds+3)*$FrameRate)){
            throw 'continuous preview duration'
        }
    }elseif ($sourceFrames -lt 4 -or $sourceFrames -gt (8*$FrameRate)){throw 'source outside fixture range'}
    $stageView=Wait-RecordControl $Preview 'video-stage'
    $track=Wait-RecordControl $Preview 'video-timeline'
    if ($stageView.y+$stageView.height -gt $track.y){throw 'overlap'}
    if (-not $Audio){
        Wait-RecordControl $Preview 'video-audio' -Disabled|Out-Null
        Wait-RecordControl $Preview 'video-mute' -Disabled|Out-Null
    }else{
        if ($KeyboardProbe) {
            Invoke-RecordControl $Preview 'video-start'
            Send-Key $Preview 77
        } else {
            Invoke-RecordControl $Preview 'video-mute'
        }
        Wait-RecordControl $Preview 'video-mute' '开启试听|Unmute preview' |Out-Null
    }
    [Threading.Thread]::Sleep(350)
    $client=[Desktop]::Client($app.Id,$Preview)
    Write-Record 'first.json' @{x=$stageView.x-$client.Left;y=$stageView.y-$client.Top;
        width=$stageView.width;height=$stageView.height;client_width=$client.Width;client_height=$client.Height;
        source_frames=$sourceFrames;duration_ms=$sourceMillis}
    Save-Client $Preview 'first'|Out-Null
    if ($VisiblePasses){Test-VisiblePlayback $Preview $sourceFrames}
    $script:stage='play'
    if ($SlowPreview) {
        # No click in the editor since the wait alert was withdrawn. Space
        # only toggles playback when the editor really owns keyboard focus.
        Confirm-DelayedFocus $Preview
        Send-Key $Preview 32
    } else {Invoke-RecordControl $Preview 'video-play'}
    Wait-RecordControl $Preview 'video-play' '暂停|Pause'|Out-Null
    [Threading.Thread]::Sleep(370)
    if ($QuitDuring -eq 'Playing'){Test-RecordingQuitGuard $Preview}
    if ($KeepPlaying){Test-UnsavedPlayback $Preview}
    else{Invoke-RecordControl $Preview 'video-play'}
    Wait-RecordControl $Preview 'video-play' '播放|Play'|Out-Null
    $paused=Wait-RecordControl $Preview 'video-position'
    if ($paused.name -ceq $initial.name){throw 'no displayed progress'}
    if ($SlowPreview) {
        Confirm-DelayedFocus $Preview
        Write-Record 'review.jsonl' @{step='delayed-playback';keyboard=$true;advanced=$true;feedback=$false}
    }
    if ($QuitDuring -eq 'Playing'){Wait-RecordingQuitNotice}
    if ($TimelineProbe){Test-SeekGestures $Preview $sourceFrames}
    $script:stage='seek-last'
    Invoke-RecordControl $Preview 'video-end'
    $lastMs=[int][Math]::Floor(1000.0*($sourceFrames-1)/$FrameRate)
    $lastLabel='{0:D2}:{1:D2}.{2:D3}' -f [int][Math]::Floor($lastMs/60000.0),([int][Math]::Floor($lastMs/1000.0)%60),($lastMs%1000)
    Wait-RecordControl $Preview 'video-position' ('^'+[regex]::Escape($lastLabel)+' / ') |Out-Null
    if ($InkProbe -ne 'None'){
        Write-Record 'review.jsonl' @{step='ink-preview';last_ms=$lastMs;frames=$sourceFrames}
    }
    Save-Client $Preview 'last'|Out-Null
    if ($Replay){
        $script:stage='replay'
        Send-Key $Preview 32
        Wait-RecordControl $Preview 'video-play' '暂停|Pause'|Out-Null
        [Threading.Thread]::Sleep(310)
        if ((Wait-RecordControl $Preview 'video-position').name.StartsWith($lastLabel)){throw 'replay stuck on end'}
        Wait-RecordControl $Preview 'video-play' '播放|Play' -Timeout 9600|Out-Null
        Wait-RecordControl $Preview 'video-position' ('^'+[regex]::Escape($lastLabel)+' / ')|Out-Null
        Save-Client $Preview 'ended'|Out-Null
    }
    $script:stage='timeline'
    Invoke-RecordControl $Preview 'video-start'
    Send-Key $Preview 39
    $oneFrame=if($FrameRate -eq 60){'00:00\.016'}else{'00:00\.033'}
    Wait-RecordControl $Preview 'video-start' $oneFrame |Out-Null
    Invoke-RecordControl $Preview 'video-end'
    Send-Key $Preview 37
    Wait-RecordControl $Preview 'video-reset'|Out-Null
    Save-Client $Preview 'trim'|Out-Null
    Invoke-RecordControl $Preview 'video-reset'
    Wait-RecordControl $Preview 'video-position' '^00:00.000'|Out-Null
    if ($PublishOne){Set-SingleFrameRange $Preview $sourceFrames}
    if ($CropProbe){Test-CropGestures $Preview}
    if ($TinyRecord){
        Write-Record 'review.jsonl' @{step='tiny-record';width=16;height=16}
    } else {
        $script:stage='crop'
        Invoke-RecordControl $Preview 'video-crop'
        Wait-RecordControl $Preview 'video-crop-apply' |Out-Null
        $view=Wait-RecordControl $Preview 'video-stage'
        $ratio=[Math]::Min(($view.width/640.0),($view.height/360.0))
        if ($SaveMinimum){
            $delta=[int][Math]::Round(7.0*$ratio)
            [Desktop]::Drag($app.Id,$Preview,$view.xcenter,$view.ycenter,$delta,$delta)
            Wait-RecordControl $Preview 'video-crop-size' '16 × 16$'|Out-Null
            Write-Record 'review.jsonl' @{step='minimum-save';width=16;height=16}
        } else {
            [Desktop]::Drag($app.Id,$Preview,($view.xcenter-240*$ratio),($view.ycenter-135*$ratio),480*$ratio,270*$ratio)
        }
        Save-Client $Preview 'crop'|Out-Null
        Invoke-RecordControl $Preview 'video-crop-apply'
        Wait-RecordControl $Preview 'video-play' |Out-Null
        [Threading.Thread]::Sleep(220)
        Save-Client $Preview 'cropped'|Out-Null
        if (-not $Edited){
            Invoke-RecordControl $Preview 'video-crop'
            Invoke-RecordControl $Preview 'video-full'
            Invoke-RecordControl $Preview 'video-crop-apply'
        }
    }
    $script:stage='edit-options'
    if ($PlaybackRate -ne '1x') {
        $choice=if ($PlaybackRate -eq '1.5x'){'video-rate-15'}else{'video-rate-20'}
        Invoke-RecordControl $Preview 'video-speed'
        Wait-RecordControl $Preview $choice|Out-Null
        Save-Client $Preview 'speed-options'|Out-Null
        Invoke-RecordControl $Preview $choice
        Wait-RecordControl $Preview 'video-speed' ([regex]::Escape($PlaybackRate.Replace('x','×'))+'$')|Out-Null
        $ratio=if ($PlaybackRate -eq '1.5x'){1.5}else{2.0}
        $retained=if($PublishOne){1}else{$sourceFrames}
        $milliseconds=[int][Math]::Floor(1000.0*[Math]::Ceiling($retained/$ratio)/$FrameRate)
        $predicted='00:{0:D2}.{1:D3}' -f [int][Math]::Floor($milliseconds/1000.0),($milliseconds%1000)
        Wait-RecordControl $Preview 'video-duration' ([regex]::Escape($predicted)+'$')|Out-Null
    }
    if ($OutputSound -ne 'Original'){
        $choice=if ($OutputSound -eq 'Half'){'video-half'}else{'video-remove'}
        Invoke-RecordControl $Preview 'video-audio'
        Wait-RecordControl $Preview $choice|Out-Null
        Save-Client $Preview 'audio-options'|Out-Null
        Invoke-RecordControl $Preview $choice
        if ($OutputSound -eq 'Half'){
            Wait-RecordControl $Preview 'video-audio' '50%'|Out-Null
            Wait-RecordControl $Preview 'video-mute' '开启试听|Unmute preview'|Out-Null
        }else{
            Wait-RecordControl $Preview 'video-audio' '移除音轨|Remove audio'|Out-Null
            Wait-RecordControl $Preview 'video-mute' '已移除音轨|Audio removed' -Disabled|Out-Null
        }
    }
    if ($PlaybackProbe){Test-PlaybackRate $Preview $sourceFrames}
    if ($PublishOne){
        $one=if($FrameRate -eq 60){'00:00\.016$'}else{'00:00\.033$'}
        Wait-RecordControl $Preview 'video-duration' $one|Out-Null
    }
    if ($WindowProbe){Test-PreviewChrome $Preview}
    if ($SoundLabels){Save-SoundControls $Preview $false}
    $script:stage='resize'
    $other=$displays|Where-Object Dpi -ne $Dpi
    [Desktop]::Place($app.Id,$Preview,$other,640,360)
    [void][Desktop]::DwmFlush()
    [Threading.Thread]::Sleep(350)
    foreach($id in 'video-play','video-save','video-stage','video-start','video-end','video-speed'){
        Wait-RecordControl $Preview $id|Out-Null
    }
    if ($SoundLabels){Save-SoundControls $Preview $true}
    else{Save-Client $Preview 'compact'|Out-Null}
    if ($ShellProof){Test-ProductRecordingMove $Preview $other.Dpi}
    [Desktop]::Place($app.Id,$Preview,($displays|Where-Object Dpi -eq $Dpi),960,760)
    [void][Desktop]::DwmFlush()
    [Threading.Thread]::Sleep(240)
    Write-Record 'review.jsonl' @{step='playback';audio=[bool]$Audio;preview_muted=[bool]$Audio;second_dpi=$other.Dpi;crop=[bool]$Edited}
}

function Save-Recording([IntPtr]$Preview){
    $script:stage='save-cancel'
    if ($KeyboardProbe) {
        Send-Key $Preview 83 17
    } else {
        Invoke-RecordControl $Preview 'video-save'
    }
    $dialog=Wait-RecordDialog $Preview
    if ($KeyboardProbe) {
        Write-Record 'review.jsonl' @{step='keyboard';save=$true;mute=($Audio -and $PreviewReadLock -ne 'Direct')}
    }
    [Desktop]::Key($dialog.Pid,$dialog.Handle,27,0)
    Wait-DialogReleased $dialog
    Wait-RecordControl $Preview 'video-save'|Out-Null
    if ([IO.Directory]::GetFileSystemEntries($exports).Count){throw 'cancelled dialog published'}
    if ($HelperExitProbe){Test-HelperExit $Preview}
    if ($ExportReadLock){Test-ExportReadLock $Preview}
    if ($OverlongGif){Test-DialogRefusal $Preview 'gif-limit'}
    if ($WrongExtension){Test-DialogRefusal $Preview 'wrong-extension'}
    if ($CancelGif -in 'Colors','Both'){Test-CancelGif $Preview 'Colors'}
    if ($CancelGif -in 'Encoding','Both'){Test-CancelGif $Preview 'Encoding'}
    if ($OverwriteProbe){Test-ExistingFile $Preview}
    $script:stage='save'
    Invoke-RecordControl $Preview 'video-save'
    $dialog=Wait-RecordDialog $Preview
    $stem='Lexift Next'
    if ($UnicodeName) {
        $script:stage='unicode-name'
        $stem=Set-GeneratedFileName $Preview $dialog
        $script:stage='save'
    }
    if ($Gif) {Select-GifFormat $dialog}
    [Desktop]::Key($dialog.Pid,$dialog.Handle,13,0)
    if ($OverwriteProbe){Confirm-TestFile $dialog $true}
    Wait-DialogReleased $dialog
    if ($QuitDuring -eq 'Export' -and $Gif){Test-RecordingQuitGuard $Preview}
    $watch=[Diagnostics.Stopwatch]::StartNew()
    foreach($window in $Preview,$pair.main,$pair.second){
        while([Desktop]::Alive($app.Id,$window)){
            if ($app.HasExited -or $watch.ElapsedMilliseconds -gt 15000){throw 'save did not retire all windows'}
            [Threading.Thread]::Sleep(30)
        }
    }
    Assert-RecordReleased
    $extension=if($Gif){'gif'}else{'mp4'}
    $output=Join-Path $exports "$stem.$extension"
    if (-not (Test-Path -LiteralPath $output -PathType Leaf) -or [IO.Directory]::GetFileSystemEntries($exports).Count -ne 1){throw 'unexpected output'}
    if ($UnicodeName) {
        $saved=[IO.Directory]::GetFiles($exports)[0]
        if ([IO.Path]::GetFileNameWithoutExtension($saved) -cne $stem -or [IO.Path]::GetExtension($saved) -ine ".$extension"){
            throw 'Unicode filename or extension changed'
        }
        Write-Record 'review.jsonl' @{step='unicode-output';stem_length=$stem.Length;extension=$extension;exact=$true}
    }
    Copy-Item -LiteralPath $output -Destination (Join-Path $evidence "video.$extension")
    Write-Record 'review.jsonl' @{step='saved';sha256=(Get-FileHash $output).Hash;type=$extension}
}

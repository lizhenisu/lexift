using namespace Lexift.Appearance
# Repeat complete, isolated screenshot -> recording -> preview -> discard
# sessions in the same process. No real device or clipboard is consulted.
function Read-RetiredResources([int]$Round,$Gpu,[int]$Millis){
    $app.Refresh()
    $state=$Gpu.Read($app.Id)
    $windows=[Lexift.Lifecycle.Desktop]::Count($app.Id)
    Write-Record 'lifetime.jsonl' @{
        round=$Round;visible=$windows.Visible;windows=$windows.Total;handles=$app.HandleCount
        measured_at_utc=[DateTime]::UtcNow.ToString('O')
        threads=$app.Threads.Count;gdi=[Lexift.Lifecycle.Desktop]::Objects($app,0)
        user=[Lexift.Lifecycle.Desktop]::Objects($app,1);private_bytes=$app.PrivateMemorySize64
        working_set_bytes=$app.WorkingSet64;gpu_instances=$state.MemoryInstances
        gpu_committed_bytes=$state.CommittedBytes;gpu_shared_bytes=$state.SharedBytes
        gpu_dedicated_bytes=$state.DedicatedBytes;cycle_ms=$Millis
    }
    if ($windows.Visible -ne 0){throw 'visible windows after discard'}
}
function Invoke-PreviewDecision([IntPtr]$Preview,[string]$Choice,[bool]$Capture){
    # GPUI exposes the modal before it has animated into place. Measure the
    # operation only after its two buttons have a stable on-screen position.
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $item=Wait-RecordControl $Preview $Choice
    do{
        $previous=$item
        [Threading.Thread]::Sleep(210)
        [void][Desktop]::DwmFlush()
        $item=Wait-RecordControl $Preview $Choice
        if ($watch.ElapsedMilliseconds -gt 3000){throw 'moving modal controls'}
    }while($item.xcenter -ne $previous.xcenter -or $item.ycenter -ne $previous.ycenter)
    $bounds=[Desktop]::Client($app.Id,$Preview)
    Write-Record 'decision.jsonl' @{id=$Choice;x=$item.xcenter-$bounds.Left;y=$item.ycenter-$bounds.Top;
        focused=([Desktop]::GetForegroundWindow() -eq $Preview);elapsed_ms=$watch.ElapsedMilliseconds}
    if ($Capture){Save-Client $Preview ($Choice.Substring('video-'.Length))|Out-Null}
    Invoke-RecordControl $Preview $Choice
}
function Test-RecordCycles([int]$Count){
    $script:stage='cycles'
    Add-Type -Path (Join-Path $PSScriptRoot '../lifecycle/Counters.cs')
    $gpu=[Lexift.Lifecycle.GpuCounters]::new()
    try {
        Read-RetiredResources 0 $gpu 0
        for($index=1;$index -le $Count;$index++){
            $watch=[Diagnostics.Stopwatch]::StartNew()
            $interrupt=$CycleInterruptions -and $index -in 1,2,3,50,100
            $bar=Open-RecordToolbar
            $script:stage='cycle-start'
            $sound=($index%4 -eq 0)
            $cut='00:00\.033'
            if($TimingMatrix){
                $selection=Set-TimingOptions $bar $index $Count
                $sound=$selection.system_sound
                if ($selection.fps -eq 60){$cut='00:00\.016'}
            } elseif ($sound){
                Invoke-RecordControl $bar 'record-audio'
                Invoke-RecordControl $bar 'record-mixed'
                Wait-RecordControl $bar 'record-audio' '系统与麦克风|System . mic' |Out-Null
            }
            if ($TimingMatrix){$startClick=Invoke-TimedAction $bar 'record-start'}
            else{Invoke-RecordControl $bar 'record-start'}
            Wait-RecordControl $bar 'record-finish'|Out-Null
            Wait-RecorderHotkeys $false
            if ($interrupt) {
                # Ensure the real color analysis and encoding each last
                # long enough to target a genuine, cancellable stage.
                [Threading.Thread]::Sleep(5400)
            } else {
                [Threading.Thread]::Sleep(520)
            }
            if ($TimingMatrix){$finishClick=Invoke-TimedAction $bar 'record-finish'}
            else{Invoke-RecordControl $bar 'record-finish'}
            $script:stage='cycle-preview'
            $preview=Wait-HostWindow $previewTitle
            Wait-RecordControl $preview 'video-play'|Out-Null
            Wait-RecorderHotkeys $true
            if ($TimingMatrix){Write-RecordTiming $index $selection $startClick $finishClick}
            if ($sound){
                Invoke-RecordControl $preview 'video-mute'
                Wait-RecordControl $preview 'video-mute' '开启试听|Unmute preview' |Out-Null
            }else{ Wait-RecordControl $preview 'video-mute' -Disabled|Out-Null }
            $start=Wait-RecordControl $preview 'video-position' '^00:00.000'
            Invoke-RecordControl $preview 'video-play'
            Wait-RecordControl $preview 'video-play' '暂停|Pause'|Out-Null
            Invoke-RecordControl $preview 'video-play'
            Wait-RecordControl $preview 'video-play' '播放|Play'|Out-Null
            if ($start.name -eq (Wait-RecordControl $preview 'video-position').name){throw 'no play progress'}
            $script:stage='cycle-seek'
            Invoke-RecordControl $preview 'video-start'
            Send-Key $preview 39
            Wait-RecordControl $preview 'video-start' $cut|Out-Null
            if ($interrupt) {
                $phase=if ($index -in 1,50){'Colors'}else{'Encoding'}
                Test-CancelGif $preview $phase -Round $index -CloseRequest ($index -in 2,100)
            }
            if (($index%5) -eq 0) {
                $script:stage='cycle-save-cancel'
                Invoke-RecordControl $preview 'video-save'
                $dialog=Wait-RecordDialog $preview
                [Desktop]::Key($dialog.Pid,$dialog.Handle,27,0)
                Wait-DialogReleased $dialog
                Wait-RecordControl $preview 'video-save'|Out-Null
                Wait-RecordControl $preview 'video-start' $cut|Out-Null
                if ([IO.Directory]::GetFileSystemEntries($exports).Length){throw 'cancelled publish'}
            }
            $script:stage='cycle-keep'
            [Desktop]::Close($app.Id,$preview)
            Wait-RecordControl $preview 'video-keep' |Out-Null
            Invoke-PreviewDecision $preview 'video-keep' ($index -eq 1)
            $closed=[Diagnostics.Stopwatch]::StartNew()
            while ((Read-RecordControls $preview).ContainsKey('video-keep')){
                if ($closed.ElapsedMilliseconds -gt 2400){
                    Save-Client $preview 'failure-keep'|Out-Null
                    throw 'discard modal stayed open'
                }
                [Threading.Thread]::Sleep(30)
            }
            Wait-RecordControl $preview 'video-start' $cut | Out-Null
            $script:stage='cycle-discard'
            if($DecisionKeys){$savedEdit=Get-DecisionEdit $preview}
            [Desktop]::Close($app.Id,$preview)
            Wait-RecordControl $preview 'video-discard' |Out-Null
            if ($DecisionKeys) {
                Test-PreviewDecisionKeys $preview $cut $savedEdit
            } else {
                Invoke-PreviewDecision $preview 'video-discard' ($index -eq 1)
            }
            $retire=[Diagnostics.Stopwatch]::StartNew()
            foreach ($window in $preview,$bar,$pair.main,$pair.second){
                while ([Desktop]::Alive($app.Id,$window)){
                    if ($app.HasExited -or $retire.ElapsedMilliseconds -gt 4800){
                        Write-Record 'retire.json' @{preview=($window -eq $preview);bar=($window -eq $bar);main=($window -eq $pair.main);
                            second=($window -eq $pair.second);visible=[Desktop]::Owned($app.Id,$window)}
                        throw 'cycle window not retired'
                    }
                    [Threading.Thread]::Sleep(25)
                }
            }
            Assert-RecordReleased
            [void][Desktop]::DwmFlush()
            Read-RetiredResources $index $gpu $watch.ElapsedMilliseconds
        }
        [Threading.Thread]::Sleep(1250)
        Read-RetiredResources ($Count+1) $gpu 0
        if ($MeasureIdle) {Test-IdleRecording $gpu}
    } finally {$gpu.Dispose()}
}

function Test-IdleRecording($Gpu) {
    $script:stage='idle'
    Set-CardBand idle
    $origin=[DateTime]::UtcNow
    $watch=[Diagnostics.Stopwatch]::StartNew()
    foreach ($name in 'headless','pages'){
        $file=Join-Path $directory $name
        do {
            if ($app.HasExited -or $watch.ElapsedMilliseconds -gt 78000){throw 'no idle acknowledgement'}
            [Threading.Thread]::Sleep(250)
        }until ([IO.File]::Exists($file) -and [IO.File]::GetLastWriteTimeUtc($file) -gt $origin -and
            [IO.File]::ReadAllText($file) -ceq [string]$app.Id)
        Write-Record 'review.jsonl' @{step=$name;elapsed_ms=$watch.ElapsedMilliseconds}
        if ($name -eq 'headless'){
            # Same grace period as the resident test. Leave the foreground
            # untouched and take the memory reading before the pages marker.
            [Threading.Thread]::Sleep(1600)
            $pending=Join-Path $directory 'pages'
            $app.Refresh()
            $before=@{
                elapsed_ms=$watch.ElapsedMilliseconds
                private_bytes=$app.PrivateMemorySize64
                working_set_bytes=$app.WorkingSet64
                handles=$app.HandleCount
                threads=$app.Threads.Count
                visible=[Lexift.Lifecycle.Desktop]::Count($app.Id).Visible
            }
            if ($before.visible -or $app.HasExited -or
                ([IO.File]::Exists($pending) -and [IO.File]::GetLastWriteTimeUtc($pending) -gt $origin)){
                throw 'not in the headless grace period'
            }
            Write-Record 'before-pages.json' $before
        }
    }
    $app.Refresh()
    $start=$app.TotalProcessorTime
    $watch.Restart()
    [Threading.Thread]::Sleep(15000)
    $app.Refresh()
    $cpu=($app.TotalProcessorTime-$start).TotalMilliseconds
    $elapsed=$watch.Elapsed.TotalMilliseconds
    $processors=[Environment]::ProcessorCount
    $state=$Gpu.Read($app.Id)
    $windows=[Lexift.Lifecycle.Desktop]::Count($app.Id)
    Write-Record 'idle.json' @{wall_ms=$elapsed;cpu_ms=$cpu;processors=$processors;percent_machine=100*$cpu/$elapsed/$processors;
        visible=$windows.Visible;windows=$windows.Total;threads=$app.Threads.Count;handles=$app.HandleCount;private_bytes=$app.PrivateMemorySize64;
        working_set_bytes=$app.WorkingSet64;gpu_instances=$state.MemoryInstances;gpu_committed_bytes=$state.CommittedBytes;
        gpu_dedicated_bytes=$state.DedicatedBytes;gpu_shared_bytes=$state.SharedBytes}
    if ($windows.Visible -ne 0){throw 'visible window after idle'}
    Assert-RecordReleased
}

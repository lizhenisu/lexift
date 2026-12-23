using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Move-RecordingFocus([IntPtr]$Toolbar,[string]$Expected,[switch]$Back) {
    $modifier=if ($Back){16}else{0}
    Send-Key $Toolbar 9 $modifier
    $focus=[PropertyCondition]::new([AutomationElement]::HasKeyboardFocusProperty,$true)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if (![Desktop]::Owned($app.Id,$Toolbar) -or [Desktop]::GetForegroundWindow() -ne $Toolbar){
            throw 'recording toolbar lost focus'
        }
        $rootNode=[AutomationElement]::FromHandle($Toolbar)
        $node=$rootNode.FindFirst([TreeScope]::Descendants,$focus)
        $observed=if ($node -and $node.Current.ProcessId -eq $app.Id -and
            $node.Current.AutomationId -cmatch '^(record|delay)-[a-z0-9-]{1,28}$'){$node.Current.AutomationId}else{'none'}
        if ($observed -ceq $Expected){
            Write-Record 'review.jsonl' @{step='option-focus';id=$observed;back=[bool]$Back}
            return
        }
        [Threading.Thread]::Sleep(30)
    } while ($clock.ElapsedMilliseconds -lt 1100)
    Write-Record 'control-failure.json' @{stage=$stage;id=$Expected;observed=$observed;reason='focus'}
    throw 'recording focus order'
}

function Open-RecordingTimerWithKeys([IntPtr]$Toolbar){
    $script:stage='keyboard-timer'
    foreach($id in 'record-audio','record-video','record-drawing','record-timer'){
        Move-RecordingFocus $Toolbar $id
    }
    Send-Key $Toolbar 13
    Wait-RecordControl $Toolbar 'record-back'|Out-Null
    foreach($id in 'record-back','delay-3','delay-5'){
        Move-RecordingFocus $Toolbar $id
    }
    Move-RecordingFocus $Toolbar 'delay-3' -Back
}

function Assert-RecordingAudioChoice([IntPtr]$Toolbar,[string]$Expected) {
    Wait-RecordControl $Toolbar 'record-silent'|Out-Null
    $rootNode=[AutomationElement]::FromHandle($Toolbar)
    $states=@()
    foreach ($name in 'record-silent','record-system','record-mic','record-mixed'){
        $condition=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,$name)
        $node=$rootNode.FindFirst([TreeScope]::Descendants,$condition)
        $toggle=$null
        if ($null -eq $node -or $node.Current.ProcessId -ne $app.Id -or
            !$node.TryGetCurrentPattern([TogglePattern]::Pattern,[ref]$toggle)){
            throw 'missing audio selection state'
        }
        $value=$toggle.Current.ToggleState
        if ($value -eq [ToggleState]::Indeterminate){throw 'indeterminate audio selection'}
        if ($value -eq [ToggleState]::On){$states+=$name}
    }
    Write-Record 'review.jsonl' @{step='audio-toggle';checked=4;selected=$states}
    if ($states.Count -ne 1 -or $states[0] -cne $Expected){throw 'audio selection disagreement'}
}

function Test-RecordingOptions([IntPtr]$Toolbar) {
    $script:stage='options-geometry'
    $client=[Desktop]::Client($app.Id,$Toolbar)
    $groups=[ordered]@{
        'record-timer'=@('delay-3','delay-5','delay-10')
        'record-video'=@('record-30','record-60','record-standard','record-high')
        'record-audio'=@('record-silent','record-system','record-mic','record-mixed')
    }
    foreach($key in $groups.Keys){
        $button=Wait-RecordControl $Toolbar $key
        $timer=$key -eq 'record-timer'
        $repeat=$false
        $double=$elapsed=0
        if($timer){
            $double=[Lexift.Recording.Host]::GetDoubleClickTime()
            $watch=[Diagnostics.Stopwatch]::StartNew()
            [Desktop]::Click($app.Id,$Toolbar,$button.xcenter,$button.ycenter)
            $choice=Wait-RecordControl $Toolbar 'delay-5'
            if ($button.xcenter -lt $choice.x -or $button.xcenter -ge $choice.x+$choice.width -or
                $button.ycenter -lt $choice.y -or $button.ycenter -ge $choice.y+$choice.height){
                throw 'timer is not close to the middle delay'
            }
            if ($watch.ElapsedMilliseconds+40 -ge $double){throw 'double click time not available'}
            [Desktop]::Click($app.Id,$Toolbar,$button.xcenter,$button.ycenter)
            $elapsed=$watch.ElapsedMilliseconds
            $repeat=$elapsed -lt $double
            [Threading.Thread]::Sleep(180)
            if (!$repeat -or ![Desktop]::Owned($app.Id,$Toolbar) -or
                [Desktop]::Find($app.Id,$delayTitle) -ne [IntPtr]::Zero){
                throw 'opening gesture unexpectedly started the countdown'
            }
        }else{Invoke-RecordControl $Toolbar $key}
        $back=Wait-RecordControl $Toolbar 'record-back'
        $buttons=foreach($id in $groups[$key]){
            $b=Wait-RecordControl $Toolbar $id
            @{id=$id;left=($b.x-$client.Left);top=($b.y-$client.Top);width=$b.width;height=$b.height}
        }
        if ($key -eq 'record-video'){
            Assert-VideoChoice $Toolbar 30 'high'
            Invoke-RecordControl $Toolbar 'record-back'
        }else{
            if ($key -eq 'record-audio'){Assert-RecordingAudioChoice $Toolbar 'record-silent'}
            Send-Key $Toolbar 27
        }
        Wait-RecordControl $Toolbar 'record-start'|Out-Null
        Wait-RecorderHotkeys $true
        Assert-RecordReleased
        $restored=[Desktop]::Client($app.Id,$Toolbar)
        if (!$restored.Equals($client)){throw 'menu moved the recording toolbar'}
        Write-Record 'review.jsonl' @{step='record-menu';entry=$key;trigger=($button.xcenter-$client.Left);
            double=$repeat;limit_ms=$double;repeat_ms=$elapsed;
            back_right=($back.x+$back.width-$client.Left);buttons=@($buttons);
            width=$client.Width;height=$client.Height;restored=$true}
    }
}

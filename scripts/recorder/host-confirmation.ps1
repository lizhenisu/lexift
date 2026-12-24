using namespace Lexift.Appearance
using namespace System.Windows.Automation

# Exercise only the host's disposable, generated clip in the controlled preview.
# Never send Enter if the active window or the intended target has changed.
function Get-PreviewDecisionFocus([IntPtr]$Preview) {
    if (![Desktop]::Owned($app.Id,$Preview) -or [Desktop]::GetForegroundWindow() -ne $Preview){
        throw 'decision window not active'
    }
    $root=[AutomationElement]::FromHandle($Preview)
    $active='dialog'
    foreach($name in 'video-keep','video-discard'){
        $id=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,$name)
        $matchesFound=$root.FindAll([TreeScope]::Descendants,$id)
        if($matchesFound.Count -ne 1){throw 'absent or duplicated decision'}
        $item=$matchesFound[0].Current
        if($item.ProcessId -ne $app.Id -or $item.ControlType -ne [ControlType]::Button -or
           !$item.IsEnabled -or !$item.IsKeyboardFocusable -or $item.IsOffscreen){
            throw 'unavailable decision button'
        }
        $expected=if($name -eq 'video-keep'){
            if($Language -eq 'zh'){'继续编辑'}else{'Keep editing'}
        }else{
            if($Language -eq 'zh'){'丢弃'}else{'Discard'}
        }
        if($item.Name -cne $expected){throw 'unexpected decision label'}
        if($item.HasKeyboardFocus){
            if($active -ne 'dialog'){throw 'multiple active decisions'}
            $active=$name
        }
    }
    return $active
}

function Move-PreviewDecisionFocus([IntPtr]$Preview,[string]$Target,[switch]$Back){
    $modifier=if($Back){16}else{0}
    Send-Key $Preview 9 $modifier
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do{
        $observed=Get-PreviewDecisionFocus $Preview
        if($observed -ceq $Target){return}
        [Threading.Thread]::Sleep(25)
    }while($timer.ElapsedMilliseconds -lt 1200)
    Write-Record 'control-failure.json' @{stage=$stage;target=$Target;observed=$observed;back=[bool]$Back}
    throw 'unexpected decision focus'
}

function Assert-PreviewDecisionOpen([IntPtr]$Preview) {
    Wait-RecordControl $Preview 'video-keep' |Out-Null
    Wait-RecordControl $Preview 'video-discard' |Out-Null
    [Threading.Thread]::Sleep(280)
    [void][Desktop]::DwmFlush()
    $initial=Get-PreviewDecisionFocus $Preview
    if($initial -eq 'video-discard'){throw 'unsafe initial focus'}
    $buttons=Read-RecordControls $Preview
    $keep=$buttons['video-keep']
    $discard=$buttons['video-discard']
    $client=[Desktop]::Client($app.Id,$Preview)
    if(!$keep -or !$discard -or $keep.x -lt $client.Left -or
       $keep.x+$keep.width -ge $discard.x -or $discard.x+$discard.width -gt $client.Left+$client.Width -or
       [math]::Abs($keep.ycenter-$discard.ycenter) -gt 2 -or
       $keep.y -lt $client.Top -or $keep.y+$keep.height -gt $client.Top+$client.Height){
        throw 'misaligned decision controls'
    }
    return $initial
}

function Get-DecisionEdit([IntPtr]$Preview){
    $nodes=Read-RecordControls $Preview
    $names=foreach($name in 'video-start','video-end','video-position','video-play'){
        $node=$nodes[$name]
        if(!$node -or [string]::IsNullOrWhiteSpace($node.name)){throw 'incomplete edit state'}
        $node.name
    }
    return $names -join [char]10
}

function Test-PreviewDecisionKeys([IntPtr]$Preview,[string]$Cut,[string]$Edit) {
    foreach($action in 'initial-enter','escape','keep','discard'){
        $script:stage='decision-'+$action
        if($action -ne 'initial-enter'){[Desktop]::Close($app.Id,$Preview)}
        $initial=Assert-PreviewDecisionOpen $Preview
        if($action -in 'keep','discard' -and $initial -ne 'video-keep'){
            Move-PreviewDecisionFocus $Preview 'video-keep'
        }
        if($action -eq 'discard'){
            Move-PreviewDecisionFocus $Preview 'video-discard'
            Move-PreviewDecisionFocus $Preview 'video-keep' -Back
            Move-PreviewDecisionFocus $Preview 'video-discard'
        }
        if($action -in 'keep','discard'){
            Save-Client $Preview "decision-$action"|Out-Null
        }
        $active=Get-PreviewDecisionFocus $Preview
        $expected=if($action -in 'keep','discard'){"video-$action"}else{$initial}
        if($expected -cne $active){throw 'decision focus changed'}
        $key=if($action -eq 'escape'){27}else{13}
        Send-Key $Preview $key
        if ($action -ne 'discard'){
            $watch=[Diagnostics.Stopwatch]::StartNew()
            do{
                if(![Desktop]::Owned($app.Id,$Preview) -or [Desktop]::GetForegroundWindow() -ne $Preview){
                    throw 'preview lost on non-destructive decision'
                }
                $tree=Read-RecordControls $Preview
                if(!$tree.ContainsKey('video-keep') -and !$tree.ContainsKey('video-discard')){break}
                if($watch.ElapsedMilliseconds -gt 2400){throw 'decision dialog still active'}
                [Threading.Thread]::Sleep(30)
            }while($true)
            Wait-RecordControl $Preview 'video-start' $Cut |Out-Null
            Wait-RecordControl $Preview 'video-play' '^(播放|Play)$'|Out-Null
            if((Get-DecisionEdit $Preview) -cne $Edit){throw 'decision changed the current edit'}
        }
        Write-Record 'decision-keys.jsonl' @{action=$action;initial=$initial;active=$active;key=$key
            preserved=($action -ne 'discard');reverse=($action -eq 'discard')}
    }
}

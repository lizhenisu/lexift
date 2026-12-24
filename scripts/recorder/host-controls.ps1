using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Start-RecordCards {
    $child=[Diagnostics.Process]::new()
    $start=$child.StartInfo
    $start.FileName=(Get-Command pwsh).Source
    $start.WorkingDirectory=$root
    $start.UseShellExecute=$false
    $start.WindowStyle='Hidden'
    $start.CreateNoWindow=$true
    $start.RedirectStandardInput=$true
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardError=$true
    $start.Environment['LEXIFT_RECORDING_FIXTURE']='controlled'
    foreach ($arg in '-NoProfile','-File',(Join-Path $PSScriptRoot 'source.ps1'),'-HostFixture') {
        $start.ArgumentList.Add($arg)
    }
    if ($SaveMinimum -or $TinyRecord){$start.ArgumentList.Add('-Minimum')}
    if ($FineLines){$start.ArgumentList.Add('-FineLines')}
    if ($DynamicInk){
        $start.ArgumentList.Add('-Effects')
        $start.ArgumentList.Add('-CardHash')
        $start.ArgumentList.Add($effectCardHash)
    }
    if (-not $child.Start()) {throw 'card launch'}
    $script:cards=$child
    $header=$child.StandardOutput.ReadLineAsync()
    if (-not $header.Wait(9000) -or $header.Result -cnotmatch '^ready ([0-9]+) ([0-9]+)$'){throw 'card handshake'}
    $handles=@([intptr][long]$Matches[1],[intptr][long]$Matches[2])
    $panels=@()
    foreach ($window in $handles){
        if (-not [Desktop]::Owned($child.Id,$window)){throw 'fixture identity'}
        $bounds=[Desktop]::Client($child.Id,$window)
        $panels+=[pscustomobject]@{Hwnd=$window;Dpi=[Desktop]::GetDpiForWindow($window);
            X=$bounds.Left;Y=$bounds.Top;Width=$bounds.Width;Height=$bounds.Height}
    }
    if ($panels[0].Dpi -ne 96 -or $panels[1].Dpi -ne 120){throw 'fixture DPI'}
    $active=$panels|Where-Object Dpi -eq $Dpi
    $script:desktopSource=[pscustomobject]@{Pid=$child.Id;Displays=$panels;Current=$active;Foreground=$active.Hwnd;
        Argument=(@($child.Id)+@($handles|ForEach-Object{[long]$_})) -join ','}
}

function Set-CardBand([ValidateSet('show','behind','idle','mask-open','mask-ready','lens-open','lens-ready','tail')][string]$Band){
    if ($Band -notin 'show','behind','idle' -and !$DynamicInk){throw 'effect card command without its source'}
    if ($cards.HasExited -or -not [Desktop]::Owned($cards.Id,$desktopSource.Foreground)){throw 'source exited'}
    $launch=[IntPtr]::Zero
    try{
        if ($Band -eq 'show'){
            $launch=[Desktop]::PrepareLaunch()
            if (-not [Desktop]::AllowSetForegroundWindow($cards.Id)){throw 'activation'}
        }
        $cards.StandardInput.WriteLine("$Band $Dpi")
        $reply=$cards.StandardOutput.ReadLineAsync()
        if (-not $reply.Wait(2200) -or $reply.Result -cne 'ok'){throw 'source placement'}
    } finally {if ($launch -ne [IntPtr]::Zero) {[Desktop]::Release($launch)}}
    [void][Desktop]::DwmFlush()
    if ($Band -eq 'show' -and [Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground) {throw 'card not foreground'}
}
function Stop-RecordCards{
    if ($null -eq $script:cards){return}
    try{
        if (-not $cards.HasExited){
            $cards.StandardInput.WriteLine('quit')
            $cards.StandardInput.Close()
            if (-not $cards.WaitForExit(2400)){throw 'card exit'}
        }
        if ($cards.ExitCode -ne 0){throw 'card failed'}
    }finally{
        if (-not $cards.HasExited){$cards.Kill();[void]$cards.WaitForExit(2500)}
        $cards.Dispose();$script:cards=$null
    }
}
function Wait-HostWindow([string]$Title,[int]$Timeout=7600){
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{
        if ($app.HasExited){throw 'app retired'}
        $h=[Desktop]::Find($app.Id,$Title)
        if ($h -ne [IntPtr]::Zero){
            if (-not [Desktop]::Owned($app.Id,$h)){throw 'foreign visible window'}
            # Check only our actual HWND styles, without enumerating Shell content.
            $style=[Lexift.Background.Source]::GetWindowLongW($h,-20) -band 0x08040088
            $expected=if ($Title -ceq $previewTitle) {0x40000}elseif($Title -ceq $delayTitle){0x08000088}else{0x88}
            if ($style -ne $expected){
                Write-Record 'role-failure.json' @{stage=$stage;actual=$style;expected=$expected}
                throw 'unexpected taskbar or activation flags'
            }
            return $h
        }
        [Threading.Thread]::Sleep(25)
    }while($watch.ElapsedMilliseconds -lt $Timeout)
    throw 'host window timeout'
}
function Read-RecordControls([IntPtr]$Window){
    if (-not [Desktop]::Owned($app.Id,$Window)){throw 'control owner'}
    $rootNode=[AutomationElement]::FromHandle($Window)
    $scope=$uiaCache.Activate()
    try{$nodes=$rootNode.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition)}
    finally{$scope.Dispose()}
    $result=@{}
    foreach ($node in $nodes) {
        $a=$node.Cached
        $id=$a.AutomationId
        if ($a.ControlType -eq [ControlType]::MenuItem) {
            switch ($a.Name) {
                '录制选区' {$id='record-selection'}
                'Record selection' {$id='record-selection'}
                '1.5×' {$id='video-rate-15'}
                '2×' {$id='video-rate-20'}
                '50% 音量' {$id='video-half'}
                '50% volume' {$id='video-half'}
                '移除音轨' {$id='video-remove'}
                'Remove audio' {$id='video-remove'}
            }
        }
        if ($a.Name -in '录制未能开始，请检查音源和存储空间',"Couldn’t start. Check audio and available space."){ $id='record-rejected' }
        if ($a.Name -in '标注预览失败，请撤销后重试','Annotation preview failed. Undo and retry.'){ $id='record-render-failed' }
        if ($id -cnotmatch '^(?:record|video|anno|delay)-[a-z0-9-]{1,40}$'){continue}
        if ($result.ContainsKey($id)){throw 'ambiguous recording control'}
        $r=$a.BoundingRectangle
        if ($r.IsEmpty -or $r.Width -le 0 -or $r.Height -le 0 -or $a.IsOffscreen){continue}
        $result[$id]=[pscustomobject]@{x=[int]$r.X;y=[int]$r.Y;width=[int]$r.Width;height=[int]$r.Height;
            xcenter=[int]($r.X+$r.Width/2); ycenter=[int]($r.Y+$r.Height/2);enabled=[bool]$a.IsEnabled;name=$a.Name}
    }
    return $result
}
function Wait-RecordControl([IntPtr]$Window,[string]$Id,[string]$Match='',[switch]$Disabled,[int]$Timeout=6400){
    if ($Id -cnotmatch '^(?:record|video|anno|delay)-[a-z0-9-]{1,40}$') {throw 'unexpected control ID'}
    $script:lastRequest=$Id
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $script:lastButtons=@{}
    $prior=''
    do {
        try {$script:lastButtons=Read-RecordControls $Window}
        catch [ElementNotAvailableException] {
            if ($app.HasExited -or ![Desktop]::Owned($app.Id,$Window)) {throw}
            $script:lastButtons=@{}
        }
        $item=$lastButtons[$Id]
        if ($InkProbe -ne 'None' -and $stage -eq 'drawing-keys' -and $lastButtons.ContainsKey('record-status')){
            $change=switch -Regex ($lastButtons['record-status'].name) {
                '^(正在完成录制|Finishing recording)$' {'finishing'}
                '^(正在关闭|Closing)$' {'retiring'}
                '^(正在暂停|Pausing)$' {'pausing'}
                '^(正在打开预览|Opening preview)$' {'opening'}
                default {'other'}
            }
            if ($change -ne $prior){
                Write-Record 'review.jsonl' @{step='ink-transition';phase=$change;awaited=$Id}
                $prior=$change
            }
        }
        if ($stage -eq 'ink-cancel' -and $Id -eq 'record-finish'){
            $state=@($lastButtons.Keys|Sort-Object) -join ','
            if ($state -ne $prior) {
                Write-Record 'review.jsonl' @{step='ink-start';elapsed=$watch.ElapsedMilliseconds;controls=$state;
                    focused=([Desktop]::GetForegroundWindow() -eq $Window)}
                $prior=$state
            }
        }
        if ($null -ne $item -and $item.enabled -ne [bool]$Disabled -and (-not $Match -or $item.name -match $Match)){
            $client=[Desktop]::Client($app.Id,$Window)
            if ($item.xcenter -lt $client.Left -or $item.xcenter -ge $client.Right -or
                $item.ycenter -lt $client.Top -or $item.ycenter -ge $client.Bottom) {throw 'control overflow'}
            return $item
        }
        [Threading.Thread]::Sleep(30)
    }while ($watch.ElapsedMilliseconds -lt $Timeout)
    $reason=if ($null -eq $item){'absent'}elseif ($item.enabled -eq [bool]$Disabled){'state'}else{'label'}
    Write-Record 'control-failure.json' @{stage=$stage;id=$Id;reason=$reason;expected_enabled=(-not $Disabled)}
    throw "missing $Id"
}
function Invoke-RecordControl([IntPtr]$Window,[string]$Id){
    $item=Wait-RecordControl $Window $Id
    [Desktop]::Click($app.Id,$Window,$item.xcenter,$item.ycenter)
    [Threading.Thread]::Sleep(90)
}
function Assert-VideoChoice([IntPtr]$Window,[int]$Fps,[string]$Quality){
    Wait-RecordControl $Window 'record-standard'|Out-Null
    $rootNode=[AutomationElement]::FromHandle($Window)
    $selected=@()
    foreach($name in 'record-30','record-60','record-standard','record-high') {
        $match=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,$name)
        $node=$rootNode.FindFirst([TreeScope]::Descendants,$match)
        if ($null -eq $node -or $node.Current.ProcessId -ne $app.Id){throw 'missing recording quality item'}
        $toggle=$null
        if (-not $node.TryGetCurrentPattern([TogglePattern]::Pattern,[ref]$toggle)){throw 'missing recording quality state'}
        if ($toggle.Current.ToggleState -eq [ToggleState]::On){$selected+=$name}
    }
    Write-Record 'review.jsonl' @{step='video-selection';selected=$selected}
    if (($selected -join ',') -cne "record-$Fps,record-$Quality"){throw 'incorrect recording quality selection'}
}
function Wait-RecordDialog([IntPtr]$Preview){
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $title=if($Language -ceq 'zh'){'保存录制'}else{'Save recording'}
    do{
        $process=[Lexift.Recording.Host]::Dialog($app.Id,$Preview,$title)
        if ($process -ne 0){
            $active=[Desktop]::GetForegroundWindow()
            if (-not [Desktop]::Owned($process,$active)){throw 'dialog changed'}
            [Threading.Thread]::Sleep(110)
            $worker=[Diagnostics.Process]::GetProcessById($process)
            # Pin a handle while alive so ExitCode remains available after Esc.
            [void]$worker.SafeHandle
            return [pscustomobject]@{Pid=$process;Handle=$active;Worker=$worker}
        }
        [Threading.Thread]::Sleep(30)
    }while($watch.ElapsedMilliseconds -lt 6800)
    throw 'dialog timeout'
}
function Wait-DialogReleased($Dialog) {
    # The modal helper leaves its UIA subtree connected until its process
    # exits. Traversing the parent during this transition races COM teardown.
    try {
        $exited=$Dialog.Worker.WaitForExit(4800)
        $code=if ($exited){$Dialog.Worker.ExitCode}else{$null}
        $alive=[Desktop]::Alive($Dialog.Pid,$Dialog.Handle)
        Write-Record 'review.jsonl' @{step=$stage;exited=$exited;code=$code;window=$alive}
        if (-not $exited -or $code -ne 0 -or $alive) {throw 'save helper did not retire'}
    } finally {$Dialog.Worker.Dispose()}
}
function Select-GifFormat($Dialog) {
    if (-not [Desktop]::Owned($Dialog.Pid,$Dialog.Handle) -or
        [Desktop]::GetForegroundWindow() -ne $Dialog.Handle) {throw 'save dialog lost'}
    # Resolve only the owned, two-entry format ComboBox. Modern Shell
    # dialogs may omit the legacy UI Automation ID and SelectionPattern.
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        $items=[Lexift.Recording.Host]::Formats($Dialog.Pid,$Dialog.Handle)
        if ($items.Length -gt 0){break}
        [Threading.Thread]::Sleep(50)
    }while($watch.ElapsedMilliseconds -lt 2500)
    if ($items.Length -ne 1){throw 'unique shell format control absent'}
    $control=$items[0]
    $select=[AutomationElement]::FromHandle($control)
    if ($select.Current.ProcessId -ne $Dialog.Pid -or -not $select.Current.IsEnabled -or $select.Current.IsOffscreen -or
        [Lexift.Recording.Host]::FormatIndex($Dialog.Pid,$Dialog.Handle,$control) -ne 0){throw 'MP4 not the default'}
    $select.SetFocus()
    [Threading.Thread]::Sleep(220)
    if (-not $select.Current.HasKeyboardFocus){throw 'format focus rejected'}
    $box=[Desktop]::Client($Dialog.Pid,$control)
    [Desktop]::Click($Dialog.Pid,$control,($box.Right-11),($box.Top+$box.Height/2))
    [Threading.Thread]::Sleep(200)
    if (-not [Lexift.Recording.Host]::FormatOpen($Dialog.Pid,$Dialog.Handle,$control)){throw 'format did not open'}
    [Desktop]::Key($Dialog.Pid,$Dialog.Handle,35,0)
    [Threading.Thread]::Sleep(150)
    $index=[Lexift.Recording.Host]::FormatIndex($Dialog.Pid,$Dialog.Handle,$control)
    Write-Record 'review.jsonl' @{step='choose-gif';index=$index}
    if ($index -ne 1){throw 'GIF not selected'}
    [Desktop]::Key($Dialog.Pid,$Dialog.Handle,13,0)
    [Threading.Thread]::Sleep(200)
    if ([Lexift.Recording.Host]::FormatIndex($Dialog.Pid,$Dialog.Handle,$control) -ne 1){throw 'format unchanged'}
    Write-Record 'review.jsonl' @{step='format';initial=0;selected=1}
}
function Assert-RecordReleased{
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $path=Join-Path $directory 'Recording'
    do {
        if (-not [IO.Directory]::Exists($path) -or [IO.Directory]::GetFileSystemEntries($path).Length -eq 0){return}
        [Threading.Thread]::Sleep(25)
    }while ($watch.ElapsedMilliseconds -lt 4500)
    throw 'unreleased temporary recording'
}
function Wait-RecorderHotkeys([bool]$Free){
    foreach($key in 120,121){ Wait-KeyState $key $Free 3 }
}

function Open-ExternalFocus {
    $target=[Lexift.Recording.Host]::Pointer($cards.Id,$desktopSource.Current.Hwnd,$false)
    $box=[Desktop]::Client($cards.Id,$target)
    if ($box.Width -ne 480 -or $box.Height -ne 224){throw 'unexpected focus target'}
    [Desktop]::Click($cards.Id,$target,($box.Left+30),($box.Top+185))
    [Threading.Thread]::Sleep(80)
    [Desktop]::Key($cards.Id,$target,27,0)
    [Threading.Thread]::Sleep(90)
    if ([Desktop]::GetForegroundWindow() -ne $target){throw 'lost input target'}
    return $target
}
function Close-ExternalFocus([IntPtr]$Target,[string]$Phase){
    if ([Desktop]::GetForegroundWindow() -ne $Target -or -not [Desktop]::Owned($cards.Id,$Target)) {
        throw 'application stole focus from input target'
    }
    $mask=[int][Lexift.Recording.Host]::Pointer($cards.Id,$desktopSource.Current.Hwnd,$true)
    if ($mask -ne 8 -or [Desktop]::Alive($cards.Id,$Target)){throw 'external Escape or retirement failed'}
    Write-Record 'review.jsonl' @{step='external-focus';phase=$Phase;escape=$true;preserved=$true}
}

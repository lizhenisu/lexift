using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Start-GuardedHost {
    Set-TestFocus
    $script:app=New-Launch @("--$Language",'--background','--test-ocr-source',$desktopSource.Argument)
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $marker=Join-Path $directory 'ready'
    do {
        if ($app.HasExited -or $watch.ElapsedMilliseconds -gt 8000){throw 'native test handshake'}
        [Threading.Thread]::Sleep(25)
    }until([IO.File]::Exists($marker) -and [IO.File]::ReadAllText($marker) -ceq [string]$app.Id)
    foreach($key in $recordingHostKeys){Wait-KeyState $key $false}
}

function Confirm-DisposableHost {
    $expected=Join-Path $root ("target/m14/bin/host-"+$executableHash.Substring(0,12)+".exe")
    if ($executable -ine [IO.Path]::GetFullPath($expected) -or $app.HasExited -or
        $app.Id -eq $PID -or $app.MainModule.FileName -ine $executable -or
        (Get-FileHash -LiteralPath $executable).Hash -cne $executableHash -or
        [IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$app.Id){
        throw 'disposable host identity changed'
    }
    if ($identity -cnotmatch '^[0-9a-f]{32}$' -or
        [IO.Path]::GetFullPath($directory) -ine [IO.Path]::Combine($root,'target','m3','profiles',$identity)){
        throw 'unexpected fixture profile'
    }
    New-OwnedRoot $directory
}

function Write-MediaPresence([ValidateSet('startup','selected','missing','retry','ready','retired')][string]$Phase){
    Confirm-DisposableHost
    $app.Refresh()
    # Observe only our own hashed binary. Keep two booleans, never names
    # or paths of any other modules present in the process.
    $platform=$false
    $streams=$false
    foreach($module in $app.Modules){
        if ($module.ModuleName -ieq 'mfplat.dll'){$platform=$true}
        if ($module.ModuleName -ieq 'mfreadwrite.dll'){$streams=$true}
    }
    Write-Record 'review.jsonl' @{step='media-modules';phase=$Phase;platform=$platform;streams=$streams}
}

function Test-NoMediaRecovery {
    $script:stage='missing-media'
    Confirm-DisposableHost
    $initial=Wait-Controls $pair.main @('capture-size','anno-undo')
    if ($initial['capture-size'].name -cne '640 × 360' -or $initial['anno-undo'].enabled){throw 'initial selection'}
    $expected=if($Language -eq 'zh'){'录屏需要 Windows 媒体组件，请检查媒体功能包'}else{
        'Recording requires Windows media support. Check the Media Feature Pack.'
    }
    Send-Key $pair.main 71
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $tree=$null
    $retried=$false
    do {
        if ($app.HasExited -or -not [Desktop]::Alive($app.Id,$pair.main)){throw 'screen owner lost'}
        if ([Desktop]::GetForegroundWindow() -eq $pair.main -and [Desktop]::Owned($app.Id,$pair.main)){
            $tree=$null
            try {$tree=Read-Controls $pair.main}
            catch [System.Windows.Automation.ElementNotAvailableException] {}
            catch [Runtime.InteropServices.COMException] {
                # The same overlay is being restored. Retry an observation,
                # never the key event, and only while this HWND is still ours.
                if ($retried -or $app.HasExited -or ![Desktop]::Owned($app.Id,$pair.main)){throw}
                $retried=$true
                Write-Record 'uia-retry.jsonl' @{hresult=$_.Exception.GetBaseException().HResult}
            }
            if ($tree -and $tree.ContainsKey('capture-feedback') -and $tree['capture-feedback'].name -ceq $expected){break}
        }
        if ($watch.ElapsedMilliseconds -gt 6000){
            Write-Record 'missing-condition.json' @{
                foreground=([Desktop]::GetForegroundWindow() -eq $pair.main)
                restored=[Desktop]::Owned($app.Id,$pair.main)
                recording=([Desktop]::Find($app.Id,$recordTitle) -ne [intptr]::Zero)
                feedback=[bool]($tree -and $tree.ContainsKey('capture-feedback'))
                selection=[bool]($tree -and $tree.ContainsKey('capture-size'))
            }
            throw 'missing media notice or source not restored'
        }
        [Threading.Thread]::Sleep(35)
    } while ($true)
    $state=Wait-Controls $pair.main @('capture-feedback','capture-size','anno-undo')
    if ($state['capture-feedback'].name -cne $expected -or $state['capture-size'].name -cne '640 × 360' -or
        $state['anno-undo'].enabled -or [Desktop]::Find($app.Id,$recordTitle) -ne [intptr]::Zero -or
        [Desktop]::Find($app.Id,$previewTitle) -ne [intptr]::Zero -or
        [IO.Directory]::GetFileSystemEntries($exports).Count){throw 'failed media setup changed the source'}
    Wait-RecorderHotkeys $true
    Assert-RecordReleased
    Write-MediaPresence 'missing'
    $feedback=$state['capture-feedback']
    $client=[Desktop]::Client($app.Id,$pair.main)
    if ($feedback.x -lt 0 -or $feedback.y -lt 0 -or $feedback.height -le 0 -or
        $feedback.x+$feedback.width -gt $client.Width -or $feedback.y+$feedback.height -gt $client.Height){
        throw 'media feedback extends beyond the client'
    }
    $badge=$state['capture-size']
    $gap=[int][Math]::Ceiling(8*[Desktop]::GetDpiForWindow($pair.main)/96)
    $separated=($badge.x+$badge.width+$gap -le $feedback.x -or
        $feedback.x+$feedback.width+$gap -le $badge.x -or
        $badge.y+$badge.height+$gap -le $feedback.y -or
        $feedback.y+$feedback.height+$gap -le $badge.y)
    $layout=@{left=$badge.x;top=$badge.y;width=$badge.width;height=$badge.height}
    Write-Record 'feedback-geometry.json' @{label=$layout;gap=$gap;clear=$separated;
        left=$feedback.x;top=$feedback.y;width=$feedback.width;height=$feedback.height}
    if (!$separated){throw 'media message and dimensions overlap'}
    $affinity=[Lexift.Recording.Host]::Affinity($app.Id,$pair.main)
    $picture=$affinity -eq 0
    if ($picture) {Save-Client $pair.main 'missing-media'|Out-Null}
    Write-Record 'review.jsonl' @{step='missing-media';notice=$true;released=$true;preserved=$true;
        published=$false;picture=$picture;affinity=$affinity;label=$layout;gap=$gap;left=$feedback.x;top=$feedback.y;
        width=$feedback.width;height=$feedback.height;client_width=$client.Width;client_height=$client.Height}
    $script:stage='media-retry'
}

function Get-SyntheticSource {
    Confirm-DisposableHost
    $temporary=Join-Path $directory 'Recording'
    New-OwnedRoot $temporary
    $files=@(Get-ChildItem -LiteralPath $temporary -Force -File)
    if ($files.Count -ne 1 -or $files[0].Name -cnotmatch '^lexift-next-[A-Za-z0-9_-]{4,32}\.part\.mp4$' -or
        ($files[0].Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        [IO.Directory]::GetFileSystemEntries($exports).Count){throw 'expected one disposable synthetic source'}
    return $files[0].FullName
}

function Test-PreviewRetryFocus([IntPtr]$Preview) {
    if (![Desktop]::Owned($app.Id,$Preview)) {throw 'lost preview owner'}
    $id=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'video-retry')
    $node=[AutomationElement]::FromHandle($Preview).FindFirst([TreeScope]::Descendants,$id)
    if (!$node -or $node.Current.ControlType -ne [ControlType]::Button -or !$node.Current.IsKeyboardFocusable) {
        throw 'retry action is not a focusable button'
    }
    return $node.Current.HasKeyboardFocus
}

function Assert-PreviewRecovery([IntPtr]$Preview,[ValidateSet('preview','compact','export')][string]$Sample) {
    $tree=Read-RecordControls $Preview
    $zh=$Language -eq 'zh'
    $label=if ($zh) {'重试预览'} else {'Retry preview'}
    $title=if ($zh) {'预览失败'} else {'Preview unavailable'}
    $help=if ($zh) {'仍可另存这段录制。'} else {'You can still save this recording.'}
    if ($Sample -eq 'export') {
        $title=if ($zh) {'保存失败'} else {"Couldn’t save"}
        $help=if ($zh) {'暂时无法读取录制。请稍后重试。'} else {"Can’t read the recording. Try again shortly."}
    }
    $picture=$tree['video-stage']
    $heading=$tree['video-issue']
    $detail=$tree['video-recovery-hint']
    $retry=$tree['video-retry']
    if (!$picture -or !$heading -or !$detail -or !$retry -or !$tree['video-save'].enabled -or
        !$retry.enabled -or $retry.name -cne $label -or $heading.name -cne $title -or $detail.name -cne $help) {
        throw 'missing or incorrect preview recovery'
    }
    [void](Test-PreviewRetryFocus $Preview)
    $bottom=$picture.y
    foreach ($row in $heading,$detail,$retry) {
        if ($row.y -lt $bottom -or $row.y+$row.height -ge $picture.y+$picture.height -or
            $row.x -lt $picture.x -or $row.x+$row.width -gt $picture.x+$picture.width -or
            [Math]::Abs($row.xcenter-$picture.xcenter) -gt 3) {
            throw 'clipped or misaligned preview recovery'
        }
        $bottom=$row.y+$row.height
    }
    Write-Record 'recovery.jsonl' @{sample=$Sample;dpi=[Desktop]::GetDpiForWindow($Preview)
        localized=$true;contained=$true;focusable=$true;save=$true}
}

function Test-PreviewReadLock([string]$Candidate) {
    $script:stage='block-preview-header'
    $block=[Lexift.Recording.RecordingReadLock]::new($directory,$Candidate)
    try {
        Write-Record 'review.jsonl' @{step='read-lock';phase='preview';length=$block.Length;
            digest=$block.Digest;denied=$true}
        $preview=Wait-HostWindow $previewTitle 12000
        Wait-RecordControl $preview 'video-issue' '预览失败|Preview unavailable'|Out-Null
        Wait-RecordControl $preview 'video-retry' '重试|Retry'|Out-Null
        Wait-RecordControl $preview 'video-save'|Out-Null
        foreach($id in 'video-play','video-speed','video-crop','video-start','video-end'){
            Wait-RecordControl $preview $id -Disabled|Out-Null
        }
        [Threading.Thread]::Sleep(220)
        Assert-PreviewRecovery $preview 'preview'
        Save-Client $preview 'preview-error'|Out-Null
        if ([IO.Directory]::GetFileSystemEntries($exports).Count){throw 'failed preview published a file'}
    } finally {$block.Dispose()}
    $retry=$PreviewReadLock -eq 'Retry'
    if ($retry){
        $script:stage='retry-preview'
        if ($KeyboardProbe) {
            for ($n=0;$n -lt 16 -and !(Test-PreviewRetryFocus $preview);$n++) {Send-Key $preview 9}
            if (!(Test-PreviewRetryFocus $preview)) {throw 'Tab did not reach retry preview'}
            Send-Key $preview 13
            Write-Record 'recovery.jsonl' @{sample='keyboard';tabs=$n;enter=$true}
        } else {Invoke-RecordControl $preview 'video-retry'}
        Wait-RecordControl $preview 'video-play' '播放|Play'|Out-Null
        Wait-RecordControl $preview 'video-position' '^00:00\.000 / '|Out-Null
        if ((Read-RecordControls $preview).ContainsKey('video-issue')){throw 'failure persisted after retry'}
    }
    Write-Record 'review.jsonl' @{step='read-release';phase='preview';retry=$retry;
        visible=$true;save=$true;blocked_edit=$true;published=$false}
    return $preview
}

function Test-DirectSave([IntPtr]$Preview) {
    $script:stage='direct-after-decode-failure'
    Wait-RecordControl $Preview 'video-issue' '预览失败|Preview unavailable'|Out-Null
    $initial=Wait-RecordControl $Preview 'video-position'
    if ($initial.name -cnotmatch '^00:00\.000 / (\d{2}):([0-5]\d)\.(\d{3})$'){throw 'source timing unavailable'}
    $ms=[int]$Matches[1]*60000+[int]$Matches[2]*1000+[int]$Matches[3]
    Write-Record 'direct.json' @{source_frames=[int][Math]::Round($ms*$FrameRate/1000.0);duration_ms=$ms}
    [Desktop]::Place($app.Id,$Preview,($displays|Where-Object Dpi -ne $Dpi),640,360)
    [void][Desktop]::DwmFlush()
    [Threading.Thread]::Sleep(350)
    Wait-RecordControl $Preview 'video-issue' '预览失败|Preview unavailable'|Out-Null
    Wait-RecordControl $Preview 'video-play' -Disabled|Out-Null
    Wait-RecordControl $Preview 'video-save'|Out-Null
    Assert-PreviewRecovery $Preview 'compact'
    Save-Client $Preview 'compact'|Out-Null
}

function Test-ExportReadLock([IntPtr]$Preview) {
    $script:stage='block-export-header'
    $before=Get-PublishState $Preview
    $candidate=Get-SyntheticSource
    $block=[Lexift.Recording.RecordingReadLock]::new($directory,$candidate)
    try {
        Write-Record 'review.jsonl' @{step='read-lock';phase='export';length=$block.Length;
            digest=$block.Digest;denied=$true}
        Invoke-RecordControl $Preview 'video-save'
        $dialog=Wait-RecordDialog $Preview
        if ($Gif){Select-GifFormat $dialog}
        [Desktop]::Key($dialog.Pid,$dialog.Handle,13,0)
        Wait-DialogReleased $dialog
        Wait-RecordControl $Preview 'video-issue' "保存失败|Couldn’t save"|Out-Null
        if ((Get-PublishState $Preview) -cne $before -or [IO.Directory]::GetFileSystemEntries($exports).Count){
            throw 'failed export changed destination or edit'
        }
        [Threading.Thread]::Sleep(320)
        Save-Client $Preview 'export-error'|Out-Null
        if ($PreviewReadLock -eq 'Direct') {
            Assert-PreviewRecovery $Preview 'export'
        } elseif ($setup.ContainsKey('source_read_hint')) {
            $notice=(Read-RecordControls $Preview)['video-issue']
            $expected=if ($Language -eq 'zh') {'保存失败，暂时无法读取录制。请稍后重试。'}
                else {"Couldn’t save. Can’t read the recording. Try again shortly."}
            if (!$notice -or $notice.name -cne $expected) {throw 'incorrect read error while previewing'}
        }
    } finally {$block.Dispose()}
    $release=@{step='read-release';phase='export';visible=$true;published=$false;preserved=$true}
    if ($setup.ContainsKey('source_read_hint')) {
        $release.reason='source-read'
        $release.hint=if ($PreviewReadLock -eq 'Direct') {'empty'} else {'overlay'}
    }
    Write-Record 'review.jsonl' $release
}

function Test-HostTermination {
    $script:stage='retire-guard'
    Confirm-DisposableHost
    $bar=Open-RecordToolbar
    Invoke-RecordControl $bar 'record-start'
    Wait-RecordControl $bar 'record-finish'|Out-Null
    Wait-RecorderHotkeys $false
    [Threading.Thread]::Sleep(920)
    $dialog=$null
    $preview=[IntPtr]::Zero
    if ($AbortHost -eq 'Choosing') {
        Invoke-RecordControl $bar 'record-finish'
        $preview=Wait-HostWindow $previewTitle
        Invoke-RecordControl $preview 'video-save'
        $dialog=Wait-RecordDialog $preview
    }
    $script:stage="retire-$AbortHost"
    $temporary=Join-Path $directory 'Recording'
    New-OwnedRoot $temporary
    $files=@(Get-ChildItem -LiteralPath $temporary -File -Filter 'lexift-next-*.part.mp4')
    if ($files.Count -ne 1 -or ($files[0].Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        [IO.Directory]::GetFileSystemEntries($exports).Count){throw 'expected one private recording'}
    $before=$app.Id
    $others=@([Diagnostics.Process]::GetProcessesByName($app.ProcessName))
    try {
        # Examine only the uniquely named, hashed fixture image. Never
        # terminate descendants manually: the application's job must do so.
        $workers=@($others|Where-Object Id -ne $before)
        if ($workers.Count -ne 1 -or $workers[0].HasExited -or $workers[0].MainModule.FileName -ine $executable -or
            $workers[0].StartTime -lt $app.StartTime){throw 'expected one private child process'}
        $child=$workers[0]
        [void]$child.SafeHandle
        if ($dialog){
            if ($dialog.Pid -ne $child.Id -or -not [Desktop]::Owned($dialog.Pid,$dialog.Handle)){throw 'wrong helper'}
        }elseif (-not [Desktop]::Owned($before,$bar)){throw 'active capture missing'}
        Confirm-DisposableHost
        $clock=[Diagnostics.Stopwatch]::StartNew()
        $app.Kill()
        if (-not $app.WaitForExit(5000) -or $app.ExitCode -eq 0 -or -not $child.WaitForExit(4800)){
            throw 'fixture process failed to retire'
        }
        $ms=$clock.ElapsedMilliseconds
        if ($dialog -and [Desktop]::Alive($dialog.Pid,$dialog.Handle)){throw 'dialog survived owner exit'}
        foreach($window in $preview,$bar,$pair.main,$pair.second){
            if ($window -ne [IntPtr]::Zero -and [Desktop]::Alive($before,$window)){throw 'window survived owner exit'}
        }
    }finally{
        if ($dialog){$dialog.Worker.Dispose()}
        foreach($process in $others){$process.Dispose()}
    }
    $script:stage='reopen-same-profile'
    $former=$app
    $script:app=$null
    try{
        foreach($key in $recordingHostKeys){Wait-KeyState $key $true}
        Wait-RecorderHotkeys $true
        Assert-RecordReleased
        if ([IO.Directory]::GetFileSystemEntries($exports).Count){throw 'exit unexpectedly published media'}
        Start-GuardedHost
        Confirm-DisposableHost
        if ($app.Id -eq $before){throw 'host did not restart'}
    }finally{$former.Dispose()}
    Write-Record 'review.jsonl' @{step='abrupt-retirement';phase=$AbortHost;child_exited=$true;released=$true;
        windows=$false;restarted=$true;published=$false;elapsed_ms=$ms}
}

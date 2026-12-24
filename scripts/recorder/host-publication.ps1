using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Set-GeneratedFileName([IntPtr]$Preview,$Dialog,[switch]$Mismatch) {
    if ($Dialog.Worker.HasExited -or $Dialog.Pid -eq $app.Id -or
        $Dialog.Worker.MainModule.FileName -ine $executable -or
        -not [Desktop]::Owned($Dialog.Pid,$Dialog.Handle) -or
        [Desktop]::GetForegroundWindow() -ne $Dialog.Handle){throw 'missing isolated filename area'}
    if ([IO.Directory]::GetFileSystemEntries($exports).Count){throw 'generated filename requires empty test directory'}
    $title=if($Language -ceq 'zh'){'保存录制'}else{'Save recording'}
    $stem=if($Mismatch){'Lexift Next'}else{'界面 测试 '+('示例录制片段'*18)}
    $name=if($Mismatch){$stem+'.GiF'}else{$stem+'.Mp4'}
    if ([IO.Path]::GetFileName($name) -cne $name -or (Join-Path $exports $name).Length -ge 260){
        throw 'synthetic filename outside test range'
    }
    if ([Desktop]::GetForegroundWindow() -ne $Dialog.Handle){throw 'lost file name focus'}
    [Lexift.Recording.Host]::FixtureName($app.Id,$Preview,$Dialog.Pid,$Dialog.Handle,$title,$name)
    return $stem
}

function Get-PublishState([IntPtr]$Preview) {
    Wait-RecordControl $Preview 'video-save' |Out-Null
    $tree=Read-RecordControls $Preview
    return ('video-position','video-start','video-end','video-duration','video-speed','video-audio','video-mute' |
        ForEach-Object { $tree[$_].name }) -join '|'
}

function Test-DialogRefusal([IntPtr]$Preview,[ValidateSet('gif-limit','wrong-extension')]$Reason) {
    $script:stage="$Reason-cancel"
    $before=Get-PublishState $Preview
    Invoke-RecordControl $Preview 'video-save'
    $dialog=Wait-RecordDialog $Preview
    if ($Reason -eq 'gif-limit'){
        Select-GifFormat $dialog
        $message=if ($Language -eq 'zh'){'GIF 时长不能超过 60 秒，请缩短片段或选择 MP4。'}else{'Trim the clip to 60 seconds or less, or choose MP4.'}
    } else {
        Set-GeneratedFileName $Preview $dialog -Mismatch|Out-Null
        $message=if ($Language -eq 'zh'){'文件扩展名与格式不一致。'}else{"Use the selected file format’s extension."}
    }
    [Desktop]::Key($dialog.Pid,$dialog.Handle,13,0)
    $match=[PropertyCondition]::new([AutomationElement]::NameProperty,$message)
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{
        if ($dialog.Worker.HasExited -or [Desktop]::GetForegroundWindow() -ne $dialog.Handle -or
            -not [Desktop]::Owned($dialog.Pid,$dialog.Handle)){
            $other=[Lexift.Recording.Host]::Confirmation($dialog.Pid,$dialog.Handle)
            [Threading.Thread]::Sleep(850)
            $names=@([IO.Directory]::GetFiles($exports)|ForEach-Object{[IO.Path]::GetFileName($_)})
            Write-Record 'refusal.json' @{modal=($other -ne [intptr]::Zero);exited=$dialog.Worker.HasExited;
                published=$names.Count;appended=('Lexift Next.GiF.mp4' -in $names);normalized=('Lexift Next.mp4' -in $names);
                wrong=('Lexift Next.GiF' -in $names)}
            throw 'invalid request accepted or helper lost focus'
        }
        $rootNode=[AutomationElement]::FromHandle($dialog.Handle)
        $note=$rootNode.FindFirst([TreeScope]::Descendants,$match)
        if ($note -and $note.Current.ProcessId -eq $dialog.Pid -and -not $note.Current.IsOffscreen){break}
        if ($watch.ElapsedMilliseconds -gt 4000){throw 'rejection message not visible'}
        [Threading.Thread]::Sleep(40)
    }while($true)
    if ([IO.Directory]::GetFileSystemEntries($exports).Count){throw 'invalid request created an output'}
    [Desktop]::Key($dialog.Pid,$dialog.Handle,27,0)
    Wait-DialogReleased $dialog
    if ((Get-PublishState $Preview) -cne $before -or [IO.Directory]::GetFileSystemEntries($exports).Count){
        throw 'save refusal changed edit'
    }
    Write-Record 'review.jsonl' @{step=$Reason;visible=$true;preserved=$true;published=$false}
}

function Select-PreviewAfterHelper([IntPtr]$Preview,[IntPtr]$Target) {
    if (![Desktop]::Owned($PID,$Target) -or [Desktop]::GetForegroundWindow() -ne $Target -or
        ![Desktop]::Owned($app.Id,$Preview) -or $app.HasExited) {throw 'lost controlled preview focus'}
    # Click the centre of the test preview's title bar. Click rechecks
    # ownership, the physical pointer location and the exact hit HWND.
    $box=[Desktop]::Client($app.Id,$Preview)
    $y=$box.Top+[int](22*[Desktop]::GetDpiForWindow($Preview)/96)
    [Desktop]::Click($app.Id,$Preview,($box.Left+[int]($box.Width/2)),$y)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::GetForegroundWindow() -ne $Preview) {
        if ($clock.ElapsedMilliseconds -ge 1200 -or ![Desktop]::Owned($app.Id,$Preview)){
            throw 'preview did not accept input'
        }
        [Threading.Thread]::Sleep(15)
    }
}

function Test-HelperExit([IntPtr]$Preview) {
    $script:stage='helper-exit'
    $before=Get-PublishState $Preview
    $title=if($Language -ceq 'zh'){'保存录制'}else{'Save recording'}
    foreach ($route in 'dialog','external') {
        # A disabled Shell owner may be skipped by Windows when its modal
        # process dies. Put a test-owned ordinary window behind it. Separately
        # exercise a user who switched away before the helper exited.
        $target=$source.Window
        if ($route -eq 'dialog') {
            Set-TestFocus
            Select-PreviewAfterHelper $Preview $target
        }
        if ([Desktop]::GetForegroundWindow() -ne $Preview){throw 'lost preview before save'}
        Invoke-RecordControl $Preview 'video-save'
        $dialog=Wait-RecordDialog $Preview
        try {
            if ($route -eq 'external') {Set-TestFocus}
            $expected=if ($route -eq 'external'){$target}else{$dialog.Handle}
            if ($dialog.Worker.HasExited -or $dialog.Worker.Id -eq $app.Id -or
                $dialog.Worker.Id -ne $dialog.Pid -or $dialog.Worker.MainModule.FileName -ine $executable -or
                $dialog.Worker.Id -ne [Lexift.Recording.Host]::OwnedDialog($app.Id,$Preview,$dialog.Handle,$title) -or
                ![Desktop]::Owned($PID,$target) -or [Desktop]::GetForegroundWindow() -ne $expected) {
                throw 'isolated helper identity lost'
            }
            $dialog.Worker.Kill()
            if (-not $dialog.Worker.WaitForExit(4000) -or $dialog.Worker.ExitCode -eq 0 -or
                [Desktop]::Alive($dialog.Pid,$dialog.Handle)){throw 'helper exit injection failed'}
        } finally {$dialog.Worker.Dispose()}
        Wait-RecordControl $Preview 'video-issue' "保存失败|Couldn’t save"|Out-Null
        if ((Get-PublishState $Preview) -cne $before -or [IO.Directory]::GetFileSystemEntries($exports).Count) {
            throw 'helper failure changed the edit'
        }
        [Threading.Thread]::Sleep(320)
        $front=[Desktop]::GetForegroundWindow()
        $focus=if ($front -eq $target){'source'}elseif ($front -eq $Preview){'preview'}else{'outside'}
        Write-Record 'helper-focus.jsonl' @{route=$route;focus=$focus;
            kind=[Lexift.Background.Source]::FocusKind();no_foreground=($front -eq [IntPtr]::Zero)}
        if ($focus -eq 'outside' -or ($route -eq 'external' -and $focus -ne 'source')){
            throw 'unexpected foreground after dialog failure'
        }
        if ($focus -eq 'source') {Select-PreviewAfterHelper $Preview $target}
        if ([Desktop]::GetForegroundWindow() -ne $Preview){throw 'helper focus receiver still active'}
        Wait-RecordControl $Preview 'video-issue' "保存失败|Couldn’t save"|Out-Null
        if ((Get-PublishState $Preview) -cne $before -or [IO.Directory]::GetFileSystemEntries($exports).Count) {
            throw 'delayed edit change after helper failure'
        }
        $stem=if ($route -eq 'dialog'){'helper-error'}else{'helper-error-return'}
        Save-Client $Preview $stem|Out-Null
        Write-Record 'review.jsonl' @{step='helper-exit';route=$route;focus=$focus;restored=$true;
            same_edit=$true;published=$false;error_shown=$true}
    }
}

function Test-CancelGif([IntPtr]$Preview,[ValidateSet('Colors','Encoding')]$Phase,
        [int]$Round=0,[bool]$CloseRequest=[bool]$CloseEncoding) {
    $script:stage=if ($Round){"cycle-gif-$Round-$Phase"}else{"cancel-gif-$Phase"}
    $before=Get-PublishState $Preview
    Invoke-RecordControl $Preview 'video-save'
    $dialog=Wait-RecordDialog $Preview
    Select-GifFormat $dialog
    [Desktop]::Key($dialog.Pid,$dialog.Handle,13,0)
    Wait-DialogReleased $dialog
    $expected=if ($Phase -eq 'Colors'){'正在分析 GIF 颜色|Analyzing GIF colors'}else{'正在生成 GIF|Encoding GIF'}
    $close=$CloseRequest -and $Phase -eq 'Encoding'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if (-not [Desktop]::Owned($app.Id,$Preview)){throw 'export completed before cancellation'}
        if ($QuitDuring -eq 'Export') {
            if (!$close -or $Round -or $Gif){throw 'expected one close request while encoding'}
            Test-RecordingQuitGuard $Preview -CancelExport
            break
        }
        $controls=Read-RecordControls $Preview
        if ($controls.ContainsKey('video-progress') -and $controls['video-progress'].name -match $expected -and
            $controls.ContainsKey('video-cancel-save') -and $controls['video-cancel-save'].enabled) {
            $cancel=$controls['video-cancel-save']
            if ([Desktop]::GetForegroundWindow() -ne $Preview) {throw 'cancel focus'}
            if ($close){
                [Desktop]::Close($app.Id,$Preview)
            } else {
                [Desktop]::Click($app.Id,$Preview,$cancel.xcenter,$cancel.ycenter)
            }
            break
        }
        if ($timer.ElapsedMilliseconds -gt 5200){throw 'export progress not observed'}
        [Threading.Thread]::Sleep(8)
    }while ($true)
    if ((Get-PublishState $Preview) -cne $before -or (Read-RecordControls $Preview).ContainsKey('video-issue') -or
        [IO.Directory]::GetFileSystemEntries($exports).Count) {throw 'cancel changed the edit or published'}
    $step=if($Round){'cycle-cancel-gif'}else{'cancel-gif'}
    Write-Record 'review.jsonl' @{step=$step;phase=$Phase;same_edit=$true;published=$false;close=$close;
        round=$Round;retired_at_utc=[DateTime]::UtcNow.ToString('O')}
}

function Assert-GeneratedTarget {
    $rootPath=[IO.Path]::GetFullPath((Join-Path $root "target/m15/dialog/$identity"))
    $ext=if ($Gif){'gif'}else{'mp4'}
    if ($identity -cnotmatch '^[0-9a-f]{32}$' -or $rootPath -ine [IO.Path]::GetFullPath($exports) -or
        $script:probeTarget -ine [IO.Path]::Combine($rootPath,"Lexift Next.$ext")) {throw 'replacement outside fixture'}
    New-OwnedRoot $rootPath
    $entry=Get-Item -LiteralPath $script:probeTarget -ErrorAction Stop
    if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint -or $entry.Length -ne 33 -or
        (Get-FileHash -LiteralPath $script:probeTarget).Hash -ne $script:probeHash) {throw 'generated original changed'}
}

function New-GeneratedTarget([string]$Path,[string]$Variant) {
    $scope=[IO.Path]::GetFullPath((Join-Path $root "target/m15/dialog/$identity"))
    $full=[IO.Path]::GetFullPath($Path)
    if ($identity -cnotmatch '^[0-9a-f]{32}$' -or [IO.Path]::GetDirectoryName($full) -ine $scope -or
        [IO.Path]::GetFileName($full) -cnotin 'Lexift Next.mp4','Lexift Next.gif','replacement.fixture'){
        throw 'invalid generated target'
    }
    New-OwnedRoot $scope
    $stream=[IO.File]::Open($Path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try {
        $bytes=[Text.Encoding]::ASCII.GetBytes($identity+$Variant)
        $stream.Write($bytes,0,$bytes.Length)
    }
    finally {$stream.Dispose()}
    return (Get-FileHash -LiteralPath $Path).Hash
}

function Confirm-TestFile($Dialog,[bool]$Accept,[switch]$Race) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $popup=[Lexift.Recording.Host]::Confirmation($Dialog.Pid,$Dialog.Handle)
        if ($popup -ne [IntPtr]::Zero){break}
        if ($Dialog.Worker.HasExited -or $clock.ElapsedMilliseconds -gt 3500){throw 'overwrite confirmation missing'}
        [Threading.Thread]::Sleep(25)
    }while($true)
    [Threading.Thread]::Sleep(510)
    $rootNode=[AutomationElement]::FromHandle($popup)
    $yes=$no=$null
    $confirmedName=$false
    foreach($node in $rootNode.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition)){
        $item=$node.Current
        if ($item.ProcessId -ne $Dialog.Pid){throw 'foreign overwrite control'}
        if ($item.Name.Contains([IO.Path]::GetFileName($script:probeTarget))){$confirmedName=$true}
        $key=$item.AutomationId
        $label=$item.Name.Trim()
        $pattern=$null
        $invokable=$node.TryGetCurrentPattern([InvokePattern]::Pattern,[ref]$pattern)
        $acceptKey=$key -match '^(?:CommandButton_)?6$' -or $label -match '^(?:是|Yes)\s*(?:[\(（]&?Y[\)）])?$'
        $rejectKey=$key -match '^(?:CommandButton_)?7$' -or $label -match '^(?:否|No)\s*(?:[\(（]&?N[\)）])?$'
        Write-Record 'overwrite-roles.jsonl' @{accept=$acceptKey;reject=$rejectKey;numeric=($key -match '^\d+$');yes_word=($label -match '是|Yes');no_word=($label -match '否|No');type=$item.ControlType.Id;invoke=$invokable;enabled=$item.IsEnabled;outside=$item.IsOffscreen}
        if ($item.IsOffscreen -or -not $item.IsEnabled -or $item.BoundingRectangle.IsEmpty){continue}
        if ($acceptKey){if ($yes){throw 'ambiguous Yes'}; $yes=$node}
        if ($rejectKey){if ($no){throw 'ambiguous No'}; $no=$node}
    }
    Write-Record 'review.jsonl' @{step='overwrite-prompt';yes=($null -ne $yes);no=($null -ne $no);target=$confirmedName;accept=$Accept;race=[bool]$Race}
    if (-not $yes -or -not $no -or -not $confirmedName){throw 'unverified confirmation'}
    Assert-GeneratedTarget
    if ($Race){
        $expected=[IO.File]::GetLastWriteTimeUtc($script:probeTarget)
        if ($InPlaceRace) {
            $bytes=[Text.Encoding]::ASCII.GetBytes($identity+'B')
            $newHash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
            # Mutate only the validated 33-byte sentinel while holding the
            # same file open. Do not truncate, rename or re-open by name.
            $owned=[IO.File]::Open($script:probeTarget,[IO.FileMode]::Open,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
            try {
                if ($owned.Length -ne $bytes.Length -or
                    [IO.File]::GetLastWriteTimeUtc($owned.SafeFileHandle) -ne $expected -or
                    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($owned)) -cne $script:probeHash){
                    throw 'not the original generated sentinel'
                }
                $owned.Position=0
                $owned.Write($bytes,0,$bytes.Length)
                $owned.Flush($true)
                [IO.File]::SetLastWriteTimeUtc($owned.SafeFileHandle,$expected)
            } finally {$owned.Dispose()}
        } else {
            $replacement=[IO.Path]::Combine($exports,'replacement.fixture')
            $newHash=New-GeneratedTarget $replacement 'B'
            [IO.File]::SetLastWriteTimeUtc($replacement,$expected)
            Assert-GeneratedTarget
            [IO.File]::Move($replacement,$script:probeTarget,$true)
        }
        $script:probeHash=$newHash
        Assert-GeneratedTarget
        if ([IO.File]::GetLastWriteTimeUtc($script:probeTarget) -ne $expected){throw 'replacement time not preserved'}
        if ($InPlaceRace) {
            Write-Record 'review.jsonl' @{step='same-file';length=33;mtime_preserved=$true;new_bytes=$true}
        }
    }
    $button=if ($Accept){$yes}else{$no}
    if ([Lexift.Recording.Host]::Confirmation($Dialog.Pid,$Dialog.Handle) -ne $popup){throw 'overwrite focus lost'}
    $bounds=$button.Current.BoundingRectangle
    $x=[int]($bounds.X+$bounds.Width/2)
    $y=[int]($bounds.Y+$bounds.Height/2)
    $target=[Lexift.Recording.Host]::ConfirmTarget($Dialog.Pid,$Dialog.Handle,$popup,$x,$y)
    [Desktop]::Click($Dialog.Pid,$target,$x,$y)
}

function Test-ExistingFile([IntPtr]$Preview) {
    $script:stage='overwrite-refuse'
    $before=Get-PublishState $Preview
    $extension=if ($Gif){'gif'}else{'mp4'}
    $script:probeTarget=Join-Path $exports "Lexift Next.$extension"
    if ([IO.Directory]::GetFileSystemEntries($exports).Count){throw 'unexpected prior file'}
    $script:probeHash=New-GeneratedTarget $script:probeTarget 'A'
    Assert-GeneratedTarget
    Invoke-RecordControl $Preview 'video-save'
    $dialog=Wait-RecordDialog $Preview
    if ($Gif){Select-GifFormat $dialog}
    [Desktop]::Key($dialog.Pid,$dialog.Handle,13,0)
    Confirm-TestFile $dialog $false
    [Threading.Thread]::Sleep(260)
    Assert-GeneratedTarget
    [Desktop]::Key($dialog.Pid,$dialog.Handle,27,0)
    Wait-DialogReleased $dialog
    if ((Get-PublishState $Preview) -cne $before){throw 'declined replacement changed edit'}
    if ($ReplacementRace -or $InPlaceRace){
        $script:stage='overwrite-race'
        Invoke-RecordControl $Preview 'video-save'
        $dialog=Wait-RecordDialog $Preview
        if ($Gif){Select-GifFormat $dialog}
        [Desktop]::Key($dialog.Pid,$dialog.Handle,13,0)
        Confirm-TestFile $dialog $true -Race
        Wait-DialogReleased $dialog
        Wait-RecordControl $Preview 'video-issue' '文件已改变|Destination changed'|Out-Null
        Assert-GeneratedTarget
        if ((Get-PublishState $Preview) -cne $before -or [IO.Directory]::GetFileSystemEntries($exports).Count -ne 1){
            throw 'replacement race lost edit or target'
        }
        Save-Client $Preview 'changed-target'|Out-Null
        Write-Record 'review.jsonl' @{step='overwrite-preserved';same_edit=$true;unchanged=$true}
    }
}

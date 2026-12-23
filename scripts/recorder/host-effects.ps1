# Dedicated silent trial. The generated card is the only WGC source.
# Never take a screen image, save a recording, access audio or use paste.
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation

Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')

function Confirm-EffectBinary {
    $target=[IO.Path]::Combine($root,'target','m14','bin',("host-"+$executableHash.Substring(0,12)+'.exe'))
    if ($executable -ine $target -or [Native]::Hash($executable) -cne $executableHash) {throw 'unverified test host'}
    $script:effectCardHash=[Native]::Hash((Join-Path $PSScriptRoot 'EffectsCard.cs'))
    $script:effectProfileKey=[Native]::Inspect($directory,$true)
    if (!$effectProfileKey){throw 'effect profile missing'}
}

function Confirm-EffectHost {
    $expected=@('--test-profile',$identity,"--$Language",'--background','--test-ocr-source',$desktopSource.Argument)
    $helper=@('-NoProfile','-File',(Join-Path $PSScriptRoot 'source.ps1'),'-HostFixture','-Effects','-CardHash',$effectCardHash)
    if (!$DynamicInk -or $Audio -or $app.HasExited -or $cards.HasExited -or $app.Id -eq $cards.Id -or
        $cards.Id -ne $desktopSource.Pid -or $desktopSource.Displays.Count -ne 2 -or
        ($cards.StartInfo.ArgumentList -join '|') -cne ($helper -join '|') -or
        ($app.StartInfo.ArgumentList -join '|') -cne ($expected -join '|') -or
        $desktopSource.Argument -cne ((@($cards.Id)+@($desktopSource.Displays|ForEach-Object {[long]$_.Hwnd})) -join ',') -or
        [Native]::Inspect($directory,$true) -cne $effectProfileKey -or ![Native]::Inspect($exports,$true) -or
        [IO.Directory]::GetFileSystemEntries($exports).Count){throw 'effect fixture ownership changed'}
    foreach ($card in $desktopSource.Displays){
        if (![Desktop]::Owned($cards.Id,$card.Hwnd) -or [Desktop]::GetDpiForWindow($card.Hwnd) -ne $card.Dpi -or
            [Desktop]::GetForegroundWindow() -eq $card.Hwnd -or
            ([Source]::GetWindowLongW($card.Hwnd,-20) -band 0x08080028) -ne 0x08000000){
            throw 'generated card was not a passive rear source'
        }
    }
    Assert-ExternalBindings $bindings
}

function Assert-EffectLayers([string]$Phase,[bool]$Drawing) {
    Confirm-EffectHost
    $owner=Confirm-RecordingLayers $toolbar $plane $tools
    if ($owner -ne $content -or ![Desktop]::Client($app.Id,$owner).Equals($box) -or
        [Desktop]::Owned($app.Id,$tools) -ne $Drawing -or
        ([Source]::GetWindowLongW($owner,-20) -band 0x80020) -ne 0x80020 -or
        [Desktop]::GetDpiForWindow($owner) -ne $Dpi){throw 'ink owner changed'}
    Write-Record 'effect-layers.jsonl' @{phase=$Phase;drawing=$Drawing;owned=$true;ink=17;plane=17;bar=17;tools=17}
}

function Invoke-EffectStroke([string]$Id,[int]$X,[int]$Y,[int]$Dx,[int]$Dy) {
    $script:stage=$Id
    Invoke-RecordControl $tools $Id
    [void](Wait-Controls $tools @($Id) @($Id))
    # The first click activates this exact owned drawing plane. A degenerate
    # rectangle/lens is inert and a pencil dot coincides with the stroke.
    Confirm-DrawingPath 'before' $X $Y $Dx $Dy
    [Desktop]::Click($app.Id,$plane,($box.Left+$X),($box.Top+$Y))
    [Threading.Thread]::Sleep(145)
    Confirm-DrawingPath 'activated' $X $Y $Dx $Dy
    [Desktop]::Drag($app.Id,$plane,($box.Left+$X),($box.Top+$Y),$Dx,$Dy)
    Wait-RecordControl $tools 'anno-undo'|Out-Null
    [Threading.Thread]::Sleep(165)
    if ([Desktop]::DwmFlush() -lt 0){throw 'effect presentation failed'}
}

function Read-EffectMovie([IntPtr]$View) {
    $script:stage='effects-decode'
    Confirm-EffectHost
    if (![Desktop]::Owned($app.Id,$View) -or [Desktop]::GetDpiForWindow($View) -ne $Dpi){
        throw 'non-fixture preview'
    }
    $slot=Join-Path $directory 'record-ink/timing.txt'
    if (![Native]::Inspect($slot,$false)){throw 'missing sealed effect slot'}
    $line=(Read-InkEntry 'timing.txt').Trim()
    if ($line -cnotmatch '^(\d+) (\d+) (30|60) (\d+) (\d+) (\d+) (\d+) (\d+) (\d+)$' -or
        [int]$Matches[1] -ne $app.Id -or [int]$Matches[3] -ne $FrameRate){
        throw 'unexpected effect slot identity'
    }
    Write-Record 'effect-slot.json' @{pid=$app.Id;request=[int]$Matches[2];fps=$FrameRate;
        frames=[long]$Matches[4];pts=[long]$Matches[5];fresh=[long]$Matches[6];
        source=[long]$Matches[7];sealed=[long]$Matches[8];marker=[int]$Matches[9]}
    $file=Get-SyntheticSource
    $fileKey=[Native]::Inspect($file,$false)
    # The private media artifact already owns a delete-capable handle.
    # Preserve its cleanup right, deny writers and pin the same file object
    # across the independent review.
    $stream=[IO.File]::Open($file,'Open','Read',([IO.FileShare]::Read -bor [IO.FileShare]::Delete))
    try {
        if (!$fileKey -or [Native]::FileIdentity($stream.SafeFileHandle) -cne $fileKey -or
            $stream.Length -lt 512 -or $stream.Length -gt 64MB){throw 'unexpected sealed recording'}
        $digest=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream))
        $leaf=[IO.Path]::GetFileName($file)
        $decoder=Join-Path $PSScriptRoot 'effects.py'
        $raw=python -I -B $decoder $stamp $identity $executableHash $leaf $digest
        $code=$LASTEXITCODE
        $result=$raw|ConvertFrom-Json -AsHashtable
        Write-Record 'effects.json' $result
        $stream.Position=0
        $after=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream))
        if ($code -ne 0 -or $result.status -cne 'passed' -or $result.sha256 -cne $digest -or
            $result.frames -lt 2 -or $result.ending_paused -ne [bool]$FinishPaused -or
            [Native]::Inspect($file,$false) -cne $fileKey -or [Native]::FileIdentity($stream.SafeFileHandle) -cne $fileKey -or $after -cne $digest){
            throw 'movie verification failed'
        }
        Confirm-EffectHost
    } finally {$stream.Dispose()}
}

function Wait-EffectRetirement([IntPtr[]]$Owners) {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    foreach ($owner in $Owners) {
        while ([Desktop]::Alive($app.Id,$owner)) {
            if ($app.HasExited -or $watch.ElapsedMilliseconds -gt 5500){throw 'effect owner still live'}
            [Threading.Thread]::Sleep(22)
        }
    }
}

function Invoke-DynamicInk {
    $script:stage='effects-start'
    Confirm-DisposableHost
    Confirm-EffectHost
    $toolbar=Open-RecordToolbar
    Wait-RecordControl $toolbar 'record-audio' '(无声|Silent)$'|Out-Null
    Invoke-RecordControl $toolbar 'record-video'
    Assert-VideoChoice $toolbar 30 'high'
    Invoke-RecordControl $toolbar "record-$FrameRate"
    Wait-RecordControl $toolbar 'record-start'|Out-Null
    Invoke-RecordControl $toolbar 'record-video'
    Assert-VideoChoice $toolbar $FrameRate 'high'
    Send-Key $toolbar 27
    Wait-RecordControl $toolbar 'record-start'|Out-Null
    Assert-RecordReleased
    Confirm-EffectHost
    $clock=[Diagnostics.Stopwatch]::StartNew()
    Invoke-RecordControl $toolbar 'record-start'
    Wait-RecordControl $toolbar 'record-pause' '暂停|Pause'|Out-Null
    $started=$clock.ElapsedMilliseconds
    Wait-RecorderHotkeys $false
    Assert-LockedRecordingOptions $toolbar 'running'
    [Threading.Thread]::Sleep(370)
    Invoke-RecordControl $toolbar 'record-drawing'
    Wait-RecordControl $toolbar 'record-drawing' '操作鼠标|Use pointer'|Out-Null
    $tools=Find-InkHost 'anno-mosaic-area'
    $plane=Find-InkHost 'record-boundary'
    $content=Confirm-RecordingLayers $toolbar $plane $tools
    $box=[Desktop]::Client($app.Id,$plane)
    if ($box.Width -ne 640 -or $box.Height -ne 360 -or
        $box.Left -ne $desktopSource.Current.X+8 -or $box.Top -ne $desktopSource.Current.Y+4){
        throw 'unexpected physical recording bounds'
    }
    Assert-EffectLayers 'mask' $true
    Set-CardBand mask-open
    Invoke-EffectStroke 'anno-mosaic-area' 42 245 156 86
    Set-CardBand mask-ready
    [Threading.Thread]::Sleep(570)
    Assert-EffectLayers 'lens' $true
    Set-CardBand lens-open
    Invoke-EffectStroke 'anno-lens' 296 256 96 48
    Set-CardBand lens-ready
    Invoke-RecordControl $toolbar 'record-drawing'
    Wait-RecordControl $toolbar 'record-drawing' '绘制标注|Draw'|Out-Null
    Assert-EffectLayers 'running' $false
    [Threading.Thread]::Sleep(715)
    $script:stage='effects-pause'
    $beforePause=$clock.ElapsedMilliseconds
    Invoke-RecordControl $toolbar 'record-pause'
    Wait-RecordControl $toolbar 'record-pause' '继续|Resume'|Out-Null
    $paused=$clock.ElapsedMilliseconds
    Assert-LockedRecordingOptions $toolbar 'paused'
    Wait-RecorderHotkeys $false
    $frozen=(Wait-RecordControl $toolbar 'record-time' '^(已暂停|Paused) ').name
    Invoke-RecordControl $toolbar 'record-drawing'
    Wait-RecordControl $toolbar 'record-drawing' '操作鼠标|Use pointer'|Out-Null
    Assert-EffectLayers 'paused' $true
    Invoke-EffectStroke 'anno-pencil' 462 246 146 84
    Invoke-RecordControl $toolbar 'record-drawing'
    Wait-RecordControl $toolbar 'record-drawing' '绘制标注|Draw'|Out-Null
    Assert-EffectLayers 'pen' $false
    $remaining=1220-($clock.ElapsedMilliseconds-$paused)
    if ($remaining -gt 0){[Threading.Thread]::Sleep([int]$remaining)}
    if ((Wait-RecordControl $toolbar 'record-time').name -cne $frozen){throw 'drawing advanced paused time'}
    $script:stage='effects-resume'
    $beforeResume=$clock.ElapsedMilliseconds
    Invoke-RecordControl $toolbar 'record-pause'
    Wait-RecordControl $toolbar 'record-pause' '暂停|Pause'|Out-Null
    $resumed=$clock.ElapsedMilliseconds
    Write-Record 'pause.json' @{lower_ms=$beforeResume-$paused;upper_ms=$resumed-$beforePause}
    Assert-EffectLayers 'resumed' $false
    [Threading.Thread]::Sleep(925)
    if ($FinishPaused){
        $script:stage='effects-pause-tail'
        $beforeTail=$clock.ElapsedMilliseconds
        Invoke-RecordControl $toolbar 'record-pause'
        Wait-RecordControl $toolbar 'record-pause' '继续|Resume'|Out-Null
        $tailAck=$clock.ElapsedMilliseconds
        $frozen=(Wait-RecordControl $toolbar 'record-time' '^(已暂停|Paused) ').name
        [Threading.Thread]::Sleep(1250)
        if ((Wait-RecordControl $toolbar 'record-time').name -cne $frozen){throw 'tail pause changed time'}
    }
    Assert-EffectLayers 'finish' $false
    $script:stage='effects-final'
    Set-CardBand tail
    $trigger=[Diagnostics.Stopwatch]::GetTimestamp()
    $finish=$clock.ElapsedMilliseconds
    Invoke-RecordControl $toolbar 'record-finish'
    $view=Wait-HostWindow $previewTitle 12000
    Wait-RecordControl $view 'video-play'|Out-Null
    Wait-RecordControl $view 'video-save'|Out-Null
    Wait-RecordControl $view 'video-mute' -Disabled|Out-Null
    if ((Read-RecordControls $view).ContainsKey('video-interruption')){throw 'unexpected interrupted movie'}
    $arrived=$clock.ElapsedMilliseconds
    Write-Record 'effect-clock.json' @{frequency=[Diagnostics.Stopwatch]::Frequency;trigger=$trigger;pid=$app.Id;
        preview=[Diagnostics.Stopwatch]::GetTimestamp()}
    if ($FinishPaused){
        Write-Record 'pause-tail.json' @{active_lower_ms=$beforePause-$started+$beforeTail-$resumed;
            active_upper_ms=$paused+$tailAck-$beforeResume;paused_lower_ms=$finish-$tailAck;
            paused_upper_ms=$arrived-$beforeTail}
    }
    Wait-RecorderHotkeys $true
    Wait-EffectRetirement @($toolbar,$plane,$content,$tools)
    Read-EffectMovie $view
    $script:stage='effects-discard'
    [Desktop]::Close($app.Id,$view)
    Invoke-PreviewDecision $view 'video-discard' $false
    Wait-Window $previewTitle -Closed
    Wait-EffectRetirement @($view,$pair.main,$pair.second)
    Assert-RecordReleased
    Confirm-EffectHost
    Stop-RecordCards
    Quit-FromPanel
    foreach ($key in $recordingHostKeys){Wait-KeyState $key $true}
    Wait-RecorderHotkeys $true
    Assert-ExternalBindings $bindings
    Write-Record 'result.json' @{status='passed';scope='dynamic recording ink';decoded=$true;
        video_published=$false;source='guarded synthetic rear HWND';system_clipboard=$false;audio=$false;
        ending_paused=[bool]$FinishPaused;dpi=$Dpi;language=$Language;fps=$FrameRate;
        host_keys_released=$recordingHostKeys.Count;record_keys_released=2;
        released_keys=$recordingHostKeys;external_keys_preserved=$externalBindings}
}

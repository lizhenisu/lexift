# Invoked only by host.ps1 -ReadOnlyScene. Never sample a monitor, snapshot
# a desktop HWND, publish a file, or inspect a real clipboard / history.
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.PictureTests

Add-Type -Path (Join-Path $PSScriptRoot '../picture-ui/Pin.cs')
Add-Type -Path (Join-Path $PSScriptRoot '../scrolling/Wheel.cs')
if ($SceneEnd -eq 'PreviewRetry') {Add-Type -Path (Join-Path $PSScriptRoot 'RecordingReadLock.cs')}

function Confirm-SceneBinary {
    $expected=[IO.Path]::Combine($root,'target','m14','bin',("host-"+$executableHash.Substring(0,12)+".exe"))
    if ($executable -ine $expected){throw 'use the hashed native-tests host under target/m14/bin'}
    $item=[IO.FileInfo]::new($executable)
    foreach ($part in $item,$item.Directory,$item.Directory.Parent,$item.Directory.Parent.Parent) {
        if (!$part.Exists -or ($part.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'linked recording binary'}
    }
}

function Confirm-SceneHost {
    Confirm-DisposableHost
    $expected=@('--test-profile',$identity,"--$Language",'--background','--test-ocr-source',$desktopSource.Argument)
    if (!$ReadOnlyScene -or $Audio -or $cards.HasExited -or $cards.Id -ne $desktopSource.Pid -or
        ($app.StartInfo.ArgumentList -join '|') -cne ($expected -join '|') -or
        $desktopSource.Argument -cne ((@($cards.Id)+@($desktopSource.Displays | ForEach-Object {[long]$_.Hwnd})) -join ',') -or
        [IO.Directory]::GetFileSystemEntries($exports).Count) {throw 'unexpected scene host'}
    foreach ($card in $desktopSource.Displays) {
        if (![Desktop]::Owned($cards.Id,$card.Hwnd) -or [Desktop]::GetDpiForWindow($card.Hwnd) -ne $card.Dpi) {
            throw 'synthetic source changed'
        }
    }
    Assert-ExternalBindings $bindings
}

function Wait-SceneRetirement([IntPtr[]]$Owners) {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    foreach ($owner in $Owners) {
        while ([Desktop]::Alive($app.Id,$owner)) {
            if ($app.HasExited -or $watch.ElapsedMilliseconds -gt 5500){throw 'scene owner not retired'}
            [Threading.Thread]::Sleep(22)
        }
    }
}

function Get-SceneWindow([string]$Title,[IntPtr[]]$Except=@()) {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        $found=@([Lexift.Recording.Host]::Windows($app.Id,$Title) | Where-Object {$_ -notin $Except})
        if ($app.HasExited -or $found.Count -gt 1){throw 'ambiguous scene owner'}
        if ($found.Count -eq 1){return $found[0]}
        [Threading.Thread]::Sleep(24)
    }while($watch.ElapsedMilliseconds -lt 4800)
    throw 'scene window unavailable'
}

function New-SceneImagePin([ValidateSet('hidden','through','ordinary')]$Kind) {
    $script:stage="scene-pin-$Kind"
    Confirm-SceneHost
    $before=@([Pin]::VisiblePins($app.Id,$sceneImageTitle))
    $card=$desktopSource.Current
    Set-CardBand show
    [Desktop]::Move(($card.X+152),($card.Y+142))
    if ([Source]::Free(1,83)){throw 'screenshot binding lost'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($cards.Id,$card.Hwnd,83,18)
    $capture=Wait-Region $Dpi $clock
    Wait-Controls $capture.main @('capture-rectangle')|Out-Null
    Set-CardBand behind
    Select-Block $capture 260 206 364 186
    # Native-test freeze is pinned to the two synthetic cards. Ctrl+T pins
    # this selection with pin_copy explicitly off in the throwaway profile.
    Send-Key $capture.main 84 17
    Wait-SceneRetirement @($capture.main,$capture.second)
    $owner=Get-SceneWindow $sceneImageTitle $before
    Wait-Controls $owner @('picture-stage')|Out-Null
    if (![Pin]::Passive($app.Id,$owner) -or ![Pin]::Topmost($app.Id,$owner) -or
        [Desktop]::GetDpiForWindow($owner) -ne $Dpi){throw 'wrong generated image role'}
    $box=[Desktop]::Client($app.Id,$owner)
    if ($box.Width -ne 364 -or $box.Height -ne 186){throw 'unexpected pin dimensions'}
    Set-TestFocus
    $x=$box.Left+104
    $y=$box.Top+88
    if ($Kind -eq 'ordinary') {
        # The ordinary topmost pin must cover the receiver's click, drag and
        # wheel coordinates. The original hit tests are kept in Test-RecordPointer.
        [Pin]::Across($app.Id,$owner,$source.Window,$x,$y,($card.X+212),($card.Y+168))
        $box=[Desktop]::Client($app.Id,$owner)
        if ($box.Left -gt $card.X+164 -or $box.Top -gt $card.Y+112 -or
            $box.Right -le $card.X+394 -or $box.Bottom -le $card.Y+182){throw 'receiver not beneath ordinary pin'}
    } else {
        [Pin]::Pointer($app.Id,$owner,$source.Window,$x,$y,'right')
        $popup=Wait-Window $sceneMenuTitle
        if ($Kind -eq 'hidden') {Invoke-Control $popup 'picture-menu-hide'}
        else {
            Invoke-Control $popup 'picture-menu-window'
            Invoke-Control $popup 'picture-menu-passthrough'
        }
        Wait-Window $sceneMenuTitle -Closed
        Wait-TestFocus
        if ($Kind -eq 'through'){Wait-Window 'Lexift Next' -Closed}
        if ([Desktop]::Owned($app.Id,$owner) -ne ($Kind -eq 'through') -or
            [Pin]::Transparent($app.Id,$owner) -ne ($Kind -eq 'through')){throw 'pin policy did not settle'}
    }
    return $owner
}

function New-SceneDesktopInk {
    $script:stage='scene-desktop-ink'
    Confirm-SceneHost
    $card=$desktopSource.Current
    Set-CardBand show
    [Desktop]::Move(($card.X+150),($card.Y+188))
    if ([Source]::Free(1,$bindings.annotation)){throw 'annotation binding lost'}
    [Desktop]::Key($cards.Id,$card.Hwnd,$bindings.annotation,18)
    $bar=Get-SceneWindow $sceneToolsTitle
    Wait-Controls $bar @('anno-rectangle','anno-pointer','anno-undo','anno-close')|Out-Null
    $main=[Desktop]::FindAtDpi($app.Id,$sceneInkTitle,$Dpi,[IntPtr]::Zero)
    $other=[Desktop]::FindExcept($app.Id,$sceneInkTitle,$main)
    if (![Desktop]::Owned($app.Id,$main) -or ![Desktop]::Owned($app.Id,$other) -or
        [Desktop]::GetDpiForWindow($other) -eq $Dpi -or [Desktop]::GetForegroundWindow() -ne $card.Hwnd){
        throw 'desktop annotation owners changed'
    }
    Invoke-Control $bar 'anno-rectangle'
    Wait-Controls $bar @('anno-rectangle') @('anno-rectangle')|Out-Null
    [Desktop]::Click($app.Id,$main,($card.X+128),($card.Y+310))
    [Threading.Thread]::Sleep(150)
    # Only the upper part of this rectangle is in the 640x360 source.
    [Desktop]::Drag($app.Id,$main,($card.X+160),($card.Y+315),245,126)
    Invoke-Control $bar 'anno-pointer'
    $tree=Wait-Controls $bar @('anno-undo','anno-pointer') @('anno-pointer')
    if (!$tree['anno-undo'].enabled){throw 'desktop document was empty'}
    return @($bar,$main,$other)
}

function Assert-ScenePins([string]$Phase,[ValidateSet('Original','Hidden','Borrowed')]$State,
        [IntPtr]$Toolbar=[IntPtr]::Zero) {
    $script:stage="scene-$Phase"
    [void][Desktop]::DwmFlush()
    $foreground=[Desktop]::GetForegroundWindow()
    foreach ($name in 'ordinary','through','hidden','text') {
        $entry=$sceneOwners[$name]
        $h=$entry.window
        $visible=$State -ne 'Hidden' -and $name -ne 'hidden'
        if (![Desktop]::Alive($app.Id,$h) -or $foreground -eq $h -or
            [Desktop]::Owned($app.Id,$h) -ne $visible -or
            [bool]([Source]::GetWindowLongW($h,-16) -band 0x10000000) -ne $visible){
            throw 'pin changed identity, focus or visibility'
        }
        $style=[Source]::GetWindowLongW($h,-20) -band 0x080c00a8
        $expected=$entry.style
        if ($visible -and $State -eq 'Borrowed'){
            $expected=$expected -bor 0x08080020
            if ([Lexift.Recording.Host]::Affinity($app.Id,$h) -ne 0){throw 'pin capture affinity changed'}
        }
        if ($style -ne $expected){throw 'pin input policy or band changed'}
        if ($visible -and !$entry.bounds.Equals([Desktop]::Client($app.Id,$h))){throw 'pin bounds changed'}
    }
    foreach ($h in $sceneInk) {
        if (![Desktop]::Alive($app.Id,$h) -or [Desktop]::Owned($app.Id,$h) -ne ($State -eq 'Original')){
            throw 'suspended desktop was replaced or activated'
        }
    }
    $imageCount=if ($State -eq 'Hidden'){0}else{2}
    $textCount=if ($State -eq 'Hidden'){0}else{1}
    if (@([Pin]::VisiblePins($app.Id,$sceneImageTitle)).Count -ne $imageCount -or
        @([Pin]::VisiblePins($app.Id,$sceneTextTitle)).Count -ne $textCount){throw 'unexpected pin window'}
    if ($State -eq 'Borrowed') {
        $plane=Find-InkHost 'record-boundary'
        $windows=@([Lexift.Recording.Host]::Windows($app.Id,$inkTitle))
        $ink=@($windows|Where-Object {$_ -ne $plane})
        if (![Desktop]::Owned($app.Id,$Toolbar) -or $windows.Count -ne 2 -or $ink.Count -ne 1 -or
            [Lexift.Recording.Host]::Affinity($app.Id,$Toolbar) -ne 17 -or
            [Lexift.Recording.Host]::Affinity($app.Id,$plane) -ne 17 -or
            [Lexift.Recording.Host]::Affinity($app.Id,$ink[0]) -ne 17 -or ![Pin]::Transparent($app.Id,$ink[0])){
            throw 'recording controls and content were not separated'
        }
        $bounds=[Desktop]::Client($app.Id,$ink[0])
        if (!$bounds.Equals([Desktop]::Client($app.Id,$plane)) -or
            $bounds.Left -ne $desktopSource.Current.X+8 -or $bounds.Top -ne $desktopSource.Current.Y+4 -or
            $bounds.Width -ne 640 -or $bounds.Height -ne 360){throw 'recording ink escaped the selected area'}
    }
    $record=@{phase=$Phase;state=$State;user_hidden=$true;owners=4;inactive=$true;original_band=$true}
    if ($State -eq 'Borrowed'){$record.ink_affinity=17}
    Write-Record 'scene.jsonl' $record
}

function Test-ScenePreparation($Capture) {
    Assert-ScenePins 'selection' 'Hidden'
    Confirm-SceneHost
    $original=Wait-Controls $Capture.main @('capture-size','anno-undo')
    if ($original['capture-size'].name -cne '640 × 360' -or $original['anno-undo'].enabled) {
        throw 'desktop marks became editable screenshot objects'
    }
    # The guarded recorder recognizes this fixed directory for session 1
    # only. Do not invoke Test-NoMediaRecovery, which takes a screen image.
    New-OwnedRoot (Join-Path $directory 'record-missing-media')
    $script:stage='scene-missing-media'
    Send-Key $Capture.main 71
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or ![Desktop]::Alive($app.Id,$Capture.main) -or
            $watch.ElapsedMilliseconds -gt 7500){throw 'failed scene was not restored'}
        [Threading.Thread]::Sleep(35)
        if ([Desktop]::GetForegroundWindow() -ne $Capture.main -or
            ![Desktop]::Owned($app.Id,$Capture.main)){continue}
        try {$tree=Read-Controls $Capture.main}
        catch [System.Windows.Automation.ElementNotAvailableException]{continue}
        catch {
            # The first foreground notification can precede the hide. Only
            # retry a read of the original, still-owned HWND. Never replay G.
            if ($_.Exception.Message -ne 'UIA target unavailable' -or
                ![Desktop]::Alive($app.Id,$Capture.main)){throw}
            continue
        }
        if ($tree.ContainsKey('capture-feedback') -and $tree['capture-feedback'].name -cin
            '录屏需要 Windows 媒体组件，请检查媒体功能包','Recording requires Windows media support. Check the Media Feature Pack.'){break}
    }while($true)
    $back=Wait-Controls $Capture.main @('capture-size','anno-undo')
    if ($back['capture-size'].name -cne '640 × 360' -or $back['anno-undo'].enabled -or
        [Desktop]::Find($app.Id,$recordTitle) -ne [IntPtr]::Zero){throw 'failed preparation changed selection'}
    Wait-RecorderHotkeys $true
    Assert-RecordReleased
    Assert-ScenePins 'preparation-failed' 'Hidden'
}

function Start-ScenePreview([IntPtr]$Toolbar) {
    Confirm-SceneHost
    Wait-RecordControl $Toolbar 'record-audio' '(无声|Silent)$'|Out-Null
    Invoke-RecordControl $Toolbar 'record-start'
    Wait-RecordControl $Toolbar 'record-pause' '暂停|Pause'|Out-Null
    Wait-RecorderHotkeys $false
    Assert-ScenePins 'running' 'Borrowed' $Toolbar
    [Threading.Thread]::Sleep(950)
    Invoke-RecordControl $Toolbar 'record-pause'
    Wait-RecordControl $Toolbar 'record-pause' '继续|Resume'|Out-Null
    Assert-ScenePins 'paused' 'Borrowed' $Toolbar
    Invoke-RecordControl $Toolbar 'record-pause'
    Wait-RecordControl $Toolbar 'record-pause' '暂停|Pause'|Out-Null
    Assert-ScenePins 'resumed' 'Borrowed' $Toolbar
    [Threading.Thread]::Sleep(910)
    $script:stage="scene-end-$SceneEnd"
    Confirm-SceneHost
    $block=$null
    try {
        switch ($SceneEnd) {
            'SourceClosed' {
                # Close only our synthetic rear HWND process, never a desktop,
                # endpoint or service. A new source cannot be registered.
                Stop-RecordCards
            }
            'PreviewRetry' {
                $candidate=Get-SyntheticSource
                [Lexift.Recording.Host]::Shortcut($app.Id,$Toolbar,$true)
                $block=[Lexift.Recording.RecordingReadLock]::new($directory,$candidate)
            }
            'Finish' {Invoke-RecordControl $Toolbar 'record-finish'}
        }
        $view=Wait-HostWindow $previewTitle 12000
        if ($SceneEnd -eq 'PreviewRetry') {
            Wait-RecordControl $view 'video-issue' '预览失败|Preview unavailable'|Out-Null
            Wait-RecordControl $view 'video-retry'|Out-Null
        }
        Wait-RecordControl $view 'video-save'|Out-Null
        Wait-RecorderHotkeys $true
        Wait-SceneRetirement @($Toolbar)
        Assert-ScenePins 'preview' 'Hidden'
    } finally {
        if ($null -ne $block){$block.Dispose()}
    }
    if ($SceneEnd -eq 'PreviewRetry') {
        Invoke-RecordControl $view 'video-retry'
        Wait-RecordControl $view 'video-play' '播放|Play'|Out-Null
        if ((Read-RecordControls $view).ContainsKey('video-issue')){throw 'failed preview did not recover'}
        Assert-ScenePins 'preview-retry' 'Hidden'
    }
    Wait-RecordControl $view 'video-play'|Out-Null
    Wait-RecordControl $view 'video-mute' -Disabled|Out-Null
    return $view
}

function Invoke-ReadOnlyRecordingScene {
    $script:stage='scene-guard'
    Confirm-SceneHost
    $zh=$Language -eq 'zh'
    $sceneImageTitle=if($zh){'Lexift Next · 图片贴图'}else{'Lexift Next · Image pin'}
    $sceneTextTitle=if($zh){'Lexift Next · 文字贴图'}else{'Lexift Next · Text pin'}
    $sceneMenuTitle=if($zh){'Lexift Next · 贴图菜单'}else{'Lexift Next · Pin menu'}
    $sceneToolsTitle=if($zh){'Lexift Next · 标注工具'}else{'Lexift Next · Annotation tools'}
    $sceneInkTitle=if($zh){'Lexift Next · 屏幕标注'}else{'Lexift Next · Screen annotations'}
    foreach ($title in $sceneImageTitle,$sceneTextTitle,$sceneMenuTitle,$sceneToolsTitle,$sceneInkTitle) {
        if ([Desktop]::Find($app.Id,$title) -ne [IntPtr]::Zero){throw 'nonempty scene profile'}
    }
    # Only the native-tests text context enables this panel command. It
    # comes from the controlled source in context/data/fixtures.rs.
    $script:stage='scene-pin-text'
    Set-TestFocus
    $panel=Open-HotPanel
    [Desktop]::Unicode($app.Id,$panel,'wztt')
    Invoke-Control $panel 'clipboard-pin.text'
    Wait-Window 'Lexift Next' -Closed
    $text=Get-SceneWindow $sceneTextTitle
    Wait-Controls $text @('picture-text-pin','picture-text-value')|Out-Null
    $sceneOwners=@{}
    foreach ($name in 'text','hidden','through','ordinary') {
        $h=if ($name -eq 'text'){$text}else{New-SceneImagePin $name}
        $bounds=if ($name -ne 'hidden'){[Desktop]::Client($app.Id,$h)}
        $style=[Source]::GetWindowLongW($h,-20) -band 0x080c00a8
        if (($style -band 0x40088) -ne 0x88 -or [Pin]::Passive($app.Id,$h) -ne ($name -ne 'text') -or
            [Pin]::Transparent($app.Id,$h) -ne ($name -eq 'through')){throw 'wrong original pin state'}
        $sceneOwners[$name]=@{window=$h;bounds=$bounds;style=$style}
    }
    $sceneInk=New-SceneDesktopInk
    if ($sceneInk.Count -ne 3){throw 'unexpected desktop ink group'}
    Assert-ScenePins 'initial' 'Original'
    $toolbar=Open-RecordToolbar
    Assert-ScenePins 'retry' 'Borrowed' $toolbar
    Wait-RecordControl $toolbar 'record-audio' '(无声|Silent)$'|Out-Null
    # Test-InkCancel calls the existing, PID-guarded receiver while recording.
    # Scope this option locally so the regular host flow remains unchanged.
    $PointerProbe=$true
    $toolbar=Test-InkCancel $toolbar
    Assert-ScenePins 'reopened' 'Borrowed' $toolbar
    Test-Delay $toolbar
    Assert-ScenePins 'countdown-cancel' 'Borrowed' $toolbar
    $view=Start-ScenePreview $toolbar
    $script:stage='scene-discard'
    [Desktop]::Close($app.Id,$view)
    Invoke-PreviewDecision $view 'video-discard' $false
    Wait-SceneRetirement @($view,$pair.main,$pair.second)
    Assert-RecordReleased
    if ([IO.Directory]::GetFileSystemEntries($exports).Count){throw 'scene trial published a file'}
    $restored=Get-SceneWindow $sceneToolsTitle
    $tree=Wait-Controls $restored @('anno-undo','anno-close')
    if ($restored -ne $sceneInk[0] -or !$tree['anno-undo'].enabled){throw 'original ink did not return'}
    Assert-ScenePins 'restored' 'Original'
    Invoke-Control $restored 'anno-close'
    Wait-SceneRetirement $sceneInk
    Stop-RecordCards
    Quit-FromPanel
    foreach($key in $recordingHostKeys){Wait-KeyState $key $true}
    Wait-RecorderHotkeys $true
    Assert-ExternalBindings $bindings
    Write-Record 'result.json' @{status='passed';scope='read-only recording scene';dpi=$Dpi;language=$Language;
        termination=$SceneEnd;source='guarded synthetic rear HWND';pins=4;video_published=$false;
        native_window_policy=$true;desktop_ink_pixels='not measured';monitor_composition='not covered'}
    Write-Host "Passed read-only scene $Language $Dpi $SceneEnd"
}

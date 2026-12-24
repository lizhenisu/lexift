using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Confirm-DelayedBinary {
    $expected=Join-Path $root ("target/m14/bin/host-"+$executableHash.Substring(0,12)+".exe")
    if (!$SlowPreview -or $executable -ine [IO.Path]::GetFullPath($expected)) {
        throw 'use the hashed native-tests host under target/m14/bin'
    }
    $file=[IO.FileInfo]::new($executable)
    foreach ($part in $file,$file.Directory,$file.Directory.Parent,$file.Directory.Parent.Parent) {
        if (!$part.Exists -or ($part.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'linked test host'
        }
    }
}

function Confirm-DelayedHosts {
    Confirm-DisposableHost
    $arguments=@('--test-profile',$identity,"--$Language",'--background','--test-ocr-source',$desktopSource.Argument)
    if (!$SlowPreview -or $Audio -or $cards.HasExited -or $cards.Id -ne $desktopSource.Pid -or
        ($app.StartInfo.ArgumentList -join '|') -cne ($arguments -join '|') -or
        $desktopSource.Argument -cne ((@($cards.Id)+@($desktopSource.Displays | ForEach-Object {[long]$_.Hwnd})) -join ',')) {
        throw 'uncontrolled preview source'
    }
    foreach ($card in $desktopSource.Displays) {
        if (![Desktop]::Owned($cards.Id,$card.Hwnd) -or [Desktop]::GetDpiForWindow($card.Hwnd) -ne $card.Dpi) {
            throw 'source identity'
        }
    }
    Assert-ExternalBindings $bindings
}

function Get-DelayedPath([ValidateSet('discard','resume')][string]$Phase,
    [ValidateSet('arm','held','cancelled','release','released','timeout')][string]$Key) {
    $folder=Join-Path $directory "preview-delay-$Phase"
    $info=[IO.DirectoryInfo]::new($folder)
    foreach ($part in $info,$info.Parent,$info.Parent.Parent,$info.Parent.Parent.Parent,$info.Parent.Parent.Parent.Parent) {
        if (!$part.Exists -or ($part.Attributes -band [IO.FileAttributes]::ReparsePoint)) {throw 'unsafe test folder'}
    }
    return Join-Path $folder "preview-delay-$Key"
}

function Set-DelayedMarker([string]$Phase,[ValidateSet('arm','release')][string]$Key) {
    $path=Get-DelayedPath $Phase $Key
    [IO.File]::Open($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None).Dispose()
}

function Wait-DelayedMarker([string]$Phase,[string]$Key,[int]$Limit=4000) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $path=Get-DelayedPath $Phase $Key
    while (![IO.File]::Exists($path)) {
        if ($app.HasExited -or $cards.HasExited -or $clock.ElapsedMilliseconds -gt $Limit) {throw 'preview handshake'}
        [Threading.Thread]::Sleep(20)
    }
    $file=[IO.FileInfo]::new($path)
    if ($file.Length -ne 0 -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) {throw 'invalid marker'}
}

function Confirm-DelayedMarkers([string]$Phase,[string[]]$Names) {
    $directoryPath=[IO.Path]::GetDirectoryName((Get-DelayedPath $Phase arm))
    $items=[IO.Directory]::GetFileSystemEntries($directoryPath)
    if ($items.Count -ne $Names.Count) {throw 'extra preview marker'}
    foreach ($name in $Names) {Wait-DelayedMarker $Phase $name 50}
}

function Get-DelayedTextHash([string]$Label) {
    return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($Label)))
}

function Get-DelayedFeedback([IntPtr]$Window,[switch]$FocusClose) {
    $label=if ($Language -ceq 'zh') {'预览尚未就绪，可以直接保存'} else {"Preview isn’t ready. You can still save."}
    $close=if ($Language -ceq 'zh') {'关闭录制提示'} else {'Dismiss recording notification'}
    Wait-RecordControl $Window 'record-preview-feedback-close' -Timeout 1600 | Out-Null
    Wait-RecordControl $Window 'video-save' -Timeout 1000 | Out-Null
    $buttons=Read-RecordControls $Window
    $message=$buttons['record-preview-feedback']
    $dismiss=$buttons['record-preview-feedback-close']
    if (!$message -or !$dismiss -or !$dismiss.enabled -or $message.name -cne $label -or $dismiss.name -cne $close -or
        $buttons.ContainsKey('video-issue') -or $buttons.ContainsKey('video-retry') -or
        [Desktop]::GetForegroundWindow() -ne $Window -or [Desktop]::GetDpiForWindow($Window) -ne $Dpi) {
        throw 'incorrect recording notification or focus'
    }
    $owner=[AutomationElement]::FromHandle($Window)
    $selector=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'record-preview-feedback-close')
    $target=$owner.FindFirst([TreeScope]::Descendants,$selector)
    if (!$target -or $target.Current.ProcessId -ne $app.Id -or $target.Current.HasKeyboardFocus -or
        $target.Current.ControlType -ne [ControlType]::Button) {throw 'notification stole keyboard focus'}
    if ($FocusClose) {
        # Move directly from the editor to the alert, avoiding unrelated tab
        # stops. Do not invoke the button. The next key is Space in the editor.
        if (!$target.Current.IsKeyboardFocusable -or !$target.Current.IsEnabled -or
            $owner.Current.ProcessId -ne $app.Id -or [Desktop]::GetForegroundWindow() -ne $Window) {
            throw 'unavailable recording notification action'
        }
        $target.SetFocus()
        $timer=[Diagnostics.Stopwatch]::StartNew()
        do {
            if ($timer.ElapsedMilliseconds -gt 1000 -or ![Desktop]::Owned($app.Id,$Window) -or
                [Desktop]::GetForegroundWindow() -ne $Window -or $target.Current.ProcessId -ne $app.Id) {
                throw 'notification failed to receive requested keyboard focus'
            }
            [Threading.Thread]::Sleep(20)
        } until ($target.Current.HasKeyboardFocus)
    }
    $client=[Desktop]::Client($app.Id,$Window)
    $boxes=@{}
    foreach ($key in 'body','close') {
        $item=if ($key -eq 'body') {$message} else {$dismiss}
        $x=$item.x-$client.Left
        $y=$item.y-$client.Top
        if ($x -lt 0 -or $y -lt 0 -or ($x+$item.width) -gt $client.Width -or
            ($y+$item.height) -gt $client.Height) {throw 'clipped feedback'}
        $boxes[$key]=@{x=$x;y=$y;width=$item.width;height=$item.height}
    }
    return @{text=Get-DelayedTextHash $message.name;dismiss=Get-DelayedTextHash $dismiss.name;
        boxes=$boxes;width=$client.Width;height=$client.Height}
}

function Confirm-DelayedFocus([IntPtr]$Window) {
    if (![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window) {
        throw 'preview lost foreground'
    }
    $items=Read-RecordControls $Window
    foreach ($name in 'record-preview-feedback','record-preview-feedback-close','video-issue','video-retry') {
        if ($items.ContainsKey($name)) {throw 'unexpected preview error or stale notification'}
    }
}

function Wait-DelayedPreview([string]$Phase,[IntPtr]$Toolbar,[Diagnostics.Stopwatch]$Clock) {
    $script:stage="preview-$Phase-hold"
    Wait-DelayedMarker $Phase held 6400
    $held=$Clock.ElapsedMilliseconds
    Confirm-DelayedMarkers $Phase @('arm','held')
    if ($Phase -ceq 'resume') {
        # Deliberately release session 1 after session 2 has a decoded image.
        # Its worker must already have acknowledged cancellation.
        Confirm-DelayedMarkers discard @('arm','held','cancelled')
        Set-DelayedMarker discard release
    }
    if (![Desktop]::Alive($app.Id,$Toolbar) -or [Desktop]::Find($app.Id,$previewTitle) -ne [IntPtr]::Zero) {
        throw 'premature preview'
    }
    $script:stage="preview-$Phase-timeout"
    $window=Wait-HostWindow $previewTitle 14000
    $elapsed=$Clock.ElapsedMilliseconds
    $script:noticeClock=[Diagnostics.Stopwatch]::StartNew()
    if ($elapsed -lt 8000 -or $elapsed -gt 16000 -or $held -ge $elapsed) {throw 'unexpected preview deadline'}
    Wait-RecorderHotkeys $true
    [Threading.Thread]::Sleep(300)
    $feedback=Get-DelayedFeedback $window
    Confirm-DelayedMarkers $Phase @('arm','held')
    if (![Desktop]::Alive($app.Id,$Toolbar)) {throw 'timeout retired the toolbar before presentation'}
    $overlap=$false
    if ([Desktop]::Owned($app.Id,$Toolbar)) {
        $toolbarBox=[Desktop]::Client($app.Id,$Toolbar)
        $previewBox=[Desktop]::Client($app.Id,$window)
        $overlap=$toolbarBox.Left -lt $previewBox.Right -and $toolbarBox.Right -gt $previewBox.Left -and
            $toolbarBox.Top -lt $previewBox.Bottom -and $toolbarBox.Bottom -gt $previewBox.Top
    }
    Write-Record 'review.jsonl' @{step='delayed-timeout';phase=$Phase;held_ms=$held;visible_ms=$elapsed;
        dpi=$Dpi;message=$feedback.text;dismiss=$feedback.dismiss;save_enabled=$true;foreground=$true;
        notice_focused=$false;decoder_error=$false;toolbar_intersects=$overlap;toolbar_alive=$true}
    return $window
}

function Confirm-DelayedSeparation([IntPtr]$Window,[IntPtr]$Toolbar) {
    Confirm-DelayedHosts
    Confirm-DelayedMarkers discard @('arm','held')
    if (![Desktop]::Alive($app.Id,$Toolbar) -or ![Desktop]::Owned($app.Id,$Window) -or
        [Desktop]::Find($app.Id,$previewTitle) -ne $Window -or [Desktop]::GetForegroundWindow() -ne $Window -or
        [Desktop]::GetDpiForWindow($Window) -ne $Dpi) {throw 'delayed preview owner changed'}
    $view=[Desktop]::Client($app.Id,$Window)
    if ([Desktop]::Owned($app.Id,$Toolbar) -and $view.Overlaps([Desktop]::Client($app.Id,$Toolbar))) {
        throw 'toolbar still covers the held preview'
    }
    Wait-RecordControl $Window 'video-save' -Timeout 600 | Out-Null
}

function Move-DelayedPreview([IntPtr]$Window,[IntPtr]$Toolbar) {
    Confirm-DelayedHosts
    if (![Desktop]::Alive($app.Id,$Toolbar) -or ![Desktop]::Owned($app.Id,$Window) -or
        [Desktop]::GetForegroundWindow() -ne $Window -or [Desktop]::GetDpiForWindow($Window) -ne $Dpi) {
        throw 'lost preview before placement'
    }
    $view=[Desktop]::Client($app.Id,$Window)
    $moved=$false
    if ([Desktop]::Owned($app.Id,$Toolbar)) {
        $barBox=[Desktop]::Client($app.Id,$Toolbar)
        if ($view.Overlaps($barBox)) {
            # Use a strictly smaller part of the actual work area on the same
            # monitor. Keep the original 960 x 760 DIP window and all guards.
            $screen=@($displays | Where-Object Dpi -eq $Dpi)
            if ($screen.Count -ne 1 -or !$screen[0].Work.Contains($view)) {throw 'unknown work area'}
            $actual=$screen[0]
            $space=[Desktop+Display]::new()
            $space.Dpi=$actual.Dpi
            $space.Primary=$actual.Primary
            $gap=$actual.Scale(24)
            foreach ($side in 'right','left','below','above') {
                $area=$actual.Work
                switch ($side) {
                    'right' {$area.Left=$barBox.Right+$gap}
                    'left' {$area.Right=$barBox.Left-$gap}
                    'below' {$area.Top=$barBox.Bottom+$gap}
                    'above' {$area.Bottom=$barBox.Top-$gap}
                }
                if ($area.Width -lt $actual.Scale(960) -or $area.Height -lt $actual.Scale(760) -or
                    !$actual.Work.Contains($area) -or $area.Overlaps($barBox)) {continue}
                $space.Work=$area
                [Desktop]::Place($app.Id,$Window,$space,960,760)
                $moved=$true
                break
            }
            if (!$moved) {throw 'insufficient unobstructed preview space'}
            [Threading.Thread]::Sleep(160)
            $now=[Desktop]::Client($app.Id,$Window)
            if (!$actual.Work.Contains($now) -or $now.Width -ne $view.Width -or $now.Height -ne $view.Height) {
                throw 'preview size or monitor changed during placement'
            }
        }
    }
    Confirm-DelayedSeparation $Window $Toolbar
    return $moved
}

function Test-DelayedManualClose([IntPtr]$Window,[IntPtr]$Toolbar) {
    $script:stage='preview-discard-notification'
    $moved=Move-DelayedPreview $Window $Toolbar
    $feedback=Get-DelayedFeedback $Window
    Save-Client $Window 'preview-delay-visible' | Out-Null
    Confirm-DelayedSeparation $Window $Toolbar
    $after=Get-DelayedFeedback $Window
    if ($feedback.text -cne $after.text -or $feedback.dismiss -cne $after.dismiss) {throw 'feedback changed'}
    Invoke-RecordControl $Window 'record-preview-feedback-close'
    $closed=[Diagnostics.Stopwatch]::StartNew()
    do {
        $status=Read-RecordControls $Window
        if ($closed.ElapsedMilliseconds -gt 1500) {throw 'notification remained after manual close'}
        if (!$status.ContainsKey('record-preview-feedback') -and !$status.ContainsKey('record-preview-feedback-close')) {
            break
        }
        [Threading.Thread]::Sleep(30)
    } while ($true)
    $elapsed=$closed.ElapsedMilliseconds
    $age=$noticeClock.ElapsedMilliseconds
    if ($age -ge 4500) {throw 'manual dismissal not separated from natural expiry'}
    Confirm-DelayedFocus $Window
    Confirm-DelayedSeparation $Window $Toolbar
    [Threading.Thread]::Sleep(200)
    Save-Client $Window 'preview-delay-cleared' | Out-Null
    Confirm-DelayedFocus $Window
    Confirm-DelayedSeparation $Window $Toolbar
    Write-Record 'review.jsonl' @{step='delayed-manual';phase='discard';moved=$moved;toolbar_separate=$true;
        held=$true;foreground=$true;dismissed=$true;save_enabled=$true;clear_ms=$elapsed;notice_ms=$age;
        message=$feedback.text;dismiss=$feedback.dismiss;width=$feedback.width;height=$feedback.height;
        boxes=$feedback.boxes}
}

function Test-DelayedDiscard {
    $script:stage='preview-isolation'
    Confirm-DelayedHosts
    foreach ($phase in 'discard','resume') {
        $path=Join-Path $directory "preview-delay-$phase"
        if (Test-Path -LiteralPath $path) {throw 'occupied preview proof'}
        New-OwnedRoot $path
        Set-DelayedMarker $phase arm
        Confirm-DelayedMarkers $phase @('arm')
    }
    $bar=Open-RecordToolbar
    Wait-RecordControl $bar 'record-audio' '(无声|Silent)$' | Out-Null
    Invoke-RecordControl $bar 'record-start'
    Wait-RecordControl $bar 'record-pause' '暂停|Pause' | Out-Null
    Wait-RecorderHotkeys $false
    [Threading.Thread]::Sleep(970)
    Wait-RecordControl $bar 'record-finish' | Out-Null
    $stop=[Diagnostics.Stopwatch]::StartNew()
    Invoke-RecordControl $bar 'record-finish'
    $window=Wait-DelayedPreview discard $bar $stop
    Test-DelayedManualClose $window $bar
    $script:stage='preview-discard-confirm'
    [Desktop]::Close($app.Id,$window)
    Wait-RecordControl $window 'video-discard' | Out-Null
    Confirm-DelayedMarkers discard @('arm','held')
    Invoke-PreviewDecision $window 'video-discard' $false
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Wait-DelayedMarker discard cancelled
    foreach ($owner in $window,$bar,$pair.main,$pair.second) {
        while ([Desktop]::Alive($app.Id,$owner)) {
            if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 5200) {throw 'discard did not retire'}
            [Threading.Thread]::Sleep(25)
        }
    }
    Assert-RecordReleased
    Wait-RecorderHotkeys $true
    if ([IO.Directory]::GetFileSystemEntries($exports).Length) {throw 'discard published'}
    Confirm-DelayedMarkers discard @('arm','held','cancelled')
    Confirm-DelayedMarkers resume @('arm')
    Write-Record 'review.jsonl' @{step='delayed-discard';retired=$true;cancelled=$true;published=$false}
    Confirm-DelayedHosts
}

function Resume-DelayedPreview([IntPtr]$Toolbar,[Diagnostics.Stopwatch]$Clock) {
    $window=Wait-DelayedPreview resume $Toolbar $Clock
    $script:stage='preview-delayed-release'
    Confirm-DelayedMarkers discard @('arm','held','cancelled','release')
    $feedback=Get-DelayedFeedback $window -FocusClose
    Confirm-DelayedMarkers resume @('arm','held')
    if (![Desktop]::Alive($app.Id,$Toolbar)) {throw 'premature toolbar retirement'}
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Set-DelayedMarker resume release
    Wait-DelayedMarker resume released
    # Tool windows can still be topmost before the first presentation.
    # Capture only when the genuine ready event has retired them and
    # Save-Client can verify the whole client before and after readback.
    $clearMs=$retiredMs=$noticeMs=$null
    $retries=0
    do {
        if (![Desktop]::Owned($app.Id,$window) -or [Desktop]::GetForegroundWindow() -ne $window) {
            throw 'lost resumed preview'
        }
        try { $status=Read-RecordControls $window }
        catch [ElementNotAvailableException] {
            # The disappearing status and close button can invalidate this
            # UIA walk. Take a fresh snapshot, never replay the release.
            if ($retries -ge 2 -or $timer.ElapsedMilliseconds -ge 2700 -or $app.HasExited -or
                [Desktop]::Find($app.Id,$previewTitle) -ne $window -or
                [Desktop]::GetForegroundWindow() -ne $window) {throw}
            $retries++
            Write-Record 'uia-retry.jsonl' @{stage=$stage;attempt=$retries;elapsed_ms=$timer.ElapsedMilliseconds}
            [Threading.Thread]::Sleep(16)
            continue
        }
        if ($status.ContainsKey('video-issue') -or $status.ContainsKey('video-retry')) {throw 'unexpected decode failure'}
        if ($null -eq $retiredMs -and ![Desktop]::Alive($app.Id,$Toolbar)) {$retiredMs=$timer.ElapsedMilliseconds}
        if ($null -eq $clearMs -and !$status.ContainsKey('record-preview-feedback') -and
            !$status.ContainsKey('record-preview-feedback-close')) {
            $clearMs=$timer.ElapsedMilliseconds
            $noticeMs=$noticeClock.ElapsedMilliseconds
        }
        if ($timer.ElapsedMilliseconds -gt 2700) {throw 'first presentation did not retire tools'}
        if ($null -ne $clearMs -and $null -ne $retiredMs) {break}
        [Threading.Thread]::Sleep(16)
    } while ($true)
    if ($clearMs -gt 1500 -or $noticeMs -ge 4500) {throw 'stale preview timeout notification'}
    [Threading.Thread]::Sleep(180)
    $script:stage='preview-delayed-image'
    Confirm-DelayedFocus $window
    Wait-RecordControl $window 'video-save' -Timeout 600 | Out-Null
    Save-Client $window 'preview-delay-resumed' | Out-Null
    Confirm-DelayedFocus $window
    Write-Record 'review.jsonl' @{step='delayed-release';phase='resume';stale_rejected=$true;released=$true;dismissed=$true;
        close_focused=$true;manual_close=$false;auto_withdrawn=$true;toolbar_held=$true;save_enabled=$true;
        clear_ms=$clearMs;notice_ms=$noticeMs;retired_ms=$retiredMs;
        foreground=$true;message=$feedback.text;dismiss=$feedback.dismiss;width=$feedback.width;height=$feedback.height;
        boxes=$feedback.boxes}
    return $window
}

function Confirm-DelayedRetirement {
    Confirm-DelayedHosts
    Assert-RecordReleased
    Confirm-DelayedMarkers discard @('arm','held','cancelled','release')
    Confirm-DelayedMarkers resume @('arm','held','release','released')
    if ([Desktop]::Find($app.Id,$previewTitle) -ne [IntPtr]::Zero) {throw 'preview survived save'}
    Write-Record 'review.jsonl' @{step='delayed-complete';stale_release=$false;retired=$true;remaining=0}
}

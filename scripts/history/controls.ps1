using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation
using namespace Lexift.HistoryTests
using namespace System.Windows.Automation

function Assert-HistoryRoot {
    if ($identity -cnotmatch '^h(en|zh)(96|120)-[a-f0-9]{32}$' -or
        $directory -cne (Join-Path $root "target/m3/profiles/$identity") -or
        [Lexift.Installation.Native]::Inspect($directory,$true) -cne $dirKey -or -not $dirKey -or
        [Lexift.Installation.Native]::Inspect((Join-Path $directory 'history-fixture'),$false) -cne $markerKey -or
        [IO.File]::ReadAllText((Join-Path $directory 'history-fixture')) -cne $kind) {throw 'unverified test profile'}
}

function New-HistoryData {
    param([string]$Name,[string]$Value)
    if ($Name -cnotin 'config.toml','history-fixture','history-target','context','clipboard.toml','history-release') { throw 'unexpected fixture' }
    if (-not $dirKey -or [Lexift.Installation.Native]::Inspect($directory,$true) -cne $dirKey) { throw 'substitution' }
    $stream=[IO.File]::Open((Join-Path $directory $Name),'CreateNew','Write','None')
    try { $bytes=[Text.Encoding]::UTF8.GetBytes($Value);$stream.Write($bytes,0,$bytes.Length) }
    finally{$stream.Dispose()}
}

# The writer may already have set the file length while its flush still
# owns a write handle. Read only after that handle is gone, with identity
# checked on the actual read handle. Only a sharing violation is transient.
function Read-HistoryEvidence([string]$Name) {
    $expected=switch ($Name) {
        'history-probe.bin' {5}
        'history-probed' {1}
        'history-samples-ready' {1}
        'history-review-ready' {1}
        'history-review-done' {1}
        'history-copy.sha256' {32}
        'history-paste.sha256' {32}
        default {throw 'invalid receipt name'}
    }
    Assert-HistoryRoot
    $file=Join-Path $directory $Name
    $id=[Lexift.Installation.Native]::Inspect($file,$false)
    if (!$id){throw 'receipt disappeared'}
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        try {
            $stream=[IO.File]::Open($file,'Open','Read','Read')
            break
        } catch {
            $cause=$_.Exception.GetBaseException()
            if ($cause -isnot [IO.IOException] -or ($cause.HResult -band 65535) -ne 32 -or
                $timer.ElapsedMilliseconds -gt 1200 -or $app.HasExited){throw}
            [Threading.Thread]::Sleep(16)
            Assert-HistoryRoot
        }
    }while($true)
    try {
        if ([Lexift.Installation.Native]::FileIdentity($stream.SafeFileHandle) -cne $id -or
            $stream.Length -ne $expected){throw 'receipt changed'}
        $bytes=[byte[]]::new($expected)
        $stream.ReadExactly($bytes,0,$bytes.Length)
        return ,$bytes
    } finally {$stream.Dispose()}
}

function Start-HistoryWindow {
    param([ValidateSet('settings','images','text','background')][string]$Page)
    $script:stage="$tag/launch-$Page"
    Assert-HistoryRoot
    if ($null -ne $app -or -not [Lexift.Background.Source]::Free(1,32) -or
        [Lexift.Background.Source]::Free(1,65) -eq $BusyAnnotation.IsPresent -or [Lexift.Installation.Native]::Hash($executable) -cne $hash) {
        throw 'launch guard failed'
    }
    $command=switch($Page){settings{'--history-settings'}images{'--image-history'}text{'--clipboard-history'}background{'--background'}}
    [Lexift.Appearance.Desktop]::Move(($display.Work.Left+[int]($display.Work.Width/2)),($display.Work.Top+[int]($display.Work.Height/2)))
    Set-TestFocus
    [Threading.Thread]::Sleep(100)
    Wait-TestFocus
    $options=@("--$locale",$command)
    if ($EditorOnly) {
        if (($Page -cne 'text' -and !($Page -ceq 'background' -and $scenario -ceq 'toolbar')) -or
            $source -isnot [Lexift.HistoryTests.Editor]) {throw 'unexpected editor mode'}
        foreach ($key in 49,83,84,88) {
            if (![Lexift.Background.Source]::Free(1,$key)){throw 'editor shortcut in use'}
        }
        $source.VerifyFocus()
        $options+=@('--test-selection-source',[string]$PID)
    }
    $script:app=New-Launch $options
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $ready=Join-Path $directory 'ready'
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 6600) { throw 'isolated process did not start' }
        [Threading.Thread]::Sleep(22)
    } until ([Lexift.Installation.Native]::Inspect($ready,$false) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    Wait-KeyState 32 $false
    # Only a profile bound to our dedicated editor registers the feature keys.
    Wait-KeyState 65 (!$EditorOnly -and !$BusyAnnotation)
    if ($EditorOnly){foreach($key in 49,83,84,88){Wait-KeyState $key $false}}
    if ($Page -eq 'background'){
        try {Wait-TestFocus} catch {
            $front=[Desktop]::GetForegroundWindow()
            Write-Record 'foreground.jsonl' @{test=$stage;none=($front -eq [IntPtr]::Zero);kind=[Lexift.Background.Source]::FocusKind();owned=[Desktop]::Alive($app.Id,$front);fixture=[Desktop]::Owned($PID,$source.Window);sameProcess=[Desktop]::Owned($PID,$front);settings=([Desktop]::Find($app.Id,$settingsTitle) -ne [IntPtr]::Zero);panel=([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero)}
            throw
        }
        return
    }
    $script:title=switch ($Page) {
        settings { $settingsTitle }
        images { if ($locale -eq 'zh') {'Lexift Next · 图片历史'} else {'Lexift Next · Image history'} }
        text { if ($locale -eq 'zh') {'Lexift Next · 剪贴板历史'} else {'Lexift Next · Clipboard history'} }
    }
    $script:passive=$Page -eq 'text'
    if ($passive) {
        $timer.Restart()
        do {
            if ($timer.ElapsedMilliseconds -gt 3000) { throw 'passive window not found' }
            $script:window=[Lexift.Appearance.Desktop]::Find($app.Id,$title)
            [Threading.Thread]::Sleep(30)
        } while ($window -eq [IntPtr]::Zero)
        Wait-TestFocus
    } else {
        $script:window=Wait-Window $title
    }
    if ($Page -ne 'settings') {
        $style=[Lexift.Background.Source]::GetWindowLongW($window,-20)
        if (($style -band 0x80) -eq 0 -or ($style -band 0x40000) -ne 0 -or
            ($passive -and ($style -band 0x08000000) -eq 0)) { throw 'wrong window class' }
    }
    if ([Lexift.Appearance.Desktop]::GetDpiForWindow($window) -ne $requestedDpi) {throw 'wrong launch display'}
    Write-Record 'checks.jsonl' @{test=$stage; passive=$passive; dpi=$requestedDpi; native_test=$true}
}

function Read-HistoryTree {
    $owner=if ($passive) {$source.Window} else {$window}
    if ([Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $owner -or -not [Lexift.Appearance.Desktop]::Owned($app.Id,$window)) {
        throw 'history focus changed'
    }
    $element=[AutomationElement]::FromHandle($window)
    if ($element.Current.ProcessId -ne $app.Id) { throw 'unexpected UI provider' }
    $request=$uiaCache.Activate()
    try { $nodes=$element.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition) }
    finally { $request.Dispose() }
    $map=@{}
    foreach ($node in $nodes) {
        $item=$node.Cached
        $id=$item.AutomationId
        if ($item.Name -cin '记录剪贴板文字','Record clipboard text' -and
            $item.ControlType -in [ControlType]::Button,[ControlType]::CheckBox) { $id='history-record' }
        if ($id -cnotmatch '^(?:history|clipboard|images)-[a-z0-9-]+$') {continue}
        if ($map.ContainsKey($id)) { throw 'non-unique UI identity' }
        $toggle=$node.GetCachedPropertyValue([TogglePattern]::ToggleStateProperty,$true)
        $selected=$node.GetCachedPropertyValue([SelectionItemPattern]::IsSelectedProperty,$true)
        $map[$id]=@{
            role=$item.ControlType; bounds=$item.BoundingRectangle; visible=(-not $item.IsOffscreen)
            name=$item.Name; enabled=$item.IsEnabled; focused=$item.HasKeyboardFocus
            checked=if ($toggle -is [ToggleState]) { $toggle -eq [ToggleState]::On } else {$null}
            selected=if ($selected -is [bool]) { $selected } else {$null}
        }
    }
    $script:observed=@($map.Keys|Sort-Object)
    return $map
}

function Wait-HistoryTree {
    param([string[]]$Present,[string[]]$Gone=@(),[string[]]$Enabled=@())
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) {throw 'history app exited'}
        try {
            $tree=Read-HistoryTree
            $ok=$true
            foreach ($id in $Present) {
                if (-not $tree.ContainsKey($id) -or $tree[$id].bounds.IsEmpty -or -not $tree[$id].visible) {$ok=$false}
            }
            foreach ($id in $Enabled) { if (-not $tree.ContainsKey($id) -or -not $tree[$id].enabled) { $ok=$false } }
            foreach ($id in $Gone) { if ($tree.ContainsKey($id)) { $ok=$false } }
            if ($ok) { return $tree }
        } catch [ElementNotAvailableException] { }
        [Threading.Thread]::Sleep(24)
    } while ($timer.ElapsedMilliseconds -lt 4800)
    throw 'UI state not observed'
}

function Click-History {
    param([string]$Id)
    $script:stage="$tag/click-$Id"
    if ($Id.EndsWith('-clear-confirm')) {
        # The accessibility tree appears before the dialog's slide-in ends.
        Wait-HistoryTree @($Id) | Out-Null
        [Threading.Thread]::Sleep(280)
    }
    $tree=Wait-HistoryTree @($Id) -Enabled @($Id)
    $bounds=$tree[$Id].bounds
    $client=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
    if ($bounds.Left -lt $client.Left -or $bounds.Top -lt $client.Top -or
        $bounds.Right -gt $client.Right+1 -or $bounds.Bottom -gt $client.Bottom+1) { throw 'target outside client' }
    [Lexift.Appearance.Desktop]::Click($app.Id,$window,[int]($bounds.Left+$bounds.Width/2),[int]($bounds.Top+$bounds.Height/2))
    [Threading.Thread]::Sleep(120)
}

function Save-HistoryView {
    param([string]$Name,[int]$PreviewWidth=0,[int]$PreviewHeight=0)
    $script:stage="$tag/view-$Name"
    Assert-HistoryRoot
    $ready=Join-Path $directory 'ready'
    if (-not [Lexift.Installation.Native]::Inspect($ready,$false) -or [IO.File]::ReadAllText($ready) -cne [string]$app.Id) {throw 'wrong pid'}
    # Virtualized rows can retire during a native resize. Reacquire only
    # under the same HWND and foreground checks as ordinary interactions.
    $tree=Wait-HistoryTree @()
    $frame=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
    if ([Lexift.Appearance.Desktop]::GetDpiForWindow($window) -ne $requestedDpi -or -not $display.Work.Contains($frame)) {
        throw 'unexpected display'
    }
    [Threading.Thread]::Sleep(155)
    $pixels=Save-Client $window "$tag-$Name"
    if ($PreviewWidth -or $PreviewHeight) {
        $area=$tree['images-preview'].bounds
        $fit=Measure-HistoryPreview $pixels ($area.Left-$frame.Left) ($area.Top-$frame.Top) `
            $area.Width $area.Height $PreviewWidth $PreviewHeight $requestedDpi $mode
        Write-Record 'checks.jsonl' @{test="$stage/fit";source=@($PreviewWidth,$PreviewHeight);fit=$fit}
    }
    Write-Record 'checks.jsonl' @{test=$stage; dpi=$requestedDpi; width=$frame.Width; height=$frame.Height}
}

function Stop-HistorySession {
    Quit-FromPanel
    Wait-KeyState 65 (!$BusyAnnotation)
    if ($EditorOnly){foreach($key in 49,83,84,88){Wait-KeyState $key $true}}
}

function Close-HistoryWindow {
    if ([Lexift.Appearance.Desktop]::Owned($app.Id,$window)) {
        [Lexift.Appearance.Desktop]::Close($app.Id,$window)
        Wait-Window $title -Closed
    }
    Stop-HistorySession
}

function Test-PassiveGeometry {
    $script:stage="$tag/passive-geometry"
    $frame=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
    [Lexift.HistoryTests.Passive]::Drag($app.Id,$window,$source.Window,($frame.Left+80),($frame.Top+22),42,36,$GeometryOnly.IsPresent)
    $rect=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
    if ([Math]::Abs($rect.Left-$frame.Left-42) -gt 3 -or [Math]::Abs($rect.Top-$frame.Top-36) -gt 3) {
        throw 'passive title drag'
    }
    $count=0
    foreach ($x in -1,0,1) {foreach ($y in -1,0,1) {
        if (-not $x -and -not $y) { continue }
        $px=if ($x -lt 0) {$rect.Left+3} elseif ($x -gt 0) {$rect.Right-3} else {$rect.Left+[int]($rect.Width/2)}
        $py=if ($y -lt 0) {$rect.Top+3} elseif ($y -gt 0) {$rect.Bottom-3} else {$rect.Top+[int]($rect.Height/2)}
        $dx=$x*12; $dy=$y*10
        [Lexift.HistoryTests.Passive]::Drag($app.Id,$window,$source.Window,$px,$py,$dx,$dy,$GeometryOnly.IsPresent)
        $after=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
        Write-Record 'checks.jsonl' @{test="$stage/edge"; direction=@($x,$y);
            width_change=($after.Width-$rect.Width); height_change=($after.Height-$rect.Height)}
        if ([Math]::Abs($after.Width-$rect.Width-[Math]::Abs($dx)) -gt 3 -or
            [Math]::Abs($after.Height-$rect.Height-[Math]::Abs($dy)) -gt 3) {throw 'passive tracking'}
        $rect=$after
        ++$count
    }}
    Wait-TestFocus
    Write-Record 'checks.jsonl' @{test=$stage; drag=$true; resize_directions=$count; stayed_passive=$true}
}

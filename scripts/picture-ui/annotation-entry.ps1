#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests
using namespace System.Windows.Automation

function Initialize-AnnotationImport {
    $script:decoder=Join-Path $PSScriptRoot 'pixels.py'
    $script:expected=python -I -B $decoder --check | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $expected.source -cne '6546da50d44be2566dd44bbd57f7de0dab710973b6d13fe98ed3c750c095f943') {
        throw 'independent image decoder failed'
    }
}

function Invoke-InkImageButton {
    param([ValidateSet('anno-open-image','anno-clipboard-pin')][string]$Id)
    Confirm-PictureFixture
    # Drawing a stroke can focus the active input plane. It must be that
    # original plane or the corresponding synthetic card, never a third HWND.
    $focus=[Desktop]::GetForegroundWindow()
    $drawing=$focus -eq $ink.main -and [Desktop]::Owned($app.Id,$ink.main)
    $card=$focus -eq $desktopSource.Foreground -and [Desktop]::Owned($desktopSource.Pid,$focus)
    Write-Record 'checks.jsonl' @{test=$stage;active_plane=$drawing;active_card=$card}
    if (![Desktop]::Owned($app.Id,$ink.bar) -or (!$drawing -and !$card)) {
        throw 'annotation image source lost'
    }
    $name=if($Id -eq 'anno-open-image'){
        if($zh){'打开图片…'}else{'Open image…'}
    }else{
        if($zh){'从剪贴板贴图'}else{'Pin from clipboard'}
    }
    # This case needs only these two additional IDs, scoped to the current
    # passive toolbar. Don't widen the allowlist of unrelated UIA harnesses.
    $hostNode=[AutomationElement]::FromHandle($ink.bar)
    if($hostNode.Current.ProcessId -ne $app.Id){throw 'annotation image source lost'}
    $query=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,$Id)
    $buttons=$hostNode.FindAll([TreeScope]::Descendants,$query)
    if ($buttons.Count -ne 1){throw 'annotation image button missing'}
    $button=$buttons[0].Current
    $area=$button.BoundingRectangle
    $client=[Desktop]::Client($app.Id,$ink.bar)
    if ($button.ControlType -ne [ControlType]::Button -or !$button.IsEnabled -or $button.IsOffscreen -or
        $button.Name -cne $name -or $area.IsEmpty -or $area.Width -lt $display.Scale(22) -or
        $area.Height -lt $display.Scale(22) -or $area.Left -lt $client.Left -or $area.Right -gt $client.Right -or
        $area.Top -lt $client.Top -or $area.Bottom -gt $client.Bottom) {throw 'annotation image button unusable'}
    [Desktop]::Click($app.Id,$ink.bar,($area.Left+$area.Width/2),($area.Top+$area.Height/2))
}

function Write-InkFocus([string]$Phase) {
    $h=[Desktop]::GetForegroundWindow()
    $role=if ($h -eq $desktopSource.Foreground){'source'}elseif ($h -eq $ink.bar){'tools'}
        elseif ($h -eq $ink.main){'main'}elseif ($h -eq $ink.second){'second'}
        elseif ($h -eq [IntPtr]::Zero){'none'}elseif ([Desktop]::Owned($app.Id,$h)){'other-owned'}else{'outside'}
    Write-Record 'focus.jsonl' @{stage=$stage;phase=$Phase;role=$role}
}

function Assert-InkImageStack {
    Confirm-PictureFixture
    if ((Wait-InkWindow $ink.title) -ne $ink.bar -or
        ![Desktop]::Owned($app.Id,$ink.main) -or ![Desktop]::Owned($app.Id,$ink.second)) {
        throw 'annotation image source lost'
    }
    foreach ($step in 'initial','undo','redo') {
        if ($step -ne 'initial') {
            $button=(Wait-Controls $ink.bar @("anno-$step"))["anno-$step"]
            $box=[Desktop]::Client($app.Id,$ink.bar)
            $hit=[Pin]::HitOwner($app.Id,$desktopSource.Pid,$ink.bar,
                ($box.Left+$button.x+$button.width/2),($box.Top+$button.y+$button.height/2))
            Write-Record 'checks.jsonl' @{test=$stage;step=$step;hit=$hit}
            if ($hit -cne 'pin') {throw 'pointer target changed'}
            Invoke-Control $ink.bar "anno-$step"
        }
        $watch=[Diagnostics.Stopwatch]::StartNew()
        do {
            $tree=Wait-Controls $ink.bar @('anno-undo','anno-redo','anno-pointer') @('anno-pointer')
            $undone=$step -eq 'undo'
            if ($tree['anno-undo'].enabled -ne $undone -and $tree['anno-redo'].enabled -eq $undone){break}
            if ($watch.ElapsedMilliseconds -gt 1400){throw 'annotation undo stack changed'}
            [Threading.Thread]::Sleep(32)
        } while($true)
        Write-InkFocus $step
        if ([Desktop]::GetForegroundWindow() -eq [IntPtr]::Zero) {
            # A transition between GUI threads can briefly have no owner.
            # Do not deliver another input or tolerate another foreground.
            $settling=[Diagnostics.Stopwatch]::StartNew()
            do {
                [Threading.Thread]::Sleep(18)
            }while([Desktop]::GetForegroundWindow() -eq [IntPtr]::Zero -and $settling.ElapsedMilliseconds -lt 600)
            Write-InkFocus "$step-settled"
        }
        if ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground) {throw 'annotation image source lost'}
    }
    Write-Record 'checks.jsonl' @{test=$stage;layers=2;undo=1;redo=1;pointer=$true;focus=$true}
}

function Assert-InkImageHistory([ValidateSet(0,1)][int]$Count) {
    Confirm-PictureFixture
    foreach ($name in 'history-fixture','copied.png','output.png','history-copy.png') {
        if ([Native]::Inspect((Join-Path $directory $name),$false)) {throw 'annotation changed output'}
    }
    $option=(Wait-Controls $ink.bar @('anno-capture-options'))['anno-capture-options']
    $bounds=[Desktop]::Client($app.Id,$ink.bar)
    $owner=[Pin]::HitOwner($app.Id,$desktopSource.Pid,$ink.bar,
        ($bounds.Left+$option.x+$option.width/2),($bounds.Top+$option.y+$option.height/2))
    Write-Record 'checks.jsonl' @{test=$stage;control='anno-capture-options';hit=$owner}
    if ($owner -ne 'pin'){throw 'pointer target changed'}
    Invoke-Control $ink.bar 'anno-capture-options'
    Invoke-Control $ink.bar 'anno-history'
    $title=if ($zh){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $history=Wait-Window $title
    Wait-InkHistoryLayer $history $true
    $tree=Wait-Controls $history @('images-title','images-close')
    $rows=@($tree.Keys | Where-Object {$_ -cmatch '^images-row-\d+$'})
    if ($tree.ContainsKey('images-error') -or $rows.Count -ne $Count -or
        ($Count -eq 0 -and ($tree.ContainsKey('images-clear') -or $tree.ContainsKey('images-preview')))) {
        throw 'annotation history mismatch'
    }
    Write-Record 'checks.jsonl' @{test=$stage;rows=$rows.Count;seeded=$false;clipboard=$false}
    if ($Count) {
        $label=if($zh){'导入图片'}else{'Imported image'}
        if (!$tree[$rows[0]].selected -or !$tree[$rows[0]].name.StartsWith("$label · 400 × 240 · ",[StringComparison]::Ordinal)){
            throw 'annotation history mismatch'
        }
        # Keep the source pin and the passive toolbar visible on their own
        # monitor. Only the already-populated history view moves across.
        $other=@($displays | Where-Object Dpi -ne $scale)
        if($other.Count -ne 1){throw 'annotation image source lost'}
        [Desktop]::Place($app.Id,$history,$other[0],800,600)
        [Threading.Thread]::Sleep(180)
        [void](Wait-Controls $history @('images-copy','images-preview'))
        Enable-PictureHistoryReceipt
        Invoke-Control $history 'images-copy'
        Assert-FixturePixels 'history-copy' 'source'
        Wait-Window 'Lexift Next' -Closed
    }
    Send-Key $history 27
    Wait-Window $title -Closed
    Assert-InkImageStack
}

function Select-InkRectangle {
    Confirm-PictureFixture
    Invoke-Control $ink.bar 'anno-rectangle'
    [void](Wait-Controls $ink.bar @('anno-rectangle','anno-undo') @('anno-rectangle'))
    [Threading.Thread]::Sleep(180)
}

function Measure-InkWhileEditing([IntPtr]$Window) {
    Confirm-PictureFixture
    [Threading.Thread]::Sleep(165)
    if ([Desktop]::GetForegroundWindow() -ne $Window) {throw 'annotation image source lost'}
    $visible=0
    foreach ($surface in $ink.bar,$ink.main,$ink.second) {
        if (![Desktop]::Alive($app.Id,$surface)) {throw 'annotation image source lost'}
        if ([Desktop]::Owned($app.Id,$surface)){++$visible}
    }
    $clickable=$false
    if ([Desktop]::Owned($app.Id,$ink.bar)) {
        $undo=(Wait-Controls $ink.bar @('anno-undo'))['anno-undo']
        $bounds=[Desktop]::Client($app.Id,$ink.bar)
        $hit=[Pin]::HitOwner($app.Id,$desktopSource.Pid,$ink.bar,
            ($bounds.Left+$undo.x+$undo.width/2),($bounds.Top+$undo.y+$undo.height/2))
        $clickable=$undo.enabled -and $hit -ceq 'pin'
    }
    $script:entryPaused=$visible -eq 0
    Write-Record 'checks.jsonl' @{test=$stage;retained=3;visible=$visible;undo_hit=$clickable;paused=$entryPaused}
}

function Test-InkPinMenu([IntPtr]$Window,[switch]$Edit) {
    Confirm-PictureFixture
    if (!$ink -or $desktopSource.Process.HasExited -or $desktopSource.Pid -ne $desktopSource.Process.Id -or
        ![Desktop]::Owned($app.Id,$ink.bar) -or $desktopSource.Foreground -ne [IntPtr]$desktopSource.Current.Hwnd) {
        throw 'annotation image source lost'
    }
    [void](Wait-Controls $ink.bar @('anno-pointer') @('anno-pointer'))
    $area=[Desktop]::Client($app.Id,$Window)
    [Pin]::RightFromCard($app.Id,$Window,$desktopSource.Process,$desktopSource.Foreground,($area.Left+82),($area.Top+74))
    $menu=Wait-Window $popupTitle
    $tree=Wait-Controls $menu @('picture-menu-edit','picture-menu-copy','picture-menu-save')
    foreach ($id in 'picture-menu-edit','picture-menu-copy','picture-menu-save') {
        if (!$tree[$id].enabled) {throw 'annotation pin not interactive'}
    }
    if ($Edit) {
        Invoke-Control $menu 'picture-menu-edit'
        Wait-Window $popupTitle -Closed
        [void](Wait-PictureReady $Window '400 × 240 px')
        [void](Wait-Controls $Window @('picture-stage','picture-done'))
        Measure-InkWhileEditing $Window
        Invoke-Control $Window 'picture-done'
        if ((Wait-ImagePin 400 240) -ne $Window){throw 'annotation pin replaced'}
    } else {
        Send-Key $menu 27
    }
    Wait-Window $popupTitle -Closed
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground) {
        if ($clock.ElapsedMilliseconds -gt 1650){
            $focused=[Desktop]::GetForegroundWindow()
            Write-Record 'checks.jsonl' @{test=$stage;edit=$Edit.IsPresent;focus=$false;
                pin_focused=$focused -eq $Window;owned=[Desktop]::Owned($app.Id,$focused);
                passive=[Pin]::Passive($app.Id,$Window);card=[Desktop]::Owned($desktopSource.Pid,$focused)}
            throw 'annotation image source lost'
        }
        [Threading.Thread]::Sleep(25)
    }
    Write-Record 'checks.jsonl' @{test=$stage;menu=$true;cancelled=!$Edit;focus=$true}
}

function Test-AnnotationImageEntry {
    $SceneProof=$false
    $script:entryPaused=$false
    $editorTitle=if($zh){'Lexift Next · 图片编辑器'}else{'Lexift Next · Image editor'}
    $suite=if($case -eq 'annotationReveal'){'importReveal'}else{'importEmpty'}
    Confirm-PictureFixture
    Wait-KeyState $annotationKey $false
    $seed=python -I -B $decoder $identity seed source | ConvertFrom-Json
    if ($LASTEXITCODE -or $seed.rgba -cne $expected.source) {throw 'fixture verification'}
    $ink=Open-DesktopInk $scale $annotationKey
    if ($case -eq 'annotationPin'){
        $cards=@($desktopSource.Displays | Where-Object Dpi -ne $scale)
        if ($cards.Count -ne 1){throw 'unexpected annotation fixture'}
        $fixture=Join-Path $root 'target/platform-check/release/examples/freeze.exe'
        [Pin]::LowerOtherCard($desktopSource.Process,$fixture,$desktopSource.Foreground,[IntPtr]$cards[0].Hwnd)
    }
    $script:stage="$tag/one-stroke"
    Add-DesktopInk $ink
    if ($case -eq 'annotationEdit') {
        $script:stage="$tag/pin-edit"
        Invoke-InkImageButton 'anno-clipboard-pin'
        $pin=Wait-ImagePin 400 240
        [void](Wait-Controls $pin @('picture-stage'))
        Test-InkPinMenu $pin -Edit
        $script:stage="$tag/pin-return"
        Assert-InkImageStack
        Close-DesktopInk $ink
        Stop-OcrSource $desktopSource
        Invoke-PinChoice @('close')
        Wait-Window $pinTitle -Closed
        Assert-FixturePixels 'fixture' 'source'
        return $true
    }
    if ($case -eq 'annotationPin') {
        $script:stage="$tag/open"
        Invoke-InkImageButton 'anno-open-image'
        $editor=Wait-Window $editorTitle
        $initial=Wait-PictureReady $editor '400 × 240 px'
        Measure-InkWhileEditing $editor
        if (![Pin]::Editor($app.Id,$editor) -or $initial['picture-undo'].enabled -or $initial['picture-redo'].enabled) {
            throw 'unexpected annotation import'
        }
        $other=@($displays | Where-Object Dpi -ne $scale)
        if ($other.Count -ne 1 -or [Desktop]::GetDpiForWindow($editor) -ne $scale){throw 'wrong annotation monitor'}
        [Desktop]::Place($app.Id,$editor,$other[0],928,600)
        [Threading.Thread]::Sleep(180)
        Invoke-Control $editor 'picture-rotate-right'
        [void](Wait-PictureReady $editor '240 × 400 px')
        $script:stage="$tag/cancel-close"
        [Desktop]::Close($app.Id,$editor)
        [void](Wait-Controls $editor @('picture-modal','picture-save-close'))
        Send-Key $editor 27
        Wait-Absent $editor @('picture-modal')
        $same=Wait-PictureReady $editor '240 × 400 px'
        if (!$same['picture-undo'].enabled -or $same['picture-redo'].enabled) {throw 'editor cancellation changed undo'}
        Send-Key $editor 90 17
        [void](Wait-PictureReady $editor '400 × 240 px')
        Send-Key $editor 89 17
        [void](Wait-PictureReady $editor '240 × 400 px')
        [Desktop]::Close($app.Id,$editor)
        $tree=Wait-Controls $editor @('picture-modal','picture-save-close')
        $discard=if ($tree.ContainsKey('picture-discard')){'picture-discard'}else{'dialog-ok'}
        Invoke-Control $editor $discard
        Wait-Window $editorTitle -Closed
        Assert-FixturePixels 'fixture' 'source'
        $script:stage="$tag/discarded"
        Assert-InkImageHistory 0
    }

    $script:stage="$tag/$suite"
    New-ImportFailureFixture
    if ($case -in 'annotationEmpty','annotationReveal') {
        [void](Wait-Controls $ink.bar @('anno-rectangle','anno-undo') @('anno-rectangle'))
    } else {Select-InkRectangle}
    $beforeEmpty=[Desktop]::GetForegroundWindow()
    Invoke-InkImageButton 'anno-clipboard-pin'
    $received=$false
    $restored=$false
    try {
        $tip=Wait-VisiblePin 'Lexift Next'
        $receipt=Wait-Controls $tip @('tip-status')
        $message=if ($case -eq 'annotationReveal'){
            if ($zh){'无法打开图片，请检查格式和文件。'}else{"Couldn’t open the image. Check the file and format."}
        } elseif ($zh){'剪贴板中没有图片。'}else{'No image in the clipboard.'}
        Write-InkFocus 'receipt'
        Write-Record 'checks.jsonl' @{test=$stage;message=($receipt['tip-status'].name -ceq $message)
            passive=[Pin]::Passive($app.Id,$tip);focus=([Desktop]::GetForegroundWindow() -eq $beforeEmpty)
            empty=([Desktop]::Find($app.Id,$pinTitle) -eq [IntPtr]::Zero)}
        if ($receipt['tip-status'].name -cne $message -or ![Pin]::Passive($app.Id,$tip) -or
            [Desktop]::GetForegroundWindow() -ne $beforeEmpty -or
            [Desktop]::Find($app.Id,$pinTitle) -ne [IntPtr]::Zero){throw 'annotation import failure not isolated'}
        $received=$true
        Wait-Window 'Lexift Next' -Closed
    } finally {
        if (!$app.HasExited -and [Desktop]::Owned($app.Id,$ink.bar)) {
            $tree=Wait-Controls $ink.bar @('anno-pointer','anno-rectangle','anno-undo')
            $restored=$tree['anno-rectangle'].selected -eq $true -and $tree['anno-pointer'].selected -ne $true
            Write-Record 'checks.jsonl' @{test=$stage;receipt=$received;draw_restored=$restored;
                pointer=$tree['anno-pointer'].selected;undo=$tree['anno-undo'].enabled}
        }
    }
    # Retain any failure above, then check that the original stroke remains
    # reversible and a fresh click on the same toolbar can still succeed.
    Assert-InkImageHistory 0

    $script:stage="$tag/retry"
    Restore-ImportFixture
    Select-InkRectangle
    Invoke-InkImageButton 'anno-clipboard-pin'
    $pin=Wait-ImagePin 400 240
    [void](Wait-Controls $pin @('picture-stage'))
    if ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground) {throw 'annotation image source lost'}
    Assert-PinEdges
    $script:stage="$tag/immediate-menu"
    Test-InkPinMenu $pin
    $script:stage="$tag/first-frame"
    Assert-InkImageHistory 1
    Close-DesktopInk $ink
    if ((Wait-ImagePin 400 240) -ne $pin){throw 'annotation pin replaced'}
    $bounds=[Desktop]::Client($app.Id,$pin)
    $hit=[Pin]::HitOwner($app.Id,$desktopSource.Pid,$pin,
        ($bounds.Left+$bounds.Width/2),($bounds.Top+$bounds.Height/2))
    Write-Record 'checks.jsonl' @{test=$stage;control='picture-stage';hit=$hit;
        source=([Desktop]::GetForegroundWindow() -eq $desktopSource.Foreground)}
    if ($hit -ne 'pin'){throw 'pin occluded'}
    Save-PictureFrame $pin 'pin' -Colors
    Stop-OcrSource $desktopSource
    $script:stage="$tag/pin-output"
    Invoke-PinChoice @('copy')
    Assert-FixturePixels 'copied' 'source'
    Wait-Window 'Lexift Next' -Closed
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
    Write-Record 'checks.jsonl' @{test=$stage;untouched_source=$true;copied=$true;clipboard=$false}
    return $restored
}

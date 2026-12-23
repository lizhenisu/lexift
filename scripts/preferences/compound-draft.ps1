using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Read-CompoundPage {
    switch ($compoundCase) {
        'translation' {
            return Wait-Services @('services-viewport','service-check','service-url',
                'service-header-native-5-name','service-apply') -Idle
        }
        'ocr' {return Wait-OcrIdle @('ocr-viewport','ocr-enabled','ocr-base-status','ocr-korean-status')}
        'capture' {
            return Wait-CaptureControls @('capture-viewport','capture-prefix','capture-prefix-example',
                'capture-prefix-save') @('capture-directory-name')
        }
    }
}

function Assert-CompoundDraft {
    $tree=Read-CompoundPage
    switch ($compoundCase) {
        'translation' {
            if ($tree['service-url'].value -cne $address -or !$tree['service-apply'].enabled -or
                $tree['service-header-native-5-name'].value -cne 'x-sample-5') {throw 'connection draft lost'}
        }
        'capture' {
            Assert-CompoundValue $settings 'capture-prefix' $draftPrefix
            if (!$tree['capture-prefix-save'].enabled) {throw 'inactive screenshot draft'}
        }
        'ocr' {
            if (!$tree['ocr-enabled'].checked) {throw 'OCR changed during navigation'}
        }
    }
    if ((Get-CompoundHash 'translation.toml') -cne $savedTranslation -or
        (Get-CompoundHash 'capture.toml') -cne $savedCapture) {throw 'draft unexpectedly saved'}
}

function Get-AnchorPosition {
    $tree=Read-CompoundPage
    $view=$tree[$viewport].bounds
    $item=$tree[$anchor].bounds
    if ($view.IsEmpty -or $view.Height -lt 105) {throw 'missing scrollable viewport'}
    if ($item.IsEmpty) {return $null}
    return [int][Math]::Round($item.Top-$view.Top)
}

function Move-CompoundPage([int]$Steps) {
    $view=(Read-CompoundPage)[$viewport].bounds
    if ($view.IsEmpty -or $view.Height -lt 105 -or $view.Width -lt 150) {throw 'scroll target unavailable'}
    $x=[int]($view.Left+38)
    $y=[int]($view.Bottom-28)
    for ($index=0;$index -lt 2;$index++) {
        [Desktop]::Wheel($app.Id,$settings,$x,$y,$Steps)
        [Threading.Thread]::Sleep(210)
    }
}

function Read-CompoundFrame([string]$Name,[int]$ExpectedDpi) {
    $script:stage="$compoundCase/frame/$Name"
    Assert-MainWindow $settings
    if ([Desktop]::GetDpiForWindow($settings) -ne $ExpectedDpi) {throw 'wrong DPI after placement'}
    $client=[Desktop]::Client($app.Id,$settings)
    # Trigger a real pointer transition, then wait for Kit's scroll thumb.
    [Desktop]::Move(($client.Left+18),($client.Top+40))
    [Threading.Thread]::Sleep(45)
    [Desktop]::Move(($client.Left+16),($client.Top+40))
    [Threading.Thread]::Sleep(2700)
    Assert-CompoundDraft
    $tree=Read-CompoundPage
    $layout=[ordered]@{}
    $focused=@()
    foreach ($id in ($tree.Keys|Sort-Object)) {
        $control=$tree[$id]
        $bounds=$control.bounds
        if ($control.focused) {$focused+=$id}
        if ($bounds.IsEmpty) {$layout[$id]=@('hidden',$control.focused,$control.enabled);continue}
        $layout[$id]=@(
            [int][Math]::Round($bounds.Left-$client.Left),[int][Math]::Round($bounds.Top-$client.Top),
            [int][Math]::Round($bounds.Width),[int][Math]::Round($bounds.Height),
            $control.focused,$control.enabled,$control.visible
        )
    }
    $nav=(Wait-Controls $settings @("nav-$compoundCase") @("nav-$compoundCase"))["nav-$compoundCase"]
    $layout['navigation']=@($nav.focused,$nav.selected,$nav.x,$nav.y)
    $position=Get-AnchorPosition
    Write-Record 'layout.jsonl' @{sample=$Name; page=$compoundCase; dpi=$ExpectedDpi; controls=$layout;
        focused=$focused; anchor=$anchor; position=$position}
    return @{pixels=(Save-Client $settings "$compoundCase-$Name"); layout=($layout|ConvertTo-Json -Depth 5 -Compress); position=$position}
}

function Compare-CompoundDraft {
    $script:stage="$compoundCase/scroll"
    $positive=$false
    $sizes=@(@(720,536),@(688,500))
    if ($compoundCase -eq 'capture') {
        # The short save form may fit at the default size. Stay above the
        # supported minimum and record the actual physical viewport as well.
        $sizes+=@(@(680,488),@(680,482))
    }
    foreach ($size in $sizes) {
        [Desktop]::Place($app.Id,$settings,$origin,$size[0],$size[1])
        [Threading.Thread]::Sleep(210)
        Move-CompoundPage 8
        $start=Get-AnchorPosition
        Move-CompoundPage -8
        $end=Get-AnchorPosition
        $controls=Read-CompoundPage
        $footer=$controls[$anchor]
        $view=$controls[$viewport].bounds
        $reachable=($footer.visible -and !$footer.bounds.IsEmpty -and $footer.bounds.Top -ge $view.Top-1 -and
            $footer.bounds.Bottom -le $view.Bottom+1)
        $positive=($reachable -and $null -ne $end -and ($null -eq $start -or $start -gt $end))
        $client=[Desktop]::Client($app.Id,$settings)
        Write-Record 'range.jsonl' @{page=$compoundCase; width=$size[0]; height=$size[1]; top=$start; bottom=$end
            client_width=$client.Width; client_height=$client.Height; dpi=[Desktop]::GetDpiForWindow($settings)
            scrolled=$positive; reached_footer=$reachable}
        if ($positive) {break}
    }
    if (!$reachable) {throw 'scroll did not reach the target control'}
    $baseline=Read-CompoundFrame 'before' $scale
    [Desktop]::MinimizeAndRestore($app.Id,$settings)
    $same=Read-CompoundFrame 'same' $scale
    [Desktop]::Place($app.Id,$settings,$other,$size[0],$size[1])
    [void](Read-CompoundFrame 'other' $other.Dpi)
    [Desktop]::MinimizeAndRestore($app.Id,$settings)
    [Desktop]::Place($app.Id,$settings,$origin,$size[0],$size[1])
    $back=Read-CompoundFrame 'back' $scale
    $differences=0
    foreach ($pair in @(@{name='same';data=$same},@{name='back';data=$back})) {
        $frame=$pair.data
        $changed=$baseline.pixels.ChangedPixels($frame.pixels)
        $equal=$baseline.layout -ceq $frame.layout
        Write-Record 'comparisons.jsonl' @{page=$compoundCase; phase=$pair.name; layout=$equal; changed=$changed
            total=($baseline.pixels.Width*$baseline.pixels.Height); before=$baseline.position; after=$frame.position}
        if (!$equal -or $changed -ne 0) {$differences++}
    }
    # Continue collecting keyboard/draft evidence after visual differences.
    return @{differences=$differences; scrolled=$positive}
}

function New-CompoundDraft {
    $script:stage="$compoundCase/draft"
    Invoke-Control $settings 'nav-shortcuts'
    New-Candidate $settings
    Assert-CompoundValue $settings 'shortcut-candidate' 'Alt+F8'
    Invoke-Control $settings "nav-$compoundCase"
    if ($compoundCase -eq 'translation') {
        Click-Service 'service-ollama'
        Enter-Service 'service-url' $address
        foreach ($i in 1..5) {
            Click-Service 'service-add-header'
            Enter-Service "service-header-native-$i-name" "x-sample-$i"
        }
        # A focused text caret would blink between the two samples.
        for ($i=0;$i -lt 4;$i++) {
            $tree=Read-CompoundPage
            $edits=@($tree.Keys | Where-Object {$_ -match '^(service-header-.+-(?:name|value)|service-url)$' -and $tree[$_].focused})
            if (!$edits.Count) {break}
            Send-Key $settings 9
        }
        if ($edits.Count) {throw 'cannot park keyboard focus outside the editor'}
    } elseif ($compoundCase -eq 'capture') {
        [void](Wait-CaptureControls @('capture-prefix') @('capture-directory-name'))
        Click-Capture 'capture-prefix'
        Send-Key $settings 65 17
        [Desktop]::Unicode($app.Id,$settings,$draftPrefix)
        Assert-CompoundValue $settings 'capture-prefix' $draftPrefix
        # A full-length draft with a real write denial creates the overflow
        # case without resizing below the supported minimum.
        $lease=[IO.File]::Open($captureFile,'Open','Read','Read')
        try {
            if ((Get-CompoundHash 'capture.toml') -cne $savedCapture){throw 'unexpected setup write'}
            Send-Key $settings 13
            [void](Wait-CaptureControls @('capture-error','capture-prefix-save') @('capture-retry') @('capture-prefix-save'))
            if ((Get-CompoundHash 'capture.toml') -cne $savedCapture){throw 'locked prefix saved'}
        } finally {$lease.Dispose()}
        Send-Key $settings 9
        if ((Read-CompoundPage)['capture-prefix'].focused) {throw 'prefix still owns the text caret'}
    }
    Assert-CompoundDraft
}

function Test-CompoundDraft([string]$Section) {
    Start-CompoundHost
    $window=$settings
    $draftPrefix='截图编辑与识别示例'*3+'截屏示范集'
    if ($Section -eq 'capture') {
        if ($draftPrefix.Length -ne 32){throw 'invalid controlled prefix'}
        $captureFile=Join-Path $directory 'capture.toml'
        if ([IO.File]::Exists($captureFile)) {throw 'unexpected initial capture config'}
        Invoke-Control $settings 'nav-capture'
        Click-Capture 'capture-pin-copy'
        $timer=[Diagnostics.Stopwatch]::StartNew()
        do {
            [Threading.Thread]::Sleep(30)
            if ($timer.ElapsedMilliseconds -gt 4000 -or $app.HasExited){throw 'setup write not completed'}
        } until ([IO.File]::Exists($captureFile) -and (Get-CompoundHash 'capture.toml') -ne 'absent')
        [void](Wait-CaptureControls @('capture-prefix') @('capture-error') @('capture-prefix'))
    }
    $address='http://127.0.0.1:65431/unsaved'
    $savedTranslation=Get-CompoundHash 'translation.toml'
    $savedCapture=Get-CompoundHash 'capture.toml'
    $viewport=if ($Section -eq 'translation') {'services-viewport'} else {"$Section-viewport"}
    $anchor=switch ($Section) {
        'translation' {'service-check'}
        'capture' {'capture-prefix-example'}
        'ocr' {'ocr-korean-status'}
    }
    New-CompoundDraft
    $review=Compare-CompoundDraft
    $script:stage="$Section/deep-link"
    $panel=Open-HotPanel 32 $settings
    Invoke-PanelCommand $panel 'guide' 'app.guide'
    Assert-MainWindow $settings
    [void](Wait-Controls $settings @('guide-key') @('nav-guide'))
    Test-CompoundPanelReturn
    Set-CompoundLanguage $(if ($locale -eq 'zh') {'en'} else {'zh'})
    Invoke-Control $settings "nav-$Section"
    Assert-CompoundDraft
    $before=Get-CompoundHash 'config.toml'
    if ($Section -eq 'translation') {
        Click-Service 'services-back'
        [void](Wait-Services @('service-dialog-approve','service-dialog-cancel'))
        [Threading.Thread]::Sleep(220)
        Send-Key $settings 27
        [void](Wait-Services @('service-url') -Absent @('service-dialog-approve'))
        Assert-CompoundDraft
    }
    $action=Get-CompoundText '放弃更改' 'Discard changes'
    foreach ($key in 13,27) {
        $script:stage="$Section/keep-$key"
        Send-Key $settings 115 18
        Wait-Dialog $settings $action
        Send-Key $settings 75 17
        [Threading.Thread]::Sleep(220)
        if ([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero) {throw 'Ctrl+K escaped the confirmation'}
        Wait-Dialog $settings $action
        Send-Key $settings $key
        Wait-Absent $settings @('dialog-ok','dialog-cancel')
        Assert-CompoundDraft
        if ((Get-CompoundHash 'config.toml') -cne $before) {throw 'dismissal saved an edit'}
    }
    Invoke-Control $settings 'nav-shortcuts'
    Assert-CompoundValue $settings 'shortcut-candidate' 'Alt+F8'
    Wait-KeyState 119 $true
    $script:stage="$Section/discard"
    Send-Key $settings 115 18
    Wait-Dialog $settings $action
    Invoke-Control $settings 'dialog-ok'
    Wait-Window $settingsTitle -Closed
    Set-TestFocus
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'settings' 'app.settings'
    $script:settings=Wait-Window $settingsTitle
    Invoke-Control $settings 'nav-shortcuts'
    [void](Wait-Controls $settings @('shortcut-record'))
    Wait-Absent $settings @('shortcut-candidate','shortcut-apply')
    Close-PreferenceProcess $settings
    if ((Get-CompoundHash 'config.toml') -cne $before -or
        (Get-CompoundHash 'translation.toml') -cne $savedTranslation -or
        (Get-CompoundHash 'capture.toml') -cne $savedCapture) {throw 'discard changed durable settings'}
    Write-Record 'checks.jsonl' @{test='compound-draft'; page=$Section; kept_enter=$true; kept_escape=$true
        shortcut_guarded=$true; explicit_discard=$true; unchanged=$true; visual_review=$review}
    if ($review.differences) {$script:stage="$Section/pixel-or-layout-difference";throw 'restoration changed the full client'}
    if (!$review.scrolled) {
        $script:stage="$Section/no-scroll-positive-control"
        Write-Record 'coverage.json' @{status='environment-not-covered'; precondition='measurable scroll range'; page=$Section}
        throw 'no measurable scroll range'
    }
}

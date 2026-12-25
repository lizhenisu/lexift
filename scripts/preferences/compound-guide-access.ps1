using namespace Lexift.Appearance
using namespace Lexift.Background

function Test-GuideSearch {
    # Follow the fallback advice, stopping at the command. Never invoke the
    # translator or copy text. The profile's only context is the empty marker.
    $script:stage="guideaccess/$locale/search"
    Send-Key $settings 75 17
    $panel=Wait-Window 'Lexift Next'
    $tree=Wait-Controls $panel @('panel-search','app.settings')
    if (!$tree['panel-search'].focused) {throw 'search does not have focus'}
    Assert-CompoundValue $panel 'panel-search' ''
    $command=Get-CompoundText '打开翻译窗口' 'Open translator'
    [Desktop]::Unicode($app.Id,$panel,$command)
    Assert-CompoundValue $panel 'panel-search' $command
    [void](Wait-Controls $panel @('translate.open') @('translate.open'))
    Send-Key $panel 27
    Assert-CompoundValue $panel 'panel-search' ''
    Send-Key $panel 27
    Assert-MainWindow $settings
    [void](Wait-Controls $settings @('guide-shortcuts') @('nav-guide'))
    Write-Record 'keys.jsonl' @{stage=$stage;ctrl_k=$true;match='translate.open';escaped_twice=$true}
}

function Test-GuidePages {
    param([string]$Step,[switch]$Failed,[switch]$Recovered,[switch]$Search,[switch]$Middle)
    $script:stage="guideaccess/$Step/top"
    $hash=Get-CompoundHash 'config.toml'
    Invoke-Control $settings 'nav-guide'
    [void](Wait-Controls $settings @('guide-access') @('nav-guide'))
    # At 824 DIP the sidebar already has its full labels, while the
    # content still stacks the two topics in a single column.
    $windowWidth=if ($Middle) {824} else {688}
    [Desktop]::Place($app.Id,$settings,$origin,$windowWidth,504)
    [Threading.Thread]::Sleep(210)
    $width=[Desktop]::Client($app.Id,$settings).Width
    $height=[Desktop]::Client($app.Id,$settings).Height
    $scale=[Desktop]::GetDpiForWindow($settings)
    if ($scale -ne $origin.Dpi -or $width -gt $windowWidth*$scale/96 -or $height -gt 504*$scale/96) {
        throw 'not the requested guide size'
    }
    if (($width -ge 768*$scale/96) -ne $Middle.IsPresent) {throw 'incorrect sidebar width'}
    $ids=@('guide-key','guide-shortcuts','guide-access')
    if ($Recovered) {$ids+='guide-tray'}
    $top=Wait-Controls $settings $ids @('nav-guide')
    Assert-GuideTop $top $locale -Failed:$Failed -Recovered:$Recovered
    foreach ($id in $ids) {
        if (!(Test-GuideBounds $top[$id] $width $height $scale)) {throw "clipped top control $id"}
    }
    if (Test-GuideBounds $top['guide-images'] $width $height $scale) {throw 'guide already fits'}
    Save-Client $settings "guide-$Step-top" | Out-Null
    if ($Search) {Test-GuideSearch}
    $script:stage="guideaccess/$Step/paging"
    $topics=@{}
    $seen=@{}
    $target=@('guide-translation','guide-key-translation','guide-ocr','guide-images')
    foreach ($id in $target) {
        if (Test-GuideBounds $top[$id] $width $height $scale) {
            $topics[$id]=$top[$id]
            $seen[$id]=0
        }
    }
    # Begin with keyboard focus on the only button. A paging gesture must
    # release it before Enter can act on a hidden row.
    Invoke-PreferenceKey $settings 'guide-shortcuts' 34
    for ($page=1; $page -le 8; $page++) {
        [Threading.Thread]::Sleep(130)
        $tree=Wait-Controls $settings @('nav-guide') @('nav-guide')
        if ($tree.ContainsKey('guide-shortcuts') -and $tree['guide-shortcuts'].focused) {
            throw 'button kept focus after paging'
        }
        foreach ($id in $target) {
            if (!$topics.ContainsKey($id) -and (Test-GuideBounds $tree[$id] $width $height $scale)) {
                $topics[$id]=$tree[$id]
                $seen[$id]=$page
                if ($id -ne 'guide-key-translation') {Save-Client $settings "$Step-$id" | Out-Null}
            }
        }
        if ($topics.ContainsKey('guide-images')) {break}
        if ($page -lt 8) {Send-Key $settings 34}
    }
    $help=Get-GuideHelp $locale -Blocked:(!$Recovered) -Tray:$Recovered -Narrow:(!$Middle)
    Assert-GuideHelp $topics $help
    if ([Math]::Abs($topics['guide-ocr'].x-$topics['guide-translation'].x) -gt 2) {
        throw 'expected a single column of guide topics'
    }
    $expected=Get-CompoundText '翻译选区' 'Translate selection'
    $expected+=' '+$(if ($Recovered) {'Alt+X'} else {Get-CompoundText '快捷键已被占用' 'Shortcut in use'})
    if (!$topics.ContainsKey('guide-key-translation') -or $topics['guide-key-translation'].role -cne 'ControlType.StatusBar' -or
        $topics['guide-key-translation'].name -cne $expected) {throw 'wrong or unreachable translation binding'}
    Send-Key $settings 13
    [void](Wait-Controls $settings @('guide-images') @('nav-guide'))
    for ($n=0;$n -lt $page;$n++) {Send-Key $settings 33}
    $returned=Wait-Controls $settings $ids @('nav-guide')
    Assert-GuideTop $returned $locale -Failed:$Failed -Recovered:$Recovered
    foreach ($id in $ids) {
        if ($returned[$id].y -ne $top[$id].y) {throw 'PageUp did not restore the original position'}
    }
    if ((Get-CompoundHash 'config.toml') -cne $hash -or (Get-CompoundHash 'translation.toml') -cne 'absent') {
        throw 'guide or search wrote preferences'
    }
    Write-Record 'guide-access.jsonl' @{step=$Step;language=$locale;dpi=$scale;width=$width;height=$height
        instructions=$help;translation=$expected;key=$top['guide-key'].name;access=$top['guide-access'].name
        tray=$top.ContainsKey('guide-tray');seen=$seen;down=$page;up=$n;hidden_button_released=$true;untouched=$true}
}

function Open-GuideManagement([int]$Key) {
    Invoke-PreferenceKey $settings 'guide-shortcuts' $Key
    [void](Wait-Controls $settings @('shortcut-current','shortcut-record') @('nav-shortcuts'))
    [Desktop]::Place($app.Id,$settings,$origin,928,660)
    [Threading.Thread]::Sleep(180)
    [void](Wait-Controls $settings @('tray-error','shortcut-retry') @('nav-shortcuts'))
    Write-Record 'keys.jsonl' @{stage=$stage;binding=$Key;opened='nav-shortcuts'}
}

function Test-CompoundGuideAccess {
    $script:stage='guideaccess/preflight'
    foreach ($vk in 88,119) {
        if (![Source]::Free(1,$vk)) {
            Write-Record 'coverage.json' @{status='environment-not-covered';precondition='test binding unavailable';key=$vk}
            throw "required synthetic binding unavailable ($vk)"
        }
    }
    $initial=$locale
    $blockTranslation=[Source]::new(1,88)
    try {
        Start-CompoundHost -RealKeys -NoTray
        Test-GuidePages 'unavailable' -Search
        Open-GuideManagement 13
        $script:stage='guideaccess/failed-rebind'
        $hash=Get-CompoundHash 'config.toml'
        New-Candidate $settings 119
        Assert-CompoundValue $settings 'shortcut-candidate' 'Alt+F8'
        $blockCandidate=[Source]::new(1,119)
        try {
            Invoke-Control $settings 'shortcut-apply'
            [void](Wait-Controls $settings @('shortcut-error','shortcut-candidate'))
            if ((Get-CompoundHash 'config.toml') -cne $hash) {throw 'failed binding persisted'}
            Test-ActualKey $settings 32
            Test-GuidePages 'retained' -Failed
            Set-CompoundLanguage $(if ($initial -eq 'zh') {'en'} else {'zh'})
            Test-GuidePages 'relabelled' -Failed -Search
            Open-GuideManagement 32
            [void](Wait-Controls $settings @('shortcut-error','shortcut-candidate'))
            Assert-CompoundValue $settings 'shortcut-candidate' 'Alt+F8'
            Test-ActualKey $settings 32
            Invoke-Control $settings 'shortcut-cancel'
            Wait-Absent $settings @('shortcut-candidate','shortcut-error')
            Test-GuidePages 'discarded'
            Open-GuideManagement 13
        } finally {$blockCandidate.Dispose()}
    } finally {$blockTranslation.Dispose()}
    $script:stage='guideaccess/retry'
    Wait-KeyState 119 $true
    Wait-KeyState 88 $true
    Invoke-Control $settings 'shortcut-retry'
    Wait-Absent $settings @('tray-error','shortcut-retry','shortcut-error')
    Invoke-Control $settings 'translate-shortcut-retry'
    # Free() briefly registers the chord. Observe the end of registration
    # first so our own probe cannot make the application's retry fail.
    Wait-Absent $settings @('translate-shortcut-retry','translate-shortcut-error')
    Wait-KeyState 88 $false
    Set-CompoundLanguage $initial
    Test-GuidePages 'recovered' -Recovered
    Test-GuidePages 'middle' -Recovered -Middle
    Test-ActualKey $settings 32
    Close-PreferenceProcess $settings
    foreach ($vk in 32,88,119) {Wait-KeyState $vk $true}
    Write-Record 'checks.jsonl' @{test='guideaccess';released=$true;physical=$true;retry=$true;retained_after_language=$true}
}

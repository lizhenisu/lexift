using namespace Lexift.Appearance
using namespace Lexift.Background

function Assert-CompoundGuide {
    param([string]$Step,[string]$TranslationKey,[switch]$Conflict,[switch]$Failed,[switch]$OcrOff)
    $script:stage="guide/$Step"
    $before=Get-CompoundHash 'config.toml'
    $tree=Read-Controls $settings
    if (!$tree['nav-guide'].selected) {Invoke-Control $settings 'nav-guide'}
    [void](Wait-Controls $settings @('guide-type','guide-key') @('nav-guide'))
    $client=[Desktop]::Client($app.Id,$settings)
    [Desktop]::Wheel($app.Id,$settings,($client.Right-122),($client.Bottom-125),-8)
    [Threading.Thread]::Sleep(230)
    $occupied=Get-CompoundText '快捷键已被占用' 'Shortcut in use'
    $old=Get-CompoundText '改键失败，原快捷键仍有效' 'Change failed. The previous shortcut still works.'
    $inactive=Get-CompoundText '先在文字识别中启用 OCR' 'Turn on OCR in Text recognition'
    $expected=@{
        translation=Get-CompoundText '翻译选区' 'Translate selection'
        ocr=Get-CompoundText '框选翻译' 'Translate screen region'
        capture=Get-CompoundText '截图' 'Take screenshot'
        annotation=Get-CompoundText '屏幕标注' 'Annotate screen'
        custom=Get-CompoundText '自定义截图' 'Custom screenshot'
    }
    $bindings=@{capture='Alt+S'; annotation='Alt+A'; custom='Alt+1'}
    foreach ($name in $bindings.Keys) {
        $expected[$name]+=' '+$(if ($availability[$name]) {$bindings[$name]} else {$occupied})
    }
    $expected.translation+=' '+$(if ($Conflict) {$occupied} elseif ($Failed) {"$TranslationKey $old"} else {$TranslationKey})
    $expected.ocr+=' '+$(if ($OcrOff) {$inactive} else {'Alt+T'})
    $ids=@($expected.Keys | ForEach-Object {"guide-key-$_"})
    $guide=Wait-Controls $settings ($ids+@('guide-translation','guide-ocr','guide-scroll','guide-images'))
    $instructions=Get-GuideHelp $locale -Blocked:$Conflict -Tray
    Assert-GuideHelp $guide $instructions
    foreach ($name in $expected.Keys) {
        if ($guide["guide-key-$name"].name -cne $expected[$name]) {throw "incorrect guide binding for $name"}
    }
    if ((Get-CompoundHash 'config.toml') -cne $before -or (Get-CompoundHash 'translation.toml') -ne 'absent') {
        throw 'guide changed preference files'
    }
    $packs=Join-Path $directory 'ocr'
    if ((Test-Path -LiteralPath $packs) -and @(Get-ChildItem -LiteralPath $packs -File -Recurse).Count) {
        throw 'guide started resource acquisition'
    }
    Save-Client $settings "guide-$Step" | Out-Null
    Write-Record 'guide.jsonl' @{step=$Step; language=$locale; dpi=[Desktop]::GetDpiForWindow($settings)
        labels=$expected; instructions=$instructions; occupied=[bool]$Conflict; restored=[bool]$Failed; ocr_disabled=[bool]$OcrOff
        untouched=$true; external_conflicts=@($availability.Keys|Where-Object {!$availability[$_]})}
    [Desktop]::Wheel($app.Id,$settings,($client.Right-122),($client.Bottom-125),8)
    [Threading.Thread]::Sleep(150)
}

function Set-CompoundOcr([bool]$Enabled) {
    Invoke-Control $settings 'nav-ocr'
    $tree=Wait-Controls $settings @('ocr-enabled') @('nav-ocr')
    if ($tree['ocr-enabled'].selected -ne (!$Enabled)) {throw 'unexpected preceding OCR state'}
    Invoke-Control $settings 'ocr-enabled'
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $off=[IO.File]::ReadAllText($configuration) -match '(?m)^ocr_enabled\s*=\s*false\s*$'
        $tree=Wait-Controls $settings @('ocr-enabled')
        if ($tree['ocr-enabled'].enabled -and $tree['ocr-enabled'].selected -eq $Enabled -and $off -ne $Enabled) {break}
        if ($clock.ElapsedMilliseconds -gt 4800) {throw 'OCR state not committed'}
        [Threading.Thread]::Sleep(30)
    } while ($true)
    # Disabled OCR still owns the registered shortcut to reach its settings.
    Wait-KeyState 84 $false
}

function Test-CompoundGuide {
    $script:stage='guide/preflight'
    foreach ($vk in 84,88,119) {
        if (![Source]::Free(1,$vk)) {
            Write-Record 'coverage.json' @{status='environment-not-covered'; precondition='test binding unavailable'; key=$vk}
            throw "required synthetic binding unavailable ($vk)"
        }
    }
    $otherKeys=@{capture=83; annotation=65; custom=49}
    $availability=@{}
    foreach ($name in $otherKeys.Keys) {$availability[$name]=[Source]::Free(1,$otherKeys[$name])}
    # Never send an externally owned key. Only the two temporary conflicts
    # below are controlled by this process and disposed by it.
    $holder=[Source]::new(1,88)
    try {
        Start-CompoundHost -RealKeys
        Wait-KeyState 84 $false
        Assert-CompoundGuide 'no-binding' '' -Conflict
    } finally {$holder.Dispose()}
    Wait-KeyState 88 $true
    $script:stage='guide/restore-registration'
    Invoke-Control $settings 'nav-shortcuts'
    Invoke-Control $settings 'translate-shortcut-retry'
    # Free() briefly registers the chord. Observe the end of registration
    # first so our own probe cannot make the application's retry fail.
    Wait-Absent $settings @('translate-shortcut-retry','translate-shortcut-error')
    Wait-KeyState 88 $false
    Assert-CompoundGuide 'restored' 'Alt+X'
    Set-CompoundOcr $false
    Assert-CompoundGuide 'disabled' 'Alt+X' -OcrOff
    $script:stage='guide/record-candidate'
    Invoke-Control $settings 'nav-shortcuts'
    Invoke-Control $settings 'translate-shortcut-record'
    [void](Wait-Controls $settings @('translate-shortcut-listening'))
    Send-Key $settings 119 18
    [void](Wait-Controls $settings @('translate-shortcut-candidate','translate-shortcut-apply'))
    Assert-CompoundValue $settings 'translate-shortcut-candidate' 'Alt+F8'
    Wait-KeyState 119 $true
    Assert-CompoundGuide 'unapplied' 'Alt+X' -OcrOff
    Set-CompoundLanguage $(if ($locale -eq 'zh') {'en'} else {'zh'})
    Assert-CompoundGuide 'translated-draft' 'Alt+X' -OcrOff
    Invoke-Control $settings 'nav-shortcuts'
    Assert-CompoundValue $settings 'translate-shortcut-candidate' 'Alt+F8'
    $before=Get-CompoundHash 'config.toml'
    $holder=[Source]::new(1,119)
    try {
        $script:stage='guide/rebind-conflict'
        Invoke-Control $settings 'translate-shortcut-apply'
        [void](Wait-Controls $settings @('translate-shortcut-candidate','translate-shortcut-error'))
        Wait-KeyState 88 $false
        if ((Get-CompoundHash 'config.toml') -cne $before) {throw 'conflict persisted'}
        Assert-CompoundGuide 'old-key' 'Alt+X' -Failed -OcrOff
    } finally {$holder.Dispose()}
    Wait-KeyState 119 $true
    Invoke-Control $settings 'nav-shortcuts'
    Invoke-Control $settings 'translate-shortcut-apply'
    Wait-TestValue '(?m)^translation_hotkey\s*=\s*"Alt\+F8"\s*$'
    Wait-Absent $settings @('translate-shortcut-candidate','translate-shortcut-error')
    Wait-KeyState 119 $false
    Wait-KeyState 88 $true
    Set-CompoundOcr $true
    Assert-CompoundGuide 'rebound' 'Alt+F8'
    $script:stage='guide/reopened'
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Set-TestFocus
    [Desktop]::Move(($other.Work.Left+40),($other.Work.Top+70))
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'guide' 'app.guide'
    $script:settings=Wait-Window $settingsTitle
    [Desktop]::Place($app.Id,$settings,$other,928,660)
    [void](Wait-Controls $settings @('guide-key') @('nav-guide'))
    Assert-CompoundGuide 'reopened' 'Alt+F8'
    Close-PreferenceProcess $settings
    foreach ($vk in 84,88,119) {Wait-KeyState $vk $true}
    foreach ($name in $otherKeys.Keys) {
        if ([Source]::Free(1,$otherKeys[$name]) -ne $availability[$name]) {throw 'entry ownership changed'}
    }
    Write-Record 'checks.jsonl' @{test='guide'; released=$true; physical=$true; independent_conflicts_preserved=$true}
}

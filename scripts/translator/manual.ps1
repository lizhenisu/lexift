using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Test-Manual {
    $n = Get-RequestCount
    Start-TranslatorTest 'm' '--translate'
    $w = Wait-Translator
    $script:stage = "$tag-manual"
    $tree = Wait-Controls $w @('translation-input','translation-output','translate-submit')
    if (-not $tree['translation-input'].focused -or $tree['translate-submit'].enabled -or $tree['copy-output'].enabled) { throw 'wrong empty state' }
    Save-Translation $w 'empty'
    if ((Get-RequestCount) -ne $n) {throw 'empty translation was submitted'}
    [Desktop]::Unicode($app.Id,$w,'Hello world')
    [Threading.Thread]::Sleep(90)
    Send-Key $w 13 17
    Assert-Request (++$n) 'Hello world'
    Wait-TranslationResult $w
    Save-Translation $w 'done'
    Assert-TranslationCopy $w 'source' 'Hello world'
    Assert-TranslationCopy $w 'output' '你好，世界。'
    $script:stage = "$tag-cancellation"
    Set-TranslationInput $w 'Delay'
    Send-Key $w 13 17
    Wait-Controls $w @('translation-pending') | Out-Null
    Assert-Request (++$n) 'Delay'
    Send-Key $w 13 17
    if ((Read-Controls $w)['copy-output'].enabled) { throw 'copy permitted before completion' }
    Save-Translation $w 'busy'
    Set-TranslationInput $w 'Ready'
    Wait-TranslationResult $w -Empty
    Invoke-Control $w 'translate-submit'
    Wait-TranslationResult $w
    Assert-Request (++$n) 'Ready'
    [Threading.Thread]::Sleep(1480)
    Assert-TranslationCopy $w 'output' '准备就绪'
    $script:stage = "$tag-cancel-key"
    Set-TranslationInput $w 'Delay'
    Send-Key $w 13 17
    Wait-Controls $w @('translation-pending') | Out-Null
    Assert-Request (++$n) 'Delay'
    Send-Key $w 27
    Wait-TranslationResult $w -Empty
    $script:stage = "$tag-rate-limit"
    Set-TranslationInput $w 'Quota'
    Send-Key $w 13 17
    $tree=Wait-Controls $w @('translation-error','translation-configure')
    Assert-Request (++$n) 'Quota' 429
    if ($tree['copy-output'].enabled) { throw 'copy enabled on error' }
    Save-Translation $w 'failure'
    $script:stage = "$tag-menu"
    Set-TranslationInput $w 'Welcome'
    Invoke-Control $w 'translation-into'
    Save-Translation $w 'menu'
    Send-Key $w 27
    [Threading.Thread]::Sleep(160)
    $tree=Wait-Controls $w @('translation-input')
    if (-not $tree['translation-input'].focused) { throw 'focus did not return from language menu' }
    if ((Get-RequestCount) -ne $n) { throw 'language menu triggered submission' }
    $script:stage = "$tag-long"
    Set-TranslationInput $w 'Long'
    Send-Key $w 13 17
    Wait-TranslationResult $w
    Assert-Request (++$n) 'Long'
    Save-Translation $w 'long'
    $h = [Desktop]::Client($app.Id,$w).Height
    if ($h -le $origin.Scale(410)) {throw 'translation failed to expand'}
    Set-TranslationInput $w 'Welcome'
    Send-Key $w 13 17
    Wait-TranslationResult $w
    Assert-Request (++$n) 'Welcome'
    Assert-TranslationCopy $w 'output' '欢迎'
    if ([Desktop]::Client($app.Id,$w).Height -ge $h) {throw 'translation failed to contract'}
    $script:stage = "$tag-pinned"
    Invoke-Control $w 'translator-pin'
    Wait-Controls $w @('translator-pin') @('translator-pin') | Out-Null
    Set-TestFocus
    [Threading.Thread]::Sleep(180)
    if (-not [Desktop]::Owned($app.Id,$w)) {throw 'pinned window dismissed'}
    [Desktop]::Move(($origin.Work.Left+90),($origin.Work.Top+130))
    $panel = Open-HotPanel
    Invoke-PanelCommand $panel 'translator' 'translate.open'
    $next = Wait-Translator -Except $w
    if (-not [Desktop]::Owned($app.Id,$w) -or $next -eq $w) { throw 'window identities collapsed' }
    Set-TranslationInput $next 'Delay'
    Send-Key $next 13 17
    Assert-Request (++$n) 'Delay'
    Invoke-Control $next 'translator-close'
    [Threading.Thread]::Sleep(250)
    if ([Desktop]::Owned($app.Id,$next)) {throw 'second window not closed'}
    Assert-TranslationCopy $w 'output' '欢迎'
    Invoke-Control $w 'translator-pin'
    Set-TestFocus
    Wait-Window $title -Closed
    $script:stage = "$tag-quit"
    Quit-FromPanel
    if ((Get-RequestCount) -ne $n) {throw 'unexpected resubmit'}
    if ($locale -eq 'zh' -and $scale -eq 96) {
        Start-TranslatorTest 'missing' '--translate' -NoKey
        $w=Wait-Translator
        Set-TranslationInput $w 'Ready'
        Send-Key $w 13 17
        Wait-Controls $w @('translation-configure','translation-error') | Out-Null
        Save-Translation $w 'missing'
        Invoke-Control $w 'translation-configure'
        $settings=Wait-Window $settingsTitle
        Wait-Controls $settings @('nav-translation') @('nav-translation') | Out-Null
        if ((Get-RequestCount) -ne $n) {throw 'network without credentials'}
        Close-PreferenceProcess $settings
    }
}

function Test-TranslatorPanel {
    Start-TranslatorTest 'p' '--background'
    $n = Get-RequestCount
    foreach ($scene in 'selection','text','stale') {
        $script:stage = "$tag-panel-$scene"
        Set-ContextScene $scene
        Set-TestFocus
        [Desktop]::Move(($origin.Work.Left+96),($origin.Work.Top+140))
        $panel=Open-HotPanel
        $prefix = if ($scene -eq 'selection') {'selection'} else {'clipboard'}
        $body = if ($scene -eq 'selection') {'SEL-7K3-ABCD'} else {'CLIP-8M4-ABCDEFGHI'}
        $answer = if ($scene -eq 'selection') {'选区内容'} else {'剪贴板内容'}
        Wait-Controls $panel @("$prefix-translate.text") | Out-Null
        [Threading.Thread]::Sleep(150)
        $tree = Wait-Controls $panel @("$prefix-translate.text")
        $box = $tree["$prefix-translate.text"]
        $bounds = [Desktop]::Client($app.Id,$panel)
        Write-Record 'checks.jsonl' @{stage=$stage; row=@($box.x,$box.y,$box.width,$box.height); client=@($bounds.Width,$bounds.Height)}
        Invoke-Control $panel "$prefix-translate.text"
        if ($scene -eq 'stale') {
            Wait-Controls $panel @('panel-feedback') | Out-Null
            if ((Get-RequestCount) -ne $n) {throw 'stale clipboard reached service'}
            Send-Key $panel 27
            Wait-Window 'Lexift Next' -Closed
            continue
        }
        $w = Wait-Translator -Passive
        Assert-Request (++$n) $body
        Wait-TranslationResult $w
        Wait-TestFocus
        Save-Translation $w "panel-$scene"
        Assert-TranslationCopy $w 'output' $answer
        Invoke-Control $w 'translator-close'
        Wait-Window $title -Closed
    }
    Quit-FromPanel
}

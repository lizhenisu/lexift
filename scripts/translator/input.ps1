using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Find-Candidate {
    param([IntPtr[]]$Before)
    return [ShellProbe]::Visible() | Where-Object {
        $_ -notin $Before -and [ShellProbe]::Shown($_) -and
        [ShellProbe]::ClassName($_) -match '^WeType\.NativeCandidate\.Direct2D|^Microsoft\.UI\.Content\.PopupWindowSite\.Bridge$|^IME_Candidate$'
    } | Select-Object -First 1
}

function Test-TranslatorIme {
    $ref=@{}
    foreach ($action in 'enter','space','escape') { $ref[$action] = Test-ReferenceEdit $origin $action }
    Start-TranslatorTest 'ime' '--translate'
    $n=Get-RequestCount
    $w=Wait-Translator
    if ([ShellProbe]::Language($w) -ne 0x804) { throw 'Chinese IME unavailable' }
    foreach ($action in 'enter','escape','space') {
        $script:stage="$tag-ime-$action"
        Invoke-Control $w 'translation-input'
        Send-Key $w 65 17
        Send-Key $w 8
        $before=[ShellProbe]::Visible()
        foreach ($key in 'SHEZHI'.ToCharArray()) {
            [ShellProbe]::Chord($w,$app.Id,[int]$key)
            [Threading.Thread]::Sleep(45)
        }
        [Threading.Thread]::Sleep(270)
        $candidate=Find-Candidate $before
        if ($null -eq $candidate -or [ShellProbe]::ClassName($candidate) -ne $ref[$action].provider) {throw 'wrong candidate provider'}
        $box = [ShellProbe]::Rect($candidate)
        $client = [Desktop]::Client($app.Id,$w)
        $aligned = $box.Left -ge $client.Left -and $box.Left -lt $client.Right -and $box.Top -ge $client.Top -and $box.Top -lt $client.Bottom -and
            $box.Right -le $origin.Work.Right -and $box.Bottom -le $origin.Work.Bottom
        $key=@{enter=13; space=32; escape=27}[$action]
        [ShellProbe]::Chord($w,$app.Id,$key)
        [Threading.Thread]::Sleep(250)
        if (-not $aligned -or [ShellProbe]::Shown($candidate) -or [Desktop]::GetForegroundWindow() -ne $w) { throw 'candidate dismissal or placement' }
        $tree = Wait-Controls $w @('translation-input','translate-submit')
        if ($action -eq 'escape') {
            if (-not $ref[$action].empty -or $tree['copy-source'].enabled -or $tree['translate-submit'].enabled) {throw 'composition not cleared'}
        } else {
            if ($ref[$action].chinese) { $expected = '设置' }
            elseif ($ref[$action].pinyin) { $expected = 'shezhi' }
            else { throw 'reference did not confirm fixture' }
            if ($action -eq 'space' -and $expected -ne '设置') { throw 'Chinese candidate did not commit' }
            Assert-TranslationCopy $w 'source' $expected
        }
        if ((Get-RequestCount) -ne $n) {throw 'unexpected request during composition'}
        Write-Record 'checks.jsonl' @{stage=$stage; dpi=$scale; matched_edit=$true; candidate_placed=$aligned}
    }
    Invoke-Control $w 'translation-input'
    Send-Key $w 13 17
    Assert-Request (++$n) '设置'
    Wait-TranslationResult $w
    Invoke-Control $w 'translator-close'
    Wait-Window $title -Closed
    Quit-FromPanel
}

function Choose-Language([IntPtr]$Window, [string]$Id, [string]$Name) {
    Invoke-Control $Window $Id
    [Threading.Thread]::Sleep(130)
    $client = [Desktop]::Client($app.Id,$Window)
    $owner = [AutomationElement]::FromHandle($Window)
    if ($owner.Current.ProcessId -ne $app.Id -or [Desktop]::GetForegroundWindow() -ne $Window) { throw 'language picker not foreground' }
    $condition = [PropertyCondition]::new([AutomationElement]::NameProperty,$Name)
    $picker = (Read-Controls $Window)[$Id]
    $x=[int]($client.Left+$picker.x+$picker.width/2)
    $y=[int]($client.Top+$picker.y+$picker.height+$origin.Scale(65))
    $rows = [Math]::Clamp([Math]::Floor((($client.Height*96.0/$scale)-126)/25.0),5.0,12.0)
    $menuBottom = $client.Top+$picker.y+$picker.height+$origin.Scale([int]($rows*25+13))
    for ($turn=0; $turn -lt 5; $turn++) {
        foreach ($item in $owner.FindAll([TreeScope]::Descendants,$condition)) {
            $rect=$item.Current.BoundingRectangle
            if ($rect.IsEmpty -or $item.Current.IsOffscreen -or $rect.Width -lt 8 -or $rect.Height -lt 10) {continue}
            if ($rect.Left -lt $client.Left -or $rect.Right -gt $client.Right -or $rect.Top -lt ($client.Top+$picker.y+$picker.height-2) -or $rect.Bottom -gt $menuBottom) {continue}
            $tx=[int]($rect.Left+$rect.Width/2)
            $ty=[int]($rect.Top+$rect.Height/2)
            [Desktop]::Move($tx,$ty)
            [Threading.Thread]::Sleep(110)
            $again=$item.Current.BoundingRectangle
            Write-Record 'picker.jsonl' @{stage=$stage; turn=$turn; area=@(($rect.Left-$client.Left),($rect.Top-$client.Top),$rect.Width,$rect.Height); active=($again -eq $rect)}
            if ($stage -match '-to-(1|10)$') { Save-Client $Window "$stage-hover" | Out-Null }
            if ($again -ne $rect) {continue}
            [Desktop]::Click($app.Id,$Window,$tx,$ty)
            [Threading.Thread]::Sleep(125)
            return
        }
        [Desktop]::Move($x,$y)
        [Threading.Thread]::Sleep(30)
        $direction=if ($Name -in 'Detect language','Simplified Chinese','自动检测','简体中文') {1}else{-1}
        [Lexift.Context.Wheel]::Turn($app.Id,$Window,$x,$y,$direction)
        [Threading.Thread]::Sleep(155)
    }
    throw 'language choice unavailable'
}

function Test-TranslatorLanguages {
    Start-TranslatorTest 'lang' '--translate'
    $w=Wait-Translator
    $n=Get-RequestCount
    Set-TranslationInput $w 'Welcome'
    $from=@('EN','ZH','JA','KO','DE','FR','ES','IT','PT','AUTO')
    $into=@('ZH-HANT','EN-US','EN-GB','JA','KO','DE','FR','ES','IT','PT-PT','PT-BR','ZH-HANS')
    $src = if ($locale -eq 'zh') {
        '英语','中文','日语','韩语','德语','法语','西班牙语','意大利语','葡萄牙语','自动检测'
    } else {'English','Chinese','Japanese','Korean','German','French','Spanish','Italian','Portuguese','Detect language'}
    $to = if ($locale -eq 'zh') {
        '繁体中文','英语（美国）','英语（英国）','日语','韩语','德语','法语','西班牙语','意大利语','葡萄牙语（葡萄牙）','葡萄牙语（巴西）','简体中文'
    } else {'Traditional Chinese','English (US)','English (UK)','Japanese','Korean','German','French','Spanish','Italian','Portuguese (Portugal)','Portuguese (Brazil)','Simplified Chinese'}
    $config=Join-Path $directory 'translation.toml'
    $hash=(Get-FileHash -LiteralPath $config).Hash
    for ($index=0; $index -lt $from.Count; ++$index) {
        $script:stage="$tag-from-$index"
        Choose-Language $w 'translation-from' $src[$index]
        Assert-Request (++$n) 'Welcome' 200 'ZH-HANS' $from[$index]
        Wait-TranslationResult $w
    }
    for ($index=0; $index -lt $into.Count; ++$index) {
        $script:stage="$tag-to-$index"
        Choose-Language $w 'translation-into' $to[$index]
        Assert-Request (++$n) 'Welcome' 200 $into[$index]
        Wait-TranslationResult $w
    }
    if ((Get-FileHash -LiteralPath $config).Hash -ne $hash) {throw 'window language changed global settings'}
    Invoke-Control $w 'translator-close'
    Wait-Window $title -Closed
    Quit-FromPanel
}

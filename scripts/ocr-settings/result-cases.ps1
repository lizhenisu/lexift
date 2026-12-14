using namespace Lexift.Appearance
using namespace Lexift.Background

function Start-ResultCase {
    $script:stage="$tag/launch"
    if ($null -ne $app -or -not [Source]::Free(1,32)) { throw 'test launcher unavailable' }
    if ((Get-FileHash -LiteralPath $executable).Hash -cne $hash) { throw 'native-tests build changed' }
    Set-TestProfile "r$locale$requestedDpi"
    if (Test-Path -LiteralPath $directory) { throw 'fresh test profile required' }
    New-Item -ItemType Directory -Path $directory | Out-Null
    Assert-OcrPath $directory (Join-Path $root 'target/m3/profiles') -Directory
    $language=if ($locale -eq 'zh') { 'zh-CN' } else { 'en' }
    $mode=if (($requestedDpi -eq 96) -eq ($locale -eq 'en')) { 'light' } else { 'dark' }
    [IO.File]::WriteAllText($configuration, @"
version = 1
language = "$language"
theme = "$mode"
accent = "lavender"
hotkey = "Alt+Space"
first_tip_shown = true
show_recent = true
recent_limit = 5
"@)
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    Set-TestFocus
    [Desktop]::Move(($origin.Work.Left+[int]($origin.Work.Width/2)),($origin.Work.Top+[int]($origin.Work.Height/2)))
    $script:app=New-Launch @("--$locale",'--test-ocr-result',$scene)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $ready=Join-Path $directory 'ready'
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 5800) { throw 'isolated handshake' }
        [Threading.Thread]::Sleep(25)
    } until ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    Wait-KeyState 32 $false
    $script:resultTitle=if ($scene -eq 'busy') {
        if ($locale -eq 'zh') { 'Lexift Next · 正在识别' } else { 'Lexift Next · Recognizing text' }
    } elseif ($locale -eq 'zh') { 'Lexift Next · 识别结果' } else { 'Lexift Next · Recognized text' }
    $script:resultWindow=Wait-ResultWindow
    $style=[Source]::GetWindowLongW($resultWindow,-20)
    if (($style -band 0x80) -eq 0 -or ($style -band 0x40000) -ne 0) { throw 'result taskbar style' }
    $script:stage="$tag/passive"
    if ([Desktop]::GetForegroundWindow() -ne $source.Window) {throw 'result stole focus'}
    if ([IO.File]::Exists((Join-Path $directory 'ocr-copy.sha256'))) {throw 'unrequested copy'}
    if ([Desktop]::Find($app.Id,$translationTitle) -ne [IntPtr]::Zero) { throw 'unrequested translation' }
    Write-Record 'checks.jsonl' @{test='passive'; case=$tag; role='tool'; source_preserved=$true; automatic_copy=$false; automatic_translation=$false}
}

function Assert-ReadyLayout {
    $tree=Wait-ResultControls @('ocr-text','ocr-copy-all','ocr-translate','ocr-close','ocr-settings')
    $body=$tree['ocr-text'].bounds
    $copy=$tree['ocr-copy-all'].bounds
    $translate=$tree['ocr-translate'].bounds
    if ($body.Bottom -gt $copy.Top+1 -or $copy.Right -gt $translate.Left -or
        $body.Height -lt 56 -or $body.Width -lt 220) { throw 'unusable result layout' }
}

function Test-ReadyResult {
    Assert-ReadyLayout
    Save-Result 'passive'
    Invoke-ResultControl 'ocr-text'
    $script:stage="$tag/first-click"
    if ([Desktop]::GetForegroundWindow() -ne $resultWindow) { throw 'result did not accept first click' }
    Send-Key $resultWindow 65 17
    Test-ResultCopy $sample
    Select-ResultPrefix 17
    Test-ResultCopy $sample.Substring(0,17)
    Send-Key $resultWindow 9
    $tree=Wait-ResultControls @('ocr-copy-all')
    if (-not $tree['ocr-copy-all'].focus) {throw 'Tab did not reach copy all'}
    Test-ResultCopy $sample 'enter'
    $body=(Wait-ResultControls @('ocr-text'))['ocr-text'].bounds
    $script:stage="$tag/drag-selection"
    $start=[int]$body.Left+1
    $height=[int]$body.Top+$origin.Scale(13)
    [Desktop]::Drag($app.Id,$resultWindow,$start,$height,$origin.Scale(190),0)
    Wait-ResultControls @('ocr-copy-selection') | Out-Null
    Test-ResultCopy "Morning light" 'ocr-copy-selection'
    Save-Result 'selection'
    $script:stage="$tag/move"
    $before=[Desktop]::Client($app.Id,$resultWindow)
    $left=$before.Left+$origin.Scale(110)
    $top=$before.Top+$origin.Scale(23)
    $dx=if ($before.Left-120 -gt $origin.Work.Left) {-110} else {110}
    [Desktop]::Drag($app.Id,$resultWindow,$left,$top,$dx,0)
    $moved=[Desktop]::Client($app.Id,$resultWindow)
    if ([Math]::Abs($moved.Left-$before.Left) -lt 72) { throw 'title drag' }
    $script:stage="$tag/resize"
    [Desktop]::Drag($app.Id,$resultWindow,($moved.Right-4),($moved.Bottom-4),66,54)
    $after=[Desktop]::Client($app.Id,$resultWindow)
    if ($after.Width -lt $before.Width+32 -or $after.Height -lt $before.Height+22) { throw 'resize grip' }
    Assert-ReadyLayout
    if ([Desktop]::Find($app.Id,$translationTitle) -ne [IntPtr]::Zero) { throw 'translation before user request' }
    Invoke-ResultControl 'ocr-translate'
    $script:stage="$tag/translate"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $translate=[Desktop]::Find($app.Id,$translationTitle)
        if ($translate -ne [IntPtr]::Zero) { break }
        [Threading.Thread]::Sleep(30)
    } while ($timer.ElapsedMilliseconds -lt 4200)
    if ($translate -eq [IntPtr]::Zero) {throw 'requested translation did not appear'}
    $tree=Wait-Controls $translate @('translation-error','translation-configure','translation-input')
    if ($tree['translation-error'].name -cnotin 'Set an API key first.','请先设置 API 密钥。') {throw 'expected isolated missing key'}
    Write-Record 'checks.jsonl' @{test='explicit-translate'; case=$tag; missing_key_visible=$true}
    Invoke-Control $translate 'translator-close'
    Wait-Window $translationTitle -Closed
    if ([Desktop]::Owned($app.Id,$resultWindow)) { Invoke-ResultControl 'ocr-close' }
}

function Test-LongResult {
    Assert-ReadyLayout
    Save-Result 'long'
    Invoke-ResultControl 'ocr-text'
    $script:stage="$tag/long"
    $client=[Desktop]::Client($app.Id,$resultWindow)
    if ($client.Height -lt $origin.Scale(480)) { throw 'long result did not expand' }
    [Lexift.OcrTests.Navigation]::Press($app.Id,$resultWindow,35,17)
    [Lexift.OcrTests.Navigation]::Press($app.Id,$resultWindow,37,16)
    [Lexift.OcrTests.Navigation]::Press($app.Id,$resultWindow,37,16)
    Wait-ResultControls @('ocr-copy-selection') | Out-Null
    Test-ResultCopy '햇살'
    Save-Result 'last'
    Send-Key $resultWindow 65 17
    Test-ResultCopy ((1..80 | ForEach-Object {$sample}) -join [char]10)
    Send-Key $resultWindow 27
}

function Test-FailedResult {
    $tree=Wait-ResultControls @('ocr-retry','ocr-error') @('ocr-copy-all','ocr-translate')
    if ($tree['ocr-error'].name -cnotin 'No text found. Select an area with clearer text.','未识别到文字，请选择文字更清晰的区域。') {
        throw 'unknown failure text'
    }
    Save-Result 'failure'
    Invoke-ResultControl 'ocr-retry'
    Wait-ResultControls @('ocr-text','ocr-copy-all') @('ocr-retry','ocr-error') | Out-Null
    Test-ResultCopy $sample 'ocr-copy-all'
    Invoke-ResultControl 'ocr-close'
}

function Test-BusyResult {
    Wait-ResultControls @('ocr-cancel','ocr-pending') @('ocr-text','ocr-translate','ocr-copy-all') | Out-Null
    Save-Result 'working'
    Invoke-ResultControl 'ocr-cancel'
    if ([IO.File]::Exists((Join-Path $directory 'ocr-copy.sha256'))) { throw 'copy from progress indicator' }
}

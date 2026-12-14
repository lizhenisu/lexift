using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Test-TranslatorSource {
    $script:stage = "$tag-owner"
    $nonce = [Guid]::NewGuid().ToString('N')
    $name = "Local\LexiftContext-$nonce"
    $script:signal = [Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::ManualReset,$name)
    $script:child = [Diagnostics.Process]::new()
    $nativeSelection='Edit'
    $script:ownerRunning=$false
    $owner = Start-SelectionOwner $child $name "LexiftSource-$nonce" -IdentifyEdit
    foreach ($key in 88,119) { if (-not [Lexift.Background.Source]::Free(1,$key)) {throw 'occupied test binding'} }
    $n=Get-RequestCount
    Start-TranslatorTest 'sx' '--settings' $child.Id
    $settings=Wait-Window $settingsTitle
    Wait-KeyState 88 $false
    $script:stage = "$tag-trigger"
    [Desktop]::ActivateEdit($child.Id,$owner,$guardedEdit,2,12)
    $work=$origin.Work
    [Desktop]::Move(($work.Right-5),($work.Bottom-6))
    [Desktop]::Key($child.Id,$owner,88,18)
    $w=Wait-Translator -Passive
    Assert-Request (++$n) '  测试 β🚀  '
    Wait-TranslationResult $w
    if ([Desktop]::GetForegroundWindow() -ne $owner) {throw 'selected text lost focus'}
    Save-Translation $w 'passive'
    Invoke-Control $w 'translation-input'
    if ([Desktop]::GetForegroundWindow() -ne $w) {throw 'first click failed'}
    Assert-TranslationCopy $w 'source' '  测试 β🚀  '
    Assert-TranslationCopy $w 'output' '选区译文'
    $script:stage = "$tag-native-resize"
    $before=[Desktop]::Client($app.Id,$w)
    [Desktop]::Drag($app.Id,$w,($before.Left+110),($before.Top+24),-140,-96)
    $moved=[Desktop]::Client($app.Id,$w)
    if ($moved.Left -ge $before.Left-80 -or $moved.Top -ge $before.Top-50) {throw 'top drag failed'}
    [Desktop]::Drag($app.Id,$w,($moved.Right-4),($moved.Bottom-4),68,56)
    $larger=[Desktop]::Client($app.Id,$w)
    if ($larger.Width -lt $before.Width+30 -or $larger.Height -lt $before.Height+25) {throw 'resize failed'}
    Set-TranslationInput $w 'Long'
    Send-Key $w 13 17
    Assert-Request (++$n) 'Long'
    Wait-TranslationResult $w
    Save-Translation $w 'resized'
    if ([Desktop]::Client($app.Id,$w).Height -ne $larger.Height) {throw 'manual size overridden'}
    $script:stage = "$tag-empty-selection"
    [Desktop]::ActivateEdit($child.Id,$owner,$guardedEdit,2,2)
    Wait-Window $title -Closed
    [Desktop]::Move(($work.Left+4),($work.Top+4))
    [Desktop]::Key($child.Id,$owner,88,18)
    $w=Wait-Translator
    Wait-TranslationResult $w -Empty
    $tree=Wait-Controls $w @('translation-input')
    if ((Get-RequestCount) -ne $n -or $tree['translate-submit'].enabled -or -not $tree['translation-input'].focused) { throw 'empty selection was sent' }
    Invoke-Control $w 'translator-close'
    Wait-Window $title -Closed
    $script:stage = "$tag-rebind"
    Invoke-Control $settings 'nav-shortcuts'
    Invoke-Control $settings 'translate-shortcut-record'
    Wait-Controls $settings @('translate-shortcut-listening') | Out-Null
    Send-Key $settings 119 18
    Invoke-Control $settings 'translate-shortcut-apply'
    Wait-KeyState 119 $false
    Wait-KeyState 88 $true
    Wait-TestValue 'translation_hotkey\s*=\s*"Alt\+F8"'
    Save-Translation $settings 'shortcuts'
    [Desktop]::ActivateEdit($child.Id,$owner,$guardedEdit,2,12)
    [Desktop]::Move(($work.Right-12),($work.Top+4))
    [Desktop]::Key($child.Id,$owner,119,18)
    $w=Wait-Translator -Passive
    Wait-TranslationResult $w
    Assert-Request (++$n) '  测试 β🚀  '
    if ([Desktop]::GetForegroundWindow() -ne $owner) {throw 'rebound key lost focus'}
    $script:stage = "$tag-toolbar"
    Invoke-Control $settings 'nav-general'
    Wait-Window $title -Closed
    $tree=Wait-Controls $settings @('selection-toolbar')
    if ($tree['selection-toolbar'].selected -eq $true) {throw 'monitor must start disabled'}
    Invoke-Control $settings 'selection-toolbar'
    Wait-TestValue 'selection_toolbar\s*=\s*true'
    Save-Translation $settings 'toolbar-enabled'
    [Desktop]::ActivateEdit($child.Id,$owner,$guardedEdit,2,2)
    $edit=[Desktop]::Client($child.Id,$guardedEdit)
    [Desktop]::Drag($child.Id,$guardedEdit,($edit.Left+2),($edit.Top+9),230,0)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $bar=[Desktop]::Find($app.Id,'Lexift Next')
        if ($bar -ne [IntPtr]::Zero) { break }
        [Threading.Thread]::Sleep(35)
    } while ($clock.ElapsedMilliseconds -lt 3600)
    if ($bar -eq [IntPtr]::Zero -or [Desktop]::GetForegroundWindow() -ne $owner) {throw 'missing toolbar or stole focus'}
    Wait-Controls $bar @('selection-translate','selection-copy') | Out-Null
    Save-Translation $bar 'selection'
    Invoke-Control $bar 'selection-translate'
    $w=Wait-Translator -Passive
    Wait-TranslationResult $w
    Assert-Request (++$n) 'AA  测试 β🚀  BB'
    if ([Desktop]::GetForegroundWindow() -ne $owner) {throw 'toolbar action lost focus'}
    [Desktop]::ActivateEdit($child.Id,$owner,$guardedEdit,2,2)
    $edit=[Desktop]::Client($child.Id,$guardedEdit)
    [Desktop]::Click($child.Id,$guardedEdit,($edit.Left+15),($edit.Top+9))
    Wait-Window $title -Closed
    Invoke-Control $settings 'selection-toolbar'
    Wait-Absent $settings @('app-feedback')
    [Threading.Thread]::Sleep(120)
    if ([IO.File]::ReadAllText($configuration) -match 'selection_toolbar\s*=\s*true') {throw 'monitor persisted'}
    $script:stage="$tag-stop"
    Close-PreferenceProcess $settings
    Wait-KeyState 119 $true
    [void]$signal.Set()
    if (-not $child.WaitForExit(3000) -or $child.ExitCode -ne 0) {throw 'test owner did not exit'}
    $signal.Dispose()
    $child.Dispose()
    $script:signal=$null
    $script:child=$null
    $script:ownerRunning=$false
    Write-Record 'checks.jsonl' @{stage=$stage; passed=$true; requests=$n}
}

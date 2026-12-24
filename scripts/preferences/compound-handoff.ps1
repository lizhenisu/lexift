using namespace Lexift.Appearance

# Never inspect the IME window's content. The reference EDIT receives the
# same synthetic preedit on each screen so a blur may cancel or commit it.
function Get-HandoffBlur([object]$Origin,[object]$Other,[switch]$RightEdge) {
    $scale=$Origin.Dpi
    Get-CompoundReference blur -RightEdge:$RightEdge
}

function Assert-HandoffFocus([IntPtr]$Window) {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $tree=Wait-Controls $Window @('translation-input')
    $foreground=[Desktop]::GetForegroundWindow() -eq $Window
    $initialForeground=$foreground
    $focused=$tree['translation-input'].focused
    $immediate=$foreground -and $focused
    $first=[Math]::Round($watch.Elapsed.TotalMilliseconds,2)
    $checks=1
    # Observe the same click. Do not send any input, refocus or retry it.
    while ((!$foreground -or !$focused) -and $watch.ElapsedMilliseconds -lt 250) {
        if ($app.HasExited -or ![Desktop]::Owned($app.Id,$Window)) {throw 'focus target retired'}
        [Threading.Thread]::Sleep(5)
        $next=Read-Controls $Window
        $foreground=[Desktop]::GetForegroundWindow() -eq $Window
        $focused=$next.ContainsKey('translation-input') -and $next['translation-input'].focused
        $checks++
    }
    Write-Record 'activation.jsonl' @{stage=$stage;first_ms=$first;immediate=$immediate;queries=$checks
        initial_foreground=$initialForeground;initial_focus=$tree['translation-input'].focused;foreground=$foreground;focused=$focused
        elapsed_ms=[Math]::Round($watch.Elapsed.TotalMilliseconds,2)}
    if (!$immediate) {throw 'translation editor did not take keyboard focus'}
}

function Assert-HandoffTitle([IntPtr]$Window,[IntPtr]$Except=[IntPtr]::Zero) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if (![Desktop]::Owned($app.Id,$Window)) {throw 'translator was replaced'}
        if ([Desktop]::FindExcept($app.Id,$title,$Except) -eq $Window) {return}
        [Threading.Thread]::Sleep(25)
    } while ($timer.ElapsedMilliseconds -lt 2500)
    throw 'translator native title did not follow display language'
}

function Assert-HandoffText([IntPtr]$Window,[string]$Expected,[string]$Answer,[int]$Count) {
    Assert-CompoundOrigin $Window $Count
    Assert-CompoundValue $Window 'translation-input' $Expected
    Assert-CompoundValue $Window 'translation-output' $Answer
    $tree=Wait-Controls $Window @('translation-output')
    if ($tree['translation-output'].name -cne (Get-CompoundText '译文' 'Translation')) {
        throw 'translation result label did not follow display language'
    }
}

function Assert-HandoffDraft([string]$Expected,[switch]$Focused) {
    Assert-CompoundValue $settings 'services-prompt-input' $Expected
    $fields=Wait-Services @('services-prompt-input','services-prompt-apply') -Idle
    if ($fields['services-prompt-apply'].enabled -or
        $fields['services-prompt-apply'].name -cne (Get-CompoundText '应用' 'Apply') -or
        $fields['services-prompt-input'].name -cne (Get-CompoundText '翻译提示词' 'Translation prompt') -or
        ($Focused -and !$fields['services-prompt-input'].focused) -or
        (Get-CompoundHash 'translation.toml') -cne $config) {
        throw 'lost draft, validation, language or editor focus'
    }
}

function Open-HandoffManual([IntPtr]$Pinned,[int]$Count) {
    Set-TestFocus
    [Desktop]::Move(($origin.Work.Left+52),($origin.Work.Top+70))
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'translator' 'translate.open'
    $manual=Wait-Translator -Except $Pinned
    Wait-TranslationResult $manual -Empty
    Assert-HandoffFocus $manual
    $tree=Wait-Controls $manual @('translator-pin','translate-submit')
    if ($tree['translator-pin'].selected -or $tree['translate-submit'].enabled -or
        (Get-RequestCount) -ne $Count) {throw 'manual translator reused the previous document'}
    [Desktop]::Unicode($app.Id,$manual,'Replay')
    Assert-CompoundValue $manual 'translation-input' 'Replay'
    return $manual
}

function Wait-HandoffClosed([IntPtr]$Window) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    # Owned excludes hidden and minimized windows. A retired HWND must
    # actually leave this process before the replacement is opened.
    while ([Desktop]::Alive($app.Id,$Window)) {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -ge 3200) {throw 'retired document still present'}
        [Threading.Thread]::Sleep(25)
    }
}

function Test-HandoffWindows([IntPtr]$Owner) {
    $initial=$locale
    $next=if ($initial -eq 'zh') {'en'} else {'zh'}
    $title=Get-CompoundText 'Lexift Next · 翻译' 'Lexift Next · Translation'
    $config=Get-CompoundHash 'translation.toml'
    if ($config -eq 'absent') {throw 'missing controlled translation settings'}
    Invoke-Control $settings 'nav-general'
    [void](Wait-Controls $settings @('zh-CN','en') @('nav-general'))
    Wait-KeyState 88 $false
    $script:stage='handoff/passive-selection'
    [Desktop]::ActivateEdit($child.Id,$Owner,$guardedEdit,2,12)
    [Desktop]::Move(($origin.Work.Right-5),($origin.Work.Bottom-6))
    [Desktop]::Key($child.Id,$Owner,88,18)
    $a=Wait-Translator -Passive
    Assert-Request 1 '  测试 β🚀  '
    [void](Wait-Controls $a @('translation-pending'))
    if ([Desktop]::GetForegroundWindow() -ne $Owner) {throw 'selection stole focus'}
    $script:stage='handoff/first-click'
    Invoke-Control $a 'translation-input'
    Assert-HandoffFocus $a
    Send-Key $a 65 17
    [Desktop]::Unicode($app.Id,$a,'Seed-')
    Wait-TranslationResult $a -Empty
    Assert-CompoundValue $a 'translation-input' 'Seed-'
    Invoke-Control $a 'translator-pin'
    [void](Wait-Controls $a @('translator-pin') @('translator-pin'))
    $script:stage='handoff/pinned-refocus'
    Invoke-Control $a 'translation-input'
    Send-Key $a 35
    Assert-HandoffFocus $a

    $script:stage='handoff/retired-selection-during-ime'
    $candidate=Start-CompoundPreedit $a $editorRef.provider $origin $editorRef.edge
    Release-HandoffResponse 1
    Assert-CompoundOrigin $a 1 -Focused
    if (![ShellProbe]::Shown($candidate)) {throw 'stale reply interrupted composition'}
    Set-CompoundLanguage $next -OnGeneral
    if ([ShellProbe]::Shown($candidate) -or [Desktop]::GetForegroundWindow() -ne $settings) {
        throw 'candidate did not follow translator blur'
    }
    $title=Get-CompoundText 'Lexift Next · 翻译' 'Lexift Next · Translation'
    Assert-HandoffTitle $a
    Assert-CompoundOrigin $a 1
    Assert-CompoundValue $a 'translation-input' $editorRef.value
    Wait-TranslationResult $a -Empty
    Write-Record 'checks.jsonl' @{test='selection-to-preedit'; passive=$true; first_click=$true
        retired_during_preedit=$true; same_document=$true; native_edit_match=$true; language=$locale}

    $script:stage='handoff/blur-prompt-to-first-editor'
    Invoke-Control $settings 'nav-translation'
    [void](Wait-Services @('services-select') -Idle)
    Click-Service 'services-prompt'
    Enter-Service 'services-prompt-input' 'Seed-'
    Assert-HandoffDraft 'Seed-' -Focused
    $candidate=Start-CompoundPreedit $settings $promptRef.provider $other
    Invoke-Control $a 'translation-input'
    Assert-HandoffFocus $a
    if ([ShellProbe]::Shown($candidate)) {throw 'candidate did not follow prompt blur'}
    Assert-CompoundValue $settings 'services-prompt-input' $promptRef.value
    Assert-CompoundOrigin $a 1 -Focused
    Send-Key $a 13 17
    Assert-Request 2 $editorRef.value
    Wait-TranslationResult $a
    [void](Get-HandoffReceipt 2)
    Assert-HandoffText $a $editorRef.value '已核对 A' 2

    $script:stage='handoff/dismiss-pending-on-focus-loss'
    $b=Open-HandoffManual $a 2
    Send-Key $b 13 17
    Assert-Request 3 'Replay'
    [void](Wait-Controls $b @('translation-pending'))
    Invoke-Control $settings 'nav-translation'
    Wait-HandoffClosed $b
    [void](Get-HandoffReceipt 3)
    Assert-HandoffDraft $promptRef.value
    Click-Service 'services-prompt-input'
    Assert-HandoffDraft $promptRef.value -Focused
    Send-Key $settings 115 18
    Wait-Dialog $settings (Get-CompoundText '放弃更改' 'Discard changes')
    Send-Key $settings 27
    Wait-Absent $settings @('dialog-ok','dialog-cancel')
    Assert-HandoffDraft $promptRef.value
    Assert-HandoffText $a $editorRef.value '已核对 A' 3

    # A recycled HWND is legal. Use session/revision from the application to
    # distinguish B and C, whose inputs deliberately have the same digest.
    $script:stage='handoff/reopen-identical-input'
    $c=Open-HandoffManual $a 3
    $candidate=Start-CompoundPreedit $c $escapeRef.provider $origin
    [ShellProbe]::Chord($c,$app.Id,27)
    [Threading.Thread]::Sleep(280)
    if ([ShellProbe]::Shown($candidate) -or (Get-RequestCount) -ne 3) {throw 'composition escaped into application'}
    Assert-HandoffFocus $c
    Assert-CompoundValue $c 'translation-input' 'Replay'
    Send-Key $c 13 17
    Assert-Request 4 'Replay'
    Wait-TranslationResult $c
    [void](Get-HandoffReceipt 4)
    Invoke-Control $c 'translator-pin'
    [void](Wait-Controls $c @('translator-pin') @('translator-pin'))
    $script:stage='handoff/release-retired-document-after-success'
    Release-HandoffResponse 3
    Assert-HandoffText $c 'Replay' '已核对 C' 4
    Assert-HandoffText $a $editorRef.value '已核对 A' 4
    Write-Record 'checks.jsonl' @{test='ime-document-replacement'; ime_escape=$true; old_destroyed=$true
        same_input=$true; hwnd_reused=($b -eq $c); answers_preserved=$true}

    Set-CompoundLanguage $initial
    $title=Get-CompoundText 'Lexift Next · 翻译' 'Lexift Next · Translation'
    Assert-HandoffTitle $a $c
    Assert-HandoffTitle $c $a
    Assert-HandoffText $a $editorRef.value '已核对 A' 4
    Assert-HandoffText $c 'Replay' '已核对 C' 4
    Test-CompoundPanelReturn
    $script:stage='handoff/recover-invalid-prompt'
    Invoke-Control $settings 'nav-translation'
    Assert-HandoffDraft $promptRef.value
    Click-Service 'services-prompt-input'
    Assert-HandoffDraft $promptRef.value -Focused
    Send-Key $settings 35 17
    [Desktop]::Unicode($app.Id,$settings,'!')
    Assert-HandoffDraft ($promptRef.value+'!') -Focused
    Click-Service 'services-prompt-cancel'
    [void](Wait-Services @('services-select') -Idle)
    if ((Get-CompoundHash 'translation.toml') -cne $config) {throw 'invalid prompt escaped into saved settings'}
    Write-Record 'checks.jsonl' @{test='ime-draft-and-titles'; same_windows=$true; prompt_native_edit_match=$true
        focus_recovered=$true; close_cancel=$true; invalid_apply_disabled=$true; config_unchanged=$true}
    Invoke-Control $c 'translator-close'
    Wait-HandoffClosed $c
    Assert-HandoffText $a $editorRef.value '已核对 A' 4
    Invoke-Control $a 'translator-close'
    Wait-HandoffClosed $a
    Wait-Window $title -Closed
    Close-PreferenceProcess $settings
    Wait-KeyState 88 $true
    $script:stage='handoff/settled-receipts'
    Complete-HandoffLedger
}

function Test-CompoundHandoff {
    try {
        if (![Lexift.Background.Source]::Free(1,88)) {throw 'occupied test binding'}
        $editorRef=Get-HandoffBlur $origin $other -RightEdge
        $promptRef=Get-HandoffBlur $other $origin
        $escapeRef=Test-ReferenceEdit $origin 'escape'
        if (!$escapeRef.empty -or !$escapeRef.dismissed -or $escapeRef.dpi -ne $origin.Dpi) {
            throw 'native reference did not cancel preedit'
        }
    } catch {
        $reason=$_.Exception.GetBaseException().Message
        $environment=$reason -match '(Chinese IME unavailable|EDIT baseline unavailable|candidate unavailable|no native reference candidate|Caps Lock is on|occupied test binding)'
        $status=if ($environment) {'environment-not-covered'} else {'reference-failed'}
        Write-Record 'coverage.json' @{status=$status; precondition='controlled hotkeys and native EDIT'; stage=$stage}
        throw
    }
    $script:stage='handoff/owned-edit'
    $nativeSelection='Edit'
    $nonce=[Guid]::NewGuid().ToString('N')
    $eventName="Local\LexiftContext-$nonce"
    $wake=[Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::ManualReset,$eventName)
    $child=[Diagnostics.Process]::new()
    $script:ownerRunning=$false
    try {
        $owner=Start-SelectionOwner $child $eventName "LexiftSource-$nonce" -IdentifyEdit
        Start-CompoundPeer -Handoff
        Start-CompoundHost -Translator -SelectionOwner $child.Id
        Test-HandoffWindows $owner
    } finally {
        try {
            if ($ownerRunning) {
                [void]$wake.Set()
                if (!$child.WaitForExit(3500)) {
                    $child.Kill()
                    [void]$child.WaitForExit(2000)
                    throw 'controlled EDIT did not stop'
                }
                if ($child.ExitCode) {throw 'controlled EDIT failed'}
            }
        } finally {
            $child.Dispose()
            $wake.Dispose()
        }
    }
}

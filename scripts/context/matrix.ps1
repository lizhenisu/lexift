using namespace Lexift.Appearance

$script:selectionRows = $selectionActions + $appRows
$script:clipboardRows = $clipboardActions + $appRows
$script:bothRows = $selectionActions + $clipboardActions + $appRows
$script:imageRows = @($clipboardRow,$imageSave) + $appRows

function Move-PastTextGroup {
    param([IntPtr]$Window)
    foreach ($id in $selectionActions) { Send-Key $Window 40 }
}

function Test-EmptyPanel {
    Open-ContextPanel empty
    [Threading.Thread]::Sleep(160)
    Wait-ContextState 'app-only' -Headers text
    foreach ($queryText in '设置','settings','shezhi','sz','preferences','shè zhì','ＳＺ') {
        # The initials are also a lower-ranked subsequence in shiyongzhinan.
        $hits = @('app.settings')
        if ($queryText -in 'sz','ＳＺ') { $hits += 'app.guide' }
        [Desktop]::Unicode($app.Id,$panel,$queryText)
        Wait-ContextState 'settings-match' -Rows $hits -Query $queryText
        Send-Key $panel 27
        Wait-ContextState 'search-cleared' -Headers text
    }
    [Desktop]::Unicode($app.Id,$panel,'n0match9')
    Wait-ContextState 'no-matches' -Rows @() -Selected '' -Query 'n0match9'
    Send-Key $panel 13
    Wait-ContextState 'no-match-enter-inert' -Rows @() -Selected '' -Query 'n0match9'
    Send-Key $panel 27
    Wait-ContextState 'clear-no-matches' -Headers text
    Close-ContextPanel -ByHotkey
}

function Test-ContextFailure {
    Open-ContextPanel unavailable
    $requestRows = $appRows + @('context.acquire')
    Wait-ContextState 'acquisition-is-opt-in' -Rows $requestRows -Headers text
    Invoke-Control $panel 'context.acquire'
    $feedback = if ($locale -eq 'zh') { '手动复制' } else { 'copy manually' }
    Wait-ContextState 'incomplete-backup' -Rows $requestRows -Selected 'context.acquire' -Feedback $feedback
    Save-ContextPanel 'manual-copy'
    [Desktop]::Unicode($app.Id,$panel,'hqxzwz')
    Wait-ContextState 'manual-lookup' -Rows @('context.acquire') -Selected 'context.acquire' -Query 'hqxzwz'
    Send-Key $panel 13
    Wait-ContextState 'manual-key-release' -Rows @('context.acquire') -Selected 'context.acquire' -Query 'hqxzwz' -Feedback $feedback
    Send-Key $panel 27
    Wait-ContextState 'manual-clear' -Rows $requestRows
    Close-ContextPanel

    Open-ContextPanel stale
    Wait-ContextState 'original-clipboard' -Rows $clipboardRows -Selected $clipboardRow -Headers text
    Send-Key $panel 13
    $feedback = if ($locale -eq 'zh') { '变化' } else { 'changed' }
    Wait-ContextState 'version-rejected' -Rows $clipboardRows -Selected '' -Feedback $feedback
    Save-ContextPanel 'changed'
    Send-Key $panel 13
    [Threading.Thread]::Sleep(140)
    Wait-ContextState 'new-version-needs-choice' -Rows $clipboardRows -Selected ''
    Send-Key $panel 40
    Wait-ContextState 'choose-again' -Rows $clipboardRows -Selected $clipboardRow
    Close-ContextPanel
    Assert-ContextHistory 'failures-not-recorded'
}

function Test-DoubleSource {
    Open-ContextPanel dual
    Wait-ContextState 'default-selection' -Rows $bothRows -Selected $selectionRow -Headers text
    Save-ContextPanel 'dual'
    # Search for unique fragments of both synthetic inputs. Neither body is
    # indexed. Only commands are searchable, in either display language.
    foreach ($needle in '7K3','8M4') {
        [Desktop]::Unicode($app.Id,$panel,$needle)
        Wait-ContextState 'body-not-searchable' -Rows @() -Selected '' -Query $needle
        Send-Key $panel 27
        Wait-ContextState 'back-to-selection' -Rows $bothRows -Selected $selectionRow -Headers text
    }
    Send-Key $panel 9
    Wait-ContextState 'tab-selection' -Rows $bothRows -Selected $selectionRow -Preview selection
    Assert-ContextHistory 'expanded' @('context.preview')
    $database = Join-Path $directory 'recent.sqlite3'
    $hash = (Get-FileHash -LiteralPath $database).Hash
    Send-Key $panel 9
    Wait-ContextState 'tab-collapsed' -Rows $bothRows -Selected $selectionRow
    [Threading.Thread]::Sleep(220)
    if ((Get-FileHash -LiteralPath $database).Hash -cne $hash) { throw 'collapse recorded a new success' }
    Move-PastTextGroup $panel
    Wait-ContextState 'down-to-clipboard' -Rows $bothRows -Selected $clipboardRow
    Send-Key $panel 13
    Wait-ContextState 'enter-clipboard' -Rows $bothRows -Selected $clipboardRow -Preview text
    Send-Key $panel 27
    Wait-ContextState 'escape-collapsed' -Rows $bothRows -Selected $clipboardRow
    Invoke-Control $panel $selectionRow
    Wait-ContextState 'click-selection' -Rows $bothRows -Selected $selectionRow -Preview selection
    Move-PastTextGroup $panel
    Wait-ContextState 'navigation-collapsed' -Rows $bothRows -Selected $clipboardRow
    Invoke-Control $panel $clipboardRow
    Wait-ContextState 'click-clipboard' -Rows $bothRows -Selected $clipboardRow -Preview text
    $queryText = if ($locale -eq 'zh') { '预览' } else { 'preview' }
    [Desktop]::Unicode($app.Id,$panel,$queryText)
    $matchesBoth = @($selectionRow,$clipboardRow)
    Wait-ContextState 'prefer-current-source' -Query $queryText -Rows $matchesBoth -Selected $clipboardRow
    Send-Key $panel 9
    Wait-ContextState 'filtered-preview' -Query $queryText -Rows $matchesBoth -Selected $clipboardRow -Preview text
    Send-Key $panel 27
    Wait-ContextState 'escape-keeps-query' -Query $queryText -Rows $matchesBoth -Selected $clipboardRow
    Send-Key $panel 27
    Wait-ContextState 'escape-clears-query' -Rows $bothRows -Selected $selectionRow -Headers text
    Close-ContextPanel
}

function Test-SingleSource {
    Open-ContextPanel selection
    Wait-ContextState 'selection-only' -Rows $selectionRows -Selected $selectionRow -Headers text
    Save-ContextPanel 'selection-hidden'
    Send-Key $panel 13
    Wait-ContextState 'enter-selection' -Rows $selectionRows -Selected $selectionRow -Preview selection
    $selectionFrame = Save-SyntheticText 'selection-open'
    Send-Key $panel 13
    Wait-ContextState 'enter-collapse' -Rows $selectionRows -Selected $selectionRow
    Assert-PreviewRetired 'selection'
    Close-ContextPanel

    Open-ContextPanel text
    Wait-ContextState 'clipboard-only' -Rows $clipboardRows -Selected $clipboardRow -Headers text
    Save-ContextPanel 'text-hidden'
    Send-Key $panel 9
    Wait-ContextState 'tab-clipboard' -Rows $clipboardRows -Selected $clipboardRow -Preview text
    if ($selectionFrame -ceq (Save-SyntheticText 'text-open')) { throw 'two distinct text sources rendered identically' }
    Send-Key $panel 27
    Wait-ContextState 'collapsed' -Rows $clipboardRows -Selected $clipboardRow
    Assert-PreviewRetired 'text'
    Close-ContextPanel

    Open-ContextPanel image
    Wait-ContextState 'image-metadata' -Rows $imageRows -Selected $clipboardRow -Headers image
    Save-ContextPanel 'image-hidden'
    Invoke-Control $panel $clipboardRow
    Wait-ContextState 'show-image' -Rows $imageRows -Selected $clipboardRow -Preview image
    Save-ContextPanel 'image' -ImagePreview
    Send-Key $panel 27
    Wait-ContextState 'hide-image' -Rows $imageRows -Selected $clipboardRow -Headers image
    Assert-PreviewRetired 'image'
    Close-ContextPanel
}

function Test-LateContext {
    Open-ContextPanel late-selection
    Wait-ContextState 'clipboard-first' -Rows $clipboardRows -Selected $clipboardRow -Headers text -Timeout 650
    Wait-ContextState 'idle-recommends-selection' -Rows $bothRows -Selected $selectionRow -Headers text
    Close-ContextPanel

    Open-ContextPanel late-selection
    Wait-ContextState 'early-clipboard' -Rows $clipboardRows -Selected $clipboardRow -Timeout 650
    Send-Key $panel 9
    Wait-ContextState 'expanded-before-arrival' -Rows $clipboardRows -Selected $clipboardRow -Preview text -Timeout 650
    Wait-ContextState 'late-source-keeps-preview' -Rows $bothRows -Selected $clipboardRow -Preview text -Headers text
    Send-Key $panel 27
    Wait-ContextState 'still-clipboard' -Rows $bothRows -Selected $clipboardRow
    Send-Key $panel 13
    Wait-ContextState 'enter-keeps-object' -Rows $bothRows -Selected $clipboardRow -Preview text
    Send-Key $panel 27
    Close-ContextPanel

    Open-ContextPanel late-selection
    Wait-ContextState 'early-navigate' -Rows $clipboardRows -Selected $clipboardRow -Timeout 650
    Move-PastTextGroup $panel
    Wait-ContextState 'moved-before-arrival' -Rows $clipboardRows -Selected 'app.settings' -Timeout 650
    Wait-ContextState 'preserve-navigation' -Rows $bothRows -Selected 'app.settings' -Headers text
    Close-ContextPanel

    Open-ContextPanel late-clipboard
    Wait-ContextState 'selection-first' -Rows $selectionRows -Selected $selectionRow -Timeout 650
    [Desktop]::Unicode($app.Id,$panel,'preview')
    Wait-ContextState 'typing-before-arrival' -Rows @($selectionRow) -Selected $selectionRow -Query 'preview' -Timeout 650
    Wait-ContextState 'preserve-query' -Rows @($selectionRow,$clipboardRow) -Selected $selectionRow -Query 'preview'
    Send-Key $panel 27
    Wait-ContextState 'return-to-groups' -Rows $bothRows -Selected $selectionRow -Headers text
    Close-ContextPanel

    Open-ContextPanel late-selection
    Wait-ContextState 'pending-before-close' -Rows $clipboardRows -Selected $clipboardRow -Timeout 650
    $oldTimer = $sinceKey
    Close-ContextPanel
    Open-ContextPanel empty
    if ($oldTimer.ElapsedMilliseconds -ge 700) { throw 'reopen missed pending callback' }
    Wait-ContextState 'reopened-before-arrival'
    [Threading.Thread]::Sleep(900)
    Wait-ContextState 'stale-callback-discarded'
    Close-ContextPanel
}

function Test-ContextCommands {
    Open-ContextPanel selection
    Wait-ContextState 'before-theme' -Rows $selectionRows -Selected $selectionRow -Headers text
    Send-Key $panel 9
    Wait-ContextState 'preview-before-command' -Rows $selectionRows -Selected $selectionRow -Preview selection
    Invoke-Control $panel 'app.toggle-theme'
    $newTheme = if ($theme -eq 'dark') { 'light' } else { 'dark' }
    Wait-TestValue ('theme = "' + $newTheme + '"')
    Wait-ContextState 'command-collapses-preview' -Rows $selectionRows -Selected 'app.toggle-theme'
    Invoke-Control $panel $selectionRow
    Wait-ContextState 'same-source-after-theme' -Rows $selectionRows -Selected $selectionRow -Preview selection
    Send-Key $panel 27
    Close-ContextPanel
    Open-ContextPanel dual
    Wait-ContextState 'dual-after-theme' -Rows $bothRows -Selected $selectionRow
    [Desktop]::Unicode($app.Id,$panel,'settings')
    Wait-ContextState 'settings-from-dual' -Rows @('app.settings') -Query 'settings'
    Send-Key $panel 13
    Wait-Window 'Lexift Next' -Closed
    if ((Wait-Window $settingsTitle) -ne $settings) { throw 'settings window replaced' }
    Wait-Controls $settings @("theme-$newTheme") @("theme-$newTheme") | Out-Null
    $script:panel = [IntPtr]::Zero
}

function Test-ContextMatrix {
    Test-EmptyPanel
    Test-ContextFailure
    Test-DoubleSource
    Test-LateContext
    Test-SingleSource
    Test-LongPreview
    Assert-ContextHistory 'only-successful-previews' @('context.preview')
    Test-ContextCommands
    Set-ContextScene empty
    Close-PreferenceProcess $settings
    Assert-ContextHistory 'after-quit' @('context.preview','app.settings','app.toggle-theme','app.quit')
}

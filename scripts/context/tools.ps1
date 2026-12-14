using namespace Lexift.Appearance

function Test-ImageSearch {
    Open-ContextPanel image
    Wait-ContextState 'before-aliases' -Rows $imageRows -Selected $clipboardRow -Headers image
    $terms = @('png','save png','export','另存','lincun','lingcun','lwc')
    for ($i=0; $i -lt $terms.Count; ++$i) {
        [Desktop]::Unicode($app.Id,$panel,$terms[$i])
        # "p n g" also occurs in Open settings and Open user guide. Neither
        # subsequence may outrank the explicit PNG alias.
        $hits = @($imageSave)
        if ($terms[$i] -eq 'png') { $hits += @('app.settings','app.guide') }
        Wait-ContextState "save-alias-$i" -Query $terms[$i] -Rows $hits -Selected $imageSave
        Send-Key $panel 27
        Wait-ContextState 'clear-save-alias' -Rows $imageRows -Selected $clipboardRow -Headers image
    }
    Close-ContextPanel

    # Do not accept the file dialog in this suite. The export suite covers
    # confirmation/cancellation and independently decodes the original image.
    Open-ContextPanel late-image
    Wait-ContextState 'early-image' -Rows $imageRows -Selected $clipboardRow -Headers image -Timeout 650
    Send-Key $panel 40
    Wait-ContextState 'save-before-selection' -Rows $imageRows -Selected $imageSave -Headers image -Timeout 650
    $joined = $selectionActions + $imageRows
    Wait-ContextState 'save-keeps-original-image' -Rows $joined -Selected $imageSave -Headers image
    Send-Key $panel 9
    Wait-ContextState 'preview-while-saving-selected' -Rows $joined -Selected $imageSave -Preview image
    Save-ContextPanel 'late-image' -ImagePreview
    Send-Key $panel 27
    Wait-ContextState 'save-still-selected' -Rows $joined -Selected $imageSave
    Close-ContextPanel
    Assert-ContextHistory 'preview-only' @('context.preview')
}

function Test-Statistics {
    Open-ContextPanel selection
    Wait-ContextState 'before-stats' -Rows $selectionRows -Selected $selectionRow -Headers text
    $term = if ($locale -eq 'zh') { 'tjzs' } else { 'word count' }
    [Desktop]::Unicode($app.Id,$panel,$term)
    Wait-ContextState 'statistics-search' -Rows @($selectionCount) -Selected $selectionCount -Query $term
    Send-Key $panel 13
    Wait-ContextState 'word-boundaries' -Rows @($selectionCount) -Selected $selectionCount -Query $term -Preview statistics -Counts @(3,12,12,1)
    Save-ContextPanel 'count-basic' -Statistics
    Assert-ContextHistory 'count-succeeded' @('context.preview','text.count')
    Send-Key $panel 27
    Wait-ContextState 'hide-stats' -Rows @($selectionCount) -Selected $selectionCount -Query $term
    Send-Key $panel 27
    $recent = @($selectionCount,$selectionRow,$selectionCopy,$selectionTranslation) + $appRows
    Wait-ContextState 'stats-recommended' -Rows $recent -Selected $selectionCount -Headers text
    Close-ContextPanel

    Open-ContextPanel mixed
    Wait-ContextState 'stats-promoted' -Rows $recent -Selected $selectionCount -Headers mixed
    Invoke-Control $panel $selectionCount
    # Combining mark, ZWJ sequence, two line separators (CRLF and LF),
    # ideographic space and a trailing empty line.
    Wait-ContextState 'graphemes-and-lines' -Rows $recent -Selected $selectionCount -Preview statistics -Counts @(3,8,4,3)
    Save-ContextPanel 'count-unicode' -Statistics
    Send-Key $panel 27
    Wait-ContextState 'stats-retired' -Rows $recent -Selected $selectionCount
    Close-ContextPanel
}

function Test-RichPreview {
    Open-ContextPanel rich
    Wait-ContextState 'dual-rich' -Rows $bothRows -Selected $selectionRow -Headers rich
    Send-Key $panel 9
    Wait-ContextState 'rich-selection' -Rows $bothRows -Selected $selectionRow -Preview selection
    Send-Key $panel 27
    Move-PastTextGroup $panel
    Wait-ContextState 'choose-rich' -Rows $bothRows -Selected $clipboardRow
    Send-Key $panel 9
    Wait-ContextState 'literal-rich-text' -Rows $bothRows -Selected $clipboardRow -Headers rich -Preview text
    [void](Save-SyntheticText 'rich-open')
    Send-Key $panel 27
    Wait-ContextState 'hide-rich' -Rows $bothRows -Selected $clipboardRow
    Assert-NoWrite
    Close-ContextPanel
}

function Wait-ToolReceipt {
    param([string]$Check, [IntPtr]$ReturnTo, [switch]$Trim, [switch]$Capture)
    $script:stage = "$scene/$Check"
    $expected = if ($Trim) {
        if ($locale -eq 'zh') { '已去除首尾空白并复制' } else { 'Trimmed text copied' }
    } elseif ($locale -eq 'zh') { '已复制纯文本' } else { 'Plain text copied' }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw 'app exited before receipt' }
        if ([Desktop]::GetForegroundWindow() -eq $ReturnTo -and -not [Desktop]::Owned($app.Id,$panel)) {
            $tip = [Desktop]::Find($app.Id,'Lexift Next')
            if ($tip -ne [IntPtr]::Zero) { break }
        }
        if ($timer.ElapsedMilliseconds -gt 3600) { throw 'panel did not close and return focus' }
        [Threading.Thread]::Sleep(16)
    } while ($true)
    $tree = Wait-Controls $tip @('tip-status')
    if ($tree['tip-status'].name -cne $expected -or [Desktop]::GetForegroundWindow() -ne $ReturnTo) {
        throw 'unexpected or activating receipt'
    }
    $style = [Lexift.Background.Source]::GetWindowLongW($tip,-20)
    if (($style -band 0x080000A0) -ne 0x080000A0) { throw 'receipt is not a passive hint' }
    if ($Capture) {
        if ($NativeSelection -ne 'None' -or $scene -notin 'rich','write-busy','write-fail','write-stale') {
            throw 'only synthetic receipts may be saved'
        }
        [Threading.Thread]::Sleep(120)
        Save-Client $tip "$locale-$($display.Dpi)-$scene-receipt" | Out-Null
    }
    $script:panel = [IntPtr]::Zero
    Write-Record 'checks.jsonl' @{test=$stage; locale=$locale; dpi=$display.Dpi; nonactivating=$true; restored=$true}
}

function Get-FixtureReceipt {
    param([string]$Command, [string]$Kind, [string]$Expected)
    $hash = [Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($Expected))
    return "$Command $Kind $([Convert]::ToHexString($hash))"
}

function Assert-NoWrite {
    if (Test-Path -LiteralPath (Join-Path $directory 'write-result')) { throw 'unexpected test write' }
}

function Assert-ToolWrite {
    param([string]$Command, [string]$Kind, [string]$Expected)
    if ($NativeSelection -ne 'None' -or $scene -notin 'rich','write-busy','write-fail','write-stale') {
        throw 'write receipt requires a synthetic transformation'
    }
    Wait-ToolReceipt 'copy-success' $source.Window -Trim:($Command -eq 'text.trim') -Capture
    $script:stage = "$scene/verify-output"
    $resultFile = Join-Path $directory 'write-result'
    $marker = Get-FixtureReceipt $Command $Kind $Expected
    if (-not [IO.File]::Exists($resultFile) -or (Get-Item -LiteralPath $resultFile).Length -ne $marker.Length -or
        [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($resultFile)) -cne $marker) {
        throw 'wrong source or conversion bytes'
    }
    # Consume only our exact, verified synthetic marker. The next failure test
    # must independently establish that its own result file is absent.
    Remove-Item -LiteralPath $resultFile
    Write-Record 'checks.jsonl' @{test=$stage; locale=$locale; dpi=$display.Dpi; command=$Command; source=$Kind; exact_utf8=$true}
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
}

function Test-WhitespaceRejection {
    Open-ContextPanel whitespace
    Wait-ContextState 'all-whitespace' -Rows $clipboardRows -Selected $clipboardRow -Headers whitespace
    [Desktop]::Unicode($app.Id,$panel,'trim')
    $trimQuery = @{Rows=@($clipboardTrim); Selected=$clipboardTrim; Query='trim'}
    Wait-ContextState 'trim-whitespace' @trimQuery
    Send-Key $panel 13
    $message = if ($locale -eq 'zh') { '没有内容' } else { 'Only whitespace' }
    Wait-ContextState 'empty-result-preserved' @trimQuery -Feedback $message
    Assert-NoWrite
    Save-ContextPanel 'trim-whitespace'
    Send-Key $panel 27
    Wait-ContextState 'return-after-empty' -Rows $clipboardRows -Selected $clipboardRow
    Close-ContextPanel
    Assert-ContextHistory 'zero-writes' @('context.preview','text.count')
}

function Test-CopyRetries {
    $term = if ($locale -eq 'zh') { '复制为纯文本' } else { 'copy as plain text' }
    $matches = @($selectionCopy,$clipboardCopy)
    Open-ContextPanel write-busy
    $recent = @($selectionCount,$selectionRow,$selectionCopy,$selectionTranslation) + $clipboardRows
    Wait-ContextState 'fresh-source' -Rows $recent -Selected $selectionCount -Headers rich
    [Desktop]::Unicode($app.Id,$panel,$term)
    Wait-ContextState 'copy-selection' -Query $term -Rows $matches -Selected $selectionCopy
    Send-Key $panel 9
    Wait-ContextState 'preview-copy-target' -Query $term -Rows $matches -Selected $selectionCopy -Preview selection
    Send-Key $panel 13
    $message = if ($locale -eq 'zh') { '剪贴板正忙' } else { 'clipboard is busy' }
    Wait-ContextState 'busy-retry-available' -Query $term -Rows $matches -Selected $selectionCopy -Feedback $message -Preview selection
    Assert-NoWrite
    Assert-ContextHistory 'busy-not-recorded' @('context.preview','text.count')
    Send-Key $panel 13
    Assert-ToolWrite 'text.copy-plain' 'selection' $selectionToken

    Open-ContextPanel write-fail
    Wait-ContextState 'copy-promoted' -Rows $bothRows -Selected $selectionCopy
    [Desktop]::Unicode($app.Id,$panel,$term)
    Wait-ContextState 'choose-source' -Query $term -Rows $matches -Selected $selectionCopy
    Send-Key $panel 40
    Wait-ContextState 'explicit-clipboard' -Query $term -Rows $matches -Selected $clipboardCopy
    Send-Key $panel 13
    $message = if ($locale -eq 'zh') { '无法写入' } else { 'write to the clipboard' }
    Wait-ContextState 'copy-failed' -Query $term -Rows $matches -Selected $clipboardCopy -Feedback $message
    Save-ContextPanel 'copy-failure'
    Assert-NoWrite
    Invoke-Control $panel $clipboardCopy
    Assert-ToolWrite 'text.copy-plain' 'clipboard' $richText
    Assert-ContextHistory 'two-sources-one-id' @('context.preview','text.count','text.copy-plain')
}

function Test-WriteVersion {
    Open-ContextPanel write-stale
    Wait-ContextState 'old-object' -Rows $bothRows -Selected $selectionCopy
    [Desktop]::Unicode($app.Id,$panel,'trim')
    Wait-ContextState 'old-clip' -Query 'trim' -Rows @($clipboardTrim) -Selected $clipboardTrim
    Send-Key $panel 13
    $message = if ($locale -eq 'zh') { '变化' } else { 'changed' }
    Wait-ContextState 'reject-write' -Query 'trim' -Rows @($clipboardTrim) -Selected '' -Feedback $message
    Send-Key $panel 13
    [Threading.Thread]::Sleep(120)
    Wait-ContextState 'must-reselect' -Query 'trim' -Rows @($clipboardTrim) -Selected ''
    Assert-NoWrite
    Assert-ContextHistory 'stale-not-recorded' @('context.preview','text.count','text.copy-plain')
    Send-Key $panel 40
    Wait-ContextState 'now-selected' -Query 'trim' -Rows @($clipboardTrim) -Selected $clipboardTrim
    Send-Key $panel 13
    Assert-ToolWrite 'text.trim' 'clipboard' 'CLIP-NEW-123456'
    Open-ContextPanel rich
    Wait-ContextState 'fresh-after-stale' -Rows $bothRows -Selected $selectionCopy
    $term = if ($locale -eq 'zh') { '去除首尾空白并复制' } else { 'trim and copy' }
    [Desktop]::Unicode($app.Id,$panel,$term)
    Wait-ContextState 'trim-ready' -Rows @($clipboardTrim) -Selected $clipboardTrim -Query $term
    Send-Key $panel 13
    Assert-ToolWrite 'text.trim' 'clipboard' $plainBody
}

function Test-ToolMatrix {
    Test-ImageSearch
    Test-RichPreview
    Test-Statistics
    Test-WhitespaceRejection
    Test-CopyRetries
    Test-WriteVersion
    Assert-NoWrite
    Set-ContextScene empty
    Close-PreferenceProcess $settings
    Assert-ContextHistory 'tools-after-quit' @('context.preview','text.count','text.copy-plain','text.trim','app.quit')
}

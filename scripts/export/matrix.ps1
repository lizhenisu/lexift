using namespace Lexift.Appearance
using namespace Lexift.Export
using namespace System.Windows.Automation

function Wait-SavePanel {
    param([string]$Check,[string]$Feedback='')
    if ((Wait-Window 'Lexift Next') -ne $panel) { throw 'panel replaced' }
    if (-not $Feedback) {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do {
            try {
                if (-not (Read-ContextTree).ContainsKey('panel-feedback')) { break }
            } catch [ElementNotAvailableException] { }
            if ($timer.ElapsedMilliseconds -gt 3000) { throw 'save did not settle' }
            [Threading.Thread]::Sleep(20)
        } while ($true)
    }
    Wait-ContextState $Check -Rows $hits -Selected $imageSave -Query png -Preview image -Feedback $Feedback
    if (-not $Feedback -and $observed.feedback) { throw 'unexpected error on cancel' }
}

function Open-Image {
    param([switch]$PreviewFirst)
    Open-ContextPanel image
    $items = @($clipboardRow,$imageSave) + $appRows
    if ($PreviewFirst) {
        Wait-ContextState 'recent-preview' -Rows $items -Selected $clipboardRow
    } elseif ([IO.File]::Exists($sample)) {
        Wait-ContextState 'recent-save' -Rows $items -Selected $imageSave
    } else {
        Wait-ContextState 'image' -Rows $items -Selected $clipboardRow -Headers image
    }
    [Desktop]::Unicode($app.Id,$panel,'png')
    Wait-ContextState 'filter' -Rows $hits -Selected $imageSave -Query png
    Send-Key $panel 9
    Wait-SavePanel 'preview'
}

function Assert-Saved {
    param([string]$Check,[string]$Name,[int]$Count)
    $script:stage = "$Check/success"
    Wait-Window $title -Closed
    Wait-TestFocus
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($timer.ElapsedMilliseconds -ge 1700) { throw 'success tip' }
        [Threading.Thread]::Sleep(15)
        if ([Desktop]::Owned($app.Id,$panel)) { continue }
        $tip = [Desktop]::Find($app.Id,'Lexift Next')
        if ($tip -ne [IntPtr]::Zero) { break }
    } while ($true)
    $tree = Wait-Controls $tip @('tip-status')
    $expected = if ($locale -eq 'zh') { '已保存 PNG 图片' } else { 'PNG image saved' }
    if ($tree['tip-status'].name -cne $expected) { throw 'success text' }
    $script:stage = "$Check/decode"
    Assert-Remaining $Count
    $pixels = python -I -B (Join-Path $PSScriptRoot 'verify.py') $identity $Name
    if ($LASTEXITCODE) { throw 'decode' }
    $report = $pixels | ConvertFrom-Json
    if ($report.rgba_sha256 -cne $reference.rgba_sha256) { throw 'pixels' }
    Write-Record 'checks.jsonl' @{
        test=$stage; locale=$locale; dpi=$display.Dpi; output_count=$Count
        decoded=$report; source_focus=$true; tip=$true
    }
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
}

function Test-Rejected {
    param([string]$Check,[string]$Name)
    Open-SaveDialog $Check
    $script:stage = "$Check/reject"
    Submit-Name $Name
    [Threading.Thread]::Sleep(380)
    if (-not [DialogProbe]::Modal($app.Id,$dialog,$panel)) { throw 'accepted unsuitable path' }
    Close-SaveDialog
    Wait-SavePanel "$Check/cancelled"
    Assert-Remaining 0
}

function Test-Overwrite {
    Open-Image
    Open-SaveDialog 'decline'
    $before = (Get-FileHash -LiteralPath $sample).Hash
    Submit-Name
    Confirm-Overwrite -Decline
    if ((Wait-Window $title) -ne $dialog) { throw 'dialog replaced' }
    Close-SaveDialog
    Wait-SavePanel 'declined'
    Assert-Remaining 1
    if ((Get-FileHash -LiteralPath $sample).Hash -cne $before) { throw 'declined write' }

    Open-SaveDialog 'conflict'
    Submit-Name
    Confirm-Overwrite -Modify
    $message = if ($locale -eq 'zh') { '文件已变化，请重新选择保存位置。' } else { 'The file changed. Choose the location again.' }
    Wait-SavePanel 'conflict' $message
    Assert-Remaining 1
    if ([IO.File]::ReadAllBytes($sample) -join ',' -cne '42,93,15,7,23') { throw 'lost concurrent change' }

    $guard = [IO.File]::Open($sample,'Open','Read','Read')
    try {
        Open-SaveDialog 'locked'
        Submit-Name
        Confirm-Overwrite
        $message = if ($locale -eq 'zh') { '文件正被占用，请关闭后重试。' } else { 'The file is in use. Close it and try again.' }
        Wait-SavePanel 'locked' $message
        Assert-Remaining 1
        if ([IO.File]::ReadAllBytes($sample) -join ',' -cne '42,93,15,7,23') { throw 'overwrote locked file' }
        Save-ContextPanel 'locked' -ImagePreview
    } finally { $guard.Dispose() }

    Open-SaveDialog 'retry'
    Submit-Name
    Confirm-Overwrite
    Assert-Saved 'retry' 'Lexift.png' 1
}

function Test-Close {
    Open-Image
    Open-SaveDialog 'dismiss'
    $script:stage = 'dismiss/hotkey'
    if ([Lexift.Background.Source]::Free(1,32)) { throw 'hotkey unregistered' }
    Send-Key $dialog 32 18
    Wait-Window $title -Closed
    Wait-Window 'Lexift Next' -Closed
    Assert-Remaining 3
    Write-Record 'checks.jsonl' @{test=$stage; locale=$locale; dpi=$display.Dpi; cancelled=$true}

    # The previous preview succeeded, but the dismissed save must not be recent.
    Open-Image -PreviewFirst
    Open-SaveDialog 'external'
    $script:stage = 'external/cancel'
    Set-TestFocus
    if ([Desktop]::Owned($app.Id,$dialog)) { [Desktop]::Close($app.Id,$dialog) }
    Wait-Window $title -Closed
    [Threading.Thread]::Sleep(350)
    if ([Desktop]::GetForegroundWindow() -ne $source.Window) { throw 'stole focus' }
    if ([Desktop]::Owned($app.Id,$panel)) { [Desktop]::Close($app.Id,$panel) }
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    Assert-Remaining 3
    Write-Record 'checks.jsonl' @{test=$stage; locale=$locale; dpi=$display.Dpi; external_focus=$true}
}

function Test-SaveMatrix {
    $hits = @($imageSave,'app.settings','app.guide')
    $title = if ($locale -eq 'zh') { '另存为 PNG' } else { 'Save as PNG' }
    $sample = Join-Path $folder 'Lexift.png'
    Open-Image
    Open-SaveDialog 'escape'
    Close-SaveDialog
    Wait-SavePanel 'cancelled'
    Assert-Remaining 0
    if (-not $Quick) {
        Test-Rejected 'extension' 'invalid.jpg'
        [void][IO.Directory]::CreateDirectory((Join-Path $folder 'nested'))
        Test-Rejected 'scope' 'nested\blocked.png'
    }
    Open-SaveDialog 'default'
    Submit-Name
    Assert-Saved 'default' 'Lexift.png' 1
    if ($Quick) { return }
    Test-Overwrite
    Open-Image
    Open-SaveDialog 'unicode'
    Submit-Name '图片 示例.PNG'
    Assert-Saved 'unicode' '图片 示例.PNG' 2
    Open-Image
    Open-SaveDialog 'suffix'
    Submit-Name '未命名 图片'
    Assert-Saved 'suffix' '未命名 图片.png' 3
    Test-Close
}

function Test-LateImage {
    $title = if ($locale -eq 'zh') { '另存为 PNG' } else { 'Save as PNG' }
    $rows = @($clipboardRow,$imageSave) + $appRows
    Open-ContextPanel late-image
    Wait-ContextState 'only-image' -Rows $rows -Selected $clipboardRow -Headers image -Timeout 650
    Send-Key $panel 40
    Wait-ContextState 'selected-before-text' -Rows $rows -Selected $imageSave -Headers image -Timeout 650
    if ($sinceKey.ElapsedMilliseconds -ge 700) { throw 'missed initial interval' }
    Wait-ContextState 'selected-after-text' -Rows ($selectionActions + $rows) -Selected $imageSave -Headers image
    if ($sinceKey.ElapsedMilliseconds -lt 700) { throw 'selection was not delayed' }
    # No search, Tab, pointer movement or reselection between arrival and Enter.
    Open-SaveDialog 'late-image'
    Submit-Name
    Assert-Saved 'late-image' 'Lexift.png' 1
    Assert-ContextHistory 'late-image' @('image.save-png')
}

function Test-PendingOverwrite {
    $hits = @($imageSave,'app.settings','app.guide')
    $title = if ($locale -eq 'zh') { '另存为 PNG' } else { 'Save as PNG' }
    $sample = Join-Path $folder 'Lexift.png'
    Open-Image
    Open-SaveDialog 'default'
    Submit-Name
    Assert-Saved 'default' 'Lexift.png' 1
    Open-Image
    Open-SaveDialog 'nested'
    Assert-TestDirectory
    $before = (Get-FileHash -LiteralPath $sample).Hash
    $stamp = [IO.File]::GetLastWriteTimeUtc($sample)
    Submit-Name
    Confirm-Overwrite -Dismiss
    Assert-Remaining 1
    if ($stamp -ne [IO.File]::GetLastWriteTimeUtc($sample) -or
        (Get-FileHash -LiteralPath $sample).Hash -cne $before) { throw 'modified original' }
    # A subsequent request must be able to instantiate a new STA and dialog.
    Open-Image -PreviewFirst
    Open-SaveDialog 'reopen'
    Close-SaveDialog
    Wait-SavePanel 'reopened'
    Assert-Remaining 1
    Open-SaveDialog 'external-nested'
    Submit-Name
    # Activate a second controlled window, distinct from the original source.
    $origin = $source
    $source = [Lexift.Background.Source]::new()
    try {
        if ($source.Window -eq $origin.Window) { throw 'external fixture identity' }
        Confirm-Overwrite -Dismiss -External
        Assert-Remaining 1
        if ($stamp -ne [IO.File]::GetLastWriteTimeUtc($sample) -or
            (Get-FileHash -LiteralPath $sample).Hash -cne $before) { throw 'external overwrite' }
    } finally { $source.Dispose() }
}

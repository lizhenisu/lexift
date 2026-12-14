#Requires -Version 7.4
using namespace Lexift.Appearance

# Called exclusively by scripts/clipboard/run.ps1 -Mode Live after its
# guardian has proved it can back up and restore every original format.
# No clipboard API, original data, nonce, UIA text or screenshot is recorded
# by this driver. The controller owns all checks and the final restoration.

function Start-GuardedApp {
    param([Parameter(Mandatory)]$Guard)
    $script:stage = 'guarded-start'
    Set-TestProfile 'live'
    if (Test-Path -LiteralPath $directory) { throw 'profile collision' }
    if (-not [Lexift.Background.Source]::Free(1,32)) { throw 'shortcut unavailable' }
    Set-TestFocus
    $proc = [Diagnostics.Process]::new()
    $info = $proc.StartInfo
    $info.FileName = $executable
    $info.WorkingDirectory = $evidence
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    foreach ($item in '--test-profile',$identity,'--test-live-clipboard','--settings','--en') {
        $info.ArgumentList.Add($item)
    }
    Set-LexiftLiveEnvironment $Guard $info
    if (-not $proc.Start()) { throw 'test application could not start' }
    $script:app = $proc
    [void]$proc.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    [void]$proc.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
    [void][Desktop]::AllowSetForegroundWindow($app.Id)
    $marker = Join-Path $directory 'ready'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 6000) { throw 'guarded profile did not start' }
        if ([IO.File]::Exists($marker) -and [IO.File]::ReadAllText($marker) -ceq [string]$app.Id) { break }
        [Threading.Thread]::Sleep(20)
    } while ($true)
    Wait-KeyState 32 $false
    $window = Wait-Window $settingsTitle
    [Desktop]::Place($app.Id,$window,$display,810,570)
    return $window
}

function Assert-GuardedActors {
    if ($app.HasExited -or $editor.HasExited -or -not [Desktop]::Owned($editor.Id,$editorWindow) -or
        -not [Desktop]::Owned($editor.Id,$guardedEdit) -or
        [IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$app.Id) {
        throw 'controlled source or application changed'
    }
}

function Open-GuardedPanel {
    param(
        [ValidateSet('live-clipboard','live-passive','live-acquire')][string]$Mode,
        [uint32]$Version, [ValidateSet('text','image')][string]$Kind='text'
    )
    $script:scene = $Mode
    $script:stage = "$Mode/open"
    $script:anchor = $null
    Assert-GuardedActors
    if ($Version -eq 0 -or (Invoke-LexiftClipboardStep $Guard "verify $Kind") -ne $Version) {
        throw 'test sequence changed'
    }
    if ([Desktop]::GetForegroundWindow() -ne $editorWindow -or [Lexift.Background.Source]::Free(1,32)) {
        throw 'foreground target or shortcut changed'
    }
    $instruction = "$Mode $($editor.Id) $Version"
    [IO.File]::WriteAllText((Join-Path $directory 'context'),$instruction,[Text.Encoding]::ASCII)
    $client = [Desktop]::Client($app.Id,$settings)
    [Desktop]::Move(($client.Left + 25),($client.Top + 22))
    $script:sinceKey = [Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($editor.Id,$editorWindow,32,18)
    $script:panel = Wait-Window 'Lexift Next'
}

function Close-GuardedPanel {
    $script:stage = "$scene/close"
    Set-ContextScene empty
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    Assert-GuardedActors
    if ([Desktop]::GetForegroundWindow() -ne $editorWindow) { throw 'did not restore the original editor' }
    $script:panel = [IntPtr]::Zero
}

function Test-GuardedReading {
    param([uint32]$ImageVersion)
    Open-GuardedPanel live-clipboard $ImageVersion image
    Wait-ContextState 'image-ready' -Rows $imageRows -Selected $clipboardRow -Headers image
    Send-Key $panel 9
    Wait-ContextState 'image-preview' -Rows $imageRows -Selected $clipboardRow -Preview image
    Send-Key $panel 27
    Wait-ContextState 'image-closed' -Rows $imageRows -Selected $clipboardRow -Headers image
    if ((Invoke-LexiftClipboardStep $Guard 'verify image') -ne $ImageVersion) { throw 'image changed' }
    Close-GuardedPanel

    $version = Invoke-LexiftClipboardStep $Guard 'seed text'
    Open-GuardedPanel live-passive $version
    Wait-ContextState 'dual-source' -Rows $bothRows -Selected $selectionRow -Headers rich
    Send-Key $panel 9
    Wait-ContextState 'exact-edit-range' -Rows $bothRows -Selected $selectionRow -Preview selection
    Send-Key $panel 27
    Move-PastTextGroup $panel
    Wait-ContextState 'select-clipboard' -Rows $bothRows -Selected $clipboardRow
    Send-Key $panel 9
    Wait-ContextState 'exact-clipboard' -Rows $bothRows -Selected $clipboardRow -Headers rich -Preview text
    Send-Key $panel 27
    Wait-ContextState 'hide-text' -Rows $bothRows -Selected $clipboardRow
    if ((Invoke-LexiftClipboardStep $Guard 'verify text') -ne $version) { throw 'passive read changed content' }
    Close-GuardedPanel
    return $version
}

function Invoke-GuardedAcquisition {
    param([uint32]$Version)
    Open-GuardedPanel live-acquire $Version
    $rows = $clipboardRows + @('context.acquire')
    Wait-ContextState 'explicit-option' -Rows $rows -Selected $clipboardRow -Headers rich
    [Desktop]::Unicode($app.Id,$panel,'hqxzwz')
    Wait-ContextState 'explicit-choice' -Rows @('context.acquire') -Selected 'context.acquire' -Query 'hqxzwz'
    $script:stage = 'guarded-acquire'
    Assert-GuardedActors
    $authorize = "arm-copy $($editor.Id) $($guardedEdit.ToInt64()) $($app.Id)"
    if ((Invoke-LexiftClipboardStep $Guard $authorize) -ne $Version) { throw 'copy authorization changed' }
    [Desktop]::Key($app.Id,$panel,13,0)
    # The genuine EDIT is temporarily foreground. No further input may be
    # sent until the application has restored the sample and shown both rows.
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $front = [Desktop]::GetForegroundWindow()
        if ($front -notin @($editorWindow,$panel,[IntPtr]::Zero)) { throw 'foreign focus during handoff' }
        if ($front -eq $panel) {
            try {
                $tree = Read-Controls $panel
                if ($tree.ContainsKey($selectionRow) -and -not $tree.ContainsKey('context.acquire')) { break }
            } catch [Windows.Automation.ElementNotAvailableException] { }
        }
        if ($timer.ElapsedMilliseconds -gt 3800) { throw 'handoff did not complete' }
        [Threading.Thread]::Sleep(15)
    } while ($true)
    Assert-GuardedActors
    $reclaimed = Invoke-LexiftClipboardStep $Guard 'verify-restored'
    Wait-ContextState 'original-formats-restored' -Rows $bothRows -Selected $selectionRow -Headers rich
    Send-Key $panel 9
    Wait-ContextState 'exact-acquired-range' -Rows $bothRows -Selected $selectionRow -Preview selection
    Send-Key $panel 27
    Close-GuardedPanel
    return $reclaimed
}

function Get-GuardedWritePlan {
    param([ValidateSet('text','trim','selection')][string]$Kind)
    # Each success promotes its command. A fresh opening always binds the
    # action to the version just reclaimed and checked by the guardian.
    switch ($Kind) {
        text {
            return @{
                mode='live-clipboard'; initial=$clipboardRow; available=$clipboardRows
                term='copy as plain text'; matches=@($clipboardCopy); chosen=$clipboardCopy
            }
        }
        trim {
            return @{
                mode='live-clipboard'; initial=$clipboardCopy
                available=@($clipboardCopy,$clipboardRow,$clipboardTrim,$clipboardTranslation) + $appRows
                term='trim'; matches=@($clipboardTrim); chosen=$clipboardTrim
            }
        }
        selection {
            return @{
                mode='live-passive'; initial=$selectionCopy
                available=@($selectionCopy,$selectionRow,$selectionCount,$selectionTranslation,$clipboardTrim,$clipboardCopy,$clipboardRow,$clipboardTranslation) + $appRows
                term='copy as plain text'; matches=@($selectionCopy,$clipboardCopy); chosen=$selectionCopy
            }
        }
    }
}

function Invoke-GuardedWrite {
    param([uint32]$Version, [ValidateSet('text','trim','selection')][string]$Kind)
    $plan = Get-GuardedWritePlan $Kind
    Open-GuardedPanel $plan.mode $Version
    Wait-ContextState "before-$Kind" -Rows $plan.available -Selected $plan.initial -Headers rich
    [Desktop]::Unicode($app.Id,$panel,$plan.term)
    Wait-ContextState "target-$Kind" -Rows $plan.matches -Selected $plan.chosen -Query $plan.term
    Assert-GuardedActors
    if ((Invoke-LexiftClipboardStep $Guard "arm-write $($app.Id) $Kind") -ne $Version) {
        throw 'write authorization changed'
    }
    [Desktop]::Key($app.Id,$panel,13,0)
    Wait-ToolReceipt "receipt-$Kind" $editorWindow -Trim:($Kind -eq 'trim')
    Assert-GuardedActors
    $reclaimed = Invoke-LexiftClipboardStep $Guard "verify-write $Kind"
    Set-ContextScene empty
    Wait-Window 'Lexift Next' -Closed
    Assert-NoWrite
    return $reclaimed
}

function Invoke-LivePanel {
    [CmdletBinding()]
    param([Parameter(Mandatory)]$Guard, [Parameter(Mandatory)][string]$Binary)
    $wrapper = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../clipboard/live.ps1'))
    foreach ($fn in 'Get-LexiftLiveState','Set-LexiftLiveEnvironment','Invoke-LexiftClipboardStep','Stop-LexiftLiveClipboard') {
        $command = Get-Command -Name $fn -CommandType Function -ErrorAction Stop
        if ([IO.Path]::GetFullPath($command.ScriptBlock.File) -ine $wrapper) { throw 'wrong clipboard controller' }
    }
    [void](Get-LexiftLiveState $Guard)
    . (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
    . (Join-Path $PSScriptRoot 'inspect.ps1')
    . (Join-Path $PSScriptRoot 'fixture.ps1')
    . (Join-Path $PSScriptRoot 'matrix.ps1')
    . (Join-Path $PSScriptRoot 'tools.ps1')
    . (Join-Path $PSScriptRoot 'selection.ps1')
    $root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
    $executable = [IO.Path]::GetFullPath($Binary,$root)
    if (-not $executable.StartsWith((Join-Path $root 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetExtension($executable) -ine '.exe' -or -not [IO.File]::Exists($executable)) {
        throw 'expected isolated native-tests executable'
    }
    $run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
    $evidence = Join-Path $root "target/context/$run"
    New-Item -ItemType Directory -Path $evidence | Out-Null
    Write-Host "Panel evidence target/context/$run"
    $script:stage = 'guarded-setup'
    $script:observed = @{}
    $script:mismatch = ''
    $script:app = $null
    $script:ownerRunning = $false
    $script:guardedEdit = [IntPtr]::Zero
    $locale = 'en'
    $NativeSelection = 'Edit'
    $settingsTitle = 'Lexift Next · Settings'
    $uiaCache = New-Cache
    $contextCache = New-ContextCache
    $source = $null
    $cursor = $null
    $editor = [Diagnostics.Process]::new()
    $signal = "Local\LexiftContext-$([Guid]::NewGuid().ToString('N'))"
    $finished = [Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::ManualReset,$signal)
    $previous = [Desktop]::UsePhysicalCoordinates()
    try {
        $cursor = [Desktop]::Cursor()
        $displays = @([Desktop]::Displays())
        $display = $displays | Where-Object Dpi -eq 120 | Select-Object -First 1
        $origin = $displays | Where-Object Dpi -eq 96 | Select-Object -First 1
        if (-not $display -or -not $origin) { throw 'expected the preflight displays' }
        Write-Record 'session.json' @{
            release_sha256=(Get-FileHash -LiteralPath $executable).Hash; guarded=$true
            source_dpi=$origin.Dpi; panel_dpi=$display.Dpi; screenshots=$false
        }
        $source = [Lexift.Background.Source]::new()
        $imageVersion = Invoke-LexiftClipboardStep $Guard 'seed image'
        $settings = Start-GuardedApp $Guard
        $editorWindow = Start-SelectionOwner $editor $signal '' -IdentifyEdit
        $version = Test-GuardedReading $imageVersion
        $version = Invoke-GuardedAcquisition $version
        foreach ($kind in 'text','trim','selection') {
            $version = Invoke-GuardedWrite $version $kind
        }
        if ((Invoke-LexiftClipboardStep $Guard 'verify text') -ne $version) { throw 'sample changed before exit' }
        $script:stage = 'guarded-shutdown'
        Set-ContextScene empty
        Close-PreferenceProcess $settings
        Assert-NoWrite
        Write-Record 'checks.jsonl' @{test='panel-complete'; owner_alive=(-not $editor.HasExited); recovery='controller-pending'}
    } catch {
        # Keep both test actors alive while the controller checks the last
        # writer and either restores the backup or preserves a newer version.
        $failure = @{
            stage=$stage; mismatch=$mismatch; controls=$observed
            line=$_.InvocationInfo.ScriptLineNumber; error=$_.Exception.GetBaseException().GetType().Name
        }
        try { Stop-LexiftLiveClipboard $Guard }
        finally { Write-Record 'failure.json' $failure }
        throw 'guarded panel scenario stopped'
    } finally {
        try {
            [void]$finished.Set()
            if ($ownerRunning -and -not $editor.HasExited -and -not $editor.WaitForExit(1800)) {
                $editor.Kill()
                [void]$editor.WaitForExit(2000)
            }
            $editor.Dispose()
            $finished.Dispose()
        } finally {
            try {
                if ($null -ne $app) {
                    if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(3000) }
                    $app.Dispose()
                    $script:app = $null
                }
                if ($null -ne $source) { $source.Dispose() }
            } finally {
                if ($null -ne $cursor) { [Desktop]::Move($cursor.X,$cursor.Y) }
                [Desktop]::RestoreCoordinates($previous)
            }
        }
    }
}

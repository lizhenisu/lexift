using namespace Lexift.Appearance
using namespace System.Windows.Automation

# All windows come from a new child. Never enumerate tabs, attach to an
# existing browser profile, read its contents, or ask for an explicit copy.
function Start-SelectionOwner {
    param([Diagnostics.Process]$Child, [string]$Signal, [string]$Title, [switch]$IdentifyEdit,
        [switch]$UseBrowserCase)
    $start = $Child.StartInfo
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardError = $true
    $start.WorkingDirectory = $evidence
    if ($NativeSelection -eq 'Edit') {
        $script:selectionToken = '  测试 β🚀  '
        $script:selectionCharacters = 9
        $start.FileName = Join-Path $PSHOME 'pwsh.exe'
        # No console. The fixture's EDIT must be visible to receive focus.
        $start.RedirectStandardOutput = $true
        foreach ($option in '-NoProfile','-NonInteractive','-File',(Join-Path $PSScriptRoot 'edit-owner.ps1'),
            '-StopEvent',$Signal,'-MonitorDpi',([string]$origin.Dpi)) {
            $start.ArgumentList.Add($option)
        }
        if ($IdentifyEdit) { $start.ArgumentList.Add('-IdentifyEdit') }
    } else {
        $edge=$UseBrowserCase -and $BrowserProduct -eq 'Edge'
        if ($edge) {
            $relative='Microsoft/Edge/Application/msedge.exe'
            $start.FileName=Join-Path ${env:ProgramFiles(x86)} $relative
            if (![IO.File]::Exists($start.FileName)) {$start.FileName=Join-Path $env:ProgramFiles $relative}
            $expectedProduct='Microsoft Edge'
            $privateMode='--inprivate'
        } else {
            $start.FileName=Join-Path $env:ProgramFiles 'Google/Chrome/Application/chrome.exe'
            $expectedProduct='Google Chrome'
            $privateMode='--incognito'
        }
        if (![IO.File]::Exists($start.FileName) -or
            [Diagnostics.FileVersionInfo]::GetVersionInfo($start.FileName).ProductName -cne $expectedProduct) {
            throw 'controlled browser is unavailable'
        }
        $sandbox = Join-Path $evidence $Title
        if ($UseBrowserCase) {Assert-NewBrowserSandbox $sandbox $Title}
        New-Item -ItemType Directory -Path $sandbox | Out-Null
        $script:browserSandbox = $sandbox
        $page = Join-Path $sandbox 'selection.html'
        $browserProfile = Join-Path $sandbox 'profile'
        if ($UseBrowserCase) {
            $page=New-BrowserDocument $sandbox $browserProfile $Title $BrowserCase
            foreach ($arg in '--disable-component-update','--disable-default-apps','--no-pings') {
                $start.ArgumentList.Add($arg)
            }
        } else {
            # This local page selects only the synthetic text between two guards.
            # Its random title confirms that the intended tab has run the selection.
            $markup = @"
<!doctype html><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-$Title'">
<main tabindex="0">AA$($selectionToken)BB</main>
<script nonce="$Title">
const element = document.querySelector('main');
element.focus();
const text = element.firstChild;
const range = document.createRange();
range.setStart(text, 2);
range.setEnd(text, text.length - 2);
const selected = window.getSelection();
selected.removeAllRanges();
selected.addRange(range);
if (selected.toString() === text.data.slice(2, -2)) document.title = '$Title';
</script>
"@
            [IO.File]::WriteAllText($page,$markup)
        }
        foreach ($option in "--user-data-dir=$browserProfile",'--no-first-run','--no-default-browser-check',
            '--disable-background-networking','--disable-background-mode','--disable-sync','--disable-extensions',
            '--host-resolver-rules=MAP * ~NOTFOUND',$privateMode,
            "--app=$([Uri]::new($page).AbsoluteUri)") { $start.ArgumentList.Add($option) }
        if ($ForceAccessibility) { $start.ArgumentList.Add('--force-renderer-accessibility') }
        Write-Record 'checks.jsonl' @{
            test='browser'; product=$expectedProduct; version=[Diagnostics.FileVersionInfo]::GetVersionInfo($start.FileName).FileVersion
            isolated=$true; forced_accessibility=[bool]$ForceAccessibility
        }
    }
    Set-TestFocus
    if (-not $Child.Start()) { throw 'source launch failed' }
    $script:ownerRunning = $true
    [void][Desktop]::AllowSetForegroundWindow($Child.Id)
    [void]$Child.StandardError.ReadToEndAsync()
    if ($NativeSelection -eq 'Edit') {
        $ready = $Child.StandardOutput.ReadLineAsync()
        if (-not $ready.Wait(5000)) { throw 'EDIT ready timed out' }
        if ($IdentifyEdit -and $ready.Result -cmatch '^ready (-?[1-9][0-9]{0,18})$') {
            $script:guardedEdit = [IntPtr]([long]$Matches[1])
            if (-not [Desktop]::Owned($Child.Id,$guardedEdit)) { throw 'unverified EDIT handle' }
        } elseif ($IdentifyEdit -or $ready.Result -cne 'ready') {
            if ($ready.IsCompletedSuccessfully -and $ready.Result -cmatch '^failed [0-9]+ [A-Za-z]+Exception$') {
                $script:mismatch = $ready.Result
            }
            throw 'EDIT did not acquire selection'
        }
        $window = [Desktop]::Find($Child.Id,'Lexift controlled source')
    } else {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        do {
            $Child.Refresh()
            if ($Child.HasExited -or $clock.ElapsedMilliseconds -gt 9000) { throw 'isolated browser unavailable' }
            $window = $Child.MainWindowHandle
            if ([Desktop]::Owned($Child.Id,$window) -and $Child.MainWindowTitle.StartsWith($Title)) { break }
            [Threading.Thread]::Sleep(40)
        } while ($true)
        [Desktop]::Place($Child.Id,$window,$origin,840,480)
        [Threading.Thread]::Sleep(300)
    }
    if (-not [Desktop]::Owned($Child.Id,$window) -or [Desktop]::GetForegroundWindow() -ne $window -or
        -not $origin.Work.Contains([Desktop]::Client($Child.Id,$window))) {
        throw 'controlled source is not on the expected foreground display'
    }
    return $window
}

function Remove-SelectionSandbox {
    param([string]$Name)
    if (-not $browserSandbox) { return }
    $expected = [IO.Path]::GetFullPath((Join-Path $root "target/context/$run/$Name"))
    $actual = (Resolve-Path -LiteralPath $browserSandbox).ProviderPath
    if ($Name -cnotmatch '^LexiftSource-[0-9a-f]{32}$' -or $actual -cne $expected -or
        ((Get-Item -LiteralPath $actual).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'unexpected temporary profile location'
    }
    for ($retry = 0; $retry -lt 20; ++$retry) {
        try { Remove-Item -LiteralPath $actual -Force -Recurse -ErrorAction Stop; return }
        catch { if ($retry -eq 19) { throw }; [Threading.Thread]::Sleep(80) }
    }
}

function Write-BrowserSelectionDiagnostic {
    param([Diagnostics.Process]$Child, [IntPtr]$Window)
    $Child.Refresh()
    if ($Child.HasExited -or -not [Desktop]::Owned($Child.Id,$Window) -or $Child.MainWindowHandle -ne $Window -or
        -not $Child.MainWindowTitle.StartsWith($title)) { return }
    $rootNode = [AutomationElement]::FromHandle($Window)
    $selector = [PropertyCondition]::new([AutomationElement]::ControlTypeProperty,[ControlType]::Document)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($Child.HasExited -or -not [Desktop]::Owned($Child.Id,$Window)) { return }
        $docs = $rootNode.FindAll([TreeScope]::Descendants,$selector)
        if ($docs.Count -gt 0) { break }
        [Threading.Thread]::Sleep(40)
    } while ($clock.ElapsedMilliseconds -lt 1350)
    $pattern = $null
    $summary = @{
        test='owned-browser-uia'; documents=$docs.Count; lookup_ms=$clock.ElapsedMilliseconds
        root_pattern=$rootNode.TryGetCurrentPattern([TextPattern]::Pattern,[ref]$pattern)
    }
    if ($docs.Count -eq 1) {
        $doc = $docs[0]
        $summary.owned = $doc.Current.ProcessId -eq $Child.Id
        $summary.titled = $doc.Current.Name -ceq $title
        $summary.native = $doc.Current.NativeWindowHandle -ne 0
        if ($summary.owned -and $summary.titled -and -not $doc.Current.IsPassword) {
            $summary.pattern = $doc.TryGetCurrentPattern([TextPattern]::Pattern,[ref]$pattern)
            if ($summary.pattern) {
                $ranges = $pattern.GetSelection()
                $summary.range_count = $ranges.Count
                $summary.exact = $ranges.Count -eq 1 -and $ranges[0].GetText(64) -ceq $selectionToken
                if ($ranges.Count -eq 1) {
                    $node = $ranges[0].GetEnclosingElement()
                    $summary.range_in_document = $false
                    for ($depth=0; $depth -le 18; ++$depth) {
                        if ($null -eq $node -or $node.Current.ProcessId -ne $Child.Id -or $node.Current.IsPassword) { break }
                        if ([Automation]::Compare($node,$doc)) {
                            $summary.range_in_document = $true
                            $summary.enclosing_distance = $depth
                            break
                        }
                        if ([Automation]::Compare($rootNode,$node)) { break }
                        $node = [TreeWalker]::RawViewWalker.GetParent($node)
                    }
                }
            }
            if ($BrowserDiagnostic -and $before.Valid($Child.Id,$Window)) {
                $anchorNode = [AutomationElement]::FromHandle($before.Handle)
                $summary.anchor_is_root = [Automation]::Compare($rootNode,$anchorNode)
                $node = $doc
                $summary.ancestors = @()
                for ($depth=0; $depth -le 18; ++$depth) {
                    if ($null -eq $node -or $node.Current.ProcessId -ne $Child.Id) { break }
                    $summary.ancestors += @{
                        enabled=$node.Current.IsEnabled; offscreen=$node.Current.IsOffscreen
                        password=$node.Current.IsPassword
                    }
                    if ([Automation]::Compare($node,$anchorNode)) { $summary.focus_distance = $depth }
                    if ([Automation]::Compare($node,$rootNode)) { $summary.root_distance = $depth; break }
                    $node = [TreeWalker]::RawViewWalker.GetParent($node)
                }
            }
        }
    }
    Write-Record 'checks.jsonl' $summary
}

function Open-NativeSelection {
    param([Diagnostics.Process]$Child, [IntPtr]$Window,[string]$Label)
    $script:scene = $Label
    $script:stage = "$scene/open"
    $script:anchor = $null
    if ($app.HasExited -or [IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$app.Id -or
        [Lexift.Background.Source]::Free(1,32)) { throw 'application handshake failed' }
    $contextFile = Join-Path $directory 'context'
    [IO.File]::WriteAllText($contextFile,"native-selection $($Child.Id)",[Text.Encoding]::ASCII)
    $client = [Desktop]::Client($app.Id,$settings)
    [Desktop]::Move(($client.Left + 20),($client.Top + 20))
    if ($Child.HasExited -or [Desktop]::GetForegroundWindow() -ne $Window) { throw 'source focus lost' }
    if ($BrowserDiagnostic) { $before = [Lexift.Context.FocusSample]::new($Child.Id,$Window) }
    $script:sinceKey = [Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($Child.Id,$Window,32,18)
    $script:panel = Wait-Window 'Lexift Next'
    if ($BrowserDiagnostic) {
        $after = [Lexift.Context.FocusSample]::new($Child.Id,$Window)
        Write-Record 'checks.jsonl' @{
            test='owned-focus'; before=(Get-BrowserFocusFlags $before); after=(Get-BrowserFocusFlags $after)
            same=$before.Handle -eq $after.Handle
        }
        return $before
    }
}

function Assert-NativeRange {
    param([Diagnostics.Process]$Child,[IntPtr]$Window)
    try { Wait-ContextState 'selection-available' -Rows $selectionRows -Selected $selectionRow -Headers text }
    catch {
        if ($NativeSelection -eq 'Browser' -and !$expandedBrowser) { Write-BrowserSelectionDiagnostic $Child $Window }
        throw
    }
    if ($BrowserDiagnostic) { Write-BrowserSelectionDiagnostic $Child $Window }
    Send-Key $panel 9
    Wait-ContextState 'selected-range' -Rows $selectionRows -Selected $selectionRow -Headers text -Preview selection
    Send-Key $panel 27
    Wait-ContextState 'hidden-again' -Rows $selectionRows -Selected $selectionRow -Headers text
}

function Close-NativeSelection {
    param([Diagnostics.Process]$Child,[IntPtr]$Window)
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    if ($Child.HasExited -or -not [Desktop]::Owned($Child.Id,$Window) -or
        [Desktop]::GetForegroundWindow() -ne $Window) { throw 'did not restore original source' }
}

function Invoke-NativeSelection {
    param([Diagnostics.Process]$Child,[IntPtr]$Window)
    $before=Open-NativeSelection $Child $Window "native-$NativeSelection"
    Assert-NativeRange $Child $Window
    Close-NativeSelection $Child $Window
    Write-Record 'checks.jsonl' @{
        test=$scene; locale=$locale; source_dpi=$origin.Dpi; panel_dpi=$display.Dpi
        restored=$true; exact_range=$true; uia=$true; clipboard=$false
    }
    $script:panel = [IntPtr]::Zero
    Set-ContextScene empty
}

function Test-ContextSelection {
    $script:stage = "start-$NativeSelection"
    $origin = $displays | Where-Object { $_.Dpi -in 96,120 -and $_.Dpi -ne $display.Dpi } | Select-Object -First 1
    if ($null -eq $origin) { throw 'two distinct DPI displays required' }
    $nonce = [Guid]::NewGuid().ToString('N')
    $signal = "Local\LexiftContext-$nonce"
    $title = "LexiftSource-$nonce"
    $finished = [Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::ManualReset,$signal)
    $child = [Diagnostics.Process]::new()
    $script:ownerRunning = $false
    $script:browserSandbox = $null
    $window = [IntPtr]::Zero
    try {
        $window = Start-SelectionOwner $child $signal $title -IdentifyEdit:($NativeSelection -eq 'Edit') -UseBrowserCase:$expandedBrowser
        if ($expandedBrowser) {
            Test-BrowserSelection $child $window $title
        } else {
            Invoke-NativeSelection $child $window
        }
        [void]$finished.Set()
        if ($NativeSelection -eq 'Browser') { [Desktop]::Close($child.Id,$window) }
        if (-not $child.WaitForExit(5000) -or $child.ExitCode -ne 0) { throw 'source shutdown failed' }
    } finally {
        [void]$finished.Set()
        try {
            if ($ownerRunning -and -not $child.HasExited) {
                if ($window -ne [IntPtr]::Zero) { [Desktop]::Close($child.Id,$window) }
                if (-not $child.WaitForExit(1600)) { $child.Kill(); [void]$child.WaitForExit(2500) }
            }
        } finally {
            $child.Dispose()
            $finished.Dispose()
            Remove-SelectionSandbox $title
        }
    }
    Close-PreferenceProcess $settings
    $expected=if ($expandedBrowser -and $BrowserCase -in 'Password','Empty','Frames') {@('app.quit')} else {@('context.preview','app.quit')}
    Assert-ContextHistory 'native-after-quit' $expected
}

using namespace Lexift.Appearance
using namespace System.Windows.Automation

# Only the dedicated, OS-verified VS Code executable may own this window.
# Keep both the application profile and the editor profile disposable.
function Get-EditorImage {
    param([string]$Expected)
    if ($Expected -cnotmatch '\A[A-F0-9]{64}\z') { throw 'editor digest required' }
    $code=Join-Path $env:LOCALAPPDATA 'Programs/Microsoft VS Code/Code.exe'
    if (![IO.File]::Exists($code)) { $code=Join-Path $env:ProgramFiles 'Microsoft VS Code/Code.exe' }
    if ((Test-Path -LiteralPath (Join-Path (Split-Path -Parent $code) 'data')) -or
        [Diagnostics.FileVersionInfo]::GetVersionInfo($code).ProductName -cne 'Visual Studio Code' -or
        (Get-FileHash -LiteralPath $code -Algorithm SHA256).Hash -cne $Expected) {
        throw 'unexpected or portable editor'
    }
    $sign=Get-AuthenticodeSignature -LiteralPath $code
    if ($sign.Status -ne 'Valid' -or $sign.SignerCertificate.Subject -notmatch '(^|, )CN=Microsoft Corporation(,|$)') {
        throw 'verify editor publisher'
    }
    return $code
}

function New-EditorPreferences {
    param([string]$Title,[string]$Id,[string]$Folder,[bool]$Terminal=$false)
    if ($Id -cnotmatch '\A[0-9a-f]{32}\z' -or $Title -cne "LexiftSource-$Id") { throw 'invalid editor identity' }
    $terminalProfile=[ordered]@{
        path=(Join-Path $PSHOME 'pwsh.exe')
        args=@('-NoProfile','-NoLogo','-NonInteractive','-File',(Join-Path $PSScriptRoot 'terminal-source.ps1'),'-Id',$Id)
        overrideName=$true
    }
    $startup=if($Terminal){'newUntitledFile'}else{'none'}
    return [ordered]@{
        'window.title'=($Title+' ${activeEditorShort}'); 'window.restoreWindows'='none'
        'workbench.startupEditor'=$startup; 'workbench.tips.enabled'=$false
        'files.hotExit'='off'; 'editor.selectionClipboard'=$false; 'editor.detectIndentation'=$false
        'update.mode'='none'; 'telemetry.telemetryLevel'='off'
        'extensions.autoCheckUpdates'=$false; 'extensions.autoUpdate'='off'
        'git.enabled'=$false; 'git.openRepositoryInParentFolders'='never'
        'terminal.integrated.cwd'=$Folder
        'terminal.integrated.profiles.windows'=@{ LexiftProof=$terminalProfile }
        'terminal.integrated.defaultProfile.windows'='LexiftProof'
        'terminal.integrated.commandsToSkipShell'=@('workbench.action.terminal.newWithProfile',
            'workbench.action.terminal.selectAll','workbench.action.files.newUntitledFile')
        'terminal.integrated.copyOnSelection'=$false
        'terminal.integrated.enablePersistentSessions'=$false
        'terminal.integrated.shellIntegration.enabled'=$false
        'terminal.integrated.confirmOnExit'='never'
    }
}

function Get-EditorKeys {
    # Only a real selection may open an empty, unsaved tab after Lexift
    # has inspected the focused control and returned focus.
    param([bool]$Terminal)
    $scope=if($Terminal){'terminalFocus && terminalTextSelectedInFocused'}else{'editorTextFocus && editorHasSelection'}
    return @(
        @{key='f7';command='workbench.action.terminal.newWithProfile';args=@{profileName='LexiftProof';location='view'};when='editorTextFocus'}
        @{key='f9';command='workbench.action.terminal.selectAll';when='terminalFocus'}
        @{key='f8';command='workbench.action.files.newUntitledFile';when=$scope}
    )
}

function Assert-EditorTarget {
    if ($editor.HasExited -or $window -eq [IntPtr]::Zero -or
        [Desktop]::FindAtDpi($editor.Id,$caption,$origin.Dpi,[IntPtr]::Zero) -ne $window -or
        [Desktop]::GetForegroundWindow() -ne $window -or
        !$origin.Work.Contains([Desktop]::Client($editor.Id,$window))) { throw 'editor focus changed' }
    foreach($key in $pinned.Keys) {
        if ((Get-FileHash -LiteralPath $key -Algorithm SHA256).Hash -cne $pinned[$key]) { throw 'test source changed' }
    }
}

function Send-EditorGesture {
    param([ValidateSet('focus','document','new','terminal','witness')][string]$Action)
    Assert-EditorTarget
    switch ($Action) {
        'focus' { [Desktop]::Key($editor.Id,$window,49,17) }
        'document' { [Desktop]::Key($editor.Id,$window,65,17) }
        'new' { [Desktop]::Key($editor.Id,$window,118,0) }
        'terminal' { [Desktop]::Key($editor.Id,$window,120,0) }
        'witness' { [Desktop]::Key($editor.Id,$window,119,0) }
    }
}

function Write-EditorFocus {
    param([ValidateSet('initial','selected','returned','start-failed')][string]$Phase)
    # Only explicit diagnostic runs may prime the accessibility tree.
    if ($Phase -in 'initial','selected' -and !$InspectEditor) { throw 'no pre-reading' }
    Assert-EditorTarget
    $rootNode=[AutomationElement]::FromHandle($window)
    $stats=[ordered]@{test="editor-$Phase";focused='none';selected='none';visible_edit=0;docs=0
        welcome=$false;editor_focus=$false;selected_count=$false;patterns=0;selection_state=@()
        profile=$false;terminal_text=$false;trust=$false;trust_dialog=$false;launch_error=$false;requires_review=$false}
    $nodes=$rootNode.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition)
    for ($i=0; $i -lt [Math]::Min(800,$nodes.Count); $i++) {
        $node=$nodes[$i]
        if ($node.Current.ProcessId -ne $editor.Id -or $node.Current.IsOffscreen -or
            !$node.Current.IsEnabled -or $node.Current.IsPassword) { continue }
        $type=$node.Current.ControlType
        if ($Phase -eq 'start-failed') {
            $label=$node.Current.Name
            if ($label -match 'LexiftProof') { $stats.profile=$true }
            if ($label -match 'LexiftTerminal314') { $stats.terminal_text=$true }
            if ($label -match 'Workspace Trust|[Tt]rust the authors|[Rr]estricted [Mm]ode') { $stats.trust=$true }
            if ($label -match 'Creating a terminal process requires executing code|Do you trust the authors') {
                $stats.trust_dialog=$true
            }
            if ($label -match 'failed to launch|Cannot launch a terminal process|terminated with exit code|Could not find') {
                $stats.launch_error=$true
            }
            if ($label -match 'permission|blocked|consent|denied|Do you want to allow') { $stats.requires_review=$true }
        }
        if ($type -eq [ControlType]::Edit) { $stats.visible_edit++ }
        if ($type -eq [ControlType]::Document) { $stats.docs++ }
        if ($type -eq [ControlType]::Button -and $node.Current.Name -in 'Skip','Get Started','Skip for now','Continue without Sync') {
            $stats.welcome=$true
        }
        if ($node.Current.HasKeyboardFocus) {
            $stats.focused=$type.ProgrammaticName
            $stats.editor_focus=($node.Current.Name -match 'Editor content|proof[.]txt')
        }
        if ($node.Current.Name -match ('\b'+$selectionCharacters+' selected\b')) {
            $stats.selected_count=$true
        }
        if ($type -notin [ControlType]::Edit,[ControlType]::Document) { continue }
        $pattern=$null
        if ($node.TryGetCurrentPattern([TextPattern]::Pattern,[ref]$pattern)) {
            $stats.patterns++
            $ranges=$pattern.GetSelection()
            $match='other'
            if ($ranges.Count -eq 1) {
                $value=$ranges[0].GetText(64)
                if ($value -ceq $selectionToken) { $match='exact';$stats.selected=$type.ProgrammaticName }
                elseif (!$value) { $match='caret' }
                elseif ($value.Trim() -ceq $selectionToken) { $match='extra-space' }
            }
            $stats.selection_state+=@{type=$type.ProgrammaticName;focused=$node.Current.HasKeyboardFocus
                count=$ranges.Count;match=$match}
        }
    }
    Assert-EditorTarget
    Write-Record 'checks.jsonl' $stats
}

function Test-EditorSelection {
    $script:stage="editor-$NativeSelection/start"
    $origin=$displays | Where-Object { $_.Dpi -in 96,120 -and $_.Dpi -ne $display.Dpi } | Select-Object -First 1
    if (!$origin -or (Get-Process -Name 'Code' -ErrorAction SilentlyContinue)) { throw 'exclusive editor required' }
    $image=Get-EditorImage $CodeSha256
    $id=[guid]::NewGuid().ToString('N')
    $title="LexiftSource-$id"
    $terminal=$NativeSelection -eq 'Terminal'
    $caption=if($terminal){"$title Untitled-1"}else{"$title proof.txt"}
    $nextCaption=if($terminal){"$title Untitled-2"}else{"$title Untitled-1"}
    $box=Join-Path $evidence $title
    $editorProfile=Join-Path $box 'profile'
    $extensions=Join-Path $box 'extensions'
    $user=Join-Path $editorProfile 'User'
    $empty=Join-Path $box 'empty'
    foreach($dir in $box,$editorProfile,$extensions,$user,$empty) {
        [void](New-Item -ItemType Directory -Path $dir)
        if ((Get-Item -LiteralPath $dir).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'linked editor profile' }
    }
    $prefs=Join-Path $user 'settings.json'
    $keys=Join-Path $user 'keybindings.json'
    $file=Join-Path $box 'proof.txt'
    $sample='let subtotal = sum + 7'
    $config=New-EditorPreferences $title $id $empty $terminal
    if ($EditorScreenReader) { $config['editor.accessibilitySupport']='on' }
    [IO.File]::WriteAllText($prefs,($config | ConvertTo-Json -Depth 8))
    [IO.File]::WriteAllText($keys,((Get-EditorKeys $terminal) | ConvertTo-Json -Depth 4))
    $pinned=@{}
    if (!$terminal) {
        [IO.File]::WriteAllText($file,$sample)
        $pinned[$file]=(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
    }
    foreach($path in $prefs,$keys,(Join-Path $PSScriptRoot 'terminal-source.ps1')) {
        $pinned[$path]=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
    }
    $script:selectionToken=if($terminal){'LexiftTerminal314'}else{$sample}
    $script:selectionCharacters=$selectionToken.Length
    $ready=[Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::AutoReset,"Local\LexiftTerminalReady-$id")
    $stop=[Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::ManualReset,"Local\LexiftTerminalStop-$id")
    $editor=[Diagnostics.Process]::new()
    $started=$false
    $window=[IntPtr]::Zero
    $witness=$false
    try {
        $start=$editor.StartInfo
        $start.FileName=$image
        $start.WorkingDirectory=$empty
        $start.UseShellExecute=$false
        $start.CreateNoWindow=$true
        foreach($key in @($start.Environment.Keys)) {
            if ($key -like 'VSCODE_*' -or $key -in 'ELECTRON_RUN_AS_NODE','NODE_OPTIONS','NODE_PATH') {
                [void]$start.Environment.Remove($key)
            }
        }
        foreach($arg in '--new-window','--disable-extensions','--skip-welcome','--skip-release-notes',
                        '--skip-add-to-recently-opened','--user-data-dir',$editorProfile,
                        '--extensions-dir',$extensions,'--locale','en') {
            $start.ArgumentList.Add($arg)
        }
        if (!$terminal) { $start.ArgumentList.Add($file) }
        if (Get-ChildItem -LiteralPath $empty -Force) { throw 'unexpected editor working directory contents' }
        Set-TestFocus
        $started=$editor.Start()
        if (!$started) { throw 'isolated editor did not start' }
        [void][Desktop]::AllowSetForegroundWindow($editor.Id)
        $timer=[Diagnostics.Stopwatch]::StartNew()
        do {
            if ($editor.HasExited -or $timer.Elapsed.TotalSeconds -gt 20) { throw 'isolated editor unavailable' }
            [Threading.Thread]::Sleep(80)
            $window=[Desktop]::Find($editor.Id,$caption)
        } while ($window -eq [IntPtr]::Zero)
        $script:stage="editor-$NativeSelection/place"
        [Desktop]::Place($editor.Id,$window,$origin,900,630)
        [Threading.Thread]::Sleep(1900)
        Assert-EditorTarget
        Write-Record 'checks.jsonl' @{
            test='isolated-editor'; version=[Diagnostics.FileVersionInfo]::GetVersionInfo($image).FileVersion
            digest=$CodeSha256; locale=$locale; source_dpi=$origin.Dpi; panel_dpi=$display.Dpi; terminal=$terminal
            diagnostic=[bool]$InspectEditor; screen_reader=[bool]$EditorScreenReader
        }
        $script:stage="editor-$NativeSelection/select"
        Send-EditorGesture 'focus'
        [Threading.Thread]::Sleep(300)
        if ($InspectEditor) { Write-EditorFocus 'initial' }
        if ($terminal) {
            Send-EditorGesture 'new'
            if (!$ready.WaitOne(12000)) {
                $script:stage='editor-Terminal/ready'
                Write-EditorFocus 'start-failed'
                throw 'terminal not ready'
            }
            [Threading.Thread]::Sleep(700)
            Send-EditorGesture 'terminal'
        } else {
            Send-EditorGesture 'document'
        }
        [Threading.Thread]::Sleep(250)
        Assert-EditorTarget
        if ($InspectEditor) { Write-EditorFocus 'selected' }
        try {
            Invoke-NativeSelection $editor $window
        } finally {
            # On failure only, dismiss the known Lexift panel before checking
            # whether the external control still has a selection.
            if ($panel -ne [IntPtr]::Zero -and [Desktop]::GetForegroundWindow() -eq $panel -and
                [Desktop]::Owned($app.Id,$panel)) {
                try { Close-NativeSelection $editor $window } catch {}
            }
            if (!$editor.HasExited -and [Desktop]::GetForegroundWindow() -eq $window) {
                try { Write-EditorFocus 'returned' } catch { Write-Record 'checks.jsonl' @{test='editor-diagnostic-failed';line=$_.InvocationInfo.ScriptLineNumber} }
                if ($ready.WaitOne(0)) { throw 'extra terminal signal' }
                Send-EditorGesture 'witness'
                $timer.Restart()
                while (!$editor.HasExited -and $timer.ElapsedMilliseconds -lt 3000) {
                    if ([Desktop]::GetForegroundWindow() -ne $window) { break }
                    if ([Desktop]::FindAtDpi($editor.Id,$nextCaption,$origin.Dpi,[IntPtr]::Zero) -eq $window) {
                        $witness=$true
                        break
                    }
                    [Threading.Thread]::Sleep(40)
                }
            }
            Write-Record 'checks.jsonl' @{
                test='selection-witness'; locale=$locale; source_dpi=$origin.Dpi; terminal=$terminal; fired=$witness
            }
        }
        $script:stage="editor-$NativeSelection/witness"
        if (!$witness) { throw 'editor did not confirm selection' }
        [void]$stop.Set()
        [Desktop]::Close($editor.Id,$window)
        if (!$editor.WaitForExit(8000) -or $editor.ExitCode) { throw 'editor did not close' }
    } finally {
        [void]$stop.Set()
        try {
            if ($started -and !$editor.HasExited) {
                if ($window -ne [IntPtr]::Zero -and [Desktop]::Owned($editor.Id,$window)) {
                    [Desktop]::Close($editor.Id,$window)
                }
                if (!$editor.WaitForExit(3000)) {
                    $editor.Kill($true)
                    [void]$editor.WaitForExit(3000)
                }
            }
        } finally {
            $editor.Dispose()
            $ready.Dispose()
            $stop.Dispose()
        }
    }
    Close-PreferenceProcess $settings
    Assert-ContextHistory 'native-after-quit' @('context.preview','app.quit')
}

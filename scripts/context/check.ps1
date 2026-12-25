#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace System.Drawing
using namespace System.Drawing.Imaging
using namespace System.Management.Automation.Language

# Offline checks only. Do not create a window, send input or read the desktop.
$ErrorActionPreference = 'Stop'
foreach ($scriptFile in Get-ChildItem -LiteralPath $PSScriptRoot -Filter '*.ps1' -File) {
    $parseErrors = $null
    [void][Parser]::ParseFile($scriptFile.FullName,[ref]$null,[ref]$parseErrors)
    if ($parseErrors.Count) { throw $parseErrors[0] }
}
. (Join-Path $PSScriptRoot 'browser-cases.ps1')
Test-BrowserFixtures
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot 'inspect.ps1')
. (Join-Path $PSScriptRoot 'fixture.ps1')
. (Join-Path $PSScriptRoot 'matrix.ps1')
. (Join-Path $PSScriptRoot 'tools.ps1')
. (Join-Path $PSScriptRoot 'live.ps1')
. (Join-Path $PSScriptRoot 'preview.ps1')
. (Join-Path $PSScriptRoot 'browser-focus.ps1')
[void](New-ContextCache)
if ($longText.Length -ne 1412 -or $longText.Substring(0,1024) -notmatch 'Line 29 [A-Z]+$') {
    throw 'incorrect long fixture'
}
if ($richText.Trim() -cne $plainBody -or ($richText.Length - $plainBody.Length) -ne 6 -or
    $richText[0] -ne [char]0x3000 -or $richText[-1] -ne [char]0x3000) { throw 'incorrect whitespace fixture' }
if ((Get-FixtureReceipt 'text.trim' 'clipboard' 'abc') -cne
    'text.trim clipboard BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD') { throw 'invalid SHA256' }
# Pure routing only. No live guard, process or clipboard is acquired here.
foreach ($kind in 'text','trim','selection') {
    $plan = Get-GuardedWritePlan $kind
    if ($plan.available[0] -ne $plan.initial -or $plan.matches[0] -ne $plan.chosen -or
        $plan.available -notcontains $plan.chosen -or
        ($plan.mode -eq 'live-passive') -ne ($kind -eq 'selection') -or
        ($plan.chosen -eq $selectionCopy) -ne ($kind -eq 'selection') -or
        ($plan.chosen -eq $clipboardTrim) -ne ($kind -eq 'trim')) { throw 'incorrect controlled routing' }
}

function Assert-Rejected {
    param([scriptblock]$Invalid)
    try { & $Invalid | Out-Null }
    catch { return }
    throw 'an invalid fixture passed'
}

. (Join-Path $PSScriptRoot 'editor.ps1')
$id='00000000000000000000000000000001'
$preferences=New-EditorPreferences "LexiftSource-$id" $id 'test'
$proof=$preferences['terminal.integrated.profiles.windows'].LexiftProof
if ($preferences.Contains('editor.accessibilitySupport') -or
    $preferences['workbench.startupEditor'] -cne 'none' -or
    $preferences['terminal.integrated.copyOnSelection'] -ne $false -or
    $preferences['terminal.integrated.enablePersistentSessions'] -ne $false -or
    $preferences['terminal.integrated.shellIntegration.enabled'] -ne $false -or
    $preferences['terminal.integrated.defaultProfile.windows'] -cne 'LexiftProof' -or
    $preferences['window.restoreWindows'] -cne 'none' -or $preferences['telemetry.telemetryLevel'] -cne 'off' -or
    $preferences['extensions.autoUpdate'] -cne 'off' -or
    $proof.path -cne (Join-Path $PSHOME 'pwsh.exe') -or $proof.args.Count -ne 7 -or
    $proof.args[0] -cne '-NoProfile' -or $proof.args[2] -cne '-NonInteractive' -or
    $proof.args[4] -cne (Join-Path $PSScriptRoot 'terminal-source.ps1') -or
    $proof.args[6] -cne $id) { throw 'terminal profile is not isolated' }
foreach($terminal in $false,$true) {
    $bind=@(Get-EditorKeys $terminal)
    if ($bind.Count -ne 3 -or $bind[2].key -cne 'f8' -or
        $bind[2].command -cne 'workbench.action.files.newUntitledFile' -or
        $bind[0].command -cne 'workbench.action.terminal.newWithProfile' -or
        $bind[0].args.profileName -cne 'LexiftProof' -or
        $bind[2].when.Contains('terminalTextSelectedInFocused') -ne $terminal -or
        $bind[2].when.Contains('editorHasSelection') -eq $terminal -or
        $bind[1].command -cne 'workbench.action.terminal.selectAll') {
        throw 'invalid selection witness'
    }
}
Assert-Rejected { New-EditorPreferences 'uncontrolled' $id 'test' }
Assert-Rejected { New-EditorPreferences 'LexiftSource-../' '../' 'test' }

# Run only the synthetic, non-interactive terminal source with both event
# handles and redirected pipes. Never start the editor in offline tests.
function Test-TerminalSource {
    $nonce=[guid]::NewGuid().ToString('N')
    $config=New-EditorPreferences "LexiftSource-$nonce" $nonce $PSScriptRoot $true
    if ($config['workbench.startupEditor'] -cne 'newUntitledFile' -or
        $config['terminal.integrated.cwd'] -cne $PSScriptRoot -or
        @($config.Keys|Where-Object { $_ -like '*trust*' }).Count) { throw 'unexpected terminal startup' }
    $profileInfo=$config['terminal.integrated.profiles.windows'].LexiftProof
    $ready=[Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::AutoReset,"Local\LexiftTerminalReady-$nonce")
    $stop=[Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::ManualReset,"Local\LexiftTerminalStop-$nonce")
    $process=[Diagnostics.Process]::new()
    $started=$false
    try {
        $start=$process.StartInfo
        $start.FileName=$profileInfo.path
        foreach($arg in $profileInfo.args) { $start.ArgumentList.Add($arg) }
        $start.UseShellExecute=$false
        $start.CreateNoWindow=$true
        $start.RedirectStandardOutput=$true
        $start.RedirectStandardError=$true
        $start.RedirectStandardInput=$true
        $started=$process.Start()
        if (!$started) { throw 'terminal source did not start' }
        $process.StandardInput.Close()
        $output=$process.StandardOutput.ReadToEndAsync()
        $errors=$process.StandardError.ReadToEndAsync()
        if (!$ready.WaitOne(8000) -or $process.HasExited) { throw 'no terminal readiness' }
        [void]$stop.Set()
        if (!$process.WaitForExit(5000) -or $process.ExitCode -or $ready.WaitOne(0) -or
            $output.GetAwaiter().GetResult() -cne 'LexiftTerminal314' -or
            $errors.GetAwaiter().GetResult()) { throw 'terminal source output or exit' }
    } finally {
        [void]$stop.Set()
        try {
            if ($started -and !$process.WaitForExit(1500)) { $process.Kill($true) }
        } finally {
            $process.Dispose()
            $ready.Dispose()
            $stop.Dispose()
        }
    }
}
Test-TerminalSource

foreach ($token in $selectionToken,$clipboardToken) {
    Assert-PrivateField 'panel-preview' 'name' $token
    Assert-Rejected { Assert-PrivateField 'panel-preview' 'help' $token }
    Assert-Rejected { Assert-PrivateField 'source-selection' 'name' $token }
    Assert-Rejected { Assert-PrivateField '' 'value' $token }
}

foreach ($locale in 'zh','en') {
    $tree = @{}
    $y = 0
    $ids = @('panel-search','source-selection') + $selectionActions + @('source-clipboard') + $clipboardActions + @('source-app') + $appRows
    foreach ($id in $ids) {
        $tree[$id] = @{
            name=''; value=''; focused=($id -eq 'panel-search'); enabled=$true
            visible=$true; selected=($id -eq $selectionRow); bounds=@{Top=$y}
        }
        $y += 25
    }
    $tree['app.settings'].name = if ($locale -eq 'zh') { '打开设置…' } else { 'Open settings…' }
    $tree[$selectionCopy].name = if ($locale -eq 'zh') { '复制为纯文本 · 选中文字' } else { 'Copy as plain text · Selection' }
    $tree[$selectionCount].name = if ($locale -eq 'zh') { '统计字数 · 选中文字' } else { 'Count words · Selection' }
    $tree[$clipboardCopy].name = if ($locale -eq 'zh') { '复制为纯文本 · 剪贴板' } else { 'Copy as plain text · Clipboard' }
    $tree[$clipboardTrim].name = if ($locale -eq 'zh') { '去除首尾空白并复制 · 剪贴板' } else { 'Trim and copy · Clipboard' }
    $tree['source-selection'].name = if ($locale -eq 'zh') { '选中文字 12 个字符' } else { 'Selection 12 characters' }
    $tree['source-clipboard'].name = if ($locale -eq 'zh') { '剪贴板 18 个字符' } else { 'Clipboard 18 characters' }
    $argsForBoth = @($tree,$bothRows,$selectionRow,'','','','text')
    if (Get-ContextMismatch @argsForBoth) { throw 'synthetic dual source rejected' }
    $tree['panel-preview'] = @{name="Metadata  $selectionToken"; visible=$true}
    if ((Get-ContextMismatch @argsForBoth) -ne 'unexpected-preview') { throw 'unexpected preview accepted' }
    $argsForBoth[4] = 'selection'
    if (Get-ContextMismatch @argsForBoth) { throw 'expected preview rejected' }
    $tree['panel-preview'].name = $clipboardToken
    if ((Get-ContextMismatch @argsForBoth) -ne 'preview-source') { throw 'wrong source accepted' }
    $tree[$clipboardRow].selected = $true
    if ((Get-ContextMismatch @argsForBoth) -ne 'selected-target') { throw 'multiple selections accepted' }
    $tree['panel-search'].focused = $false
    if ((Get-ContextMismatch @argsForBoth) -ne 'input-focus') { throw 'lost focus accepted' }
}

function New-PixelSample {
    param([Bitmap]$Bitmap)
    $rect = [Rectangle]::new(0,0,$Bitmap.Width,$Bitmap.Height)
    $locked = $Bitmap.LockBits($rect,[ImageLockMode]::ReadOnly,[PixelFormat]::Format32bppRgb)
    try { return [Pixels]::new($locked.Scan0,$locked.Stride,$Bitmap.Width,$Bitmap.Height) }
    finally { $Bitmap.UnlockBits($locked) }
}

foreach ($theme in 'light','dark') {
    $bitmap = [Bitmap]::new(200,120,[PixelFormat]::Format32bppRgb)
    $background = if ($theme -eq 'light') { 'f8f8fb' } else { '26262b' }
    $stripe = if ($theme -eq 'light') { 'f4aabf' } else { '8c435a' }
    $paint = [Graphics]::FromImage($bitmap)
    try {
        foreach ($r in @(@('3b6bd8',25,15,75,90),@('1fa688',100,15,75,90),@($background,80,40,40,40),@($stripe,25,15,4,90))) {
            $brush = [SolidBrush]::new([ColorTranslator]::FromHtml("#$($r[0])"))
            try { $paint.FillRectangle($brush,$r[1],$r[2],$r[3],$r[4]) }
            finally { $brush.Dispose() }
        }
    } finally { $paint.Dispose() }
    try {
        $sample = New-PixelSample $bitmap
        $metrics = Measure-ImagePreview $sample $bitmap
        if ($metrics.width -ne 150 -or $metrics.height -ne 90 -or $metrics.blue -ne 5590 -or
            $metrics.green -ne 5950 -or $metrics.half_alpha -ne 360) { throw 'sample geometry or colors incorrect' }
        $bitmap.SetPixel(100,60,[Color]::Black)
        Assert-Rejected { Measure-ImagePreview $sample $bitmap }
        $bitmap.RotateFlip([RotateFlipType]::RotateNoneFlipX)
        $sample = New-PixelSample $bitmap
        Assert-Rejected { Measure-ImagePreview $sample $bitmap }
    } finally { $bitmap.Dispose() }
}
Write-Output 'Offline context checks passed. No desktop or clipboard access.'

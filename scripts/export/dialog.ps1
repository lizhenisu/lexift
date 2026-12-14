using namespace Lexift.Appearance
using namespace Lexift.Export
using namespace System.Windows.Automation

# Shell controls can contain personal paths. Query only the foreground edit
# of our owned dialog and the known Yes/No buttons of its modal prompt.
function Test-Name {
    param([IntPtr]$Window, [string]$Expected)
    if ([DialogProbe]::Matches($app.Id,$Window,$panel,$Expected)) { return $true }
    if ($Expected -ceq 'Lexift.png' -and [DialogProbe]::Matches($app.Id,$Window,$panel,'Lexift')) {
        # Shell may hide the known suffix. The decoded output must still have it.
        $script:observed.hidden_suffix = $true
        return $true
    }
    return $false
}

function Assert-TestDirectory {
    if ($identity -cnotmatch '^exp(en|zh)(96|120)-[a-f0-9]{32}$') { throw 'profile' }
    $dir = $root
    foreach ($part in 'target','m6','export',$identity) {
        $dir = Join-Path $dir $part
        if (-not [IO.Directory]::Exists($dir) -or
            ([IO.File]::GetAttributes($dir) -band [IO.FileAttributes]::ReparsePoint)) { throw 'directory' }
    }
    if ($dir -cne $folder) { throw 'scope' }
    foreach ($file in [IO.Directory]::EnumerateFiles($dir)) {
        if ([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReparsePoint) { throw 'link' }
    }
    foreach ($child in [IO.Directory]::EnumerateDirectories($dir)) {
        if ([IO.Path]::GetFileName($child) -cne 'nested' -or
            ([IO.File]::GetAttributes($child) -band [IO.FileAttributes]::ReparsePoint)) { throw 'unexpected folder' }
        if ([IO.Directory]::GetFileSystemEntries($child).Length -ne 0) { throw 'nested output' }
    }
}

function Open-SaveDialog {
    param([string]$Check)
    $script:stage = "$Check/launch"
    $script:observed = @{}
    $script:mismatch = ''
    if ($scene -cnotin 'image','late-image' -or
        [IO.File]::ReadAllText((Join-Path $directory 'context')).Trim() -cne $scene) { throw 'scene' }
    Send-Key $panel 13
    $script:dialog = Wait-Window $title
    $script:stage = "$Check/default"
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($timer.ElapsedMilliseconds -ge 3500) { throw 'filename' }
        [Threading.Thread]::Sleep(25)
        $script:observed.modal = [DialogProbe]::Modal($app.Id,$dialog,$panel)
        $script:observed.edit = [DialogProbe]::Edit($app.Id,$dialog,$panel) -ne [IntPtr]::Zero
    } until (Test-Name $dialog 'Lexift.png')
    Assert-TestDirectory
    Write-Record 'checks.jsonl' @{
        test=$stage; locale=$locale; dpi=$display.Dpi; dialog_dpi=[Desktop]::GetDpiForWindow($dialog)
        owned=$true; default_png=$true; modal=$true
    }
}

function Submit-Name {
    param([string]$Name='Lexift.png')
    if ($Name -cnotin 'Lexift.png','图片 示例.PNG','未命名 图片','invalid.jpg','nested\blocked.png') {
        throw 'unsupported fixture'
    }
    Assert-TestDirectory
    if (-not (Test-Name $dialog 'Lexift.png')) { throw 'filename unavailable' }
    if ($Name -cne 'Lexift.png') {
        Send-Key $dialog 65 17
        if (-not (Test-Name $dialog 'Lexift.png')) { throw 'lost edit' }
        [Desktop]::Unicode($app.Id,$dialog,$Name)
        [Threading.Thread]::Sleep(100)
    }
    if (-not (Test-Name $dialog $Name)) { throw 'entry differed' }
    Send-Key $dialog 13
}

function Confirm-Overwrite {
    param([switch]$Decline, [switch]$Modify, [switch]$Dismiss, [switch]$External)
    $script:stage = if ($External) { 'overwrite/external' } elseif ($Dismiss) { 'overwrite/dismiss' } elseif ($Decline) { 'overwrite/decline' }
        elseif ($Modify) { 'overwrite/change' } else { 'overwrite/approve' }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($timer.ElapsedMilliseconds -ge 3500) { throw 'prompt' }
        [Threading.Thread]::Sleep(20)
        $prompt = [Desktop]::GetForegroundWindow()
    } until ([DialogProbe]::Modal($app.Id,$prompt,$dialog))
    $script:stage += '/buttons'
    [Threading.Thread]::Sleep(120)
    $provider = [AutomationElement]::FromHandle($prompt)
    $condition = [Condition]::TrueCondition
    $script:observed.confirm_title = $provider.Current.Name -in 'Confirm Save As','确认另存为'
    if (-not $observed.confirm_title) { throw 'not the overwrite prompt' }
    do {
        $buttons = @{}
        $items = $provider.FindAll([TreeScope]::Descendants,$condition)
        foreach ($item in $items) {
            if ($item.Current.ProcessId -ne $app.Id -or -not $item.Current.IsEnabled) { continue }
            $id = $item.Current.AutomationId
            $name = $item.Current.Name.Replace('&','')
            if ($id -in '6','CommandButton_6' -or $name -in 'Yes','Yes (Y)','是(Y)','是') { $id = '6' }
            elseif ($id -in '7','CommandButton_7' -or $name -in 'No','No (N)','否(N)','否') { $id = '7' }
            else { continue }
            if ($buttons.ContainsKey($id)) { throw 'ambiguous button' }
            $buttons[$id] = $true
        }
        $script:observed.controls = $items.Count
        $script:observed.matched = $buttons.Count
        if ($timer.ElapsedMilliseconds -ge 3500) { throw 'not overwrite buttons' }
        [Threading.Thread]::Sleep(25)
    } until ($buttons.Count -eq 2)
    if ($Modify) {
        Assert-TestDirectory
        [IO.File]::WriteAllBytes($sample,[byte[]](42,93,15,7,23))
    }
    if (-not [DialogProbe]::Modal($app.Id,$prompt,$dialog)) { throw 'lost prompt' }
    if ($Dismiss) {
        if ([Lexift.Background.Source]::Free(1,32)) { throw 'shortcut no longer registered' }
        $script:observed.nested = [DialogProbe]::IsNestedPrompt($app.Id,$prompt,$dialog)
        if ($External) {
            Set-TestFocus
            if (-not [Desktop]::Owned($app.Id,$prompt)) { throw 'prompt closed before dismissal' }
        }
        $timer.Restart()
        if ($External) { [Desktop]::Key($PID,$source.Window,32,18) }
        else { Send-Key $prompt 32 18 }
        do {
            $script:observed.panel_visible = [Desktop]::Owned($app.Id,$panel)
            $script:observed.dialog_visible = [Desktop]::Owned($app.Id,$dialog)
            $script:observed.prompt_visible = [Desktop]::Owned($app.Id,$prompt)
            if ($observed.prompt_visible -and -not $observed.dialog_visible) { throw 'orphaned prompt' }
            if ($observed.dialog_visible -and -not $observed.panel_visible) { throw 'orphaned dialog' }
            if (-not $observed.panel_visible) { break }
            $script:observed.elapsed_ms = $timer.ElapsedMilliseconds
            if ($timer.ElapsedMilliseconds -ge 1800) { throw 'nested cancellation timeout' }
            [Threading.Thread]::Sleep(20)
        } while ($true)
        Wait-Window $title -Closed
        Wait-Window 'Lexift Next' -Closed
        if ($External) {
            [Threading.Thread]::Sleep(150)
            if ([Desktop]::GetForegroundWindow() -ne $source.Window) { throw 'stole external focus' }
        }
        Write-Record 'checks.jsonl' @{
            test=$stage; locale=$locale; dpi=$display.Dpi; cancelled=$true
            nested=$observed.nested; closed_ms=$timer.ElapsedMilliseconds
        }
        return
    }
    # Enter must decline by default. Affirmative replacement requires Y.
    $choice = if ($Decline) { 13 } else { 89 }
    Send-Key $prompt $choice
    Write-Record 'checks.jsonl' @{test=$stage; locale=$locale; dpi=$display.Dpi; confirmed=(-not $Decline)}
}

function Close-SaveDialog {
    if (-not [DialogProbe]::Modal($app.Id,$dialog,$panel)) { throw 'dialog unavailable' }
    Send-Key $dialog 27
    Wait-Window $title -Closed
    if ((Wait-Window 'Lexift Next') -ne $panel) { throw 'panel replaced' }
}

function Assert-Remaining {
    param([int]$Count)
    Assert-TestDirectory
    $files = [IO.Directory]::GetFiles($folder)
    if ($files.Length -ne $Count) { throw 'unexpected output count' }
    foreach ($file in $files) {
        if ([IO.Path]::GetDirectoryName($file) -cne $folder -or
            [IO.Path]::GetFileName($file) -cnotin 'Lexift.png','图片 示例.PNG','未命名 图片.png') {
            throw 'unexpected output path'
        }
    }
}

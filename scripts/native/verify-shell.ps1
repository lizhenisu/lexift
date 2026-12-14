#Requires -Version 7.4
#Requires -PSEdition Core
<#
Run in an unlocked Windows 11 desktop with a Chinese input method selected.
The script opens only its own fixture windows and the Release --probe process.
Do not run concurrently with other desktop tests. Calibration alone checks the
harness and must never count as product evidence.
#>
[CmdletBinding()]
param(
    [ValidateSet('All', 'Calibration', 'Input', 'Focus', 'Shell', 'Dpi', 'Keyboard')]
    [string]$Scenario = 'All',
    [ValidatePattern('^[0-9a-fA-F]{64}$')]
    [string]$Snapshot,
    [switch]$English
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type -AssemblyName System.Windows.Forms, UIAutomationClient, UIAutomationTypes
Add-Type -Path "$PSScriptRoot/ShellProbe.cs"
. "$PSScriptRoot/switcher.ps1"
. "$PSScriptRoot/interaction.ps1"

function Wait-Events([int]$Milliseconds) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 10
    } while ($clock.ElapsedMilliseconds -lt $Milliseconds)
}

function Wait-Condition([scriptblock]$Condition, [int]$Timeout = 3000) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (!( & $Condition )) {
        if ($clock.ElapsedMilliseconds -gt $Timeout) { throw 'Timed out waiting for native state.' }
        Wait-Events 18
    }
}

function Add-Check([string]$Name, [bool]$Passed, [hashtable]$Evidence = @{}) {
    $checks.Add([ordered]@{ name = $Name; passed = $Passed; evidence = $Evidence })
    if (!$Passed) { throw "Check failed ($Name)." }
}

function New-Fixture([string]$Title, [int]$Row = 0) {
    $screen = [Windows.Forms.Screen]::AllScreens | Where-Object { !$_.Primary } | Select-Object -First 1
    if (!$screen) { $screen = [Windows.Forms.Screen]::PrimaryScreen }
    $bounds = $screen.WorkingArea
    $form = [Windows.Forms.Form]::new()
    $form.StartPosition = 'Manual'
    $form.FormBorderStyle = 'None'
    $form.Text = "Lexift Next · $Title"
    $form.Width = 560
    $form.Height = 240
    $form.Location = [Drawing.Point]::new($bounds.Left + 32, $bounds.Top + 32 + $Row * 280)
    $form.BackColor = [Drawing.Color]::Lavender
    $form.Show()
    return $form
}

function Set-FixtureFocus($Form) {
    if ([ShellProbe]::GetForegroundWindow() -ne $Form.Handle) {
        $Form.TopMost = $true
        try {
            $Form.Activate()
            Wait-Events 100
            if ([ShellProbe]::GetForegroundWindow() -ne $Form.Handle) {
                $point = $Form.PointToScreen([Drawing.Point]::new(32, 32))
                [ShellProbe]::ClickFixture($Form.Handle, $PID, $point.X, $point.Y)
            }
            Wait-Condition { [ShellProbe]::GetForegroundWindow() -eq $Form.Handle }
        } finally { $Form.TopMost = $false }
    }
    Wait-Events 100
}

function Test-Calibration {
    $controls = [Collections.Generic.List[Windows.Forms.Form]]::new()
    try {
        foreach ($role in 'Panel', 'Settings', 'Hint') { $controls.Add((New-Fixture $role 1)) }
        Test-Switcher 'positive' -Panel 1 -Settings 1 -Hint 1
    } finally {
        foreach ($form in $controls) { $form.Dispose() }
    }
    Wait-Events 450
    Test-Switcher 'negative'
    $taskbar = Get-TaskbarCounts
    Add-Check 'negative.taskbar' ($taskbar.total -gt 0 -and $taskbar.matching -eq 0) $taskbar
}

function Read-Probe {
    $read = $probe.StandardOutput.ReadLineAsync()
    Wait-Condition { $read.IsCompleted } 10000
    if (!$read.Result) { throw 'Probe exited unexpectedly.' }
    return $read.Result | ConvertFrom-Json
}

function Invoke-Probe([string]$Command) {
    $probe.StandardInput.WriteLine($Command)
    $answer = Read-Probe
    if (!$answer.ok) { throw "Probe rejected $Command." }
    return $answer
}

function Find-ProbeWindow([string]$Role) {
    return [ShellProbe]::ProbeWindow($probe.Id, "Lexift Next · $Role")
}

function Save-WindowFrame([IntPtr]$Handle, [string]$Name) {
    $area = [ShellProbe]::ClearClient($Handle, $probe.Id)
    $image = [Drawing.Bitmap]::new($area.Right - $area.Left, $area.Bottom - $area.Top)
    try {
        $brush = [Drawing.Graphics]::FromImage($image)
        try { $brush.CopyFromScreen($area.Left, $area.Top, 0, 0, $image.Size) }
        finally { $brush.Dispose() }
        if (!$area.Equals([ShellProbe]::ClearClient($Handle, $probe.Id))) { throw 'Layout changed during capture.' }
        $image.Save((Join-Path $directory.FullName "$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
    } finally { $image.Dispose() }
}

function Test-Role([string]$Role, [IntPtr]$Handle, [string]$Case) {
    $first = $events.FirstStyle($Handle)
    $current = [ShellProbe]::Style($Handle)
    $expected = switch ($Role) {
        Settings { 0x40000 } # WS_EX_APPWINDOW
        Panel { 0x80 } # WS_EX_TOOLWINDOW
        Hint { 0x08000080 } # also WS_EX_NOACTIVATE
    }
    $mask = 0x08040080
    $pass = ($first -band $mask) -eq $expected -and ($current -band $mask) -eq $expected
    Add-Check "$Case.role" $pass @{ showEvent = $first; current = $current; dpi = [ShellProbe]::GetDpiForWindow($Handle) }
}

function Open-ProbeWindow([string]$Role, [string]$Screen, [string]$Case) {
    Set-FixtureFocus $sourceWindow
    $events.Reset()
    if (![ShellProbe]::AllowSetForegroundWindow($probe.Id)) { throw 'Foreground grant unavailable.' }
    $null = Invoke-Probe "open $($Role.ToLowerInvariant()) $Screen"
    Wait-Condition { [ShellProbe]::Shown((Find-ProbeWindow $Role)) }
    $handle = Find-ProbeWindow $Role
    # Let DWM finish the standard settings window's initial scale transition.
    # The independent SHOW-event observer has already sampled its native style.
    Wait-Events $(if ($Role -eq 'Settings') { 350 } else { 160 })
    Test-Role $Role $handle $Case
    if ($Role -eq 'Hint') {
        $protected = !$events.Activated($handle) -and [ShellProbe]::GetForegroundWindow() -eq $sourceWindow.Handle
        Add-Check "$Case.noActivation" $protected
    } else {
        Add-Check "$Case.activation" ([ShellProbe]::GetForegroundWindow() -eq $handle)
    }
    Save-WindowFrame $handle $Case
    return $handle
}

function Close-ProbeWindow([string]$Role) {
    $null = Invoke-Probe "close $($Role.ToLowerInvariant())"
    Wait-Condition { (Find-ProbeWindow $Role) -eq 0 }
}

function Test-ChineseInput([string]$Screen) {
    $case = "input.$Screen"
    $panel = Open-ProbeWindow 'Panel' $Screen $case
    $dpi = [ShellProbe]::GetDpiForWindow($panel)
    $status = Invoke-Probe 'status panel'
    $ready = $status.active -and $status.visible -and $status.focused -and !$status.composing -and $status.chars -eq 0 -and
        $status.dpi -eq $dpi -and $status.scale -eq ($dpi / 96)
    Add-Check "$case.ready" $ready @{ nativeDpi = $dpi; scale = $status.scale }
    $language = [ShellProbe]::Language($panel)
    Add-Check "$case.chinese" ($language -eq 0x804) @{ language = $language }

    $before = [ShellProbe]::Visible()
    foreach ($key in 'SHEZHI'.ToCharArray()) {
        [ShellProbe]::Chord($panel, $probe.Id, [int]$key)
        Wait-Events 45
    }
    Wait-Events 280
    $during = Invoke-Probe 'status panel'
    $candidate = [ShellProbe]::Visible() | Where-Object {
        $_ -notin $before -and [ShellProbe]::Shown($_) -and
        [ShellProbe]::ClassName($_) -match '^WeType\.NativeCandidate\.Direct2D|^Microsoft\.UI\.Content\.PopupWindowSite\.Bridge$|^IME_Candidate$'
    } | Select-Object -First 1
    Add-Check "$case.composition" ($during.composing -and !$during.matched -and $during.active -and $null -ne $candidate) @{
        composing = $during.composing
        newCandidate = $null -ne $candidate
    }
    $box = [ShellProbe]::Rect($candidate)
    $window = [ShellProbe]::Rect($panel)
    $work = [Windows.Forms.Screen]::FromHandle($panel).WorkingArea
    $aligned = $box.Left -ge $window.Left -and $box.Left -lt $window.Right -and
        $box.Top -ge $window.Top -and $box.Top -lt $window.Bottom -and
        $box.Right -le $work.Right -and $box.Bottom -le $work.Bottom -and
        $box.Right -gt $box.Left -and $box.Bottom -gt $box.Top
    Add-Check "$case.candidatePosition" $aligned @{
        x = $box.Left - $window.Left
        y = $box.Top - $window.Top
        width = $box.Right - $box.Left
        height = $box.Bottom - $box.Top
    }
    [ShellProbe]::Chord($panel, $probe.Id, 32)
    Wait-Events 250
    $after = Invoke-Probe 'status panel'
    $confirmed = $after.active -and $after.matched -and !$after.composing -and $after.chars -eq 2 -and ![ShellProbe]::Shown($candidate)
    Add-Check "$case.commit" $confirmed @{ matched = $after.matched; composing = $after.composing; chars = $after.chars }
    Save-WindowFrame $panel "$case.committed"
    [ShellProbe]::Chord($panel, $probe.Id, 27)
    Wait-Condition { (Find-ProbeWindow 'Panel') -eq 0 }
    Wait-Events 150
    Add-Check "$case.escape" ([ShellProbe]::GetForegroundWindow() -eq $sourceWindow.Handle)
    return $dpi
}

function Test-ExternalFocus {
    $null = Open-ProbeWindow 'Hint' 'primary' 'focus.hint'
    Close-ProbeWindow 'Hint'
    $null = Open-ProbeWindow 'Panel' 'primary' 'focus.panel'
    $other = New-Fixture 'External' 1
    try {
        Set-FixtureFocus $other
        Close-ProbeWindow 'Panel'
        Wait-Events 250
        Add-Check 'focus.external' ([ShellProbe]::GetForegroundWindow() -eq $other.Handle)
    } finally { $other.Dispose() }
}

function Test-Shell {
    foreach ($display in 'primary', 'secondary') {
        foreach ($role in 'Panel', 'Hint', 'Settings') {
            $case = "shell.$display.$role"
            $window = Open-ProbeWindow $role $display $case
            Wait-Events 490
            $count = [int]($role -eq 'Settings')
            $taskbar = Get-TaskbarCounts
            Add-Check "$case.taskbar" ($taskbar.total -gt 0 -and $taskbar.matching -eq $count) $taskbar
            Test-Switcher $case -Settings $count
            Add-Check "$case.stillVisible" ([ShellProbe]::Shown($window))
            Test-Role $role $window "$case.afterSwitch"
            Close-ProbeWindow $role
        }
        Wait-Events 480
        $taskbar = Get-TaskbarCounts
        Add-Check "shell.$display.closed.taskbar" ($taskbar.total -gt 0 -and $taskbar.matching -eq 0) $taskbar
        Test-Switcher "shell.$display.closed"
    }
}

$root = (Resolve-Path "$PSScriptRoot/../..").Path
$out = "target/native/shell/$([DateTime]::Now.ToString('yyyyMMdd-HHmmss-fff'))"
$directory = New-Item -ItemType Directory -Path (Join-Path $root $out) -Force
$binary = if ($Snapshot) {
    Join-Path $root "target/native/shell/bin/$Snapshot/lexift-next.exe"
} else {
    Join-Path $root 'target/release/lexift-next-probe.exe'
}
$checks = [Collections.Generic.List[object]]::new()
$report = [ordered]@{
    scenario = $Scenario
    english = $English.IsPresent
    windows = [Environment]::OSVersion.Version.ToString()
    timestampUtc = [DateTime]::UtcNow.ToString('o')
    passed = $false
    checks = $checks
}
$dpiContext = [ShellProbe]::SetThreadDpiAwarenessContext(-4)
$previous = [ShellProbe]::GetForegroundWindow()
$probe = $null
$events = $null
$sourceWindow = $null
try {
    $sourceWindow = New-Fixture 'Fixture'
    Set-FixtureFocus $sourceWindow
    if ($Scenario -in 'All', 'Calibration', 'Shell') { Test-Calibration }
    if ($Scenario -ne 'Calibration') {
        $report.sha256 = (Get-FileHash -LiteralPath $binary).Hash
        if ($Snapshot -and $Snapshot -ne $report.sha256) { throw 'Release snapshot changed.' }
        $start = [Diagnostics.ProcessStartInfo]::new($binary)
        $start.WorkingDirectory = $directory.FullName
        $start.ArgumentList.Add('--probe')
        if ($English) { $start.ArgumentList.Add('--en') }
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.RedirectStandardInput = $true
        $start.RedirectStandardOutput = $true
        $start.RedirectStandardError = $true
        $probe = [Diagnostics.Process]::Start($start)
        $discard = $probe.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        $events = [ShellProbe+Appearance]::new($probe.Id)
        Add-Check 'startup' (Read-Probe).ready
        if ($Scenario -in 'All', 'Focus') { Test-ExternalFocus }
        if ($Scenario -in 'All', 'Input') {
            $measurements = @(Test-ChineseInput 'primary'; Test-ChineseInput 'secondary')
            Add-Check 'input.dualDpi' (96 -in $measurements -and 120 -in $measurements)
        }
        if ($Scenario -in 'All', 'Dpi') { Test-RoundTrip }
        if ($Scenario -in 'All', 'Keyboard') { Test-Controls }
        if ($Scenario -in 'All', 'Shell') { Test-Shell }
        $reply = Invoke-Probe 'quit'
        $stdoutEnd = $probe.StandardOutput.ReadLineAsync()
        Wait-Condition { $probe.HasExited } 5000
        # Process signalling and final asynchronous pipe delivery are independent.
        $stderrDone = $discard.Wait(1500)
        $stdoutDone = $stdoutEnd.Wait(1500) -and $null -eq $stdoutEnd.Result
        Add-Check 'quit' ($reply.ok -and $probe.ExitCode -eq 0 -and $stdoutDone -and $stderrDone) @{
            code = $probe.ExitCode
            acknowledged = $reply.ok
            stdoutClosed = $stdoutDone
            stderrClosed = $stderrDone
        }
    }
    $report.passed = $true
} catch {
    # Keep a file/line locator, never third-party window titles, paths or error payloads.
    $report.failure = @{
        file = [IO.Path]::GetFileName($_.InvocationInfo.ScriptName)
        line = $_.InvocationInfo.ScriptLineNumber
        type = $_.Exception.GetType().Name
    }
    throw
} finally {
    if ($events) { $events.Dispose() }
    if ($probe) {
        if (!$probe.HasExited) {
            try { $probe.StandardInput.WriteLine('quit') } catch {}
            if (!$probe.WaitForExit(3000)) { $probe.Kill() }
        }
        $probe.Dispose()
    }
    if ($sourceWindow) {
        if ([ShellProbe]::GetForegroundWindow() -eq $sourceWindow.Handle -and [ShellProbe]::Shown($previous)) {
            [void][ShellProbe]::SetForegroundWindow($previous)
        }
        $sourceWindow.Dispose()
    }
    [void][ShellProbe]::SetThreadDpiAwarenessContext($dpiContext)
    $report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $directory.FullName 'report.json') -Encoding utf8
    Write-Output "Shell verification ($Scenario) passed = $($report.passed), $out/report.json"
}

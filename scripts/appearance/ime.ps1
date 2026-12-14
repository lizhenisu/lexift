#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace System.Windows.Automation

[CmdletBinding()]
param([string]$Binary = 'target/release/lexift-next.exe')
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Drawing.Common,System.Windows.Forms
Add-Type -Path (Join-Path $PSScriptRoot 'Desktop.cs'), (Join-Path $PSScriptRoot 'Pixels.cs'),
    (Join-Path $PSScriptRoot '../native/ShellProbe.cs')
. (Join-Path $PSScriptRoot 'automation.ps1')
. (Join-Path $PSScriptRoot 'edit.ps1')
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable = (Resolve-Path -LiteralPath (Join-Path $root $Binary)).Path
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence = Join-Path $root "target/appearance/$run"
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/appearance/$run"
$script:app = $null
$script:stage = 'setup'
$script:lastTree = @{}
$previous = [Desktop]::UsePhysicalCoordinates()
$cursor = [Desktop]::Cursor()
$issues = [Collections.Generic.List[string]]::new()
$reference = @{}

function Get-PanelFacts {
    param([IntPtr]$Window)
    $shown = [Desktop]::Owned($app.Id, $Window)
    $record = [ordered]@{
        visible = $shown
        active = $Window -eq [Desktop]::GetForegroundWindow()
        settings_selected = $false
        chinese = $false
        pinyin = $false
        empty = $false
    }
    if (-not $shown) { return $record }
    $tree = Wait-Controls $Window @('panel-search')
    $condition = [PropertyCondition]::new([AutomationElement]::AutomationIdProperty, 'panel-search')
    $field = [AutomationElement]::FromHandle($Window).FindFirst([TreeScope]::Descendants, $condition)
    $value = $field.GetCurrentPropertyValue([ValuePattern]::ValueProperty)
    $area = [Desktop]::Client($app.Id, $Window)
    $record.chinese = $value -ceq '设置'
    $record.pinyin = $value -ieq 'shezhi'
    $record.empty = [string]::IsNullOrEmpty($value)
    $record.settings_selected = $tree.ContainsKey('app.settings') -and $tree['app.settings'].selected
    $record.focused = $tree['panel-search'].focused
    $record.height = $area.Height
    $record.top = $area.Top
    $record.input_y = $tree['panel-search'].y
    return $record
}

function Open-Search {
    param([Desktop+Display]$Display)
    [Desktop]::Move(($Display.Work.Left + 40), ($Display.Work.Top + 40))
    Send-Key $settings 0x4b 0x11
    $window = Wait-Window 'Lexift Next'
    Wait-Controls $window @('panel-search') | Out-Null
    if ([Desktop]::GetDpiForWindow($window) -ne $Display.Dpi) { throw 'wrong panel DPI' }
    if ([ShellProbe]::Language($window) -ne 0x804) { throw 'Chinese IME unavailable' }
    return $window
}

function Find-Candidate {
    param([IntPtr[]]$Before)
    return [ShellProbe]::Visible() | Where-Object {
        $_ -notin $Before -and [ShellProbe]::Shown($_) -and
        [ShellProbe]::ClassName($_) -match '^WeType\.NativeCandidate\.Direct2D|^Microsoft\.UI\.Content\.PopupWindowSite\.Bridge$|^IME_Candidate$'
    } | Select-Object -First 1
}

function Send-Pinyin {
    param([IntPtr]$Window)
    $before = [ShellProbe]::Visible()
    foreach ($key in 'SHEZHI'.ToCharArray()) {
        [ShellProbe]::Chord($Window, $app.Id, [int]$key)
        [Threading.Thread]::Sleep(45)
    }
    [Threading.Thread]::Sleep(270)
    $candidate = Find-Candidate $before
    if ($null -eq $candidate) { throw 'IME candidate unavailable' }
    return $candidate
}

function Test-Composition {
    param([Desktop+Display]$Display, [string]$Action)
    $dpi = $Display.Dpi
    $script:stage = "$dpi $Action open"
    $panel = Open-Search $Display
    $initial = Get-PanelFacts $panel
    $script:stage = "$dpi $Action compose"
    $candidate = Send-Pinyin $panel
    $provider = [ShellProbe]::ClassName($candidate)
    $box = [ShellProbe]::Rect($candidate)
    $client = [Desktop]::Client($app.Id, $panel)
    $aligned = $box.Left -ge $client.Left -and $box.Left -lt $client.Right -and
        $box.Top -ge $client.Top -and $box.Top -lt $client.Bottom -and
        $box.Right -le $Display.Work.Right -and $box.Bottom -le $Display.Work.Bottom
    $data = [ordered]@{
        dpi = $dpi
        action = $Action
        initial = $initial
        candidate = $true
        candidate_within_work_area = $aligned
        during = Get-PanelFacts $panel
    }
    $script:stage = "$dpi $Action confirm"
    $key = @{ enter = 13; space = 32; escape = 27 }[$Action]
    [ShellProbe]::Chord($panel, $app.Id, $key)
    [Threading.Thread]::Sleep(250)
    $data.after = Get-PanelFacts $panel
    $data.dismissed = -not [ShellProbe]::Shown($candidate)
    $edit = $reference["$dpi-$Action"]
    $data.matches_reference = $edit.dpi -eq $dpi -and $edit.provider -eq $provider -and
        $edit.chinese -eq $data.after.chinese -and $edit.pinyin -eq $data.after.pinyin -and
        $edit.empty -eq $data.after.empty -and $edit.dismissed -eq $data.dismissed
    if (-not $data.matches_reference) { $issues.Add("$dpi $Action differs from reference EDIT") }
    if (-not $aligned -or -not $data.dismissed) { $issues.Add("$dpi $Action candidate placement or dismissal") }
    if (-not $data.after.active -or -not $data.after.visible) {
        $issues.Add("$dpi $Action panel closed during composition")
    } elseif ($Action -eq 'escape') {
        if (-not $data.after.empty) { $issues.Add("$dpi preedit not cleared") }
        Send-Key $panel 27
    } else {
        $data.stable_position = $data.after.top -eq $initial.top -and $data.after.input_y -eq $initial.input_y
        $data.shrank = $data.after.height -lt $initial.height
        if ($data.after.chinese -or $data.after.pinyin) {
            Save-Client $panel "$dpi-$Action-committed" | Out-Null
        }
        # Some IMEs commit the literal phonetics on Enter. The requirement is
        # that the IME gets the key first and produces the native EDIT result.
        if ($Action -eq 'enter' -and -not ($data.after.chinese -or $data.after.pinyin)) {
            $issues.Add("$dpi Enter did not commit the controlled input")
        }
        if ($Action -eq 'space' -and -not $data.after.chinese) {
            $issues.Add("$dpi Space did not commit Chinese candidate")
        }
        if (-not $data.after.settings_selected -or -not $data.stable_position -or -not $data.shrank) {
            $issues.Add("$dpi $Action command selection or resize")
        }
        if ($Action -eq 'enter' -and $data.after.settings_selected) {
            Send-Key $panel 13
            [Threading.Thread]::Sleep(180)
            $data.second_enter_opened_settings = [Desktop]::GetForegroundWindow() -eq $settings -and
                -not [Desktop]::Owned($app.Id, $panel)
            if (-not $data.second_enter_opened_settings) { $issues.Add("$dpi second Enter did not open settings") }
        } else {
            Send-Key $panel 27
            [Threading.Thread]::Sleep(100)
            $data.cleared = Get-PanelFacts $panel
            if (-not $data.cleared.active -or -not $data.cleared.empty -or $data.cleared.height -ne $initial.height -or
                $data.cleared.top -ne $initial.top) { $issues.Add("$dpi clear or re-expand failed") }
            if ($data.cleared.active) { Send-Key $panel 27 }
        }
    }
    [Threading.Thread]::Sleep(150)
    $data.closed = -not [Desktop]::Owned($app.Id, $panel)
    $data.returned = [Desktop]::GetForegroundWindow() -eq $settings
    if (-not $data.closed -or -not $data.returned) { $issues.Add("$dpi $Action close or focus") }
    Write-Record 'ime.jsonl' $data
    if (-not $data.closed) { [Desktop]::Close($app.Id, $panel) }
    Wait-Window $settingsTitle | Out-Null
}

try {
    $uiaCache = New-Cache
    $displays = @([Desktop]::Displays() | Sort-Object Primary -Descending)
    if ($displays.Count -ne 2 -or $displays.Dpi -notcontains 96 -or $displays.Dpi -notcontains 120) {
        throw 'two DPI levels required'
    }
    Write-Record 'session.json' ([ordered]@{ release_sha256 = (Get-FileHash $executable).Hash; real_ime = $true })
    foreach ($display in $displays) {
        foreach ($action in 'enter','space','escape') {
            $reference["$($display.Dpi)-$action"] = Test-ReferenceEdit $display $action
        }
    }
    $settings = Start-Lexift 'zh' -Settings
    foreach ($index in 0,1) {
        [Desktop]::Place($app.Id, $settings, $displays[1 - $index], 900, 640)
        [Threading.Thread]::Sleep(250)
        foreach ($action in 'enter','space','escape') { Test-Composition $displays[$index] $action }
    }
    Stop-Lexift
    $result = [ordered]@{ status = if ($issues.Count) { 'review' } else { 'measured' }; review = $issues.ToArray() }
    Write-Record 'result.json' $result
    $result | ConvertTo-Json
} catch {
    Write-Record 'failure.json' ([ordered]@{
        stage = $stage
        line = $_.InvocationInfo.ScriptLineNumber
        exception = $_.Exception.GetBaseException().GetType().Name
        review = $issues.ToArray()
    })
    throw
} finally {
    try { Stop-Lexift } finally {
        [Desktop]::Move($cursor.X, $cursor.Y)
        [Desktop]::RestoreCoordinates($previous)
    }
}

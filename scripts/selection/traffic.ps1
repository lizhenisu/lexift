#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$Sha256,
    [ValidateSet(96,120)][int]$Dpi=120,
    [switch]$Check
)
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
Add-Type -Path (Join-Path $PSScriptRoot 'Source.cs'),(Join-Path $PSScriptRoot 'Traffic.cs')
$workspace=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$program=[IO.Path]::GetFullPath($Binary,$workspace)
if (!$program.StartsWith((Join-Path $workspace 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($program) -ine '.exe' -or (Get-FileHash $program).Hash -ine $Sha256) {
    throw 'unexpected test binary'
}
if ($Check){Write-Output 'Compiled the isolated source and checked the test host';return}

function Confirm-SelectionThreads([int]$Expected) {
    $script:stage="workers-$Expected"
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $stable=0
    $counts=@(-1,-1)
    do {
        if ($app.HasExited) {throw 'application exited'}
        try { $counts=[Lexift.SelectionTests.Traffic]::ListenerCounts($app) } catch {
            $issue=$_.Exception.GetBaseException()
            if ($issue.Message -cne 'thread changed') {throw}
            $counts=@(-1,-1)
        }
        if ($counts[0] -eq $Expected -and $counts[1] -eq $Expected) { $stable++ } else { $stable=0 }
        [Threading.Thread]::Sleep(60)
    } while ($stable -lt 3 -and $clock.ElapsedMilliseconds -lt 4500)
    Write-Record 'workers.jsonl' @{expected=$Expected;hook=$counts[0];resolver=$counts[1];stable=$stable}
    if ($stable -ne 3) {throw 'worker count'}
}

function Set-SelectionState([bool]$Enabled) {
    $script:stage='selection-option'
    Invoke-Control $settings 'selection-toolbar'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $settings @('selection-toolbar')
        $chosen=$tree['selection-toolbar']
        if ($chosen.enabled -and $chosen.selected -eq $Enabled) {break}
        if ($timer.ElapsedMilliseconds -gt 3500) {throw 'selection option did not settle'}
        [Threading.Thread]::Sleep(32)
    } while ($true)
    if (([IO.File]::ReadAllText($configuration) -match 'selection_toolbar\s*=\s*true') -ne $Enabled) {
        throw 'persisted selection option'
    }
    Confirm-SelectionThreads ([int]$Enabled)
}

function Measure-SelectionTraffic([string]$Phase,[switch]$OpenTools) {
    $script:stage="traffic-$Phase"
    [Desktop]::ActivateEdit($PID,$probe.Root,$probe.Edit,2,2)
    $rect=[Desktop]::Client($PID,$probe.Edit)
    $x=$rect.Left+288
    $y=$rect.Top+16
    [Desktop]::Move($x,$y)
    [Threading.Thread]::Sleep(50)
    $action=$null
    if ($OpenTools) {
        $action=[Action]{
            if ([Lexift.Background.Source]::Free(1,65)) {throw 'annotation shortcut lost'}
            [Desktop]::Key($PID,$probe.Root,65,18)
            [Threading.Thread]::Sleep(12)
        }
    }
    $v=$probe.Measure($x,$y,$action)
    $n=$v.Length-1
    $sorted=@($v[0..($n-1)] | Sort-Object)
    if ($n -ne 160 -or $sorted[0] -lt 0 -or $v[$n] -le 0) {throw 'invalid traffic observations'}
    $rate=($n-1)*1000/$v[$n]
    Write-Record 'clicks.jsonl' @{phase=$Phase;arrivals=$n;interval_ms=$v[$n];rate_hz=$rate;
        median_ms=($sorted[79]+$sorted[80])/2;p95_ms=$sorted[151];maximum_ms=$sorted[-1];samples_ms=$v[0..($n-1)]}
    if ($rate -lt 100) {throw 'insufficient click rate'}
    if ([Desktop]::GetForegroundWindow() -ne $probe.Root) {throw 'focus lost during input'}
}

function Test-OutsideShortcuts {
    $script:stage='source-commands'
    $before=@($probe.Copy,$probe.Cut,$probe.Undo,$probe.Wheel)
    # Only this fixture's subclass accepts these chords and consumes them
    # without invoking the EDIT's default handler or the system clipboard.
    foreach ($key in 67,88,90) {
        [Desktop]::Key($PID,$probe.Root,$key,17)
        [Threading.Thread]::Sleep(60)
    }
    $rect=[Desktop]::Client($PID,$probe.Edit)
    [Desktop]::Wheel($PID,$probe.Edit,($rect.Left+165),($rect.Top+17),1)
    [Threading.Thread]::Sleep(115)
    $after=@($probe.Copy,$probe.Cut,$probe.Undo,$probe.Wheel)
    for ($i=0;$i -lt 4;$i++) {
        if ($after[$i]-$before[$i] -ne 1) {throw 'external key or wheel count'}
    }
    Write-Record 'input.jsonl' @{copy=$after[0];cut=$after[1];undo=$after[2];wheel=$after[3];foreground=([Desktop]::GetForegroundWindow() -eq $probe.Root)}
}

function Test-SelectionGesture([bool]$Expected) {
    $script:stage="gesture-$Expected"
    [Desktop]::ActivateEdit($PID,$probe.Root,$probe.Edit,2,2)
    $rect=[Desktop]::Client($PID,$probe.Edit)
    [Desktop]::Drag($PID,$probe.Edit,($rect.Left+2),($rect.Top+9),230,0)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $seen=$false
    do {
        if ($app.HasExited -or [Desktop]::GetForegroundWindow() -ne $probe.Root) {throw 'selection changed focus'}
        $bar=[Desktop]::Find($app.Id,'Lexift Next')
        if ($bar -ne [IntPtr]::Zero) {
            if (!$Expected) {throw 'disabled selection reacted'}
            [void](Wait-Controls $bar @('selection-translate','selection-copy'))
            $seen=$true
            break
        }
        [Threading.Thread]::Sleep(24)
    } while ($clock.ElapsedMilliseconds -lt $(if($Expected){4300}else{1250}))
    if ($seen -ne $Expected) {throw 'selection toolbar state'}
    [Desktop]::Click($PID,$probe.Edit,($rect.Left+18),($rect.Top+8))
    Wait-Window 'Lexift Next' -Closed
    if ([Desktop]::GetForegroundWindow() -ne $probe.Root) {throw 'dismissal took focus'}
    Write-Record 'gestures.jsonl' @{expected=$Expected;seen=$seen;focus_retained=$true}
}

Invoke-PreferenceSuite "traffic$Dpi" $program {
    $probe=$null
    try {
        $script:stage='setup'
        $display=$displays|Where-Object Dpi -eq $Dpi|Select-Object -First 1
        $other=$displays|Where-Object Dpi -ne $Dpi|Select-Object -First 1
        New-Item -ItemType Directory -Path $directory|Out-Null
        [IO.File]::WriteAllText($configuration,@"
version = 1
language = "en"
theme = "light"
accent = "lavender"
hotkey = "Alt+Space"
first_tip_shown = true
show_recent = false
recent_limit = 5
"@)
        [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
        if (-not [Lexift.Background.Source]::Free(1,65)) {throw 'occupied annotation binding'}
        Set-TestFocus
        $script:settingsTitle='Lexift Next · Settings'
        $script:app=New-Launch @('--en','--settings','--test-selection-source',[string]$PID)
        $marker=Join-Path $directory 'ready'
        $start=[Diagnostics.Stopwatch]::StartNew()
        do {
            if ($app.HasExited -or $start.ElapsedMilliseconds -gt 6000) {throw 'profile handshake'}
            [Threading.Thread]::Sleep(20)
        } until ([IO.File]::Exists($marker) -and [IO.File]::ReadAllText($marker) -ceq [string]$app.Id)
        $settings=Wait-Window $settingsTitle
        Wait-KeyState 32 $false
        Wait-KeyState 65 $false
        [Desktop]::Place($app.Id,$settings,$other,890,645)
        Invoke-Control $settings 'nav-general'
        [void](Wait-Controls $settings @('selection-toolbar'))
        Confirm-SelectionThreads 0
        $script:stage='editor'
        $launch=[Desktop]::PrepareLaunch()
        try { $probe=[Lexift.SelectionTests.Traffic]::new() } finally { [Desktop]::Release($launch) }
        [Desktop]::Place($PID,$probe.Root,$display,570,190)
        Measure-SelectionTraffic 'disabled'
        Test-SelectionGesture $false
        Set-SelectionState $true
        Measure-SelectionTraffic 'enabled'
        Test-SelectionGesture $true
        Measure-SelectionTraffic 'first-annotation' -OpenTools
        $script:stage='ink-through'
        $title='Lexift Next · Annotation tools'
        $bar=[Desktop]::Find($app.Id,$title)
        if ($bar -eq [IntPtr]::Zero) {throw 'annotation was not visible by the end of the burst'}
        [void](Wait-Controls $bar @('anno-close','anno-pointer'))
        if ([Desktop]::GetDpiForWindow($bar) -ne $Dpi) {throw 'annotation monitor'}
        Test-OutsideShortcuts
        [Desktop]::Key($PID,$probe.Root,65,18)
        Wait-Window $title -Closed
        Confirm-SelectionThreads 1
        Set-SelectionState $false
        Test-SelectionGesture $false
        Set-SelectionState $true
        Test-SelectionGesture $true
        Measure-SelectionTraffic 're-enabled'
        Test-OutsideShortcuts
        Set-SelectionState $false
        Test-SelectionGesture $false
        $script:stage='quit'
        Close-PreferenceProcess $settings
        Wait-KeyState 65 $true
    } finally {
        if ($null -ne $probe) { $probe.Dispose() }
    }
}

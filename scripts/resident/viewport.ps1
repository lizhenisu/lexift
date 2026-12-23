#Requires -Version 7.4
using namespace Lexift.Appearance

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$Sha256,
    [ValidateSet('en','zh')][string]$Language='en',
    [ValidateSet('light','dark')][string]$Theme='light'
)
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../panel-catalog.ps1')

function Confirm-PanelFrame {
    param([string]$Name, [string]$Row, [int]$ExpectedHeight)
    $script:stage="$($display.Dpi)-$Name"
    $ids=@('panel-search')
    if ($Row) { $ids+=$Row }
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $panel $ids
        $c=[Desktop]::Client($app.Id,$panel)
        if ($c.Height -eq $ExpectedHeight) {break}
        if ($timer.ElapsedMilliseconds -gt 3000) {throw 'filtered panel size did not settle'}
        [Threading.Thread]::Sleep(20)
    } while($true)
    # The accessible text field yields its trailing 20 DIPs to Kit's
    # clear button on a non-empty query. Wait for that subtree as well.
    $filtered=$Name -in 'one','none','partial'
    if ($Name -ne 'all') {
        $expectedWidth=$anchor.width
        if ($filtered) { $expectedWidth-=$display.Scale(20) }
        do {
            $tree=Wait-Controls $panel $ids
            if ($tree['panel-search'].width -eq $expectedWidth) {break}
            if ($timer.ElapsedMilliseconds -gt 3000) {throw 'clear affordance width'}
            [Threading.Thread]::Sleep(16)
        } while ($true)
    }
    $inputBox=$tree['panel-search']
    if (!$inputBox.focused -or !$inputBox.enabled -or $inputBox.offscreen -or
        $c.Left -ne $initial.Left -or $c.Top -ne $initial.Top -or
        $c.Width -ne $display.Scale(568) -or !$display.Work.Contains($c) -or
        [Desktop]::GetDpiForWindow($panel) -ne $display.Dpi) {throw 'panel lost its anchor or focus'}
    if ($Name -eq 'all') { $script:anchor=$inputBox }
    foreach ($field in 'x','y','height') {
        if ($inputBox[$field] -ne $anchor[$field]) {throw 'search entry moved'}
    }
    $final=[Desktop]::Client($app.Id,$panel)
    if ($final.Height -ne $c.Height -or $final.Width -ne $c.Width -or
        $final.Left -ne $c.Left -or $final.Top -ne $c.Top){throw 'geometry did not settle'}
    if ($Row -and $tree[$Row].y + $tree[$Row].height -gt $c.Height) {throw 'row clipped'}
    if ($Name -eq 'none' -and @($appRows | Where-Object {$tree.ContainsKey($_)}).Count) {
        throw 'previous rows still present after empty search'
    }
    [void](Save-Client $panel $stage)
    Write-Record 'frames.jsonl' @{
        frame=$Name; dpi=$display.Dpi; theme=$Theme; language=$Language
        height=$c.Height; width=$c.Width; field=@($inputBox.x,$inputBox.y,$inputBox.width,$inputBox.height)
    }
}

$workspace=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$program=[IO.Path]::GetFullPath($Binary,$workspace)
if (!$program.StartsWith((Join-Path $workspace 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($program) -ine '.exe' -or (Get-FileHash $program).Hash -ine $Sha256) {
    throw 'unexpected test program'
}
Invoke-PreferenceSuite 'adapter' $program {
    $script:stage='cold launch'
    New-Item -ItemType Directory -Path $directory|Out-Null
    $locale=if ($Language -eq 'zh') {'zh-CN'}else{'en'}
    [IO.File]::WriteAllText($configuration,@"
version = 1
language = "$locale"
theme = "$Theme"
accent = "lavender"
hotkey = "Alt+Space"
first_tip_shown = true
show_recent = false
recent_limit = 5
"@)
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    Start-PreferenceProcess -Language $Language -Background
    foreach ($display in $displays) {
        $script:stage='open on display'
        Wait-TestFocus
        [Desktop]::Move(($display.Work.Left+80),($display.Work.Top+160))
        $panel=Open-HotPanel
        $initial=[Desktop]::Client($app.Id,$panel)
        if ($initial.Height -ne $display.Scale($panelInitialHeight)) {throw 'wrong original size'}
        Confirm-PanelFrame all 'app.settings' $initial.Height
        $driver=Get-Content -LiteralPath (Join-Path $directory 'adapter-panel.json') -Raw|ConvertFrom-Json
        if ($driver.panel -ne $true -or $null -ne $driver.settings) {throw 'expected isolated software panel'}
        [Desktop]::Unicode($app.Id,$panel,'theme')
        Confirm-PanelFrame one 'app.toggle-theme' $display.Scale(176)
        [Desktop]::Unicode($app.Id,$panel,'qxvj')
        Wait-Absent $panel @('app.toggle-theme')
        Confirm-PanelFrame none '' $display.Scale(196)
        Send-Key $panel 27
        Confirm-PanelFrame restore 'app.settings' $initial.Height
        [Desktop]::Unicode($app.Id,$panel,'quit')
        Confirm-PanelFrame partial 'app.quit' $display.Scale(280)
        Send-Key $panel 27
        Confirm-PanelFrame again 'app.settings' $initial.Height
        Send-Key $panel 27
        Wait-Window 'Lexift Next' -Closed
        Wait-TestFocus
    }
    $script:stage='quit'
    Close-PreferenceProcess
}

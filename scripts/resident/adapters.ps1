#Requires -Version 7.4
using namespace Lexift.Appearance

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$Sha256
)
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')

function Read-AdapterEvidence([string]$Key) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $record=Join-Path $directory ("adapter-"+$Key+".json")
    do {
        if($app.HasExited -or $timer.ElapsedMilliseconds -gt 3500){throw 'incomplete window proof'}
        [Threading.Thread]::Sleep(20)
    } until (Test-Path -LiteralPath $record -PathType Leaf)
    $data=[IO.File]::ReadAllText($record)|ConvertFrom-Json
    foreach($flag in $data.panel,$data.settings) {
        if($null -ne $flag -and $flag -isnot [bool]){throw 'unknown device class'}
    }
    Write-Record 'adapters.jsonl' @{phase=$Key;settings=$data.settings;panel=$data.panel}
    return $data
}

$workspace=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$program=[IO.Path]::GetFullPath($Binary,$workspace)
if (!$program.StartsWith((Join-Path $workspace 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($program) -ine '.exe' -or (Get-FileHash $program).Hash -ine $Sha256) {
    throw 'unexpected test program'
}
Invoke-PreferenceSuite 'adapter' $program {
    $script:stage='silent'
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
    Start-PreferenceProcess -Language en -Background
    $script:stage='cold-panel'
    $panel=Open-HotPanel
    $initial=Read-AdapterEvidence 'panel'
    if ($initial.panel -ne $true -or $null -ne $initial.settings) {throw 'initial adapter unavailable'}
    $script:stage='open-settings'
    Invoke-PanelCommand $panel 'settings' 'app.settings'
    $window=Wait-Window $settingsTitle
    Wait-Window 'Lexift Next' -Closed
    [void](Wait-Controls $window @('nav-general','nav-appearance'))
    $settings=Read-AdapterEvidence 'settings'
    if($null -eq $settings.settings -or $settings.settings){throw 'settings adapter did not promote'}
    $script:stage='reopen-panel'
    Send-Key $window 75 17
    $panel=Wait-Window 'Lexift Next'
    [void](Wait-Controls $panel @('panel-search','app.settings'))
    $both=Read-AdapterEvidence 'both'
    if($null -eq $both.panel -or $both.panel -or $null -eq $both.settings -or $both.settings){
        throw 'two windows did not share the standard session'
    }
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    if ((Wait-Window $settingsTitle) -ne $window){throw 'settings window identity lost'}
    Invoke-Control $window 'nav-general'
    [void](Wait-Controls $window @('nav-general') @('nav-general'))
    $script:stage='quit'
    Close-PreferenceProcess $window
}

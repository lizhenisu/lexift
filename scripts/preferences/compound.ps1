#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Windows.Automation

<#
.SYNOPSIS
    F-08, F-09, F-12 and F-15 application-level tests on an isolated native-tests build.
.DESCRIPTION
    Run exclusively on an unlocked dual-DPI desktop. Guide and GuideAccess
    use the real shortcut host and test-owned conflicts. GuideAccess also
    tests a missing tray, keyboard paging and a failed panel rebind.
    Ime and Handoff require an already active
    Chinese IME and send synthetic text to a private numeric loopback peer.
    Draft uses separate disposable profiles for Translation, OCR and Capture.
    Handoff combines the controlled EDIT selection, two pinned translators
    and a retired document. It also requires Alt+X to be free.
    Dpi selects the translation screen in Ime and Handoff. Settings use the
    opposite display. No keyboard layout or conversion mode is set.
.EXAMPLE
    ./scripts/preferences/compound.ps1 -Binary $exe -Sha256 $hash -Suite Guide -Dpi 120 -Language zh
.EXAMPLE
    ./scripts/preferences/compound.ps1 -Binary $exe -Sha256 $hash -Suite GuideAccess -Dpi 96 -Language en
.EXAMPLE
    ./scripts/preferences/compound.ps1 -Binary $exe -Sha256 $hash -Suite Draft -Page Translation
.EXAMPLE
    ./scripts/preferences/compound.ps1 -Binary $exe -Sha256 $hash -Suite Handoff -Dpi 120 -Language en
#>
[CmdletBinding(DefaultParameterSetName='Desktop')]
param(
    [Parameter(Mandatory,ParameterSetName='Desktop')][string]$Binary,
    [Parameter(Mandatory,ParameterSetName='Desktop')][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$Sha256,
    [Parameter(ParameterSetName='Desktop')][ValidateSet('Guide','GuideAccess','Ime','Handoff','Draft','All')][string]$Suite='All',
    [Parameter(ParameterSetName='Desktop')][ValidateSet('Translation','Ocr','Capture')][string]$Page,
    [Parameter(ParameterSetName='Desktop')][ValidateSet('en','zh')][string]$Language='en',
    [Parameter(ParameterSetName='Desktop')][ValidateSet(96,120)][int]$Dpi=96,
    [Parameter(Mandatory,ParameterSetName='Check')][switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
foreach ($file in 'compound.ps1','compound-guide.ps1','compound-guide-access.ps1','guide-checks.ps1',
        'compound-ime.ps1','compound-draft.ps1',
        'compound-handoff.ps1','handoff-receipts.ps1','ime-placement.ps1') {
    $syntax=$null
    [void][Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot $file),[ref]$null,[ref]$syntax)
    if ($syntax.Count) {throw "invalid fixture $file at line $($syntax[0].Extent.StartLineNumber)"}
}
. (Join-Path $PSScriptRoot 'ime-placement.ps1')
. (Join-Path $PSScriptRoot 'guide-checks.ps1')
if ($Check) {
    Test-GuideContracts
    Test-CompoundClampControls
    . (Join-Path $PSScriptRoot 'handoff-receipts.ps1')
    Test-HandoffContracts
    Write-Output 'Parsed fixtures and checked synthetic receipt controls. Desktop not exercised.'
    return
}
if ($Page -and $Suite -ne 'Draft') {throw '-Page requires -Suite Draft'}
$workspace=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$program=[IO.Path]::GetFullPath($Binary,$workspace)
if (!$program.StartsWith((Join-Path $workspace 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($program) -ine '.exe' -or (Get-FileHash -LiteralPath $program).Hash -ine $Sha256) {
    throw 'expected a verified native-tests executable under target'
}
. (Join-Path $PSScriptRoot 'bootstrap.ps1')
. (Join-Path $PSScriptRoot 'confirm.ps1')
. (Join-Path $PSScriptRoot '../context/preview.ps1')
. (Join-Path $PSScriptRoot '../service-settings/interaction.ps1')
. (Join-Path $PSScriptRoot '../capture-settings/controls.ps1')
. (Join-Path $PSScriptRoot '../ocr-settings/controls.ps1')
. (Join-Path $PSScriptRoot '../translator/checks.ps1')
. (Join-Path $PSScriptRoot 'compound-guide.ps1')
. (Join-Path $PSScriptRoot 'compound-guide-access.ps1')
. (Join-Path $PSScriptRoot 'compound-draft.ps1')
if ($Suite -in 'Ime','Handoff','All') {
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -Path (Join-Path $PSScriptRoot '../native/ShellProbe.cs')
    . (Join-Path $PSScriptRoot '../appearance/edit.ps1')
    . (Join-Path $PSScriptRoot '../translator/input.ps1')
    . (Join-Path $PSScriptRoot 'compound-ime.ps1')
}
if ($Suite -in 'Handoff','All') {
    . (Join-Path $PSScriptRoot '../context/selection.ps1')
    . (Join-Path $PSScriptRoot 'handoff-receipts.ps1')
    . (Join-Path $PSScriptRoot 'compound-handoff.ps1')
}
$serviceCache=New-Cache
foreach ($prop in [AutomationElement]::HelpTextProperty,[AutomationElement]::ItemStatusProperty,
        [ValuePattern]::ValueProperty) {$serviceCache.Add($prop)}
$probeKey='lexift-local-fixture:fx'
$probeHeader='unused-'+[Guid]::NewGuid().ToString('N')
$server=$null

function Get-CompoundText([string]$Zh,[string]$En) {
    if ($locale -eq 'zh') {return $Zh}
    return $En
}

function Get-CompoundHash([string]$Name) {
    $file=Join-Path $directory $Name
    if (![IO.File]::Exists($file)) {return 'absent'}
    $metadata=Get-Item -LiteralPath $file
    if ($metadata.LinkType -or ($metadata.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'unexpected profile link'
    }
    return (Get-FileHash -LiteralPath $file).Hash
}

function Set-CompoundLanguage([ValidateSet('zh','en')][string]$Next,[switch]$OnGeneral) {
    $script:stage="language/$locale-$Next"
    if (!$OnGeneral) {Invoke-Control $settings 'nav-general'}
    $id=if ($Next -eq 'zh') {'zh-CN'} else {'en'}
    Invoke-Control $settings $id
    $script:locale=$Next
    $script:settingsTitle=Get-CompoundText 'Lexift Next · 设置' 'Lexift Next · Settings'
    if ((Wait-Window $settingsTitle) -ne $settings) {throw 'language switch replaced the settings window'}
    $tree=Wait-Controls $settings @('zh-CN','en') @($id,'nav-general')
    if ($tree['zh-CN'].name -cne '简体中文' -or $tree['en'].name -cne 'English' -or
        $tree['zh-CN'].selected -eq $tree['en'].selected) {throw 'display language radio group'}
    Wait-TestValue ('(?m)^language\s*=\s*"'+$id+'"\s*$')
    Write-Record 'language.jsonl' @{locale=$locale; same_window=$true; dpi=[Desktop]::GetDpiForWindow($settings)}
}

function Assert-CompoundValue([IntPtr]$Window,[string]$Id,[string]$Expected) {
    $query=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,$Id)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or ![Desktop]::Owned($app.Id,$Window)) {throw 'lost application owner'}
        try {
            $hostNode=[AutomationElement]::FromHandle($Window)
            if ($hostNode.Current.ProcessId -ne $app.Id) {throw 'unexpected UI provider'}
            $controls=$hostNode.FindAll([TreeScope]::Descendants,$query)
            if ($controls.Count -eq 1 -and
                $controls[0].GetCurrentPropertyValue([ValuePattern]::ValueProperty) -ceq $Expected) {return}
        } catch [ElementNotAvailableException] { }
        [Threading.Thread]::Sleep(30)
    } while ($timer.ElapsedMilliseconds -lt 3100)
    throw "unexpected controlled input $Id"
}

function Start-CompoundHost([switch]$RealKeys,[switch]$Translator,[int]$SelectionOwner=0,[switch]$NoTray) {
    $script:stage="start/$compoundCase"
    $options=@("--$locale",'--settings')
    if ($NoTray) {
        if (!$RealKeys -or $compoundCase -cne 'guideaccess') {throw 'unexpected tray fixture'}
        # This launch has no healthy-ready writer to create its directory.
        if ($identity -cnotmatch '^compoundguideaccess-[0-9a-f]{32}$' -or
            $directory -ine (Join-Path $root "target/m3/profiles/$identity") -or
            [IO.Path]::Exists($directory)) {throw 'wrong fault profile'}
        New-Item -ItemType Directory -Path $directory -ErrorAction Stop | Out-Null
        $options+='--test-fail-tray'
    }
    if ($RealKeys) {$options+=@('--test-selection-source',[string]$PID)}
    if ($SelectionOwner) {
        if ($RealKeys -or !$Translator -or $compoundCase -cne 'handoff' -or
            $SelectionOwner -ne $child.Id -or $child.HasExited -or ![Desktop]::Owned($child.Id,$guardedEdit)) {
            throw 'unguarded selection source'
        }
        $options+=@('--test-selection-source',[string]$SelectionOwner)
    }
    if ($Translator) {$options+=@('--test-translation-port',[string]$port)}
    Set-TestFocus
    $script:app=New-Launch $options
    $ready=Join-Path $directory 'ready'
    if (!$NoTray) {
        $clock=[Diagnostics.Stopwatch]::StartNew()
        do {
            if ($app.HasExited -or $clock.ElapsedMilliseconds -ge 6500) {throw 'test profile not ready'}
            [Threading.Thread]::Sleep(20)
        } until ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    }
    if ($identity -cnotmatch '^compound[a-z]+-[0-9a-f]{32}$' -or
        $directory -ine (Join-Path $root "target/m3/profiles/$identity")) {throw 'wrong profile'}
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    Wait-KeyState 32 $false
    $script:settings=Wait-Window $settingsTitle
    [void](Wait-Controls $settings @('nav-general','nav-shortcuts','theme-light','theme-dark'))
    if ($NoTray) {
        # "ready" is published only if both entries are operational.
        # Require the owned window, registered panel key, missing marker
        # and the actual tray fault in this deliberately degraded launch.
        Assert-MainWindow $settings
        Invoke-Control $settings 'nav-shortcuts'
        [void](Wait-Controls $settings @('tray-error','shortcut-retry') @('nav-shortcuts'))
        if ([IO.File]::Exists($ready)) {throw 'unexpected healthy marker'}
        Invoke-Control $settings 'nav-appearance'
        [void](Wait-Controls $settings @('theme-light','theme-dark') @('nav-appearance'))
        Write-Record 'checks.jsonl' @{test='missing-tray';panel=$true;fault=$true;healthy_marker=$false}
    }
    $display=if ($Translator) {$other} else {$origin}
    [Desktop]::Place($app.Id,$settings,$display,928,660)
    [Threading.Thread]::Sleep(210)
    if ([Desktop]::GetDpiForWindow($settings) -ne $display.Dpi) {throw 'settings placement'}
    $theme=if ($display.Dpi -eq 96) {'dark'} else {'light'}
    Invoke-Control $settings "theme-$theme"
    [void](Wait-Controls $settings @("theme-$theme") @("theme-$theme"))
    Wait-TestValue ('(?m)^theme\s*=\s*"'+$theme+'"\s*$')
}

function Test-CompoundPanelReturn {
    $script:stage="keyboard/$compoundCase/$locale"
    Assert-MainWindow $settings
    $before=Read-Controls $settings
    $pageIds=@($before.Keys|Where-Object {$_ -like 'nav-*' -and $before[$_].selected})
    if ($pageIds.Count -ne 1) {throw 'no unique active settings page'}
    Send-Key $settings 75 17
    $panel=Wait-Window 'Lexift Next'
    $tree=Wait-Controls $panel @('panel-search','app.settings')
    if (!$tree['panel-search'].focused) {throw 'panel search did not receive focus'}
    Assert-CompoundValue $panel 'panel-search' ''
    Send-Key $panel 27
    Assert-MainWindow $settings
    [void](Wait-Controls $settings $pageIds $pageIds)
    Write-Record 'keys.jsonl' @{stage=$stage; ctrl_k=$true; empty_search=$true; escape_returned=$true; page=$pageIds[0]}
}

function Invoke-CompoundScenario {
    if ((Get-FileHash -LiteralPath $executable).Hash -ine $Sha256) {throw 'copied test host changed'}
    $script:locale=$Language.ToLowerInvariant()
    $script:settingsTitle=Get-CompoundText 'Lexift Next · 设置' 'Lexift Next · Settings'
    $script:scale=$Dpi
    $script:origin=$displays | Where-Object Dpi -eq $Dpi | Select-Object -First 1
    $opposite=if ($Dpi -eq 96) {120} else {96}
    $script:other=$displays | Where-Object Dpi -eq $opposite | Select-Object -First 1
    $script:requestedDpi=$Dpi
    $script:tag="$locale-$Dpi"
    Write-Record 'compound.json' @{scenario=$compoundCase; language=$locale; origin=$Dpi; other=$other.Dpi}
    switch ($compoundCase) {
        'guide' {Test-CompoundGuide}
        'guideaccess' {Test-CompoundGuideAccess}
        'ime' {Test-CompoundIme}
        'handoff' {Test-CompoundHandoff}
        default {Test-CompoundDraft $compoundCase}
    }
}

$cases=@(
    if ($Suite -in 'Guide','All') {'guide'}
    if ($Suite -in 'GuideAccess','All') {'guideaccess'}
    if ($Suite -in 'Ime','All') {'ime'}
    if ($Suite -in 'Handoff','All') {'handoff'}
    if ($Suite -in 'Draft','All') {
        if ($Page) {$Page.ToLowerInvariant()} else {'translation';'ocr';'capture'}
    }
)
foreach ($compoundCase in $cases) {
    Write-Host "Running $compoundCase $Language $Dpi"
    Invoke-PreferenceSuite "compound$compoundCase" $program ${function:Invoke-CompoundScenario} {
        # Handoff checks the peer exit code on success before reporting the
        # total. Preserve the first failure if cleanup interrupts its gates.
        if ($null -ne $server) {Stop-CompoundPeer -Aborted:($compoundCase -ceq 'handoff')}
    }
}

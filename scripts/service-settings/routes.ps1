#Requires -Version 7.4
using namespace System.Windows.Automation

<#
.SYNOPSIS
    Validate LM Studio and DeepSeek settings through a real pinned translation.
.DESCRIPTION
    -Check runs only private loopback self-tests and parses the scripts. The
    desktop matrix needs a verified native-tests Release host, an unlocked
    desktop and both 96/120 DPI displays. Run it exclusively and serially.
    Omitting filters runs all eight combinations in independent profiles.
    -Dpi denotes the translation display. Settings use the opposite display.
.EXAMPLE
    pwsh -NoProfile -File scripts/service-settings/routes.ps1 -Check
.EXAMPLE
    ./scripts/service-settings/routes.ps1 -Binary $exe -Sha256 $hash -Provider lmstudio -Language zh -Dpi 120
#>
[CmdletBinding(DefaultParameterSetName='Desktop')]
param(
    [Parameter(Mandatory,ParameterSetName='Desktop')][string]$Binary,
    [Parameter(Mandatory,ParameterSetName='Desktop')][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$Sha256,
    [Parameter(ParameterSetName='Desktop')][ValidateSet('lmstudio','deepseek')][string]$Provider,
    [Parameter(ParameterSetName='Desktop')][ValidateSet('zh','en')][string]$Language,
    [Parameter(ParameterSetName='Desktop')][ValidateSet(96,120)][int]$Dpi,
    [Parameter(ParameterSetName='Desktop')][switch]$TitleProof,
    [Parameter(Mandatory,ParameterSetName='Check')][switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$fixture=Join-Path $PSScriptRoot 'routes_fixture.py'
foreach ($file in 'routes.ps1','routes-peer.ps1','routes-controls.ps1','routes-scenario.ps1') {
    $syntax=$null
    [void][Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot $file),[ref]$null,[ref]$syntax)
    if ($syntax.Count) {throw "route syntax error in $file at line $($syntax[0].Extent.StartLineNumber)"}
}
python -I -B $fixture --check
if ($LASTEXITCODE -ne 0) {throw 'loopback self-test failed'}
. (Join-Path $PSScriptRoot 'routes-peer.ps1')
$server=$null
$routeLogging=$false
if ($Check) {
    try {
        Start-RoutePeer
        Start-RoutePhase 'ds-native' missing
        Complete-RoutePhase 'ds-native' missing
    } finally {Stop-RoutePeer}
    Write-Output 'Route script syntax, control pipe and six isolated HTTP routes passed. Desktop not exercised.'
    return
}
$base=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$program=[IO.Path]::GetFullPath($Binary,$base)
if (!$program.StartsWith((Join-Path $base 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($program) -ine '.exe' -or (Get-FileHash -LiteralPath $program).Hash -ine $Sha256) {
    throw 'expected verified native-tests executable under target'
}
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../context/preview.ps1')
. (Join-Path $PSScriptRoot 'interaction.ps1')
. (Join-Path $PSScriptRoot '../translator/checks.ps1')
. (Join-Path $PSScriptRoot 'routes-controls.ps1')
. (Join-Path $PSScriptRoot 'routes-scenario.ps1')
$routeLogging=$true
$serviceCache=New-Cache
foreach ($prop in [AutomationElement]::HelpTextProperty,[AutomationElement]::ItemStatusProperty,
         [ValuePattern]::ValueProperty) {$serviceCache.Add($prop)}
$providers=if ($Provider) {$Provider.ToLowerInvariant()} else {'lmstudio';'deepseek'}
$languages=if ($Language) {$Language.ToLowerInvariant()} else {'zh';'en'}
$scales=if ($Dpi) {$Dpi} else {96;120}
foreach ($requestedProvider in $providers) {
    foreach ($requestedLanguage in $languages) {
        foreach ($requestedScale in $scales) {
            Write-Host "Running $requestedProvider $requestedLanguage at $requestedScale DPI"
            Invoke-PreferenceSuite 'routes' $program {
                if ((Get-FileHash -LiteralPath $executable).Hash -ine $Sha256) {throw 'copied host changed'}
                Invoke-RouteScenario $requestedProvider $requestedLanguage $requestedScale
            } {Stop-RoutePeer}
        }
    }
}

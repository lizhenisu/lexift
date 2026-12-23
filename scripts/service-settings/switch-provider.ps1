#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace System.Windows.Automation

<#
.SYNOPSIS
    Check a real pinned translation while a second window changes providers.
.DESCRIPTION
    Requires the isolated native-tests binary. Uses the desktop exclusively.
    Two protocols share one numeric loopback fixture. Only synthetic settings,
    a test vault and a profile-local digest destination are used.
#>
[CmdletBinding(DefaultParameterSetName='Desktop')]
param(
    [Parameter(Mandatory,ParameterSetName='Desktop')][string]$Binary,
    [Parameter(Mandatory,ParameterSetName='Desktop')][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$Sha256,
    [Parameter(ParameterSetName='Desktop')][ValidateSet('en','zh')][string]$Language='en',
    [Parameter(ParameterSetName='Desktop')][ValidateSet(96,120)][int]$Dpi=120,
    [Parameter(Mandatory,ParameterSetName='Check')][switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$fixture=Join-Path $PSScriptRoot 'switch_fixture.py'
python -I -B $fixture --check
if ($LASTEXITCODE -ne 0) {throw 'fixture controls failed'}
if ($Check) { Write-Output 'Offline provider routing checks passed'; return }
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../context/preview.ps1')
. (Join-Path $PSScriptRoot 'interaction.ps1')
. (Join-Path $PSScriptRoot 'scenario.ps1')
. (Join-Path $PSScriptRoot '../translator/checks.ps1')

function Start-SwitchPeer {
    $process=[Diagnostics.Process]::new()
    $info=$process.StartInfo
    $info.FileName=(Get-Command python -CommandType Application|Select-Object -First 1).Source
    foreach ($arg in '-I','-B',$fixture,'--serve') { $info.ArgumentList.Add($arg) }
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.WindowStyle='Hidden'
    $info.RedirectStandardInput=$true
    $info.RedirectStandardOutput=$true
    $info.RedirectStandardError=$true
    if (!$process.Start()) { $process.Dispose(); throw 'loopback fixture launch' }
    $script:server=$process
    $line=$process.StandardOutput.ReadLineAsync()
    if (!$line.Wait(3500) -or $line.Result -notmatch '^[1-9][0-9]{1,4}$' -or [int]$line.Result -gt 65535) {
        throw 'loopback fixture port'
    }
    $script:port=[int]$line.Result
}

function Stop-SwitchPeer {
    if ($null -eq $server) {return}
    try {
        if (!$server.HasExited) {
            $server.StandardInput.WriteLine('quit')
            $server.StandardInput.Close()
            if (!$server.WaitForExit(4000)) {throw 'loopback fixture did not stop'}
        }
        if ($server.ExitCode -ne 0) {throw 'loopback fixture failed'}
    } finally {
        if (!$server.HasExited) { $server.Kill();[void]$server.WaitForExit(2000) }
        $server.Dispose()
        $script:server=$null
    }
}

# Keep provider discovery independent from the shared control-name allowlist.
# Only a known element of the checked app window can supply a hit rectangle.
function Find-SwitchNode {
    param([IntPtr]$Window,[string]$Id,[string]$Name)
    $query=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,$Id)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if (!$app -or $app.HasExited -or ![Desktop]::Owned($app.Id,$Window)) {throw 'window ownership changed'}
        try {
            $element=[AutomationElement]::FromHandle($Window)
            if ($element.Current.ProcessId -ne $app.Id) {throw 'UIA host mismatch'}
            $nodes=$element.FindAll([TreeScope]::Descendants,$query)
            if ($nodes.Count -gt 1) {throw 'duplicate service element'}
            if ($nodes.Count -eq 1) {
                $node=$nodes[0].Current
                $bounds=$node.BoundingRectangle
                $client=[Desktop]::Client($app.Id,$Window)
                if ($node.Name -ceq $Name -and $node.IsEnabled -and !$node.IsOffscreen -and
                    !$bounds.IsEmpty -and $bounds.Width -gt 0 -and $bounds.Height -gt 0 -and
                    $bounds.Left -ge $client.Left -and $bounds.Top -ge $client.Top -and
                    $bounds.Right -le $client.Right+1 -and $bounds.Bottom -le $client.Bottom+1) {
                    return $bounds
                }
            }
        } catch [ElementNotAvailableException] { }
        [Threading.Thread]::Sleep(35)
    } while ($timer.ElapsedMilliseconds -lt 4200)
    throw "missing or incorrect application control $Id"
}

function Assert-SwitchLabel {
    param([IntPtr]$Window,[string]$Provider,[string]$Command='')
    [void](Find-SwitchNode $Window 'translation-provider' $Provider)
    if ($Command) { [void](Find-SwitchNode $Window 'translate-submit' $Command) }
    Write-Record 'checks.jsonl' @{stage=$stage; provider=$Provider; action_validated=[bool]$Command}
}

function Assert-SwitchCounts {
    param([int]$Streamed,[int]$DeepL)
    $counts=Invoke-Fixture stats
    if ($counts.streamed -ne $Streamed -or $counts.deepl -ne $DeepL) {
        throw 'unexpected submission or destination'
    }
    Write-Record 'checks.jsonl' @{stage=$stage; counts=$counts}
}

function Select-SwitchProvider {
    param([ValidateSet('DeepL','Ollama')][string]$Provider)
    Click-Service 'services-select'
    $id=if ($Provider -eq 'DeepL') {'services-choose-deepl-DeepL'} else {'services-choose-ollama-local-two'}
    $label=if ($Provider -eq 'DeepL') {'DeepL'}else{'local-two'}
    [void](Wait-Services @('services-choose-ollama-local-two') -Idle)
    [Threading.Thread]::Sleep(80)
    $rect=Find-SwitchNode $settings $id $label
    $viewport=(Read-Services)['services-viewport'].bounds
    if ($rect.Top -lt $viewport.Top-1 -or $rect.Bottom -gt $viewport.Bottom+1) {throw 'selector outside service page'}
    [Desktop]::Click($app.Id,$settings,[int]($rect.Left+$rect.Width/2),[int]($rect.Top+$rect.Height/2))
    [void](Wait-Services @('services-select') -Idle -Absent @('services-choose-ollama-local-two'))
}

function Add-TestRevision {
    # Simulate an independent edit to this newly created test profile only.
    if ($identity -cnotmatch '^switch-[a-f0-9]{32}$' -or
        $directory -ine (Join-Path $root "target/m3/profiles/$identity") -or
        [IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$app.Id) {
        throw 'test profile ownership'
    }
    $path=Join-Path $directory 'translation.toml'
    foreach ($item in $directory,$path) {
        $metadata=Get-Item -LiteralPath $item
        if (($metadata.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $metadata.LinkType) {
            throw 'unexpected fixture link'
        }
    }
    $file=[IO.File]::Open($path,[IO.FileMode]::Open,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try {
        if ($file.Length -le 0 -or $file.Length -gt 2MB) {throw 'unexpected test settings'}
        $file.Position=$file.Length
        $bytes=[Text.Encoding]::UTF8.GetBytes([Environment]::NewLine+'# controlled revision'+[Environment]::NewLine)
        $file.Write($bytes,0,$bytes.Length)
        $file.Flush($true)
    } finally { $file.Dispose() }
}

$base=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$program=[IO.Path]::GetFullPath($Binary,$base)
if (!$program.StartsWith((Join-Path $base 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($program) -ine '.exe' -or (Get-FileHash -LiteralPath $program).Hash -ine $Sha256) {
    throw 'unexpected native-tests build'
}
$server=$null
$serviceCache=New-Cache
foreach ($prop in [AutomationElement]::HelpTextProperty,[AutomationElement]::ItemStatusProperty,
         [ValuePattern]::ValueProperty) { $serviceCache.Add($prop) }
$probeKey='lexift-local-fixture:fx'
$probeHeader='controlled-header-'+[Guid]::NewGuid().ToString('N')
Invoke-PreferenceSuite 'switch' $program {
    if ((Get-FileHash -LiteralPath $executable).Hash -ine $Sha256) {throw 'copied host changed'}
    $script:stage='setup'
    $locale=$Language
    $scale=$Dpi
    $requestedDpi=if ($Dpi -eq 120) {96} else {120}
    $tag="$locale-$scale"
    $origin=$displays|Where-Object Dpi -eq $scale|Select-Object -First 1
    $title=if ($locale -eq 'zh') {'Lexift Next · 翻译'} else {'Lexift Next · Translation'}
    $script:settingsTitle=if ($locale -eq 'zh') {'Lexift Next · 设置'} else {'Lexift Next · Settings'}
    $theme=if ($Dpi -eq 120) {'dark'} else {'light'}
    Start-SwitchPeer
    Set-TestFocus
    $script:app=New-Launch @("--$locale",'--translation-settings','--test-translation-port',[string]$port)
    $ready=Join-Path $directory 'ready'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -ge 6500) {throw 'no test identity'}
        [Threading.Thread]::Sleep(20)
    } until ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    Wait-KeyState 32 $false
    $script:settings=Wait-Window $settingsTitle
    [void](Wait-Services @('services-select','service-deepl') -Idle)
    Invoke-Control $settings 'nav-appearance'
    Set-PreferenceLayout $settings $requestedDpi $theme
    Click-Service 'go-translation'
    [void](Wait-Services @('services-select','service-ollama') -Idle)
    Test-Connection
    Click-Service 'services-back'
    Select-SwitchProvider Ollama
    $script:stage='open translation'
    Set-TestFocus
    [Desktop]::Move(($origin.Work.Left+45),($origin.Work.Top+80))
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'translator' 'translate.open'
    $w=Wait-Translator
    Invoke-Control $w 'translator-pin'
    [void](Wait-Controls $w @('translator-pin') @('translator-pin'))
    Assert-SwitchLabel $w Ollama
    Set-TranslationInput $w 'Switch'
    $script:stage='first delta'
    [void](Invoke-Fixture hold)
    Send-Key $w 13 17
    Wait-Probe 'streamed' 1
    $tree=Wait-Controls $w @('translation-output','copy-output')
    if ($tree['copy-output'].enabled) {throw 'stream prematurely complete'}
    Assert-SwitchLabel $w Ollama
    Save-Translation $w 'partial'
    Invoke-Control $w 'translator-settings'
    if ((Wait-Window $settingsTitle) -ne $settings) {throw 'settings ownership'}
    Select-SwitchProvider DeepL
    $script:stage='in-flight provider frozen'
    Assert-SwitchLabel $w Ollama
    Assert-SwitchCounts 1 0
    [void](Invoke-Fixture normal)
    Wait-TranslationResult $w
    $next=if ($locale -eq 'zh') {'用 DeepL 翻译'} else {'Translate with DeepL'}
    $script:stage='finished with provider change'
    Assert-SwitchLabel $w Ollama $next
    Assert-TranslationCopy $w 'output' '旧服务已完成'
    Save-Translation $w 'new-command'
    Assert-SwitchCounts 1 0
    $script:stage='explicit second submission'
    Send-Key $w 13 17
    Wait-Probe 'deepl' 1
    Wait-TranslationResult $w
    Assert-SwitchLabel $w DeepL
    Assert-TranslationCopy $w 'output' '新服务已完成'
    Save-Translation $w 'new-result'
    Assert-SwitchCounts 1 1
    $script:stage='external revision'
    Add-TestRevision
    Send-Key $w 13 17
    $tree=Wait-Controls $w @('translation-error','copy-output')
    $message=if ($locale -eq 'zh') {'翻译设置已更改。请确认服务后重试。'} else {'Translation settings changed. Check the service and retry.'}
    if ($tree['translation-error'].name -cne $message -or $tree['copy-output'].enabled) {throw 'stale request handling'}
    Assert-SwitchCounts 1 1
    Assert-TranslationCopy $w 'source' 'Switch'
    Save-Translation $w 'changed-settings'
    $script:stage='explicit retry'
    Invoke-Control $w 'translate-submit'
    Wait-Probe 'deepl' 2
    Wait-TranslationResult $w
    Assert-SwitchLabel $w DeepL
    Assert-TranslationCopy $w 'output' '新服务已完成'
    Assert-SwitchCounts 1 2
    $script:stage='quit'
    Invoke-Control $w 'translator-close'
    Wait-Window $title -Closed
    Close-PreferenceProcess $settings
    Assert-SwitchCounts 1 2
} { Stop-SwitchPeer }

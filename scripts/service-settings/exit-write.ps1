#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace System.Windows.Automation

<#
.SYNOPSIS
    Exercise app.quit while Translation has a deliberately delayed settings write.
.DESCRIPTION
    Dedicated native-tests build only. Uses the foreground exclusively in
    Desktop mode, a fresh test profile per case, no clipboard, keys or network.
    A synthetic local address is saved as text only. No probe is requested.
.EXAMPLE
    ./scripts/service-settings/exit-write.ps1 -Binary $exe -Sha256 $hash -Language zh -Dpi 120
#>
[CmdletBinding(DefaultParameterSetName='Desktop')]
param(
    [Parameter(Mandatory,ParameterSetName='Desktop')][string]$Binary,
    [Parameter(Mandatory,ParameterSetName='Desktop')][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$Sha256,
    [Parameter(ParameterSetName='Desktop')][ValidateSet('zh','en')][string]$Language='en',
    [Parameter(ParameterSetName='Desktop')][ValidateSet(96,120)][int]$Dpi=96,
    [Parameter(ParameterSetName='Desktop')][ValidateSet('commit','failure','draft','during','timeout')][string]$Case,
    [Parameter(Mandatory,ParameterSetName='Check')][switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if ($Check) {
    foreach ($name in 'exit-write.ps1','interaction.ps1','../preferences/bootstrap.ps1','../preferences/confirm.ps1') {
        $errors=$null
        [void][Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot $name),[ref]$null,[ref]$errors)
        if ($errors.Count) {throw "syntax failure in $name"}
    }
    Write-Output 'Exit fixture syntax passed. Desktop not exercised.'
    return
}
$base=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$program=[IO.Path]::GetFullPath($Binary,$base)
if (!$program.StartsWith((Join-Path $base 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($program) -ine '.exe' -or (Get-FileHash -LiteralPath $program).Hash -ine $Sha256) {
    throw 'expected verified native-tests executable under target'
}
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../preferences/confirm.ps1')
. (Join-Path $PSScriptRoot '../context/preview.ps1')
. (Join-Path $PSScriptRoot 'interaction.ps1')
$serviceCache=New-Cache
foreach ($prop in [AutomationElement]::HelpTextProperty,[AutomationElement]::ItemStatusProperty,
         [ValuePattern]::ValueProperty) {$serviceCache.Add($prop)}
# Read-Services checks that private values never leak. This case never
# enters such values, so give the checks distinct nonempty sentinels.
$probeKey='unused-key-'+[Guid]::NewGuid().ToString('N')
$probeHeader='unused-header-'+[Guid]::NewGuid().ToString('N')
$locale=$Language
$requestedDpi=$Dpi
$settingsTitle=if ($locale -eq 'zh') {'Lexift Next · 设置'} else {'Lexift Next · Settings'}
$quitAction=if ($locale -eq 'zh') {'放弃并退出'} else {'Discard and quit'}
$address='http://127.0.0.1:65429/controlled'

function Wait-ExitMarker([string]$Marker,[switch]$PidMarker) {
    $path=Join-Path $directory $Marker
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) {throw "premature exit awaiting $Marker"}
        if ([IO.File]::Exists($path) -and (!$PidMarker -or [IO.File]::ReadAllText($path) -ceq [string]$app.Id)) {return}
        [Threading.Thread]::Sleep(26)
    } while ($watch.ElapsedMilliseconds -lt 6000)
    throw "missing controlled marker $Marker"
}

function Start-ExitClient {
    Set-TestFocus
    $script:app=New-Launch @("--$locale",'--translation-settings')
    Wait-ExitMarker 'ready' -PidMarker
    if ($identity -cnotmatch '^exitwrite-[0-9a-f]{32}$' -or
        $directory -ine (Join-Path $root "target/m3/profiles/$identity")) {throw 'unexpected test scope'}
    $profileFolder=Get-Item -LiteralPath $directory
    if (($profileFolder.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $profileFolder.LinkType) {
        throw 'unexpected profile redirect'
    }
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    Wait-KeyState 32 $false
    $script:settings=Wait-Window $settingsTitle
    [void](Wait-Services @('services-select','service-ollama') -Idle)
}

function Invoke-ExitCommand {
    $panel=Open-HotPanel 32 $settings
    Invoke-PanelCommand $panel 'quit' 'app.quit'
}

function New-ExitDraft {
    Invoke-Control $settings 'nav-shortcuts'
    New-Candidate $settings
    [void](Wait-Controls $settings @('shortcut-candidate','shortcut-apply'))
}

function Assert-ExitDraft {
    $query=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'shortcut-candidate')
    $editor=[AutomationElement]::FromHandle($settings).FindFirst([TreeScope]::Descendants,$query)
    if ($null -eq $editor -or $editor.GetCurrentPropertyValue([ValuePattern]::ValueProperty) -cne 'Alt+F8') {
        throw 'uncommitted shortcut changed'
    }
    Wait-KeyState 119 $true
}

function Assert-ExitValue {
    if ($exitCase -eq 'failure') {
        Click-Service 'service-ollama'
        if ((Wait-Services @('service-url') -Idle)['service-url'].value -cne $address) {
            throw 'retry did not persist the original address'
        }
    } else {
        $label=if ($locale -eq 'zh') {'译文语言'} else {'Target language'}
        $expected=if ($locale -eq 'zh') {'繁体中文'} else {'Traditional Chinese'}
        $query=[PropertyCondition]::new([AutomationElement]::NameProperty,$label)
        $matches=[AutomationElement]::FromHandle($settings).FindAll([TreeScope]::Descendants,$query)
        foreach ($node in $matches) {
            if ($node.GetCurrentPropertyValue([ValuePattern]::ValueProperty) -ceq $expected) {return}
        }
        throw 'translation target did not survive restart'
    }
}

function Wait-ExitFailure {
    $expected=if ($exitCase -eq 'failure') {
        if ($locale -eq 'zh') {'翻译设置未保存，已取消退出。'}
        else {"Quit canceled. Translation settings couldn’t be saved."}
    } elseif ($locale -eq 'zh') {'翻译设置保存超时，已取消退出。'}
    else {'Quit canceled. Timed out saving translation settings.'}
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or ![Desktop]::Owned($app.Id,$settings)) {throw 'settings lost during protected quit'}
        try {$tree=Read-Controls $settings}
        catch [ElementNotAvailableException] {
            [Threading.Thread]::Sleep(30)
            continue
        }
        if ($tree.ContainsKey('app-feedback') -and $tree['app-feedback'].name -ceq $expected) {
            # Check the settled notification as well as the first accessible
            # text. Kit slides the toast into view after UIA can see it.
            [Threading.Thread]::Sleep(390)
            $notice=Wait-Controls $settings @('app-feedback','app-feedback-close')
            $shown=$notice['app-feedback']
            $close=$notice['app-feedback-close']
            $name=if ($locale -eq 'zh') {'关闭通知'} else {'Dismiss notification'}
            $client=[Desktop]::Client($app.Id,$settings)
            if ($shown.name -cne $expected -or $shown.y -lt 44*$requestedDpi/96) {
                throw 'notification overlaps the native caption'
            }
            if ($close.role -cne 'ControlType.Button' -or $close.name -cne $name -or
                !$close.enabled -or !$close.focusable -or $close.offscreen -or
                $close.x -lt $shown.x+$shown.width-1 -or $close.x+$close.width -gt $client.Width -or
                $close.y -lt 44*$requestedDpi/96 -or $close.y+$close.height -gt $client.Height) {
                throw 'notification close action is missing, clipped or not localized'
            }
            $scale=$requestedDpi/96
            if ($client.Width -le 700*$scale -and (
                $shown.x -lt 344*$scale -or ($shown.y+$shown.height) -gt 106*$scale -or
                ($close.y+$close.height) -gt 106*$scale)){
                throw 'narrow notification overlaps the page title or first setting'
            }
            Save-Client $settings "$exitCase-notice" | Out-Null
            Write-Record 'checks.jsonl' @{test='exit-notice-close';case=$exitCase;locale=$locale;dpi=$requestedDpi;accessible=$true}
            return
        }
        [Threading.Thread]::Sleep(42)
    } while ($watch.ElapsedMilliseconds -lt 11500)
    throw 'no localized exit feedback'
}

function Test-ExitWrite {
    $script:stage="$exitCase/open"
    if ((Get-FileHash -LiteralPath $executable).Hash -ine $Sha256) {throw 'copied test build changed'}
    Start-ExitClient
    $file=Join-Path $directory 'translation.toml'
    $release=Join-Path $directory 'release-save'
    if ([IO.File]::Exists($file)) {throw 'nonempty translation profile'}
    Invoke-Control $settings 'nav-appearance'
    Set-PreferenceLayout $settings $requestedDpi $(if ($requestedDpi -eq 96) {'dark'} else {'light'})
    if ($exitCase -eq 'draft') {New-ExitDraft}
    Invoke-Control $settings 'nav-translation'
    [void](Wait-Services @('services-select') -Idle)
    [IO.File]::WriteAllText((Join-Path $directory 'hold-save'),'hold')
    if ($exitCase -eq 'failure') {
        Click-Service 'service-ollama'
        Enter-Service 'service-url' $address
        Click-Service 'service-apply'
    } else {
        Invoke-Control $settings 'services-target'
        [Threading.Thread]::Sleep(140)
        Send-Key $settings 40
        Send-Key $settings 13
    }
    $script:stage="$exitCase/held"
    Wait-ExitMarker 'save-attempt-1'
    [void](Wait-Services @('services-progress'))
    Send-Key $settings 115 18
    Assert-MainWindow $settings
    [void](Wait-Services @('services-progress'))
    $quitWatch=[Diagnostics.Stopwatch]::StartNew()
    Invoke-ExitCommand
    Wait-ExitMarker 'exit-waiting-for-settings' -PidMarker
    Assert-MainWindow $settings
    Wait-Absent $settings @('dialog-ok','dialog-cancel')
    if ($exitCase -eq 'commit') {
        Invoke-ExitCommand
        Assert-MainWindow $settings
    }
    if ($exitCase -eq 'during') {New-ExitDraft}
    if ($exitCase -eq 'timeout') {
        Wait-ExitFailure
        $elapsed=$quitWatch.ElapsedMilliseconds
        if ($elapsed -lt 8000) {throw 'protected quit timed out too early'}
        Write-Record 'checks.jsonl' @{test='timeout-settled';command_to_settled_ms=$elapsed}
    }
    if ([IO.File]::Exists($file) -or $app.HasExited) {throw 'quit or write preceded release'}
    if ([IO.File]::Exists((Join-Path $directory 'recent.sqlite3'))) {Assert-History}
    $script:stage="$exitCase/release"
    $lock=$null
    try {
        if ($exitCase -eq 'failure') {
            $lock=[IO.File]::Open((Join-Path $directory 'translation.lock'),[IO.FileMode]::OpenOrCreate,
                [IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
        }
        [IO.File]::WriteAllText($release,'release')
        if ($null -ne $lock) {
            Wait-ExitFailure
            $tree=Wait-Services @('service-apply','service-url','services-feedback') -Idle
            if ($tree['service-url'].value -cne $address -or !$tree['service-apply'].enabled -or
                [IO.File]::Exists($file)) {throw 'failed save lost its draft or changed storage'}
            [Threading.Thread]::Sleep(220)
            if ($app.HasExited) {throw 'failure followed by delayed quit'}
        }
    } finally {if ($null -ne $lock) {$lock.Dispose()}}
    $script:stage="$exitCase/settled"
    if ($exitCase -eq 'failure') {
        Click-Service 'service-apply'
        Wait-ExitMarker 'save-attempt-2'
        [void](Wait-Services @('service-url') -Idle -Absent @('service-apply'))
        Invoke-ExitCommand
    } elseif ($exitCase -in 'draft','during') {
        Wait-Dialog $settings $quitAction
        Send-Key $settings 27
        Wait-Absent $settings @('dialog-ok','dialog-cancel')
        Invoke-Control $settings 'nav-shortcuts'
        [void](Wait-Controls $settings @('shortcut-candidate','shortcut-apply'))
        Assert-ExitDraft
        Save-Client $settings "$exitCase-retained" | Out-Null
        Invoke-ExitCommand
        Wait-Dialog $settings $quitAction
        Invoke-Control $settings 'dialog-ok'
    } elseif ($exitCase -eq 'timeout') {
        [void](Wait-Services @('services-select') -Idle)
        [Threading.Thread]::Sleep(650)
        if ($app.HasExited -or ![IO.File]::Exists($file)) {throw 'late result lost or auto-quit'}
        Wait-Absent $settings @('dialog-ok','dialog-cancel')
        Close-PreferenceProcess $settings
    }
    if ($null -ne $app) {Confirm-Exit}
    Wait-KeyState 32 $true
    Assert-History @('app.quit')
    $attempts=@(Get-ChildItem -LiteralPath $directory -File -Filter 'save-attempt-*').Count
    $wanted=if ($exitCase -eq 'failure') {2} else {1}
    if ($attempts -ne $wanted -or ![IO.File]::Exists($file)) {throw 'duplicate or missing durable write'}
    $hash=(Get-FileHash -LiteralPath $file).Hash
    $script:stage="$exitCase/restart"
    Start-ExitClient
    Assert-ExitValue
    if ((Get-FileHash -LiteralPath $file).Hash -cne $hash) {throw 'reading settings rewrote the file'}
    Close-PreferenceProcess $settings
    Write-Record 'write-exit.json' @{scenario=$exitCase; locale=$locale; dpi=$requestedDpi
        release_sha256=$Sha256; held=$true; attempts=$attempts; persisted_sha256=$hash; restart_verified=$true
        lock_failure=($exitCase -eq 'failure'); delayed=($exitCase -eq 'timeout'); draft=($exitCase -in 'draft','during')}
}

$cases=if ($Case) {$Case.ToLowerInvariant()} else {'commit';'failure';'draft';'during';'timeout'}
foreach ($exitCase in $cases) {
    Write-Host "Running protected quit $exitCase"
    Invoke-PreferenceSuite 'exitwrite' $program ${function:Test-ExitWrite}
}

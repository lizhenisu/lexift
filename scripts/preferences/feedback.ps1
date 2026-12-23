#Requires -Version 7.4
using namespace Lexift.Appearance

<#
.SYNOPSIS
    Check live notification translation and dismissal with an isolated native-tests host.
.DESCRIPTION
    Run serially. The host intercepts a synthetic failed link request and
    writes its fixture receipt. No browser, real profile or network is used.
#>
[CmdletBinding(DefaultParameterSetName='Desktop')]
param(
    [Parameter(Mandatory,ParameterSetName='Desktop')][string]$Binary,
    [Parameter(Mandatory,ParameterSetName='Desktop')][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$Sha256,
    [Parameter(ParameterSetName='Desktop')][ValidateSet(96,120)][int]$Dpi=96,
    [Parameter(ParameterSetName='Desktop')][ValidateSet('light','dark')][string]$Theme='light',
    [Parameter(Mandatory,ParameterSetName='Check')][switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if ($Check) {
    foreach ($file in 'feedback.ps1','bootstrap.ps1','confirm.ps1','../appearance/automation.ps1') {
        $errors=$null
        [void][Management.Automation.Language.Parser]::ParseFile(
            (Join-Path $PSScriptRoot $file),[ref]$null,[ref]$errors)
        if ($errors.Count) { throw "syntax failure in $file" }
    }
    Write-Output 'Notification fixture syntax passed. Desktop not exercised.'
    return
}
$workspace=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$program=[IO.Path]::GetFullPath($Binary,$workspace)
if (!$program.StartsWith((Join-Path $workspace 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($program) -ine '.exe' -or (Get-FileHash -LiteralPath $program).Hash -ine $Sha256) {
    throw 'expected a verified native-tests executable under target'
}
. (Join-Path $PSScriptRoot 'bootstrap.ps1')
. (Join-Path $PSScriptRoot 'confirm.ps1')
$noticeDpi=$Dpi
$noticeTheme=$Theme
$noticeIds=@('app-feedback','app-feedback-close')

function Assert-Notice {
    param([IntPtr]$Window, [ValidateSet('en','zh')][string]$Locale, [string]$Stem)
    $body=if ($Locale -eq 'zh') {'无法打开链接，请检查默认浏览器。'}
        else {"Couldn’t open the link. Check your default browser and retry."}
    $label=if ($Locale -eq 'zh') {'关闭通知'} else {'Dismiss notification'}
    Wait-Text $Window 'app-feedback' $body
    Wait-Text $Window 'app-feedback-close' $label
    [Threading.Thread]::Sleep(450)
    $tree=Wait-Controls $Window $noticeIds
    $message=$tree['app-feedback']
    $button=$tree['app-feedback-close']
    $client=[Desktop]::Client($app.Id,$Window)
    if ($Locale -eq 'zh' -and $message.height -gt [Math]::Ceiling(20*$noticeDpi/96)+1) {
        throw 'unexpected line break in the Chinese notice'
    }
    if ($message.name -cne $body -or $button.name -cne $label -or $button.role -cne 'ControlType.Button' -or
        !$button.enabled -or !$button.focusable -or $button.x -lt $message.x+$message.width-1) {
        throw 'incorrect or overlapping notice labels'
    }
    foreach ($node in $message,$button) {
        if ($node.offscreen -or $node.x -lt 0 -or $node.y -lt 44*$noticeDpi/96 -or $node.height -lt 1 -or
            $node.x+$node.width -gt $client.Width -or $node.y+$node.height -gt $client.Height) {
            throw 'notice leaves the client or covers the caption'
        }
    }
    if ([Desktop]::GetDpiForWindow($Window) -ne $noticeDpi -or [Desktop]::GetForegroundWindow() -ne $Window) {
        throw 'unexpected DPI or window activation'
    }
    Save-Client $Window $Stem | Out-Null
    Write-Record 'notices.jsonl' @{sample=$Stem;locale=$Locale;dpi=$noticeDpi;theme=$noticeTheme
        close=@($button.x,$button.y,$button.width,$button.height);focusable=$button.focusable;localized=$true}
}

function Invoke-NoticeKeyboard {
    param([IntPtr]$Window)
    for ($step=0;$step -lt 28;$step++) {
        if ((Wait-Controls $Window $noticeIds)['app-feedback-close'].focused) {
            # Wait longer than the normal lifetime while the action owns focus.
            [Threading.Thread]::Sleep(5600)
            if (!(Wait-Controls $Window $noticeIds)['app-feedback-close'].focused) {
                throw 'tab focus lost while the alert was held'
            }
            Send-Key $Window 13
            return
        }
        Send-Key $Window 9
    }
    throw 'Tab did not reach the notification close button'
}

Invoke-PreferenceSuite 'feedback' $program {
    $script:stage='feedback/launch'
    if ((Get-FileHash -LiteralPath $executable).Hash -ine $Sha256) {throw 'test copy changed'}
    $window=Start-PreferenceProcess -Language en -Fault link
    Set-PreferenceLayout $window $noticeDpi $noticeTheme
    $marker=Join-Path $directory 'link-feedback'
    $currentLanguage='en'
    foreach ($method in 'pointer','keyboard') {
        $script:stage="feedback/$method/request"
        Invoke-Control $window 'nav-about'
        $before=if ([IO.File]::Exists($marker)) {[IO.File]::GetLastWriteTimeUtc($marker).Ticks} else {0L}
        Invoke-Control $window 'about-feedback'
        Assert-Notice $window $currentLanguage "$method-before"
        if (![IO.File]::Exists($marker) -or [IO.File]::GetLastWriteTimeUtc($marker).Ticks -le $before -or
            [IO.File]::ReadAllText($marker) -cne 'failed https://github.com/lizhenisu/lexift/issues') {
            throw 'missing isolated failure receipt'
        }
        $stamp=[IO.File]::GetLastWriteTimeUtc($marker).Ticks
        $script:stage="feedback/$method/language"
        Invoke-Control $window 'nav-general'
        $currentLanguage=if ($currentLanguage -eq 'en') {'zh'} else {'en'}
        $id=if ($currentLanguage -eq 'zh') {'zh-CN'} else {'en'}
        $script:settingsTitle=if ($currentLanguage -eq 'zh') {'Lexift Next · 设置'} else {'Lexift Next · Settings'}
        Invoke-Control $window $id
        if ((Wait-Window $settingsTitle) -ne $window) {throw 'notification language change replaced its window'}
        [void](Wait-Controls $window @('nav-general',$id) @('nav-general',$id))
        Assert-Notice $window $currentLanguage "$method-after"
        $script:stage="feedback/$method/dismiss"
        if ($method -eq 'pointer') {Invoke-Control $window 'app-feedback-close'}
        else {Invoke-NoticeKeyboard $window}
        Wait-Absent $window $noticeIds
        [void](Wait-Controls $window @('nav-general',$id) @('nav-general',$id))
        if ([IO.File]::GetLastWriteTimeUtc($marker).Ticks -ne $stamp -or
            [Desktop]::GetForegroundWindow() -ne $window) {throw 'dismissing retried the request or lost focus'}
        Write-Record 'checks.jsonl' @{test='dismiss';method=$method;same_window=$true;one_request=$true}
    }
    Close-PreferenceProcess $window
}

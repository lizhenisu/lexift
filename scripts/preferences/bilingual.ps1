#Requires -Version 7.4
using namespace Lexift.Appearance

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$Sha256,
    [switch]$Check
)
. (Join-Path $PSScriptRoot 'bootstrap.ps1')
$workspace=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$program=[IO.Path]::GetFullPath($Binary,$workspace)
if (!$program.StartsWith((Join-Path $workspace 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($program) -ine '.exe' -or (Get-FileHash $program).Hash -ine $Sha256) {
    throw 'expected a verified test program under target'
}
if ($Check) {Write-Output 'Verified test host and preference controls';return}

function Assert-LanguageValue([string]$Control,[string]$Expected) {
    $label=[System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::NameProperty,$Control)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or ![Desktop]::Owned($app.Id,$window)) {throw 'settings retired'}
        $top=[System.Windows.Automation.AutomationElement]::FromHandle($window)
        foreach($item in $top.FindAll([System.Windows.Automation.TreeScope]::Descendants,$label)) {
            if ($item.GetCurrentPropertyValue([System.Windows.Automation.ValuePattern]::ValueProperty) -ceq $Expected) {return}
        }
        [Threading.Thread]::Sleep(28)
    } while ($clock.ElapsedMilliseconds -lt 3000)
    throw 'unexpected accessible value'
}

function Assert-ContentLanguages([bool]$Chinese) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while (![IO.File]::Exists($translation) -or [IO.File]::ReadAllText($translation) -cnotmatch '(?m)^target\s*=\s*"zh-TW"\s*$') {
        if ($timer.ElapsedMilliseconds -gt 3000) {throw 'translation target unavailable'}
        [Threading.Thread]::Sleep(25)
    }
    if ((Get-FileHash -LiteralPath $translation).Hash -cne $digestBefore) {throw 'translation config changed'}
    Wait-TestValue '(?m)^ocr_language\s*=\s*"ko"\s*$'
    Invoke-Control $window 'nav-translation'
    [void](Wait-Controls $window @('services-target') @('nav-translation'))
    if ($Chinese) { Assert-LanguageValue '译文语言' '繁体中文' }
    else { Assert-LanguageValue 'Target language' 'Traditional Chinese' }
    Invoke-Control $window 'nav-ocr'
    [void](Wait-Controls $window @('ocr-language') @('nav-ocr'))
    Assert-LanguageValue $(if($Chinese){'识别语言'}else{'Recognition language'}) '한국어'
}

function Assert-DisplayLanguage([string]$Tag) {
    $script:settingsTitle=if ($Tag -eq 'en') {'Lexift Next · Settings'}else{'Lexift Next · 设置'}
    if ((Wait-Window $settingsTitle) -ne $window) {throw 'language changed window identity'}
    $tree=Wait-Controls $window @('zh-CN','en','nav-general','nav-shortcuts') @('nav-general',$Tag)
    if ($tree['zh-CN'].name -cne '简体中文' -or $tree['en'].name -cne 'English' -or
        $tree['zh-CN'].selected -eq $tree['en'].selected) {throw 'display language selection'}
    Wait-TestValue ('(?m)^language\s*=\s*"'+$Tag+'"\s*$')
}

Invoke-PreferenceSuite 'bilingual' $program {
    $script:stage='set-independent-target'
    $window=Start-PreferenceProcess
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    $translation=Join-Path $directory 'translation.toml'
    Invoke-Control $window 'nav-translation'
    Invoke-Control $window 'services-target'
    [Threading.Thread]::Sleep(120)
    Send-Key $window 40
    Send-Key $window 13
    Assert-LanguageValue 'Target language' 'Traditional Chinese'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while (![IO.File]::Exists($translation) -or [IO.File]::ReadAllText($translation) -cnotmatch '(?m)^target\s*=\s*"zh-TW"\s*$') {
        if ($timer.ElapsedMilliseconds -gt 3000) {throw 'no independent translation setting'}
        [Threading.Thread]::Sleep(25)
    }
    $digestBefore=(Get-FileHash $translation).Hash
    $script:stage='set-recognition'
    Invoke-Control $window 'nav-ocr'
    Invoke-Control $window 'ocr-language'
    [Threading.Thread]::Sleep(130)
    for ($i=0;$i -lt 7;$i++) {Send-Key $window 40}
    Send-Key $window 13
    Wait-TestValue '(?m)^ocr_language\s*=\s*"ko"\s*$'
    $script:stage='shortcut-draft'
    Invoke-Control $window 'nav-shortcuts'
    New-Candidate $window
    foreach ($display in ($displays | Sort-Object Dpi -Unique | Where-Object Dpi -in 96,120)) {
        [Desktop]::Place($app.Id,$window,$display,768,558)
        foreach ($tag in 'zh-CN','en') {
            $script:stage="$tag-$($display.Dpi)-switch"
            Invoke-Control $window 'nav-general'
            Invoke-Control $window $tag
            Assert-DisplayLanguage $tag
            Save-Client $window $stage|Out-Null
            $script:stage="$tag-$($display.Dpi)-content"
            Assert-ContentLanguages ($tag -eq 'zh-CN')
            Invoke-Control $window 'nav-shortcuts'
            [void](Wait-Controls $window @('shortcut-candidate','shortcut-apply','shortcut-cancel'))
            Assert-LanguageValue $(if($tag -eq 'en'){'New shortcut'}else{'新快捷键'}) 'Alt+F8'
            Write-Record 'languages.jsonl' @{tag=$tag;dpi=$display.Dpi;draft=$true;target=$true;ocr=$true}
        }
    }
    Invoke-Control $window 'shortcut-cancel'
    Wait-Absent $window @('shortcut-candidate')
    $script:stage='persist'
    Invoke-Control $window 'nav-general'
    Invoke-Control $window 'zh-CN'
    Assert-DisplayLanguage 'zh-CN'
    Close-PreferenceProcess $window
    $script:stage='restart'
    Start-PreferenceProcess -Background
    $script:settingsTitle='Lexift Next · 设置'
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel '设置' 'app.settings'
    $window=Wait-Window $settingsTitle
    Invoke-Control $window 'nav-general'
    Assert-DisplayLanguage 'zh-CN'
    Assert-ContentLanguages $true
    Close-PreferenceProcess $window
    Wait-KeyState 119 $true
    if (@(Get-Content (Join-Path $evidence 'languages.jsonl')).Count -ne 4){throw 'incomplete display matrix'}
}

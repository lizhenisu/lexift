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

function Test-LanguageChoice([Pixels]$Frame,[int]$Dpi,[string]$Theme,[string]$Tag) {
    $buttons=Wait-Controls $window @('zh-CN','en') @($Tag)
    $left=$buttons['zh-CN']
    $right=$buttons['en']
    $scale=$Dpi/96.0
    if ($left.width -ne $right.width -or $left.height -ne $right.height -or
        $left.y -ne $right.y -or $left.x+$left.width -ge $right.x -or
        $left.height -lt 40*$scale-1 -or $left.width -lt 120*$scale-1) {throw 'language hit areas'}
    # Sample only the interior region at the trailing edge. Exclude label,
    # focus line and border, including when activation came from Tab/Space.
    $color=if ($Theme -eq 'dark') {'BCA6FF'} else {'7154BF'}
    $ink=0
    foreach ($id in 'zh-CN','en') {
        $button=$buttons[$id]
        $x=[int]($button.x+$button.width-32*$scale)
        $y=[int]($button.y+$button.height/2-10*$scale)
        $pixels=$Frame.CountRegion($color,36,$x,$y,[int](24*$scale),[int](20*$scale))
        if ($id -eq $Tag) {$ink=$pixels}
        elseif ($pixels -ne 0) {throw 'unexpected mark on the other language'}
    }
    if ($ink -lt 4) {throw 'missing selected language mark'}
    return $ink
}

function Test-PanelEntry([int]$Dpi,[string]$Tag,[bool]$Keyboard) {
    $entry=(Wait-Controls $window @('open-panel'))['open-panel']
    $expected=if ($Tag -eq 'en') {'Open command panel'} else {'打开快捷面板'}
    if (!$entry.enabled -or $entry.name -cne $expected) {throw 'panel entry label'}
    if ($Keyboard) {Send-Key $window 75 17}
    else {Invoke-Control $window 'open-panel'}
    $panel=Wait-Window 'Lexift Next'
    $search=(Wait-Controls $panel @('panel-search','app.settings'))['panel-search']
    $name=if ($Tag -eq 'en') {'Search commands'} else {'搜索命令'}
    if (!$search.focused -or $search.name -cne $name) {throw 'panel focus or display language'}
    if ([Desktop]::GetDpiForWindow($panel) -ne $Dpi) {throw 'panel location'}
    Save-Client $panel $stage | Out-Null
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    Assert-DisplayLanguage $Tag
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
        foreach ($theme in 'light','dark') {
            $script:stage="$theme-$($display.Dpi)-layout"
            Invoke-Control $window 'nav-appearance'
            Set-PreferenceLayout $window $display.Dpi $theme
            foreach ($tag in 'zh-CN','en') {
                $script:stage="$tag-$theme-$($display.Dpi)-switch"
                Invoke-Control $window 'nav-general'
                if ($theme -eq 'light') {Invoke-Control $window $tag}
                elseif ($tag -eq 'zh-CN') {Invoke-PreferenceKey $window $tag 13}
                else {Invoke-PreferenceKey $window $tag 32}
                Assert-DisplayLanguage $tag
                $frame=Save-Client $window $stage
                $check=Test-LanguageChoice $frame $display.Dpi $theme $tag
                $script:stage="$tag-$theme-$($display.Dpi)-panel"
                Test-PanelEntry $display.Dpi $tag ($theme -eq 'dark')
                $script:stage="$tag-$theme-$($display.Dpi)-content"
                Assert-ContentLanguages ($tag -eq 'zh-CN')
                Invoke-Control $window 'nav-shortcuts'
                [void](Wait-Controls $window @('shortcut-candidate','shortcut-apply','shortcut-cancel'))
                Assert-LanguageValue $(if($tag -eq 'en'){'New shortcut'}else{'新快捷键'}) 'Alt+F8'
                Write-Record 'languages.jsonl' @{tag=$tag;dpi=$display.Dpi;theme=$theme;check=$check
                    keyboard=($theme -eq 'dark');panel=$true;draft=$true;target=$true;ocr=$true}
            }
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
    if (@(Get-Content (Join-Path $evidence 'languages.jsonl')).Count -ne 8){throw 'incomplete display matrix'}
}

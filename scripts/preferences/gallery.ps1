#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Windows.Automation
using namespace System.Drawing
[CmdletBinding()]
param([string]$Binary='target/m4/lexift-next-native.exe',[switch]$Smoke)

. (Join-Path $PSScriptRoot '../appearance/matrix.ps1')
. (Join-Path $PSScriptRoot 'bootstrap.ps1')

$registry = [ordered]@{
    appearance = $choices
    general = @('startup','startup-description','en','zh-CN','selection-toolbar','selection-description')
    panel = @('panel-show-recent','panel-recent-limit')
    translation = @('services-source','services-target','services-select')
    ocr = @('ocr-enabled','ocr-language','ocr-refresh')
    capture = @('capture-directory','capture-prefix-default','capture-prefix','capture-prefix-save','capture-prefix-example')
    history = @('history-record','history-detail','history-limit','history-apply')
    shortcuts = @('shortcut-current','shortcut-record','translate-shortcut-current','translate-shortcut-record','ocr-shortcut-current','ocr-shortcut-record','annotate-shortcut-current','annotate-shortcut-record','custom-shortcut-current','capture-shortcut-current','capture-shortcut-record','pause-shortcut-current','pause-shortcut-record','stop-shortcut-current','stop-shortcut-record')
    privacy = @('history-count','history-clear','preferences-reset','history-description','reset-description')
    guide = @('guide-key','guide-shortcuts','guide-access','guide-type','guide-select','guide-run','guide-escape','guide-tray')
    about = @('product-version','about-project','about-feedback','about-license')
}
$nav = @($registry.Keys | ForEach-Object { "nav-$_" }) + @('open-panel')

function Test-Page {
    param([IntPtr]$Window,[string]$Page,[string]$Prefix)
    $script:stage = "$Prefix-$Page"
    if ($Page -ne 'appearance') { Invoke-Control $Window "nav-$Page" }
    $tree = Wait-Controls $Window ($registry[$Page] + $nav) @("nav-$Page")
    if (@($nav | Where-Object { $_ -like 'nav-*' -and $tree[$_].selected }).Count -ne 1) {
        throw 'navigation should select exactly one page'
    }
    $client = [Desktop]::Client($app.Id,$Window)
    if ([Desktop]::GetDpiForWindow($Window) -ne $display.Dpi -or -not $display.Work.Contains($client)) {
        throw 'settings not fully inside chosen work area'
    }
    if ($Page -eq 'appearance') { Test-Controls $Window $tree $mode lavender }
    if ($Page -eq 'capture' -and ($tree.ContainsKey('capture-directory-name') -or $tree['capture-prefix-save'].enabled -or !$tree['capture-directory'].enabled)){throw 'unexpected initial screenshot preferences'}
    if ($Page -eq 'history') {
        $note=$tree['history-detail']
        $hint=if($language -eq 'zh'){'启用后在本机加密保存当前和之后复制的文字。可在设置中暂停记录。'}else{'Save current and future clipboard text encrypted on this device. Pause recording in Settings.'}
        if($note.name -cne $hint -or ($language -eq 'zh' -and $note.height -gt 24*$display.Dpi/96+1)){
            throw 'history disclosure layout or accessible name'
        }
    }
    if ($Page -eq 'privacy' -and $tree['history-clear'].enabled) { throw 'empty history can be cleared' }
    if ($Page -eq 'guide' -and $tree['guide-key'].name -cne 'Alt+Space') { throw 'wrong effective shortcut' }
    $previous = @()
    foreach ($id in ($registry[$Page] + $nav)) {
        $node = $tree[$id]
        if ($id -match 'description$|^guide-' -and [string]::IsNullOrWhiteSpace($node.name)) {
            throw "missing accessibility text $id"
        }
        if ($node.width -lt 2 -or $node.height -lt 2 -or $node.x -lt 0 -or $node.y -lt 0 -or
            ($node.x + $node.width) -gt ($client.Width + 1) -or ($node.y + $node.height) -gt ($client.Height + 1)) {
            throw "clipped $id"
        }
        foreach ($other in $previous) {
            $item = $tree[$other]
            if ($node.x -lt $item.x + $item.width - 1 -and $item.x -lt $node.x + $node.width - 1 -and
                $node.y -lt $item.y + $item.height - 1 -and $item.y -lt $node.y + $node.height - 1) {
                throw "overlap $other and $id"
            }
        }
        $previous += $id
    }
    $image = Save-Client $Window $stage
    if ($image.Count($palette[$mode].background,2) -lt $client.Width * $client.Height * 0.25) { throw 'incorrect theme' }
    Write-Record 'pages.jsonl' @{page=$Page; lang=$language; mode=$mode; size=$size; dpi=$display.Dpi; controls=$tree; capture=$stage}
}

function Test-Gallery {
    $window = Start-PreferenceProcess
    $themes = if ($Smoke) { 'light' } else { 'light','dark' }
    $sizes = if ($Smoke) { 'narrow' } else { 'narrow','wide' }
    $languages = if ($Smoke) { 'en' } else { 'en','zh' }
    foreach ($language in $languages) {
        Invoke-Control $window nav-general
        $code = if ($language -eq 'zh') { 'zh-CN' } else { 'en' }
        Invoke-Control $window $code
        $script:settingsTitle = if ($language -eq 'zh') { 'Lexift Next · 设置' } else { 'Lexift Next · Settings' }
        if ((Wait-Window $settingsTitle) -ne $window) { throw 'language replaced settings' }
        Wait-Controls $window $nav @($code) | Out-Null
        foreach ($display in ($displays | Sort-Object Dpi -Unique | Where-Object Dpi -in 96,120)) {
            foreach ($size in $sizes) {
                $script:stage = "place $language $($display.Dpi) $size"
                if ($size -eq 'narrow') { [Desktop]::Place($app.Id,$window,$display,688,500) }
                else { [Desktop]::Place($app.Id,$window,$display,930,650) }
                [Threading.Thread]::Sleep(155)
                foreach ($mode in $themes) {
                    Invoke-Control $window nav-appearance
                    Invoke-Control $window "theme-$mode"
                    Wait-Controls $window $choices @("theme-$mode") | Out-Null
                    foreach ($page in $registry.Keys) {
                        Test-Page $window $page "$language-$($display.Dpi)-$size-$mode"
                    }
                }
            }
        }
    }
    $script:stage = 'shutdown'
    Close-PreferenceProcess $window
    $expected = $registry.Count * $(if ($Smoke) { 2 } else { 16 })
    $records = Get-Content -LiteralPath (Join-Path $evidence 'pages.jsonl') | ConvertFrom-Json
    if (@($records.capture | Sort-Object -Unique).Count -ne $expected) { throw 'incomplete gallery' }
}

Invoke-PreferenceSuite gallery $Binary ${function:Test-Gallery}

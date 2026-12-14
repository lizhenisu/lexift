#Requires -Version 7.4
using namespace Lexift.Appearance
[CmdletBinding()]
param([string]$Binary='target/m4/lexift-next-native.exe')

. (Join-Path $PSScriptRoot 'bootstrap.ps1')

$destinations = [ordered]@{
    project = @{url='https://github.com/lizhenisu/lexift'; en='Project website'; zh='项目主页'}
    feedback = @{url='https://github.com/lizhenisu/lexift/issues'; en='Report an issue'; zh='问题反馈'}
    license = @{url='https://github.com/lizhenisu/lexift/blob/main/LICENSE'; en='License'; zh='开源许可'}
}
$controls = @('about-project','about-feedback','about-license','product-version')

function Get-LinkTimes {
    $snapshot = @{}
    foreach ($key in $destinations.Keys) {
        $path = Join-Path $directory "link-$key"
        $snapshot[$key] = if ([IO.File]::Exists($path)) { [IO.File]::GetLastWriteTimeUtc($path).Ticks } else { 0L }
    }
    foreach ($file in Get-ChildItem -LiteralPath $directory -Filter 'link-*' -File) {
        if ($file.Name -cnotin 'link-project','link-feedback','link-license') { throw 'unexpected outbound destination' }
    }
    return $snapshot
}

function Assert-LinksUnchanged {
    param([hashtable]$Before,[string]$Except='')
    $after = Get-LinkTimes
    foreach ($key in $destinations.Keys) {
        if ($key -ne $Except -and $Before[$key] -ne $after[$key]) { throw "unrequested link $key" }
    }
}

function Open-About {
    param([IntPtr]$Window,[string]$Language,[string]$Label)
    $before = Get-LinkTimes
    Invoke-Control $Window 'nav-about'
    $tree = Wait-Controls $Window $controls
    $client = [Desktop]::Client($app.Id,$Window)
    if ($tree['product-version'].name -cne $version) { throw 'incorrect About version' }
    foreach ($key in $destinations.Keys) {
        $button = $tree["about-$key"]
        if ($button.name -cne $destinations[$key][$Language] -or -not $button.enabled -or
            -not $button.focusable -or $button.role -ne 'ControlType.Button') {
            throw "inaccessible about button $key"
        }
        if ($button.x -lt 0 -or $button.y -lt 0 -or $button.x + $button.width -gt $client.Width -or
            $button.y + $button.height -gt $client.Height) { throw "clipped about button $key" }
    }
    [Threading.Thread]::Sleep(340)
    Save-Client $Window $Label | Out-Null
    Assert-LinksUnchanged $before
    Write-Record 'checks.jsonl' @{test='render'; label=$Label; locale=$Language; version=$version; dpi=[Desktop]::GetDpiForWindow($Window); no_request=$true}
}

function Test-Link {
    param([IntPtr]$Window, [string]$Name, [switch]$Keyboard, [switch]$Fail)
    $result = if ($Fail) { 'failed' } else { 'ok' }
    $inputType = if ($Keyboard) { 'keyboard' } else { 'pointer' }
    $script:stage = "resource $Name $inputType $result"
    $id = "about-$Name"
    $before = Get-LinkTimes
    $path = Join-Path $directory "link-$Name"
    $expected = "$result " + $destinations[$Name].url
    if ($Keyboard) { Invoke-PreferenceKey $Window $id 13 } else { Invoke-Control $Window $id }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or -not [Desktop]::Owned($app.Id,$Window)) { throw 'settings disappeared during request' }
        if ([IO.File]::Exists($path) -and [IO.File]::GetLastWriteTimeUtc($path).Ticks -gt $before[$Name]) {
            $value = [IO.File]::ReadAllText($path)
            if ($value -ceq $expected) {
                $tree = Wait-Controls $Window $controls
                if ($tree[$id].enabled) { break }
            }
        }
        if ($timer.ElapsedMilliseconds -gt 3800) { throw "missing, incorrect or stale marker $Name" }
        [Threading.Thread]::Sleep(25)
    } while ($true)
    if ([Desktop]::GetForegroundWindow() -ne $Window) { throw 'test link request lost settings focus' }
    Assert-LinksUnchanged $before $Name
    Write-Record 'checks.jsonl' @{test='request'; destination=$Name; input=$inputType; marker=$result; expected_url=$destinations[$Name].url; others_unchanged=$true}
}

function Test-AboutPage {
    $script:stage = 'product metadata'
    $manifest = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
    if ($manifest -cnotmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'workspace version unavailable' }
    $version = $Matches[1]
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($executable)
    if ($info.ProductName -cne 'Lexift Next' -or $info.ProductVersion -cne $version -or $info.FileVersion -cne $version) {
        throw 'executable version resource differs from Cargo'
    }
    $script:stage = 'English light, pointer activation'
    $window = Start-PreferenceProcess
    Set-PreferenceLayout $window 120 light
    Open-About $window en 'about-en-light'
    $initial = Get-LinkTimes
    if (@($initial.Values | Where-Object { $_ -ne 0 }).Count -ne 0) { throw 'opening settings dispatched a link' }
    foreach ($key in $destinations.Keys) { Test-Link $window $key }
    Close-PreferenceProcess $window

    $script:stage = 'controlled link failure and retry'
    $before = Get-LinkTimes
    $window = Start-PreferenceProcess -Fault link
    Set-PreferenceLayout $window 120 light
    Open-About $window en 'about-before-failure'
    Assert-LinksUnchanged $before
    Test-Link $window feedback -Fail
    Wait-PreferenceMessage $window link 'link-failed'
    Test-Link $window feedback -Fail -Keyboard
    Close-PreferenceProcess $window

    $script:stage = 'Chinese dark, keyboard activation after recovery'
    $before = Get-LinkTimes
    $window = Start-PreferenceProcess
    Set-PreferenceLayout $window 96 dark
    Invoke-Control $window 'nav-general'
    Invoke-Control $window 'zh-CN'
    $script:settingsTitle = 'Lexift Next · 设置'
    if ((Wait-Window $settingsTitle) -ne $window) { throw 'language change replaced settings' }
    Wait-TestValue 'language = "zh-CN"'
    Open-About $window zh 'about-zh-dark'
    Assert-LinksUnchanged $before
    foreach ($key in $destinations.Keys) { Test-Link $window $key -Keyboard }
    $before = Get-LinkTimes
    Close-PreferenceProcess $window
    Assert-LinksUnchanged $before
}

Invoke-PreferenceSuite resources $Binary ${function:Test-AboutPage}

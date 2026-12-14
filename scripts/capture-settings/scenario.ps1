using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation

function Start-CaptureSettings {
    $script:stage='launch'
    Assert-CaptureProfile
    if ($null -ne $script:app -or -not [Source]::Free(1,32) -or [Native]::Hash($executable) -cne $hash) {
        throw 'controlled launch unavailable'
    }
    Set-TestFocus
    $script:settingsTitle=if ($locale -eq 'zh') { 'Lexift Next · 设置' } else { 'Lexift Next · Settings' }
    $script:app=New-Launch @("--$locale",'--capture-settings')
    $ready=Join-Path $directory 'ready'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -ge 5500) { throw 'isolated launch failed' }
        [Threading.Thread]::Sleep(20)
    } until ([Native]::Inspect($ready,$false) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    Wait-KeyState 32 $false
    $script:window=Wait-Window $settingsTitle
    Wait-CaptureControls @('capture-prefix','capture-auto-save','capture-pin-copy') | Out-Null
    Click-Capture 'nav-appearance'
    $theme=if (($requestedDpi -eq 96) -eq ($locale -eq 'en')) { 'light' } else { 'dark' }
    Set-PreferenceLayout $window $requestedDpi $theme
    Click-Capture 'nav-capture'
    Wait-CaptureControls @('capture-prefix','capture-directory','capture-auto-save','tab-saving','tab-selection','tab-scrolling') | Out-Null
    if ([Desktop]::GetDpiForWindow($window) -ne $requestedDpi) { throw 'requested monitor was not used' }
}

function Edit-CapturePrefix {
    param([string]$Value)
    Click-Capture 'capture-prefix'
    $script:stage='prefix/input'
    $tree=Read-CaptureControls
    if (-not $tree['capture-prefix'].focused) { throw 'prefix not focused' }
    Send-Key $window 65 17
    if ($Value.Length -eq 0) { Send-Key $window 8 }
    else { [Desktop]::Unicode($app.Id,$window,$Value) }
    [Threading.Thread]::Sleep(110)
    if (-not (Read-CaptureControls)['capture-prefix'].focused) { throw 'input lost focus' }
}

function Assert-CaptureExample {
    param([string]$Prefix)
    $script:stage='prefix/example'
    $suffix="$Prefix-20261122-143052.png"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-CaptureControls @('capture-prefix-example')
        if ($tree['capture-prefix-example'].name.EndsWith($suffix,[StringComparison]::Ordinal)) { return }
        [Threading.Thread]::Sleep(25)
    } while ($timer.ElapsedMilliseconds -lt 3400)
    throw 'wrong prefix preview'
}

function Test-CaptureFirstUse {
    $script:stage='first'
    $initial=Wait-CaptureControls @('capture-auto-save','capture-pin-copy','capture-prefix-default','capture-prefix-save')
    if ($initial['capture-auto-save'].checked -ne $false -or $initial['capture-pin-copy'].checked -ne $false -or
        $initial['capture-prefix-save'].enabled -or $initial['capture-prefix-default'].enabled) { throw 'wrong initial settings' }
    Assert-CaptureExample 'Lexift'
    Save-CaptureView 'first'
    $before=Get-CaptureHash
    Set-CapturePicker 'cancel'
    Click-Capture 'capture-auto-save'
    [Threading.Thread]::Sleep(220)
    $tree=Wait-CaptureControls @('capture-auto-save') @('capture-directory-name','capture-error') @('capture-auto-save')
    if ($tree['capture-auto-save'].checked -ne $false -or (Get-CaptureHash) -cne $before) { throw 'changed after cancel' }
    foreach ($sample in '','text.','CON.test','路径/文件',('图'*33)) {
        Edit-CapturePrefix $sample
        Send-Key $window 13
        $script:stage='prefix/invalid'
        $tree=Wait-CaptureControls @('capture-prefix-example','capture-prefix-save')
        if ($tree['capture-prefix-save'].enabled -or $tree['capture-prefix-example'].name -cnotin
            '请输入 1 至 32 个可用于 Windows 文件名的字符。','Enter 1 to 32 characters valid in a Windows file name.') {
            throw 'invalid name was accepted'
        }
        if ($sample -ceq 'CON.test') { Save-CaptureView 'invalid' }
        Send-Key $window 27
        Assert-CaptureExample 'Lexift'
        if ((Get-CaptureHash) -cne $before) { throw 'invalid value wrote a setting' }
    }
    Edit-CapturePrefix ('图'*32)
    Assert-CaptureExample ('图'*32)
    Save-CaptureView 'long-prefix'
    Edit-CapturePrefix '草稿'
    Click-Capture 'tab-selection'
    Wait-CaptureControls @('capture-mode') | Out-Null
    Click-Capture 'tab-saving'
    Assert-CaptureExample '草稿'
    Click-Capture 'capture-prefix-default'
    Assert-CaptureExample 'Lexift'
    if ((Get-CaptureHash) -cne $before) { throw 'uncommitted draft wrote a setting' }
    Write-Record 'checks.jsonl' @{test='defaults'; cancel=$true; rejected=5; escaped=$true; longest_valid=32; draft_only=$true}
}

function Test-CaptureWriteFaults {
    Click-Capture 'capture-pin-copy'
    Wait-CaptureValue 'pin_copy' 'true'
    $before=Get-CaptureHash
    $key=[Native]::Inspect($captureFile,$false)
    $lock=[IO.File]::Open($captureFile,'Open','Read','Read')
    try {
        if ($key -cne [Native]::FileIdentity($lock.SafeFileHandle)) { throw 'config replaced' }
        Edit-CapturePrefix '  文档 2.0  '
        Assert-CaptureExample '文档 2.0'
        Send-Key $window 13
        $script:stage='prefix/locked'
        Wait-CaptureControls @('capture-error','capture-prefix-save') @('capture-retry') @('capture-prefix-save') | Out-Null
        Assert-CaptureExample '文档 2.0'
        if ((Get-CaptureHash) -cne $before) { throw 'locked save changed a file' }
        Save-CaptureView 'locked'
    } finally { $lock.Dispose() }
    Click-Capture 'capture-prefix-save'
    Wait-CaptureValue 'prefix' '文档 2.0'
    Assert-CaptureExample '文档 2.0'
    Click-Capture 'capture-prefix-default'
    Assert-CaptureExample 'Lexift'
    Wait-CaptureValue 'prefix' '文档 2.0'
    Click-Capture 'capture-prefix'
    Send-Key $window 27
    Assert-CaptureExample '文档 2.0'
    Write-Record 'checks.jsonl' @{test='locked'; guarded=$true; preserved=$true; retry=$true; normalized=$true}
}

function Test-CaptureSelection {
    Click-Capture 'tab-selection'
    $tree=Wait-CaptureControls @('capture-mode','capture-slider','capture-radius-value','capture-confirm-pin','capture-ask-mode')
    if ($tree['capture-radius-value'].name -cne '5 px' -or $tree['capture-confirm-pin'].checked -ne $true -or
        $tree['capture-ask-mode'].checked -ne $true) { throw 'selection defaults' }
    Save-CaptureView 'selection'
    Click-Capture 'capture-mode'
    Send-Key $window 40
    Send-Key $window 40
    Send-Key $window 13
    Wait-CaptureValue 'mode' 'polygon'
    Click-Capture 'capture-ask-mode'
    Wait-CaptureValue 'ask_mode' 'false'
    Click-Capture 'capture-confirm-pin'
    Wait-CaptureValue 'confirm_small_pin' 'false'
    $bounds=Get-CaptureTarget 'capture-slider'
    $before=Get-CaptureHash
    $script:stage='selection/drag'
    [Desktop]::DragWithCheck($app.Id,$window,[int]($bounds.Left+$bounds.Width/2),[int]($bounds.Top+$bounds.Height/2),
        [int]($bounds.Width/2-5),0,[Action]{
            if ((Get-CaptureHash) -cne $before) { throw 'mid-drag write' }
            $draft=Read-CaptureControls
            if ($draft['capture-radius-value'].name -cne '10 px') { throw 'preview did not follow thumb' }
        })
    Wait-CaptureValue 'polygon_radius' '10'
    Focus-Capture 'capture-slider'
    Send-Key $window 37
    Wait-CaptureValue 'polygon_radius' '9'
    Save-CaptureView 'polygon'
    Write-Record 'checks.jsonl' @{test='selection'; changed=$true; drag_single_commit=$true; arrow_adjustment=$true}
}

function Test-CaptureScrolling {
    Focus-Capture 'tab-selection'
    Send-Key $window 39
    Send-Key $window 13
    $script:stage='scrolling/entry'
    $tree=Wait-CaptureControls @('capture-entry','capture-auto-trim','capture-shortcuts','capture-confirm-clear')
    if ($tree['capture-auto-trim'].checked -ne $false -or $tree['capture-shortcuts'].checked -ne $true -or
        $tree['capture-confirm-clear'].checked -ne $true) { throw 'scrolling defaults' }
    Save-CaptureView 'scrolling'
    Click-Capture 'capture-entry'
    Send-Key $window 40
    Send-Key $window 13
    Wait-CaptureValue 'entry' 'horizontal'
    Click-Capture 'capture-auto-trim'
    Wait-CaptureValue 'auto_trim' 'true'
    Click-Capture 'capture-confirm-clear'
    Wait-CaptureValue 'confirm_clear_long' 'false'
    Focus-Capture 'capture-shortcuts'
    Send-Key $window 32
    Wait-CaptureValue 'shortcuts' 'false'
    Save-CaptureView 'shortcuts-off'
    Write-Record 'checks.jsonl' @{test='scrolling'; keyboard=$true; horizontal=$true; shortcuts_off=$true}
}

function Test-CaptureFolderAndRestart {
    Click-Capture 'tab-saving'
    Assert-CaptureExample '文档 2.0'
    Set-CapturePicker 'choose'
    $script:directoryChosen=$true
    Click-Capture 'capture-auto-save'
    Wait-CaptureValue 'auto_save' 'true'
    Wait-CaptureValue 'directory' $exports
    $tree=Wait-CaptureControls @('capture-directory-name','capture-auto-save')
    if ($tree['capture-directory-name'].name.Replace('/','\') -cne $exports -or $tree['capture-auto-save'].checked -ne $true) {
        throw 'folder and switch not committed together'
    }
    $before=Get-CaptureHash
    Set-CapturePicker 'cancel'
    Click-Capture 'capture-directory'
    Wait-CaptureControls @('capture-directory-name') @('capture-error') @('capture-auto-save') | Out-Null
    if ((Get-CaptureHash) -cne $before) { throw 'folder change cancellation' }
    Click-Capture 'capture-auto-save'
    Wait-CaptureValue 'auto_save' 'false'
    Wait-CaptureValue 'directory' $exports
    # Picker now returns cancel. A previously chosen folder must be reused.
    Click-Capture 'capture-auto-save'
    Wait-CaptureValue 'auto_save' 'true'
    Assert-CaptureValues
    Close-PreferenceProcess $window
    Start-CaptureSettings
    Assert-CaptureValues
    Assert-CaptureExample '文档 2.0'
    $script:stage='restart'
    $tree=Wait-CaptureControls @('capture-auto-save','capture-pin-copy','capture-directory-name')
    if ($tree['capture-auto-save'].checked -ne $true -or $tree['capture-pin-copy'].checked -ne $true -or
        $tree['capture-directory-name'].name.Replace('/','\') -cne $exports) { throw 'folder not reloaded' }
    Click-Capture 'tab-selection'
    $tree=Wait-CaptureControls @('capture-ask-mode','capture-confirm-pin','capture-radius-value')
    if ($tree['capture-ask-mode'].checked -ne $false -or $tree['capture-confirm-pin'].checked -ne $false -or
        $tree['capture-radius-value'].name -cne '9 px') { throw 'selection not reloaded' }
    Click-Capture 'tab-scrolling'
    $tree=Wait-CaptureControls @('capture-auto-trim','capture-shortcuts','capture-confirm-clear')
    if ($tree['capture-auto-trim'].checked -ne $true -or $tree['capture-shortcuts'].checked -ne $false -or
        $tree['capture-confirm-clear'].checked -ne $false) { throw 'scrolling not reloaded' }
    Close-PreferenceProcess $window
    Assert-CaptureValues
    Write-Record 'checks.jsonl' @{test='folder-restart'; picker='isolated'; cancel=$true; reused=$true; preferences=12; wrote_png=$false}
}

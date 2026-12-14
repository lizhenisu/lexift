using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Read-OcrControls {
    if (-not [Desktop]::Owned($app.Id,$window) -or [Desktop]::GetForegroundWindow() -ne $window) {
        throw 'settings not foreground'
    }
    $element=[AutomationElement]::FromHandle($window)
    if ($element.Current.ProcessId -ne $app.Id) { throw 'UI provider identity' }
    $scope=$uiaCache.Activate()
    try { $nodes=$element.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition) }
    finally { $scope.Dispose() }
    $controls=@{}
    foreach ($node in $nodes) {
        $item=$node.Cached
        $id=$item.AutomationId
        $name=$item.Name
        if ($item.ControlType -eq [ControlType]::TreeItem) {
            if ($name -in '文字识别','Text recognition','OCR') { $id='nav-ocr' }
            if ($name -in '外观','Appearance') { $id='nav-appearance' }
        }
        if ($item.ControlType -in [ControlType]::Button,[ControlType]::CheckBox,[ControlType]::ComboBox) {
            if ($name -in '启用文字识别','Enable text recognition') { $id='ocr-enabled' }
            if ($name -in '自动检测时包含韩文','Include Korean in auto-detection') { $id='ocr-korean-auto' }
            if ($name -in '识别语言','Recognition language') { $id='ocr-language' }
        }
        if ($id -cnotmatch '^(?:ocr-[a-z0-9-]+|nav-(?:ocr|appearance)|theme-(?:light|dark))$') { continue }
        if ($controls.ContainsKey($id)) { throw 'ambiguous control' }
        $toggle=$node.GetCachedPropertyValue([TogglePattern]::ToggleStateProperty,$true)
        $controls[$id]=@{
            bounds=$item.BoundingRectangle; visible=(-not $item.IsOffscreen)
            name=$name; enabled=$item.IsEnabled; focused=$item.HasKeyboardFocus
            checked=if ($toggle -is [ToggleState]) {$toggle -eq [ToggleState]::On} else {$null}
        }
    }
    $script:observed=@($controls.Keys|Sort-Object)
    return $controls
}

function Wait-OcrControls {
    param([string[]]$Present,[string[]]$Absent=@(),[string[]]$Enabled=@(),[int]$Timeout=5400)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw 'process exited early' }
        try {
            $controls=Read-OcrControls
            $ready=$true
            foreach ($id in $Present) { if (-not $controls.ContainsKey($id)) { $ready=$false } }
            foreach ($id in $Absent) { if ($controls.ContainsKey($id)) { $ready=$false } }
            foreach ($id in $Enabled) { if (-not $controls.ContainsKey($id) -or -not $controls[$id].enabled) { $ready=$false } }
            if ($ready) { return $controls }
        } catch [ElementNotAvailableException] { }
        [Threading.Thread]::Sleep(30)
    } while ($timer.ElapsedMilliseconds -lt $Timeout)
    throw 'missing control'
}

function Click-Ocr {
    param([string]$Id)
    $script:stage="click/$Id"
    $client=[Desktop]::Client($app.Id,$window)
    $dialog=$Id.StartsWith('ocr-dialog-')
    if ($dialog) {
        Wait-OcrControls @($Id) | Out-Null
        [Threading.Thread]::Sleep(270)
    }
    for ($attempt=0;$attempt -lt 24;++$attempt) {
        $tree=Wait-OcrControls @($Id)
        $control=$tree[$Id]
        $bounds=$control.bounds
        $top=$client.Top+32
        $bottom=$client.Bottom-5
        $content=(-not $dialog) -and $Id.StartsWith('ocr-')
        if ($content) {
            $view=$tree['ocr-viewport'].bounds
            if ($view.IsEmpty -or $view.Height -lt 155) { throw 'invalid OCR viewport' }
            $top=$view.Top
            $bottom=$view.Bottom
        }
        if (-not $bounds.IsEmpty -and $control.visible -and $bounds.Top -ge $top-1 -and $bounds.Bottom -le $bottom+1) {
            if (-not $control.enabled -or $bounds.Left -lt $client.Left -or $bounds.Right -gt $client.Right+1 -or
                $bounds.Width -lt 1 -or $bounds.Height -lt 1) { throw 'invalid hit target' }
            [Desktop]::Click($app.Id,$window,[int]($bounds.Left+$bounds.Width/2),[int]($bounds.Top+$bounds.Height/2))
            [Threading.Thread]::Sleep(95)
            return
        }
        if (-not $content) { throw 'control outside window' }
        $direction=if ($bounds.Top -lt $top) {1} else {-1}
        $x=$client.Right-60
        $y=$client.Bottom-75
        [Desktop]::Move($x,$y)
        [Threading.Thread]::Sleep(18)
        [Lexift.Context.Wheel]::Turn($app.Id,$window,$x,$y,$direction)
        [Threading.Thread]::Sleep(70)
    }
    throw 'control outside OCR viewport'
}

function Save-OcrView {
    param([string]$Name)
    $script:stage="capture/$Name"
    Wait-OcrControls @('ocr-viewport') | Out-Null
    $stem="$locale-$requestedDpi-$Name"
    [Threading.Thread]::Sleep(175)
    Save-Client $window $stem | Out-Null
    Write-Record 'checks.jsonl' @{test=$Name; image=$stem; language=$locale; dpi=$requestedDpi}
}

function Confirm-Ocr {
    param([string]$Id)
    Click-Ocr $Id
    Wait-OcrControls @('ocr-dialog-cancel','ocr-dialog-approve') | Out-Null
    Click-Ocr 'ocr-dialog-approve'
    Wait-OcrControls @('ocr-viewport') @('ocr-dialog-approve') | Out-Null
}

function Wait-OcrIdle {
    param([string[]]$Expected)
    $controls=Wait-OcrControls $Expected @('ocr-base-cancel','ocr-korean-cancel') @('ocr-refresh')
    foreach ($id in 'ocr-base-error','ocr-korean-error') {
        if ($controls.ContainsKey($id)) { throw 'package operation failed' }
    }
    return $controls
}

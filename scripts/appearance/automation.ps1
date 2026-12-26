using namespace System.Windows.Automation
using namespace Lexift.Appearance
using namespace System.Drawing

function Write-Record {
    param([string]$File, [object]$Value)
    $json = ConvertTo-Json -InputObject $Value -Depth 8 -Compress
    [IO.File]::AppendAllText((Join-Path $evidence $File), $json + [Environment]::NewLine)
}

function Start-Lexift {
    param([string]$Language, [switch]$Settings)
    $script:stage = "launch $Language"
    $script:settingsTitle = if ($Language -eq 'zh') { 'Lexift Next · 设置' } else { 'Lexift Next · Settings' }
    $proc = [Diagnostics.Process]::new()
    $proc.StartInfo.FileName = $executable
    $proc.StartInfo.WorkingDirectory = $evidence
    $proc.StartInfo.UseShellExecute = $false
    $proc.StartInfo.CreateNoWindow = $true
    $proc.StartInfo.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $proc.StartInfo.ArgumentList.Add('--ui-fixture')
    if ($Settings) { $proc.StartInfo.ArgumentList.Add('--settings') }
    $proc.StartInfo.ArgumentList.Add("--$Language")
    $launcher = [Desktop]::PrepareLaunch()
    try {
        if (-not $proc.Start()) { throw 'launch failed' }
        $script:app = $proc
        [void][Desktop]::AllowSetForegroundWindow($proc.Id)
    } finally {
        [Desktop]::Release($launcher)
    }
    if ($Settings) { return Wait-Window $settingsTitle }
    return Wait-Window 'Lexift Next'
}

function Wait-Window {
    param([string]$Title, [switch]$Closed)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -and -not $Closed) { throw 'application exited before window appeared' }
        $window = [Desktop]::Find($app.Id, $Title)
        if ($Closed) {
            if ($window -eq [IntPtr]::Zero) { return }
        } elseif ($window -ne [IntPtr]::Zero -and [Desktop]::GetForegroundWindow() -eq $window) {
            return $window
        }
        [Threading.Thread]::Sleep(30)
    } while ($timer.ElapsedMilliseconds -lt 5000)
    throw 'native foreground window timeout'
}

function Stop-Lexift {
    if ($null -eq $script:app) { return }
    try {
        foreach ($title in 'Lexift Next', $settingsTitle) {
            if ($app.HasExited) { break }
            $window = [Desktop]::Find($app.Id, $title)
            if ($window -ne [IntPtr]::Zero) {
                [Desktop]::Close($app.Id, $window)
                Wait-Window $title -Closed
            }
        }
        if (-not $app.WaitForExit(4000)) { throw 'application did not exit on close' }
        if ($app.ExitCode -ne 0) { throw 'abnormal process exit' }
    } finally {
        if (-not $app.HasExited) {
            $app.Kill()
            [void]$app.WaitForExit(3000)
        }
        $app.Dispose()
        $script:app = $null
    }
}

function New-Cache {
    $cache = [CacheRequest]::new()
    foreach ($prop in [AutomationElement]::NameProperty, [AutomationElement]::AutomationIdProperty,
        [AutomationElement]::IsEnabledProperty, [AutomationElement]::IsOffscreenProperty,
        [AutomationElement]::IsKeyboardFocusableProperty, [AutomationElement]::HasKeyboardFocusProperty,
        [AutomationElement]::ControlTypeProperty, [AutomationElement]::BoundingRectangleProperty,
        [TogglePattern]::ToggleStateProperty, [SelectionItemPattern]::IsSelectedProperty) {
        $cache.Add($prop)
    }
    return $cache
}

function Read-Controls {
    param([IntPtr]$Window)
    if (-not [Desktop]::Owned($app.Id, $Window)) { throw 'UIA target unavailable' }
    $client = [Desktop]::Client($app.Id, $Window)
    $rootNode = [AutomationElement]::FromHandle($Window)
    $request = $uiaCache.Activate()
    try {
        $nodes = $rootNode.FindAll([TreeScope]::Descendants, [Condition]::TrueCondition)
    } finally { $request.Dispose() }
    $items = @{}
    foreach ($node in $nodes) {
        $info = $node.Cached
        $id = $info.AutomationId
        if ($info.ControlType -in [ControlType]::MenuItem,[ControlType]::Button) {
            if ($info.Name -in '保存区域…','Save region…' -and $id -ne 'capture-region-save') { $id = 'capture-save-area' }
            if ($info.Name -in '更改快速保存位置…','Change quick save folder…') { $id = 'capture-quick-folder' }
        }
        if ($info.ControlType -eq [ControlType]::TreeItem -and $info.Name -in '通用','General') { $id = 'nav-general' }
        if ($info.ControlType -eq [ControlType]::TreeItem -and $info.Name -in '外观','Appearance') { $id = 'nav-appearance' }
        if ($info.ControlType -eq [ControlType]::TreeItem -and $info.Name -in '快捷键','Shortcuts') { $id = 'nav-shortcuts' }
        if ($info.ControlType -eq [ControlType]::TreeItem) {
            if ($info.Name -in '快捷面板','Command panel','Panel') { $id = 'nav-panel' }
            if ($info.Name -in '隐私与数据','Privacy & data') { $id = 'nav-privacy' }
            if ($info.Name -in '使用指南','User guide') { $id = 'nav-guide' }
            if ($info.Name -in '翻译','Translation') { $id = 'nav-translation' }
            if ($info.Name -in 'OCR','文字识别','Text recognition') { $id = 'nav-ocr' }
            if ($info.Name -in '截图','Screenshots') { $id = 'nav-capture' }
            if ($info.Name -in '剪贴板','Clipboard','剪贴板历史','Clipboard history') { $id = 'nav-history' }
            if ($info.Name -in '关于','About') { $id = 'nav-about' }
        }
        if ($info.ControlType -in [ControlType]::Button,[ControlType]::CheckBox,[ControlType]::ComboBox) {
            if ($info.Name -in '不再询问',"Don't ask again") { $id = 'capture-offer-silent' }
            if ($info.Name -in '固定大小','Fixed size') { $id = 'capture-fixed-size' }
            if ($info.Name -in '固定位置','Fixed position') { $id = 'capture-fixed-position' }
            if ($info.Name -in '延迟截图','Capture delay') { $id = 'capture-delay' }
            if ($info.Name -in '截图预设','Capture presets') { $id = 'capture-form-presets' }
            if ($info.Name -in '记录剪贴板文字','Record clipboard text') { $id = 'history-record' }
            if ($info.Name -in '启用文字识别','Enable text recognition') { $id = 'ocr-enabled' }
            if ($info.Name -in '识别语言','Recognition language') { $id = 'ocr-language' }
        }
        if ($info.Name -in '原文语言','Source language' -and $info.ControlType -in [ControlType]::Button,[ControlType]::ComboBox) { $id = 'services-source' }
        if ($info.Name -in '译文语言','Target language' -and $info.ControlType -in [ControlType]::Button,[ControlType]::ComboBox) { $id = 'services-target' }
        if ($info.ControlType -in [ControlType]::Button,[ControlType]::CheckBox) {
            if ($info.Name -in '登录时启动 Lexift Next','Start Lexift Next at sign-in') { $id = 'startup' }
            if ($info.Name -in '划词工具条','Selection toolbar') { $id = 'selection-toolbar' }
            if ($info.Name -in '显示最近使用的命令','Show recently used commands') { $id = 'panel-show-recent' }
            if ($info.Name -in '取消','Cancel','继续编辑','Keep editing' -and $id -notin 'shortcut-cancel','translate-shortcut-cancel','ocr-shortcut-cancel','annotate-shortcut-cancel','capture-shortcut-cancel','stop-shortcut-cancel','pause-shortcut-cancel','capture-keep','capture-form-cancel','region-cancel','anno-cancel','anno-text-cancel','picture-text-cancel','service-cancel','services-prompt-cancel','service-key-cancel','model-options-cancel') { $id = 'dialog-cancel' }
            if ($id -notin 'capture-prefix-default','services-prompt-reset' -and $info.Name -in '清空记录','Clear history','恢复默认','Restore defaults','放弃更改','Discard changes','放弃并退出','Discard and quit') { $id = 'dialog-ok' }
        }
        if ($id -notmatch '^(services-(?:source|target|select|prompt)|service-(?:deepl|ollama|lmstudio|deepseek)|translator(?:-(?:settings|pin|close))?|translation-(?:from|into|input|output|notice|error|pending|configure)|(?:copy|speak)-(?:source|output)|translate-(?:submit|shortcut-[a-z-]+)|ocr-(?:title|text|copy-selection|copy-all|feedback|close|shortcut-[a-z-]+|enabled|language|refresh|error|retry)|region-(?:screen|hint|dimensions|library|close|list|name|item-\d+|commit|use|cancel|existing|new|rename|remove|reselect|add)|picture-[a-z0-9.-]+|pin-menu(?:-[a-z0-9.-]+)?|capture-[a-z0-9-]+|images-(?:title|clear|close|error|preview|row-\d+|edit|save|pin|copy)|style-refresh|annotation-toolbar|anno-(?:option-\d+|field-(?:next|previous)|history|input-error|value|font-(?:retry|empty)|plus|minus|apply|cancel|inherit|channel-[0-2]|color-[a-fA-F0-9]{6}|(?:variant-)?(?:polyline|ellipse|rectangle|mosaic-(?:area|brush)|texture-(?:area|brush)|highlight-(?:box|line)|spot-(?:rect|ellipse)|eraser(?:-box)?)|watermark|copy|save|pin|ocr|pointer|pencil|arrow|text|collapse|undo|redo|delete|long|record|back|output-more|move|close|capture|capture-options|delay-(?:3|5|10)|custom|regions|multiple|clear|number|mosaic-area|lens|text-editor|text-input|text-submit|text-done|text-cancel|text-error|prop-[a-z]+)|(?:recent-)?(?:ocr\.translate|capture\.(?:screen|annotate|custom|regions|multiple)|image\.open|history\.(?:images|clipboard)|pin\.(?:image|manage|restore|toggle-visibility|recover-input)|(?:selection|clipboard)-pin\.text)|selection-(?:toolbar|translate|copy|history|description)|(?:recent-)?(?:(?:selection|clipboard)-)?translate\.(?:text|open)|(?:(?:pause|stop|annotate|custom)-)?shortcut-[a-z-]+|tray-(?:error|menu|panel|(?:app|capture|history|image|pin)\.[a-z.-]+)(?:-binding)?|tip-status|theme-(light|dark|system)|accent-(lavender|lake|teal|amber|rose|graphite)|panel-(search|show-recent|recent-limit|limit-error|show-error|retry)|(?:recent-)?app\.(toggle-theme|settings|guide|quit)|nav-(general|appearance|panel|shortcuts|translation|ocr|capture|history|privacy|guide|about)|open-panel|zh-CN|en|startup(?:-retry)?|history-(count|clear|limit|record|apply|detail)|preferences-reset|app-feedback(?:-close)?|record-preview-feedback(?:-close)?|panel-(preview|feedback)|source-(selection|clipboard|app)|context\.acquire|count-(words|characters|nonspace|lines)|(?:recent-)?(?:selection|clipboard)-(?:context\.preview|text\.(copy-plain|trim|count)|image\.save-png)|startup-description|history-description|reset-description|reset-progress|guide-(shortcuts|key(?:-translation|-ocr|-capture|-annotation|-custom)?|access|type|select|run|escape|tray|translation|ocr|capture|scroll|images)|about-(project|feedback|license)|product-version|dialog-(ok|cancel))$') {
            continue
        }
        if ($items.ContainsKey($id)) { throw "duplicate id $id" }
        $bounds = $info.BoundingRectangle
        if ($null -eq $bounds -or $bounds.IsEmpty) { continue }
        $toggle = $node.GetCachedPropertyValue([TogglePattern]::ToggleStateProperty, $true)
        $selection = $node.GetCachedPropertyValue([SelectionItemPattern]::IsSelectedProperty, $true)
        $selected = if ($toggle -is [ToggleState]) { $toggle -eq [ToggleState]::On }
            elseif ($selection -is [bool]) { $selection } else { $null }
        $items[$id] = [ordered]@{
            name = $info.Name
            role = $info.ControlType.ProgrammaticName
            enabled = $info.IsEnabled
            offscreen = $info.IsOffscreen
            focusable = $info.IsKeyboardFocusable
            focused = $info.HasKeyboardFocus
            selected = $selected
            x = [int][Math]::Round($bounds.Left) - $client.Left
            y = [int][Math]::Round($bounds.Top) - $client.Top
            width = [int][Math]::Round($bounds.Width)
            height = [int][Math]::Round($bounds.Height)
        }
    }
    return $items
}

function Wait-Controls {
    param([IntPtr]$Window, [string[]]$Ids, [string[]]$Selected = @())
    $retried=$false
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        try { $tree = Read-Controls $Window }
        catch [ElementNotAvailableException] { $tree = @{} }
        catch [Runtime.InteropServices.COMException] {
            # A filtered list can retire a cached row while UIA reads its
            # bounds. Retry a snapshot, never the action, on this same HWND.
            if ($app.HasExited -or ![Desktop]::Owned($app.Id,$Window) -or
                $clock.ElapsedMilliseconds -ge 3400 -or $retried) { throw }
            $retried=$true
            Write-Record 'uia-retry.jsonl' @{hresult=$_.Exception.GetBaseException().HResult}
            $tree = @{}
        }
        $script:lastTree = $tree
        $found = $true
        foreach ($id in $Ids) {
            if (-not $tree.ContainsKey($id) -or $tree[$id].offscreen -or $tree[$id].width -lt 1) { $found = $false; break }
        }
        foreach ($id in $Selected) {
            if (-not $tree.ContainsKey($id) -or $tree[$id].selected -ne $true) { $found = $false; break }
        }
        if ($found) { return $tree }
        [Threading.Thread]::Sleep(30)
    } while ($clock.ElapsedMilliseconds -lt 3500)
    throw 'UIA controls or expected selection unavailable'
}

function Invoke-Control {
    param([IntPtr]$Window, [string]$Id)
    $tree = Wait-Controls $Window @($Id)
    $button = $tree[$Id]
    if (-not $button.enabled) { throw "disabled control $Id" }
    $bounds = [Desktop]::Client($app.Id, $Window)
    [Desktop]::Click($app.Id, $Window, ($bounds.Left + $button.x + $button.width / 2),
        ($bounds.Top + $button.y + $button.height / 2))
    # Park on the client margin so that each screenshot records the selection
    # rather than the transient hover treatment on the last clicked control.
    [Desktop]::Move(($bounds.Left + 16), ($bounds.Top + 40))
}

function Send-Key {
    param([IntPtr]$Window, [int]$Key, [int]$Modifier = 0)
    [Desktop]::Key($app.Id, $Window, $Key, $Modifier)
    [Threading.Thread]::Sleep(45)
}

function Save-Client {
    param([IntPtr]$Window, [string]$Stem)
    $bounds = [Desktop]::Client($app.Id, $Window)
    $back = [Desktop]::Backdrop($Window, $bounds)
    try {
        [Threading.Thread]::Sleep(80)
        [void][Desktop]::DwmFlush()
        [Desktop]::EnsureClear($app.Id, $Window, $bounds)
        $bitmap = [Bitmap]::new($bounds.Width, $bounds.Height, [Imaging.PixelFormat]::Format32bppRgb)
        try {
            $graphics = [Graphics]::FromImage($bitmap)
            try {
                $graphics.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bitmap.Size)
            } finally { $graphics.Dispose() }
            [Desktop]::EnsureClear($app.Id, $Window, $bounds)
            $bitmap.Save((Join-Path $evidence "$Stem.png"), [Imaging.ImageFormat]::Png)
            $rect = [Rectangle]::new(0, 0, $bitmap.Width, $bitmap.Height)
            $locked = $bitmap.LockBits($rect, [Imaging.ImageLockMode]::ReadOnly, [Imaging.PixelFormat]::Format32bppRgb)
            try { return [Pixels]::new($locked.Scan0, $locked.Stride, $bitmap.Width, $bitmap.Height) }
            finally { $bitmap.UnlockBits($locked) }
        } finally { $bitmap.Dispose() }
    } finally { [Desktop]::Release($back) }
}

using namespace Lexift.Appearance
using namespace System.Windows.Automation

$script:selectionRow = 'selection-context.preview'
$script:clipboardRow = 'clipboard-context.preview'
$script:selectionCopy = 'selection-text.copy-plain'
$script:selectionCount = 'selection-text.count'
$script:clipboardCopy = 'clipboard-text.copy-plain'
$script:clipboardTrim = 'clipboard-text.trim'
$script:imageSave = 'clipboard-image.save-png'
$script:selectionTranslation = 'selection-translate.text'
$script:clipboardTranslation = 'clipboard-translate.text'
$script:selectionActions = @($selectionRow,$selectionCopy,$selectionCount,$selectionTranslation,'selection-pin.text')
$script:clipboardActions = @($clipboardRow,$clipboardCopy,$clipboardTrim,$clipboardTranslation,'clipboard-pin.text')
$script:countFields = @('count-words','count-characters','count-nonspace','count-lines')
. (Join-Path $PSScriptRoot '../panel-catalog.ps1')
$script:knownRows = $selectionActions + $clipboardActions + @($imageSave,'context.acquire') + $appRows
$script:contextIds = $knownRows + $countFields + @('panel-search','panel-preview','panel-feedback','source-selection','source-clipboard','source-app')
$script:selectionToken = 'SEL-7K3-ABCD'
$script:selectionCharacters = 12
$script:clipboardToken = 'CLIP-8M4-ABCDEFGHI'
$script:plainBody = "Lexift demo`r`n示例 文本`t42"
$script:richText = ([char]0x3000).ToString() + '  ' + $plainBody + '  ' + [char]0x3000
$script:imageSize = '300 × 180'
$script:longText = $selectionToken + ((1..40 | ForEach-Object {
    [char]10 + ('Line {0:d2} ABCDEFGHIJKLMNOPQRSTUVWXYZ' -f $_)
}) -join '')

function New-ContextCache {
    $cache = New-Cache
    $cache.Add([ValuePattern]::ValueProperty)
    $cache.Add([AutomationElement]::HelpTextProperty)
    $cache.Add([AutomationElement]::ItemStatusProperty)
    return $cache
}

function Assert-PrivateField {
    param([string]$Id, [string]$Field, [string]$Text)
    if (($Id -cne 'panel-preview' -or $Field -cne 'name') -and
        ($Text.Contains($selectionToken.Trim()) -or $Text.Contains($clipboardToken) -or
         $Text.Contains('SEL-7K3') -or $Text.Contains('CLIP-8M4') -or
         $Text.Contains('CLIP-NEW-') -or $Text.Contains('ABCDEFGHIJKLMNOPQRST') -or
         $Text.Contains('Lexift demo') -or $Text.Contains('示例 文本') -or $Text.Contains('测试 β'))) {
        throw 'source text exposed outside the preview'
    }
}

function Read-ContextTree {
    # Limit every read to our foreground process. Check private content even on
    # unnamed descendants. Do not copy a UIA name or value into diagnostics.
    if (-not [Desktop]::Owned($app.Id,$panel) -or [Desktop]::GetForegroundWindow() -ne $panel) {
        throw 'lost panel focus'
    }
    $provider = [AutomationElement]::FromHandle($panel)
    if ($provider.Current.ProcessId -ne $app.Id) { throw 'incorrect UIA provider' }
    $active = $contextCache.Activate()
    try {
        $nodes = $provider.FindAll([TreeScope]::Subtree,[Condition]::TrueCondition)
    } finally { $active.Dispose() }
    $tree = @{}
    foreach ($node in $nodes) {
        $info = $node.Cached
        $id = $info.AutomationId
        $value = $node.GetCachedPropertyValue([ValuePattern]::ValueProperty,$true)
        Assert-PrivateField $id 'name' $info.Name
        Assert-PrivateField $id 'id' $id
        Assert-PrivateField $id 'help' $info.HelpText
        Assert-PrivateField $id 'status' $info.ItemStatus
        if ($value -is [string]) { Assert-PrivateField $id 'value' $value }
        if ($contextIds -cnotcontains $id) { continue }
        if ($tree.ContainsKey($id)) { throw 'duplicate context id' }
        $selected = $node.GetCachedPropertyValue([SelectionItemPattern]::IsSelectedProperty,$true)
        $bounds = $info.BoundingRectangle
        if ($null -eq $bounds -or $null -eq $bounds.PSObject.Properties['IsEmpty']) {
            # A disappearing row can lose its rectangle while UIA builds the
            # cache. Retire the entire snapshot and require a complete one.
            Write-Record 'transitions.jsonl' @{test=$stage; id=$id; event='provider-removed-bounds'}
            throw [ElementNotAvailableException]::new()
        }
        $tree[$id] = @{
            name = $info.Name
            value = $value
            selected = ($selected -is [bool] -and $selected)
            enabled = $info.IsEnabled
            focused = $info.HasKeyboardFocus
            visible = (-not $info.IsOffscreen -and -not $bounds.IsEmpty)
            bounds = $bounds
        }
    }
    return $tree
}

function Get-ContextMismatch {
    param(
        [hashtable]$Tree, [string[]]$Rows, [string]$Selected, [string]$Query,
        [string]$Preview, [string]$Feedback, [string]$Headers, [int[]]$Counts
    )
    if (-not $Tree.ContainsKey('panel-search')) { return 'missing-search' }
    $search = $Tree['panel-search']
    if (-not $search.focused -or -not $search.enabled -or -not $search.visible) { return 'input-focus' }
    if ($search.value -isnot [string] -or $search.value -cne $Query) { return 'input-value' }
    foreach ($id in $knownRows) {
        if ($Tree.ContainsKey($id) -ne ($Rows -contains $id)) { return 'available-rows' }
        if (-not $Tree.ContainsKey($id)) { continue }
        $row = $Tree[$id]
        if ($row.selected -ne ($Selected -eq $id)) { return 'selected-target' }
        if ($row.selected -and (-not $row.visible -or -not $row.enabled)) { return 'active-row' }
    }
    if ($Tree.ContainsKey('app.settings')) {
        $expected = if ($locale -eq 'zh') { '打开设置…' } else { 'Open settings…' }
        if ($Tree['app.settings'].name -cne $expected) { return 'settings-locale' }
    }
    $labels = if ($locale -eq 'zh') {
        @('复制为纯文本 · 选中文字','统计字数 · 选中文字','复制为纯文本 · 剪贴板','去除首尾空白并复制 · 剪贴板','另存为 PNG… · 剪贴板')
    } else {
        @('Copy as plain text · Selection','Count words · Selection','Copy as plain text · Clipboard','Trim and copy · Clipboard','Save as PNG… · Clipboard')
    }
    $actions = @($selectionCopy,$selectionCount,$clipboardCopy,$clipboardTrim,$imageSave)
    for ($i=0; $i -lt $actions.Count; ++$i) {
        $row = $Tree[$actions[$i]]
        if ($null -ne $row -and $row.name -cne $labels[$i]) { return 'command-source-label' }
    }
    if ($Query) {
        foreach ($id in 'source-selection','source-clipboard','source-app') {
            if ($Tree.ContainsKey($id)) { return 'filtered-header' }
        }
        if ($Rows -contains $selectionRow) {
            $label = if ($locale -eq 'zh') { '预览内容 · 选中文字' } else { 'Preview content · Selection' }
            if ($Tree[$selectionRow].name -cne $label) { return 'selection-name' }
        }
        if ($Rows -contains $clipboardRow) {
            $label = if ($locale -eq 'zh') { '预览内容 · 剪贴板' } else { 'Preview content · Clipboard' }
            if ($Tree[$clipboardRow].name -cne $label) { return 'clipboard-name' }
        }
    }
    if ($Headers) {
        $lastY = $search.bounds.Top
        foreach ($id in $Rows) {
            $y = $Tree[$id].bounds.Top
            if ($lastY -ge $y) { return 'group-order' }
            $lastY = $y
        }
        if ($Rows -contains $selectionRow) {
            $label = if ($locale -eq 'zh') { '选中文字' } else { 'Selection' }
            $header = $Tree['source-selection']
            $expectedLength = switch ($Headers) {
                long { $longText.Length }
                mixed { 8 }
                default { $selectionCharacters }
            }
            if (-not $header -or $header.name -notlike "*$label*" -or $header.name -notmatch "(?<!\d)$expectedLength(?!\d)" -or
                $header.bounds.Top -ge $Tree[$selectionRow].bounds.Top) { return 'selection-header' }
        }
        if ($Rows -contains $clipboardRow) {
            $label = if ($locale -eq 'zh') { '剪贴板' } else { 'Clipboard' }
            $header = $Tree['source-clipboard']
            $size = switch ($Headers) {
                image { $imageSize }
                rich { "(?<!\d)$($richText.Length - 1)(?!\d)" }
                changed { '(?<!\d)15(?!\d)' }
                whitespace { '(?<!\d)4(?!\d)' }
                default { '(?<!\d)18(?!\d)' }
            }
            if (-not $header -or $header.name -notlike "*$label*" -or $header.name -notmatch $size -or
                $header.bounds.Top -ge $Tree[$clipboardRow].bounds.Top) { return 'clipboard-header' }
        }
    }
    if ($Preview -eq 'statistics') {
        if ($Counts.Count -ne 4 -or -not $Tree.ContainsKey('panel-preview') -or
            $Tree['panel-preview'].name -notin '字数统计','Word count') { return 'missing-counts' }
        for ($i=0; $i -lt 4; ++$i) {
            $field = $Tree[$countFields[$i]]
            if ($null -eq $field -or -not $field.visible -or
                $field.name -notmatch " $($Counts[$i])$") { return $countFields[$i] }
        }
        return ''
    }
    foreach ($id in $countFields) {
        if ($Tree.ContainsKey($id)) { return 'stale-statistics' }
    }
    if ($Preview) {
        if (-not $Tree.ContainsKey('panel-preview') -or -not $Tree['panel-preview'].visible) { return 'missing-preview' }
        $name = $Tree['panel-preview'].name
        $expectedClipboard = if ($Headers -eq 'rich') { $richText } else { $clipboardToken }
        if ($name.Contains($selectionToken) -ne ($Preview -eq 'selection') -or
            $name.Contains($expectedClipboard) -ne ($Preview -eq 'text') -or
            $name.Contains($imageSize) -ne ($Preview -eq 'image')) { return 'preview-source' }
        $text = if ($Headers -eq 'long') { $longText.Substring(0,1024) } else { $selectionToken }
        if ($Preview -eq 'selection' -and -not $name.EndsWith("  $text",[StringComparison]::Ordinal)) {
            return 'selection-range'
        }
        if ($Preview -eq 'text' -and -not $name.EndsWith("  $expectedClipboard",[StringComparison]::Ordinal)) {
            return 'clipboard-range'
        }
    } elseif ($Tree.ContainsKey('panel-preview')) { return 'unexpected-preview' }

    if ($Feedback) {
        if (-not $Tree.ContainsKey('panel-feedback') -or -not $Tree['panel-feedback'].visible -or
            $Tree['panel-feedback'].name -notlike "*$Feedback*") { return 'feedback' }
    }
    return ''
}

function Get-GeometryMismatch {
    param([hashtable]$Tree, [string]$Selected)
    $client = [Desktop]::Client($app.Id,$panel)
    if (-not $display.Work.Contains($client) -or [Desktop]::GetDpiForWindow($panel) -ne $display.Dpi) {
        return 'wrong-work-area'
    }
    if ([Math]::Abs($client.Left + $client.Right - $display.Work.Left - $display.Work.Right) -gt 3) {
        return 'horizontal-placement'
    }
    # Content grows down from the original app-only client. The search
    # origin remains stable as additional context becomes available.
    $top = $display.Work.Top + [Math]::Round(($display.Work.Height - $display.Scale($panelInitialHeight)) * 0.23)
    if ([Math]::Abs($client.Top - $top) -gt 1) {
        return 'vertical-placement'
    }
    foreach ($id in (@('panel-search',$Selected,'panel-preview','panel-feedback') + $countFields)) {
        if (-not $id -or -not $Tree.ContainsKey($id)) { continue }
        $rect = $Tree[$id].bounds
        if ($rect.Width -lt 1 -or $rect.Height -lt 1 -or $rect.Left -lt $client.Left - 1 -or
            $rect.Right -gt $client.Right + 1 -or $rect.Top -lt $client.Top - 1 -or
            $rect.Bottom -gt $client.Bottom + 1) { return 'clipped-control' }
    }
    $inputRect = $Tree['panel-search'].bounds
    if ($null -eq $script:anchor) { $script:anchor = $inputRect }
    if ([Math]::Abs($anchor.Left - $inputRect.Left) -gt 1 -or
        [Math]::Abs($anchor.Top - $inputRect.Top) -gt 1) { return 'search-moved' }
    return ''
}

function Wait-ContextState {
    param(
        [Parameter(Mandatory)][string]$Check,
        [string[]]$Rows = $appRows, [string]$Selected = 'app.settings',
        [string]$Query = '', [ValidateSet('','selection','text','image','statistics')][string]$Preview = '',
        [int[]]$Counts=@(),
        [string]$Feedback = '', [ValidateSet('','text','image','long','rich','changed','mixed','whitespace')][string]$Headers = '',
        [int]$Timeout = 3200
    )
    $script:stage = "$scene/$Check"
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        try {
            $tree = Read-ContextTree
            $script:observed = @{
                rows = @($knownRows | Where-Object { $tree.ContainsKey($_) })
                selected = @($knownRows | Where-Object { $tree.ContainsKey($_) -and $tree[$_].selected })
                preview = $tree.ContainsKey('panel-preview')
                feedback = $tree.ContainsKey('panel-feedback')
            }
            $script:mismatch = Get-ContextMismatch $tree $Rows $Selected $Query $Preview $Feedback $Headers $Counts
            if (-not $mismatch) { $script:mismatch = Get-GeometryMismatch $tree $Selected }
            if (-not $mismatch) {
                $client = [Desktop]::Client($app.Id,$panel)
                Write-Record 'checks.jsonl' @{
                    test=$stage; locale=$locale; dpi=$display.Dpi; focused=$true; verified=$observed
                    width=$client.Width; height=$client.Height; from_hotkey_ms=$sinceKey.ElapsedMilliseconds
                }
                return
            }
        } catch [ElementNotAvailableException] { $script:mismatch = 'provider-replaced' }
        [Threading.Thread]::Sleep(20)
    } while ($timer.ElapsedMilliseconds -lt $Timeout)
    throw 'context state did not settle'
}

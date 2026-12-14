using namespace Lexift.Appearance
using namespace System.Windows.Automation

# These are fixtures from the reviewed product theme, in display sRGB.
$palette = @{
    light = @{ background = 'FCFCFE'; primary = @('7154BF','1668AC','00796B','AE5612','B53B6B','555965') }
    dark = @{ background = '1C1C25'; primary = @('BCA6FF','82C3FF','59D4BE','FFB26C','FF96BA','BFC3D0') }
}
$labels = @{
    zh = @('浅色','深色','跟随系统','柔紫','湖蓝','青绿','暖橙','玫粉','石墨')
    en = @('Light','Dark','System','Lavender','Lake','Teal','Amber','Rose','Graphite')
}
$accents = @('lavender','lake','teal','amber','rose','graphite')
$choices = @('theme-light','theme-dark','theme-system') + @($accents | ForEach-Object { "accent-$_" })

function Get-SystemChoice {
    $light = Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' -Name AppsUseLightTheme -ErrorAction SilentlyContinue
    if ($null -eq $light) { return 'unknown' }
    if ($light -eq 0) { return 'dark' }
    return 'light'
}

function Test-Controls {
    param([IntPtr]$Window, [hashtable]$Tree, [string]$Theme, [string]$Accent)
    $client = [Desktop]::Client($app.Id, $Window)
    for ($i = 0; $i -lt $choices.Count; $i++) {
        $id = $choices[$i]
        $item = $Tree[$id]
        if ($item.name -cne $labels[$language][$i]) { throw "wrong accessible name $id" }
        if ($item.role -notin 'ControlType.Button', 'ControlType.RadioButton', 'ControlType.CheckBox') {
            throw "unexpected UIA role $id"
        }
        if (-not $item.enabled -or $item.offscreen) { throw "control unavailable $id" }
        if ($null -eq $item.selected -or $item.selected -ne ($id -in "theme-$Theme", "accent-$Accent")) {
            throw "unexpected selection $id"
        }
        if ($item.x -lt 0 -or $item.y -lt 0 -or $item.width -lt 20 -or $item.height -lt 20 -or
            $item.x + $item.width -gt $client.Width -or $item.y + $item.height -gt $client.Height) {
            throw "clipped or undersized control $id"
        }
        foreach ($otherId in $choices | Select-Object -First $i) {
            $other = $Tree[$otherId]
            if ($item.x -lt $other.x + $other.width -and $item.x + $item.width -gt $other.x -and
                $item.y -lt $other.y + $other.height -and $item.y + $item.height -gt $other.y) {
                throw "overlapping controls $id $otherId"
            }
        }
    }
}

function Measure-Choice {
    param([Pixels]$Frame, [object]$Region, [string]$Color)
    return $Frame.CountRegion($Color, 4, $Region.x, $Region.y, $Region.width, $Region.height)
}

function Get-SelectionColor {
    param([string]$Mode, [string]$Primary)
    $weight = if ($Mode -eq 'light') { 0.10 } else { 0.17 }
    $channels = foreach ($offset in 0,2,4) {
        $base = [Convert]::ToInt32($palette[$Mode].background.Substring($offset, 2), 16)
        $foreground = [Convert]::ToInt32($Primary.Substring($offset, 2), 16)
        $value = [int][Math]::Round($base * (1 - $weight) + $foreground * $weight)
        $value.ToString('X2')
    }
    return $channels -join ''
}

function Read-AccentRings {
    param([Pixels]$Frame, $Tree, [string]$Mode, [int]$Dpi)
    $scale = $Dpi / 96.0
    $counts = @{}
    foreach ($name in $accents) {
        $node = $Tree["accent-$name"]
        $hue = $palette[$Mode].primary[$accents.IndexOf($name)]
        # The fill has a 16 DIP radius. Only an active 22 DIP ring can
        # have opaque swatch-colored pixels out here, above the caption.
        $center = $node.x + $node.width / 2.0
        $x = [int][Math]::Ceiling($center + 17.5 * $scale)
        $w = [int][Math]::Ceiling(6 * $scale)
        $h = [int][Math]::Floor(55 * $scale)
        $counts[$name] = $Frame.CountRegion($hue,6,$x,$node.y,$w,$h)
    }
    return $counts
}

function Save-SettingsState {
    param([IntPtr]$Window, [string]$Theme, [string]$Accent, [string]$Stem)
    $script:stage = "settings $Stem"
    $first = Wait-Controls $Window $choices @("theme-$Theme", "accent-$Accent")
    # FindAll caches nodes one by one. The click can commit between reading
    # two adjacent swatches. Retain mixed reads and independently require
    # two consistent, exclusive selections after presentation.
    $observed = @($choices | Where-Object { $first[$_].selected })
    if ($observed.Count -ne 2) {
        Write-Record 'transitions.jsonl' @{shot=$Stem; selected=$observed; phase='before-DwmFlush'}
    }
    $mode = if ($Theme -eq 'system') { Get-SystemChoice } else { $Theme }
    $shot = Save-Client $Window "$Stem-settings"
    $tree = Read-Controls $Window
    $script:lastTree = $tree
    Test-Controls $Window $tree $Theme $Accent
    [void][Desktop]::DwmFlush()
    $script:lastTree = Read-Controls $Window
    Test-Controls $Window $lastTree $Theme $Accent
    if ($mode -eq 'unknown') { throw 'system appearance unavailable' }
    $expected = $palette[$mode]
    $color = $expected.primary[$accents.IndexOf($Accent)]
    $background = $shot.Count($expected.background, 2)
    $thumbnail = Measure-Choice $shot $tree["theme-$Theme"] $color
    $swatch = Measure-Choice $shot $tree["accent-$Accent"] $color
    $rings = Read-AccentRings $shot $tree $mode ([Desktop]::GetDpiForWindow($Window))
    Write-Record 'settings.jsonl' ([ordered]@{
        ring_pixels = $rings
        shot = "$Stem-settings.png"
        language = $language
        dpi = [Desktop]::GetDpiForWindow($Window)
        width = $shot.Width
        height = $shot.Height
        mode = $mode
        preference = $Theme
        accent = $Accent
        expected_rgb = $color
        background_pixels = $background
        selected_theme_accent_pixels = $thumbnail
        selected_swatch_pixels = $swatch
        controls = $tree
    })
    if ($background -lt $shot.Width * $shot.Height * 0.1) { throw 'settings background color mismatch' }
    if ($thumbnail -lt 16 -or $swatch -lt 24) { throw 'settings accent not rendered' }
    foreach ($name in $accents) {
        if ($name -eq $Accent) {
            if ($rings[$name] -lt 5) { throw 'selected ring is missing' }
        } elseif ($rings[$name] -ne 0) { throw 'another color has a selection ring' }
    }
    $script:settingsCount++
}

function Save-PanelState {
    param([IntPtr]$Window, [string]$Mode, [string]$Accent, [string]$Stem)
    $script:stage = "panel $Stem"
    $selectedId = if ($Mode -eq 'light') { 'app.settings' } else { 'app.toggle-theme' }
    $tree = Wait-Controls $Window @('panel-search', 'app.settings', 'app.toggle-theme') @($selectedId)
    $search = $tree['panel-search']
    $shot = Save-Client $Window "$Stem-panel"
    $expected = $palette[$Mode]
    $color = $expected.primary[$accents.IndexOf($Accent)]
    $background = $shot.Count($expected.background, 2)
    $accentPixels = $shot.Count($color, 4)
    $selected = Get-SelectionColor $Mode $color
    $row = $tree[$selectedId]
    $highlight = $shot.CountRegion($selected, 2, $row.x, $row.y, $row.width, $row.height)
    Write-Record 'panel.jsonl' ([ordered]@{
        shot = "$Stem-panel.png"
        language = $language
        dpi = [Desktop]::GetDpiForWindow($Window)
        width = $shot.Width
        height = $shot.Height
        mode = $Mode
        accent = $Accent
        expected_rgb = $color
        background_pixels = $background
        accent_pixels = $accentPixels
        selected_rgb = $selected
        selected_command = $selectedId
        selected_pixels = $highlight
        controls = $tree
    })
    $expectedLabel = if ($language -eq 'zh') { '搜索命令' } else { 'Search commands' }
    if (-not $search.enabled -or -not $search.focused -or $search.offscreen -or
        $search.role -ne 'ControlType.Edit' -or $search.name -cne $expectedLabel) {
        throw 'inaccessible search box'
    }
    if ($background -lt $shot.Width * $shot.Height * 0.1) { throw 'panel background color mismatch' }
    if ($accentPixels -lt 10) { throw 'panel accent not rendered' }
    if ($highlight -lt $row.width * $row.height * 0.25) { throw 'selected command highlight color mismatch' }
    $script:panelCount++
}

function Test-Keyboard {
    param([IntPtr]$Window, [string]$Prefix)
    $script:stage = "keyboard $Prefix"
    $order = [Collections.Generic.List[string]]::new()
    $tested = $false
    for ($i = 0; $i -lt 24; $i++) {
        Send-Key $Window 9
        $tree = Wait-Controls $Window $choices
        $active = @($choices | Where-Object { $tree[$_].focused })
        if ($active.Count -gt 1) { throw 'multiple keyboard targets' }
        if ($active.Count -eq 0) { continue }
        $id = $active[0]
        if (-not $order.Contains($id)) { $order.Add($id) }
        if (-not $tested -and $id.StartsWith('theme-') -and $tree[$id].selected -eq $false) {
            Save-Client $Window "$Prefix-focus" | Out-Null
            Send-Key $Window 0x20
            Wait-Controls $Window $choices @($id) | Out-Null
            Save-Client $Window "$Prefix-keyboard-selection" | Out-Null
            $tested = $true
        }
        if ($order.Count -eq $choices.Count -and $tested) { break }
    }
    Write-Record 'keyboard.jsonl' ([ordered]@{ case = $Prefix; order = $order.ToArray(); activated = $tested })
    if ($order.Count -ne $choices.Count -or -not $tested) { throw 'incomplete keyboard access' }
}

function Test-LinkedWindow {
    param([IntPtr]$Settings, [Desktop+Display]$Destination, [string]$Accent, [string]$Prefix)
    $script:stage = "open linked panel $Prefix"
    $x = $Destination.Work.Left + 40
    $y = $Destination.Work.Top + 40
    $origin = [Desktop]::Cursor()
    $attempts = 0
    do {
        $attempts++
        [Desktop]::Move($x,$y)
        $clock = [Diagnostics.Stopwatch]::StartNew()
        do {
            [Threading.Thread]::Sleep(8)
            $before = [Desktop]::Cursor()
            if ($before.X -eq $x -and $before.Y -eq $y) { break }
            if ($before.X -ne $origin.X -or $before.Y -ne $origin.Y) {
                throw 'unexpected input while moving to destination'
            }
        } while ($clock.ElapsedMilliseconds -lt 160)
        if ($before.X -eq $x -and $before.Y -eq $y) { break }
    } while ($attempts -lt 3)
    if ($before.X -ne $x -or $before.Y -ne $y) { throw 'pointer did not reach destination' }
    Send-Key $Settings 0x4b 0x11
    $panel = Wait-Window 'Lexift Next'
    $after = [Desktop]::Cursor()
    $actual = [Desktop]::Client($app.Id,$panel)
    Write-Record 'placement.jsonl' ([ordered]@{
        case = $Prefix
        pointer_attempts = $attempts
        target_dpi = $Destination.Dpi
        actual_dpi = [Desktop]::GetDpiForWindow($panel)
        inside = $Destination.Work.Contains($actual)
        pointer_unchanged = $after.X -eq $before.X -and $after.Y -eq $before.Y
        window = $actual
    })
    if ([Desktop]::GetDpiForWindow($panel) -ne $Destination.Dpi -or
        -not $Destination.Work.Contains($actual)) {
        throw 'panel did not open on cursor display'
    }
    Save-PanelState $panel 'light' $Accent "$Prefix-light"
    $script:stage = "toggle theme $Prefix"
    Send-Key $panel 0x28
    Send-Key $panel 0x0d
    Wait-Controls $Settings $choices @('theme-dark') | Out-Null
    if ([Desktop]::GetForegroundWindow() -ne $panel) { throw 'theme toggle changed foreground' }
    Save-PanelState $panel 'dark' $Accent "$Prefix-dark"
    Save-SettingsState $Settings 'dark' $Accent "$Prefix-dark"
    Send-Key $panel 0x1b
    Wait-Window 'Lexift Next' -Closed
    if ((Wait-Window $settingsTitle) -ne $Settings) { throw 'settings was recreated' }
    $script:linkedCount++
}

function Test-Layout {
    param([IntPtr]$Settings, [Desktop+Display]$Display, [Desktop+Display]$Other, [string]$Size, [string[]]$Swatches)
    $prefix = "$language-$($Display.Dpi)-$Size"
    $script:stage = "layout $prefix"
    if ($Size -eq 'narrow') { [Desktop]::Place($app.Id, $Settings, $Display, 688, 500) }
    else { [Desktop]::Place($app.Id, $Settings, $Display, 950, 680) }
    [Threading.Thread]::Sleep(200)
    Wait-Controls $Settings $choices | Out-Null
    Invoke-Control $Settings 'accent-lavender'
    Invoke-Control $Settings 'theme-dark'
    Wait-Controls $Settings $choices @('theme-dark', 'accent-lavender') | Out-Null
    Invoke-Control $Settings 'theme-system'
    Save-SettingsState $Settings 'system' 'lavender' "$prefix-system"
    Test-Keyboard $Settings $prefix
    foreach ($accent in $Swatches) {
        $script:stage = "pointer $prefix $accent"
        Invoke-Control $Settings 'theme-light'
        Invoke-Control $Settings "accent-$accent"
        Save-SettingsState $Settings 'light' $accent "$prefix-$accent-light"
        Test-LinkedWindow $Settings $Other $accent "$prefix-$accent"
    }
}

function Test-PanelLaunch {
    param([string]$Locale)
    $panel = Start-Lexift $Locale
    try {
        $script:stage = "startup panel $Locale"
        $tree = Wait-Controls $panel @('panel-search')
        Save-Client $panel "$Locale-startup" | Out-Null
        $query = if ($Locale -eq 'zh') { '设置' } else { 'Settings' }
        [Desktop]::Unicode($app.Id, $panel, $query)
        [Threading.Thread]::Sleep(140)
        Save-Client $panel "$Locale-query" | Out-Null
        $criterion = [PropertyCondition]::new([AutomationElement]::AutomationIdProperty, 'panel-search')
        $field = [AutomationElement]::FromHandle($panel).FindFirst([TreeScope]::Descendants, $criterion)
        $matched = $field.GetCurrentPropertyValue([ValuePattern]::ValueProperty) -ceq $query
        Write-Record 'launch.jsonl' ([ordered]@{
            language = $Locale
            focused = $tree['panel-search'].focused
            value_matches = $matched
        })
        if (-not $matched) { throw 'search did not accept Unicode input' }
        Send-Key $panel 0x0d
        $settings = Wait-Window $settingsTitle
        Wait-Window 'Lexift Next' -Closed
        Wait-Controls $settings $choices | Out-Null
    } finally { Stop-Lexift }
}

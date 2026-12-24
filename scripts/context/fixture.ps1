using namespace Lexift.Appearance
using namespace Lexift.Background

function Set-ContextScene {
    param([ValidateSet('dual','selection','text','image','long','empty','late-selection','late-clipboard',
        'stale','unavailable','late-image','rich','mixed','write-busy','write-fail','write-stale','whitespace')][string]$Name)
    if ($app.HasExited -or [IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$app.Id) {
        throw 'missing test profile handshake'
    }
    $script:scene = $Name
    [IO.File]::WriteAllText((Join-Path $directory 'context'),$Name + [Environment]::NewLine,[Text.Encoding]::ASCII)
}

function Open-ContextPanel {
    param([string]$Name)
    $script:stage = "$Name/open"
    $script:anchor = $null
    $script:observed = @{}
    $script:mismatch = ''
    Set-ContextScene $Name
    if ([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero) { throw 'previous panel still open' }
    if ([Desktop]::GetForegroundWindow() -ne $source.Window) { Set-TestFocus }
    # The controlled source stays on the primary monitor. Move the pointer
    # with our settings window to exercise both same-screen and split cases.
    $bounds = [Desktop]::Client($app.Id,$settings)
    [Desktop]::Move(($bounds.Left + 24),($bounds.Top + 22))
    $script:sinceKey = [Diagnostics.Stopwatch]::StartNew()
    $script:panel = Open-HotPanel
    Write-Record 'checks.jsonl' @{test=$stage; locale=$locale; dpi=$display.Dpi; input_ms=$sinceKey.ElapsedMilliseconds}
}

function Close-ContextPanel {
    param([switch]$ByHotkey)
    $script:stage = "$scene/close"
    if ($ByHotkey) {
        if ([Lexift.Background.Source]::Free(1,32)) { throw 'shortcut no longer registered' }
        Send-Key $panel 32 18
    } else { Send-Key $panel 27 }
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    $script:panel = [IntPtr]::Zero
    $script:lastTree = @{}
    Write-Record 'checks.jsonl' @{test=$stage; locale=$locale; restored=$true; hotkey=[bool]$ByHotkey}
}

function Save-ContextPanel {
    param([string]$Check, [switch]$ImagePreview, [switch]$Statistics)
    $script:stage = "$scene/capture-$Check"
    $stem = "$locale-$($display.Dpi)-$Check"
    [Threading.Thread]::Sleep(200)
    # Captures here are limited to collapsed panels or a synthetic image.
    if ($NativeSelection -ne 'None' -or [IO.File]::ReadAllText((Join-Path $directory 'context')).Trim() -cne $scene) {
        throw 'capture requires a synthetic profile'
    }
    $tree = Read-ContextTree
    if ($tree.ContainsKey('panel-preview') -ne ($ImagePreview -or $Statistics) -or
        ($Statistics -and $tree['panel-preview'].name -notin '字数统计','Word count') -or
        ($ImagePreview -and -not $tree['panel-preview'].name.Contains($imageSize))) {
        throw 'unexpected preview while capturing'
    }
    $pixels = Save-Client $panel $stem
    if ($ImagePreview) {
        $saved = [Drawing.Bitmap]::new((Join-Path $evidence "$stem.png"))
        try { $metrics = Measure-ImagePreview $pixels $saved }
        finally { $saved.Dispose() }
    } else {
        if ($pixels.Count('3B6BD8',6) -gt 150 -or $pixels.Count('1FA688',6) -gt 150) {
            throw 'image rendered before expansion'
        }
        $metrics = @{absent=$true}
    }
    Write-Record 'checks.jsonl' @{test=$stage; capture=$stem; image=$metrics}
}

function Measure-ImagePreview {
    param([Pixels]$Pixels, [Drawing.Bitmap]$Bitmap)
    # Locate the two independently colored halves in rendered pixels, not the
    # UIA container. Check aspect, orientation and the transparent interior.
    $blue = '3B6BD8'
    $green = '1FA688'
    # The leftmost 8 source pixels are half-transparent pink. These are the
    # straight-alpha composites over the two known preview backgrounds.
    $pink = if ($theme -eq 'light') { 'F4AABF' } else { '8C435A' }
    $xs = for ($x = 0; $x -lt $Pixels.Width; ++$x) {
        if ($Pixels.CountRegion($blue,6,$x,0,1,$Pixels.Height) -gt 6 -or
            $Pixels.CountRegion($green,6,$x,0,1,$Pixels.Height) -gt 6 -or
            $Pixels.CountRegion($pink,10,$x,0,1,$Pixels.Height) -gt 24) { $x }
    }
    $ys = for ($y = 0; $y -lt $Pixels.Height; ++$y) {
        if ($Pixels.CountRegion($blue,6,0,$y,$Pixels.Width,1) -gt 6 -and
            $Pixels.CountRegion($green,6,0,$y,$Pixels.Width,1) -gt 6) { $y }
    }
    if (@($xs).Count -lt 60 -or @($ys).Count -lt 36) { throw 'image too small or missing' }
    if ([Math]::Abs($xs[0] + $xs[-1] + 1 - $Pixels.Width) -gt 3) { throw 'image not centered' }
    $w = $xs[-1] - $xs[0] + 1
    $h = $ys[-1] - $ys[0] + 1
    if ([Math]::Abs($w - ($h * 300 / 180)) -gt 5) { throw 'image aspect ratio changed' }
    $left = $Pixels.CountRegion($blue,6,$xs[0],$ys[0],[int]($w / 2),$h)
    $right = $Pixels.CountRegion($green,6,$xs[0] + [int]($w / 2),$ys[0],[int]($w / 2),$h)
    $stripe = $Pixels.CountRegion($pink,10,$xs[0],$ys[0],[int]($w * 8 / 300),$h)
    if ($stripe -lt ($w * 8 / 300 - 1.5) * $h) { throw 'missing partial alpha on left edge' }
    foreach ($count in $left,$right) {
        $fraction = $count / ($w * $h)
        if ($fraction -lt 0.40 -or $fraction -gt 0.47) { throw 'unexpected color, orientation or alpha area' }
    }
    $x = $xs[0] + [int]($w / 2)
    $y = $ys[0] + [int]($h / 2)
    # The transparent center should match the preview surface on both themes.
    $color = $Bitmap.GetPixel($x,$y)
    $tone = [Math]::Round(($color.R + $color.G + $color.B) / 3)
    if (($theme -eq 'dark' -and ($tone -lt 10 -or $tone -gt 125)) -or
        ($theme -eq 'light' -and $tone -lt 190) -or
        [Math]::Abs($color.R - $color.B) -gt 40 -or [Math]::Abs($color.G - $color.B) -gt 40) {
        throw 'transparent center not composited on theme'
    }
    return @{width=$w; height=$h; blue=$left; green=$right; half_alpha=$stripe; center_tone=$tone}
}

function Assert-ContextHistory {
    param([string]$Check, [string[]]$Expected = @())
    $script:stage = "database/$Check"
    $database = Join-Path $directory 'recent.sqlite3'
    $checkHistory = Join-Path $PSScriptRoot '../background/check-history.py'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    [Threading.Thread]::Sleep(240)
    do {
        if (-not [IO.File]::Exists($database)) {
            if ($Expected.Count -eq 0) { break }
        } else {
            $checkResult = python -I -B $checkHistory $database @Expected 2>&1
            if ($LASTEXITCODE -eq 0) { break }
        }
        if ($timer.ElapsedMilliseconds -ge 2500) { throw 'invalid command history' }
        [Threading.Thread]::Sleep(65)
    } while ($true)
    foreach ($file in @($configuration,$database)) {
        if (-not [IO.File]::Exists($file)) { continue }
        if ((Get-Item -LiteralPath $file).Length -gt 1MB) { throw 'unexpected profile file size' }
        $bytes = [IO.File]::ReadAllBytes($file)
        foreach ($encoding in [Text.Encoding]::UTF8,[Text.Encoding]::Unicode) {
            $text = $encoding.GetString($bytes)
            if ($text.Contains($selectionToken) -or $text.Contains('SEL-7K3') -or $text.Contains($clipboardToken) -or
                $text.Contains('Lexift demo') -or $text.Contains('示例 文本') -or $text.Contains('测试 β')) {
                throw 'source text persisted'
            }
        }
    }
    Write-Record 'checks.jsonl' @{test=$stage; locale=$locale; dpi=$display.Dpi; successful_ids=$Expected; private=$true}
}
